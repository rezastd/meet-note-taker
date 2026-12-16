use crate::audio::resample::{downmix_to_mono, f32_to_i16, AudioResampler};
use crate::error::{AppError, AppResult};
use hound::{SampleFormat, WavSpec, WavWriter};
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Decodes WAV, MP3, FLAC, OGG, M4A, or MP4 audio tracks into a normalized 16 kHz mono 16-bit WAV.
/// Returns the duration in seconds.
pub fn decode_audio_to_16k_mono_wav(input_path: &Path, output_wav_path: &Path) -> AppResult<i64> {
    let file = File::open(input_path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = input_path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| AppError::Audio(format!("Unsupported audio/video format: {e}")))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        .ok_or_else(|| AppError::Audio("No playable audio track found in file".into()))?
        .clone();

    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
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
    let mut resampler: Option<(u32, AudioResampler)> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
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

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec_buf = *decoded.spec();
                let channels = spec_buf.channels.count().max(1);
                let src_rate = spec_buf.rate;
                let mut sample_buf =
                    SampleBuffer::<f32>::new(decoded.capacity() as u64, spec_buf);
                sample_buf.copy_interleaved_ref(decoded);
                let mono = downmix_to_mono(sample_buf.samples(), channels);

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
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(_)) => break,
            Err(e) => return Err(AppError::Audio(format!("Audio decode error: {e}"))),
        }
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

    Ok((total_16k_samples / 16_000) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn decodes_48k_stereo_wav_to_16k_mono() {
        let tmp = std::env::temp_dir().join("folio_test_import");
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("input_48k.wav");
        let dst = tmp.join("output_16k.wav");

        let spec = WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&src, spec).unwrap();
            for i in 0..48_000 * 2 {
                let s = ((2.0 * PI * 440.0 * (i as f32) / 48_000.0).sin() * 10000.0) as i16;
                w.write_sample(s).unwrap();
                w.write_sample(s).unwrap();
            }
            w.finalize().unwrap();
        }

        let secs = decode_audio_to_16k_mono_wav(&src, &dst).unwrap();
        assert_eq!(secs, 2);

        let reader = hound::WavReader::open(&dst).unwrap();
        assert_eq!(reader.spec().sample_rate, 16_000);
        assert_eq!(reader.spec().channels, 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
