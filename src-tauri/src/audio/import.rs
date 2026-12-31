use crate::audio::resample::{downmix_to_mono, f32_to_i16, AudioResampler};
use crate::error::{AppError, AppResult};
use hound::{SampleFormat, WavSpec, WavWriter};
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia_opus::OpusDecoder;

/// Builds Symphonia's default codec registry augmented with the pure-Rust
/// `symphonia-opus` decoder at `Tier::Fallback` so `.ogg`/`.opus`/`.webm`/`.mkv`
/// Opus audio decodes natively with zero C or `ffmpeg` dependencies.
pub fn build_codec_registry() -> CodecRegistry {
    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);
    codecs
}

/// Decodes WAV, MP3, FLAC, OGG, Opus, M4A, MP4, WebM, or MKV audio tracks into
/// a normalized 16 kHz mono 16-bit WAV. Returns the duration in seconds.
pub fn decode_audio_to_16k_mono_wav(input_path: &Path, output_wav_path: &Path) -> AppResult<i64> {
    decode_audio_to_16k_mono_wav_with_progress(input_path, output_wav_path, None, |_| {})
}

/// Same as [`decode_audio_to_16k_mono_wav`], with pre-flight validation,
/// percent progress callbacks (`0..=100`), cancellation polling, and automatic
/// cleanup of any partial output WAV on error or cancellation.
pub fn decode_audio_to_16k_mono_wav_with_progress(
    input_path: &Path,
    output_wav_path: &Path,
    cancel_flag: Option<&AtomicBool>,
    mut on_progress: impl FnMut(u8),
) -> AppResult<i64> {
    let meta = std::fs::metadata(input_path).map_err(|e| {
        AppError::NotFound(format!("File not found ({}): {e}", input_path.display()))
    })?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(AppError::Audio(
            "Selected audio/video file is empty or unreadable.".into(),
        ));
    }

    let result = decode_inner(input_path, output_wav_path, cancel_flag, &mut on_progress);
    if result.is_err() {
        let _ = std::fs::remove_file(output_wav_path);
    }
    result
}

fn decode_inner(
    input_path: &Path,
    output_wav_path: &Path,
    cancel_flag: Option<&AtomicBool>,
    on_progress: &mut impl FnMut(u8),
) -> AppResult<i64> {
    let file = File::open(input_path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = input_path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| AppError::Audio(format!("Unsupported audio/video format: {e}")))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| AppError::Audio("No playable audio track found in file".into()))?
        .clone();

    let track_id = track.id;
    let total_frames_hint = track.num_frames;
    let codec_params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| AppError::Audio("Track does not carry audio codec parameters".into()))?
        .clone();

    let codecs = build_codec_registry();
    let mut decoder = codecs
        .make_audio_decoder(&codec_params, &AudioDecoderOptions::default())
        .map_err(|e| AppError::Audio(format!("Failed to initialize audio decoder: {e}")))?;

    if let Some(parent) = output_wav_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let spec = WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(output_wav_path, spec)
        .map_err(|e| AppError::Audio(format!("Failed to create output WAV: {e}")))?;

    let mut total_16k_samples: u64 = 0;
    let mut decoded_src_frames: u64 = 0;
    let mut packet_count: u64 = 0;
    let mut last_percent: u8 = 0;
    let mut interleaved: Vec<f32> = Vec::new();
    let mut resampler: Option<(u32, AudioResampler)> = None;

    on_progress(0);

    loop {
        if packet_count.is_multiple_of(64) && cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed))
        {
            drop(writer);
            return Err(AppError::Audio("Audio import cancelled.".into()));
        }

        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                continue;
            }
            Err(e) => return Err(AppError::Audio(format!("Error reading audio packet: {e}"))),
        };
        packet_count += 1;

        if packet.track_id != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let buf_spec = decoded.spec();
                let src_rate = buf_spec.rate();
                let channels = buf_spec.channels().count().max(1);
                let frames = decoded.frames() as u64;
                decoded_src_frames = decoded_src_frames.saturating_add(frames);

                interleaved.clear();
                decoded.copy_to_vec_interleaved(&mut interleaved);
                let mono = downmix_to_mono(&interleaved, channels);

                let needs_new = resampler.as_ref().is_none_or(|(r, _)| *r != src_rate);
                if needs_new {
                    if let Some((_, mut prev)) = resampler.take() {
                        for s in prev.flush() {
                            writer
                                .write_sample(f32_to_i16(s))
                                .map_err(|e| AppError::Audio(e.to_string()))?;
                            total_16k_samples += 1;
                        }
                    }
                    resampler = Some((src_rate, AudioResampler::new(src_rate, 16_000)));
                }

                if let Some((_, ref mut rs)) = resampler {
                    let resampled = rs.process(&mono);
                    for s in &resampled {
                        writer
                            .write_sample(f32_to_i16(*s))
                            .map_err(|e| AppError::Audio(e.to_string()))?;
                    }
                    total_16k_samples += resampled.len() as u64;
                }

                if let Some(total) = total_frames_hint {
                    if let Some(ratio) = decoded_src_frames.saturating_mul(100).checked_div(total) {
                        let pct = ratio.min(99) as u8;
                        if pct >= last_percent.saturating_add(2) {
                            last_percent = pct;
                            on_progress(pct);
                        }
                    }
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(_)) => break,
            Err(e) => return Err(AppError::Audio(format!("Audio decode error: {e}"))),
        }
    }

    if cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
        drop(writer);
        return Err(AppError::Audio("Audio import cancelled.".into()));
    }

    if let Some((_, mut rs)) = resampler {
        for s in rs.flush() {
            writer
                .write_sample(f32_to_i16(s))
                .map_err(|e| AppError::Audio(e.to_string()))?;
            total_16k_samples += 1;
        }
    }

    writer
        .finalize()
        .map_err(|e| AppError::Audio(format!("Failed to finalize WAV: {e}")))?;

    on_progress(100);
    Ok((total_16k_samples / 16_000) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;
    use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
    use symphonia::core::codecs::audio::AudioCodecParameters;
    use symphonia::core::packet::PacketRef;
    use symphonia::core::units::{Duration, Timestamp};

    fn write_test_wav(path: &Path, sample_rate: u32, channels: u16, secs: u32) {
        let spec = WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut w = WavWriter::create(path, spec).unwrap();
        for i in 0..sample_rate * secs {
            let s = ((2.0 * PI * 440.0 * (i as f32) / sample_rate as f32).sin() * 10000.0) as i16;
            for _ in 0..channels {
                w.write_sample(s).unwrap();
            }
        }
        w.finalize().unwrap();
    }

    #[test]
    fn decodes_48k_stereo_wav_to_16k_mono() {
        let tmp = std::env::temp_dir().join("folio_test_import_wav");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("input_48k.wav");
        let dst = tmp.join("output_16k.wav");

        write_test_wav(&src, 48_000, 2, 2);

        let mut progress = Vec::new();
        let secs =
            decode_audio_to_16k_mono_wav_with_progress(&src, &dst, None, |p| progress.push(p))
                .unwrap();
        assert_eq!(secs, 2);
        assert_eq!(progress.last().copied(), Some(100));

        let reader = hound::WavReader::open(&dst).unwrap();
        assert_eq!(reader.spec().sample_rate, 16_000);
        assert_eq!(reader.spec().channels, 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn registers_pure_rust_opus_decoder_and_decodes_frame() {
        let codecs = build_codec_registry();
        let opus_head: [u8; 19] = [
            b'O', b'p', b'u', b's', b'H', b'e', b'a', b'd', 1, 2, 0x38, 0x01, 0x80, 0xBB, 0x00,
            0x00, 0x00, 0x00, 0,
        ];
        let mut params = AudioCodecParameters::new();
        params
            .for_codec(CODEC_ID_OPUS)
            .with_extra_data(Box::new(opus_head));
        let mut decoder = codecs
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .expect("OpusDecoder must be registered in CodecRegistry");
        let packet_bytes = [0xFC, 0xFF, 0xFE]; // 20 ms Fullband stereo CELT silence frame
        let packet = PacketRef::new(
            0,
            Timestamp::from(0u32),
            Duration::from(960u64),
            &packet_bytes,
        );
        let decoded = decoder.decode_ref(&packet).unwrap();
        assert_eq!(decoded.frames(), 960);
    }

    #[test]
    fn invalid_file_returns_error_and_leaves_no_partial_wav() {
        let tmp = std::env::temp_dir().join("folio_test_import_corrupt");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("corrupt.webm");
        let dst = tmp.join("out.wav");
        std::fs::write(&src, b"not a valid media file").unwrap();

        assert!(decode_audio_to_16k_mono_wav(&src, &dst).is_err());
        assert!(!dst.exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cancelled_decode_aborts_and_removes_partial_wav() {
        let tmp = std::env::temp_dir().join("folio_test_import_cancel");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("long.wav");
        let dst = tmp.join("out.wav");
        write_test_wav(&src, 48_000, 2, 2);

        let cancel = AtomicBool::new(true);
        let err = decode_audio_to_16k_mono_wav_with_progress(&src, &dst, Some(&cancel), |_| {})
            .unwrap_err();
        assert!(err.to_string().to_lowercase().contains("cancelled"));
        assert!(!dst.exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
