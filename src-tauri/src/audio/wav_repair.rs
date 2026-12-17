use crate::audio::resample::{f32_to_i16, resample_mono_f32};
use crate::error::{AppError, AppResult};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Repairs an unfinalized RIFF/WAVE file (e.g. after a crash or force-kill before
/// `WavWriter::finalize()` updated the RIFF and `data` chunk sizes) and returns
/// the repaired duration in whole seconds.
pub fn repair_unfinalized_wav(path: &Path) -> AppResult<i64> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let file_len = file.metadata()?.len();
    if file_len < 44 {
        return Err(AppError::Audio("WAV file is too short to repair".into()));
    }

    let mut riff_head = [0u8; 12];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut riff_head)?;
    if &riff_head[0..4] != b"RIFF" || &riff_head[8..12] != b"WAVE" {
        return Err(AppError::Audio("Not a valid RIFF/WAVE file".into()));
    }
    let existing_riff_size = u32::from_le_bytes([
        riff_head[4],
        riff_head[5],
        riff_head[6],
        riff_head[7],
    ]);

    let mut channels: u16 = 0;
    let mut sample_rate: u32 = 0;
    let mut bits_per_sample: u16 = 0;
    let mut found_fmt = false;

    let mut data_size_offset: Option<u64> = None;
    let mut data_payload_offset: Option<u64> = None;
    let mut existing_data_size: u32 = 0;

    let mut offset: u64 = 12;
    while offset + 8 <= file_len {
        file.seek(SeekFrom::Start(offset))?;
        let mut chunk_hdr = [0u8; 8];
        file.read_exact(&mut chunk_hdr)?;
        let chunk_id = &chunk_hdr[0..4];
        let chunk_size = u32::from_le_bytes([
            chunk_hdr[4],
            chunk_hdr[5],
            chunk_hdr[6],
            chunk_hdr[7],
        ]);

        if chunk_id == b"fmt " {
            if (chunk_size as u64) < 16 || offset + 8 + 16 > file_len {
                return Err(AppError::Audio("Corrupt WAV fmt chunk".into()));
            }
            let mut fmt_buf = [0u8; 16];
            file.read_exact(&mut fmt_buf)?;
            channels = u16::from_le_bytes([fmt_buf[2], fmt_buf[3]]);
            sample_rate = u32::from_le_bytes([fmt_buf[4], fmt_buf[5], fmt_buf[6], fmt_buf[7]]);
            bits_per_sample = u16::from_le_bytes([fmt_buf[14], fmt_buf[15]]);
            found_fmt = true;
        } else if chunk_id == b"data" {
            data_size_offset = Some(offset + 4);
            data_payload_offset = Some(offset + 8);
            existing_data_size = chunk_size;
            break;
        }

        let padded = (chunk_size as u64) + ((chunk_size as u64) & 1);
        offset = offset.saturating_add(8).saturating_add(padded);
    }

    if !found_fmt {
        return Err(AppError::Audio("WAV file missing fmt chunk".into()));
    }
    let (Some(data_size_off), Some(data_payload_off)) = (data_size_offset, data_payload_offset)
    else {
        return Err(AppError::Audio("WAV file missing data chunk".into()));
    };

    let block_align = (channels as u64) * ((bits_per_sample as u64) / 8);
    let bytes_per_sec = (sample_rate as u64) * block_align;
    if block_align == 0 || bytes_per_sec == 0 {
        return Err(AppError::Audio("WAV file has invalid audio format".into()));
    }

    let raw_data_bytes = file_len.saturating_sub(data_payload_off);
    let aligned_data_bytes = (raw_data_bytes / block_align) * block_align;
    let target_file_len = data_payload_off + aligned_data_bytes;

    if target_file_len < file_len {
        file.set_len(target_file_len)?;
    }

    let expected_riff_size = target_file_len.saturating_sub(8).min(u32::MAX as u64) as u32;
    let expected_data_size = aligned_data_bytes.min(u32::MAX as u64) as u32;

    if existing_riff_size != expected_riff_size || existing_data_size != expected_data_size {
        file.seek(SeekFrom::Start(4))?;
        file.write_all(&expected_riff_size.to_le_bytes())?;
        file.seek(SeekFrom::Start(data_size_off))?;
        file.write_all(&expected_data_size.to_le_bytes())?;
        file.flush()?;
        file.sync_data()?;
    }

    Ok((aligned_data_bytes / bytes_per_sec) as i64)
}

/// Returns the number of per-channel frames in a WAV file normalized to 16 kHz.
pub fn inspect_wav_frames_16k(path: &Path) -> AppResult<u64> {
    let reader = WavReader::open(path).map_err(|e| AppError::Audio(e.to_string()))?;
    let spec = reader.spec();
    let frames = reader.duration() as u64;
    let sr = spec.sample_rate.max(1) as u64;
    Ok((frames.saturating_mul(16_000)) / sr)
}

fn read_wav_as_stereo_16k_i16(path: &Path) -> AppResult<Vec<(i16, i16)>> {
    let mut reader = WavReader::open(path).map_err(|e| AppError::Audio(e.to_string()))?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let sample_rate = spec.sample_rate.max(1);

    if spec.sample_format == SampleFormat::Int && sample_rate == 16_000 && channels == 2 {
        let mut out = Vec::with_capacity(reader.duration() as usize);
        let mut samples = reader.samples::<i16>();
        while let (Some(l), Some(r)) = (samples.next(), samples.next()) {
            out.push((l.unwrap_or(0), r.unwrap_or(0)));
        }
        return Ok(out);
    }

    let (mut left_f32, mut right_f32) = match spec.sample_format {
        SampleFormat::Int => {
            let max_val = match spec.bits_per_sample {
                8 => 127.0f32,
                24 => 8_388_607.0f32,
                32 => 2_147_483_647.0f32,
                _ => i16::MAX as f32,
            };
            let raw: Vec<i32> = reader
                .samples::<i32>()
                .map(|s| s.unwrap_or(0))
                .collect();
            let frames = raw.len() / channels;
            let mut left = Vec::with_capacity(frames);
            let mut right = Vec::with_capacity(frames);
            for frame in raw.chunks_exact(channels) {
                let l = (frame[0] as f32 / max_val).clamp(-1.0, 1.0);
                let r = if channels >= 2 {
                    (frame[1] as f32 / max_val).clamp(-1.0, 1.0)
                } else {
                    l
                };
                left.push(l);
                right.push(r);
            }
            (left, right)
        }
        SampleFormat::Float => {
            let raw: Vec<f32> = reader
                .samples::<f32>()
                .map(|s| s.unwrap_or(0.0))
                .collect();
            let frames = raw.len() / channels;
            let mut left = Vec::with_capacity(frames);
            let mut right = Vec::with_capacity(frames);
            for frame in raw.chunks_exact(channels) {
                let l = frame[0].clamp(-1.0, 1.0);
                let r = if channels >= 2 {
                    frame[1].clamp(-1.0, 1.0)
                } else {
                    l
                };
                left.push(l);
                right.push(r);
            }
            (left, right)
        }
    };

    if sample_rate != 16_000 {
        left_f32 = resample_mono_f32(&left_f32, sample_rate, 16_000);
        right_f32 = resample_mono_f32(&right_f32, sample_rate, 16_000);
    }

    let len = left_f32.len().min(right_f32.len());
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        out.push((f32_to_i16(left_f32[i]), f32_to_i16(right_f32[i])));
    }
    Ok(out)
}

struct PcmWavInfo {
    audio_format: u16,
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    data_size_offset: u64,
    data_payload_offset: u64,
    data_size: u32,
    file_len: u64,
}

fn inspect_pcm_wav_info(path: &Path) -> Option<PcmWavInfo> {
    let mut file = OpenOptions::new().read(true).open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    if file_len < 44 {
        return None;
    }

    let mut riff_head = [0u8; 12];
    file.read_exact(&mut riff_head).ok()?;
    if &riff_head[0..4] != b"RIFF" || &riff_head[8..12] != b"WAVE" {
        return None;
    }

    let mut audio_format: u16 = 0;
    let mut channels: u16 = 0;
    let mut sample_rate: u32 = 0;
    let mut bits_per_sample: u16 = 0;
    let mut found_fmt = false;

    let mut offset: u64 = 12;
    while offset + 8 <= file_len {
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut chunk_hdr = [0u8; 8];
        file.read_exact(&mut chunk_hdr).ok()?;
        let chunk_id = &chunk_hdr[0..4];
        let chunk_size = u32::from_le_bytes([
            chunk_hdr[4],
            chunk_hdr[5],
            chunk_hdr[6],
            chunk_hdr[7],
        ]);

        if chunk_id == b"fmt " {
            if (chunk_size as u64) < 16 || offset + 8 + 16 > file_len {
                return None;
            }
            let mut fmt_buf = [0u8; 16];
            file.read_exact(&mut fmt_buf).ok()?;
            audio_format = u16::from_le_bytes([fmt_buf[0], fmt_buf[1]]);
            channels = u16::from_le_bytes([fmt_buf[2], fmt_buf[3]]);
            sample_rate = u32::from_le_bytes([fmt_buf[4], fmt_buf[5], fmt_buf[6], fmt_buf[7]]);
            bits_per_sample = u16::from_le_bytes([fmt_buf[14], fmt_buf[15]]);
            found_fmt = true;
        } else if chunk_id == b"data" {
            if !found_fmt {
                return None;
            }
            return Some(PcmWavInfo {
                audio_format,
                channels,
                sample_rate,
                bits_per_sample,
                data_size_offset: offset + 4,
                data_payload_offset: offset + 8,
                data_size: chunk_size,
                file_len,
            });
        }

        let padded = (chunk_size as u64) + ((chunk_size as u64) & 1);
        offset = offset.saturating_add(8).saturating_add(padded);
    }

    None
}

fn try_fast_append_stereo_16k_wav(base_path: &Path, part_path: &Path) -> AppResult<Option<i64>> {
    let (Some(base), Some(part)) = (
        inspect_pcm_wav_info(base_path),
        inspect_pcm_wav_info(part_path),
    ) else {
        return Ok(None);
    };

    let is_stereo_16k_pcm = |info: &PcmWavInfo| {
        info.audio_format == 1
            && info.channels == 2
            && info.sample_rate == 16_000
            && info.bits_per_sample == 16
    };
    if !is_stereo_16k_pcm(&base) || !is_stereo_16k_pcm(&part) {
        return Ok(None);
    }

    let base_raw_bytes = base.file_len.saturating_sub(base.data_payload_offset);
    let aligned_base_bytes = (base_raw_bytes / 4) * 4;
    let base_extends_to_eof = base.data_size == 0
        || base.data_size == u32::MAX
        || base.data_payload_offset.saturating_add(base.data_size as u64) == base.file_len;
    if !base_extends_to_eof {
        return Ok(None);
    }

    let part_avail_bytes = if part.data_size == 0 || part.data_size == u32::MAX {
        part.file_len.saturating_sub(part.data_payload_offset)
    } else {
        (part.data_size as u64).min(part.file_len.saturating_sub(part.data_payload_offset))
    };
    let aligned_part_bytes = (part_avail_bytes / 4) * 4;

    let mut base_file = OpenOptions::new().read(true).write(true).open(base_path)?;
    let target_append_offset = base.data_payload_offset.saturating_add(aligned_base_bytes);
    if base.file_len != target_append_offset {
        base_file.set_len(target_append_offset)?;
    }
    base_file.seek(SeekFrom::Start(target_append_offset))?;

    if aligned_part_bytes > 0 {
        let mut part_file = OpenOptions::new().read(true).open(part_path)?;
        part_file.seek(SeekFrom::Start(part.data_payload_offset))?;
        let mut limited = part_file.take(aligned_part_bytes);
        std::io::copy(&mut limited, &mut base_file)?;
    }

    let new_data_bytes = aligned_base_bytes.saturating_add(aligned_part_bytes);
    let new_file_len = base.data_payload_offset.saturating_add(new_data_bytes);
    let expected_riff_size = new_file_len.saturating_sub(8).min(u32::MAX as u64) as u32;
    let expected_data_size = new_data_bytes.min(u32::MAX as u64) as u32;

    base_file.seek(SeekFrom::Start(4))?;
    base_file.write_all(&expected_riff_size.to_le_bytes())?;
    base_file.seek(SeekFrom::Start(base.data_size_offset))?;
    base_file.write_all(&expected_data_size.to_le_bytes())?;
    base_file.flush()?;
    base_file.sync_data()?;

    Ok(Some((new_data_bytes / (16_000 * 4)) as i64))
}

/// Appends a 16 kHz stereo PCM `part_path` onto `base_path` safely.
/// Uses an O(part_size) streaming append when both files are already 16 kHz stereo PCM,
/// falling back to a full rewrite when upgrading mono or non-16kHz base files.
/// Leaves `part_path` intact so callers can run incremental transcription before deleting it.
pub fn append_stereo_16k_wav(base_path: &Path, part_path: &Path) -> AppResult<i64> {
    let part_valid = std::fs::metadata(part_path)
        .map(|m| m.is_file() && m.len() > 44)
        .unwrap_or(false);
    let base_valid = std::fs::metadata(base_path)
        .map(|m| m.is_file() && m.len() > 44)
        .unwrap_or(false);

    if !part_valid {
        if base_valid {
            let frames = inspect_wav_frames_16k(base_path)?;
            return Ok((frames / 16_000) as i64);
        }
        return Ok(0);
    }

    if !base_valid {
        if let Some(parent) = base_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::copy(part_path, base_path)?;
        let frames = inspect_wav_frames_16k(base_path)?;
        return Ok((frames / 16_000) as i64);
    }

    if let Some(secs) = try_fast_append_stereo_16k_wav(base_path, part_path)? {
        return Ok(secs);
    }

    let base_frames = read_wav_as_stereo_16k_i16(base_path)?;
    let part_frames = read_wav_as_stereo_16k_i16(part_path)?;
    let total_frames = (base_frames.len() + part_frames.len()) as u64;

    let tmp_path = base_path.with_extension("wav.merging");
    let spec = WavSpec {
        channels: 2,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    {
        let mut writer =
            WavWriter::create(&tmp_path, spec).map_err(|e| AppError::Audio(e.to_string()))?;
        for (l, r) in base_frames {
            writer
                .write_sample(l)
                .map_err(|e| AppError::Audio(e.to_string()))?;
            writer
                .write_sample(r)
                .map_err(|e| AppError::Audio(e.to_string()))?;
        }
        for (l, r) in part_frames {
            writer
                .write_sample(l)
                .map_err(|e| AppError::Audio(e.to_string()))?;
            writer
                .write_sample(r)
                .map_err(|e| AppError::Audio(e.to_string()))?;
        }
        writer
            .finalize()
            .map_err(|e| AppError::Audio(e.to_string()))?;
    }

    if std::fs::rename(&tmp_path, base_path).is_err() {
        let _ = std::fs::remove_file(base_path);
        std::fs::rename(&tmp_path, base_path)?;
    }

    Ok((total_frames / 16_000) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

    #[test]
    fn repairs_zeroed_riff_and_data_sizes_and_truncates_partial_frame() {
        let tmp = std::env::temp_dir().join("folio_test_wav_repair");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let wav_path = tmp.join("crashed.wav");

        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&wav_path, spec).unwrap();
            // Write 2 seconds of stereo 16 kHz audio (32,000 frames = 64,000 samples)
            for i in 0..32_000 {
                let v = (i % 1000) as i16;
                w.write_sample(v).unwrap();
                w.write_sample(-v).unwrap();
            }
            w.finalize().unwrap();
        }

        // Simulate a crash before finalize: zero out RIFF size (offset 4) and data size (offset 40),
        // and append 3 stray unaligned trailing bytes.
        {
            let mut f = OpenOptions::new().read(true).write(true).open(&wav_path).unwrap();
            f.seek(SeekFrom::Start(4)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.seek(SeekFrom::Start(40)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.seek(SeekFrom::End(0)).unwrap();
            f.write_all(&[0xAA, 0xBB, 0xCC]).unwrap();
            f.flush().unwrap();
        }

        let secs = repair_unfinalized_wav(&wav_path).unwrap();
        assert_eq!(secs, 2);

        let reader = WavReader::open(&wav_path).unwrap();
        let samples: Vec<i16> = reader.into_samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!(samples.len(), 64_000);
        assert_eq!(samples[0], 0);
        assert_eq!(samples[2], 1);
        assert_eq!(samples[3], -1);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn appends_stereo_part_onto_stereo_wav() {
        let tmp = std::env::temp_dir().join("folio_test_wav_append_stereo");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let base_path = tmp.join("base.wav");
        let part_path = tmp.join("part.wav");

        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&base_path, spec).unwrap();
            for _ in 0..16_000 {
                w.write_sample(100i16).unwrap();
                w.write_sample(-100i16).unwrap();
            }
            w.finalize().unwrap();
        }
        {
            let mut w = WavWriter::create(&part_path, spec).unwrap();
            for _ in 0..32_000 {
                w.write_sample(200i16).unwrap();
                w.write_sample(-200i16).unwrap();
            }
            w.finalize().unwrap();
        }

        let secs = append_stereo_16k_wav(&base_path, &part_path).unwrap();
        assert_eq!(secs, 3);
        assert!(part_path.is_file());

        let reader = WavReader::open(&base_path).unwrap();
        assert_eq!(reader.spec().channels, 2);
        assert_eq!(reader.duration(), 48_000);
        let samples: Vec<i16> = reader.into_samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!((samples[0], samples[1]), (100, -100));
        assert_eq!((samples[32_000], samples[32_001]), (200, -200));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn appends_stereo_part_onto_mono_imported_wav() {
        let tmp = std::env::temp_dir().join("folio_test_wav_append_mono");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let base_path = tmp.join("mono.wav");
        let part_path = tmp.join("part.wav");

        let mono_spec = WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&base_path, mono_spec).unwrap();
            for _ in 0..16_000 {
                w.write_sample(333i16).unwrap();
            }
            w.finalize().unwrap();
        }
        let stereo_spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&part_path, stereo_spec).unwrap();
            for _ in 0..16_000 {
                w.write_sample(444i16).unwrap();
                w.write_sample(-444i16).unwrap();
            }
            w.finalize().unwrap();
        }

        let secs = append_stereo_16k_wav(&base_path, &part_path).unwrap();
        assert_eq!(secs, 2);

        let reader = WavReader::open(&base_path).unwrap();
        assert_eq!(reader.spec().channels, 2);
        assert_eq!(reader.duration(), 32_000);
        let samples: Vec<i16> = reader.into_samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!((samples[0], samples[1]), (333, 333));
        assert_eq!((samples[32_000], samples[32_001]), (444, -444));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn appends_onto_missing_base_wav_and_keeps_part_readable() {
        let tmp = std::env::temp_dir().join("folio_test_wav_append_missing");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let base_path = tmp.join("missing.wav");
        let part_path = tmp.join("part.wav");

        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&part_path, spec).unwrap();
            for _ in 0..32_000 {
                w.write_sample(555i16).unwrap();
                w.write_sample(-555i16).unwrap();
            }
            w.finalize().unwrap();
        }

        let secs = append_stereo_16k_wav(&base_path, &part_path).unwrap();
        assert_eq!(secs, 2);
        assert!(base_path.is_file());
        assert!(part_path.is_file());
        assert_eq!(inspect_wav_frames_16k(&base_path).unwrap(), 32_000);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fast_appends_multiple_stereo_parts_preserving_samples_and_duration() {
        let tmp = std::env::temp_dir().join("folio_test_wav_fast_multi_append");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let base_path = tmp.join("base.wav");
        let part1_path = tmp.join("part1.wav");
        let part2_path = tmp.join("part2.wav");

        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        for (path, val) in [(&base_path, 10i16), (&part1_path, 20i16), (&part2_path, 30i16)] {
            let mut w = WavWriter::create(path, spec).unwrap();
            for _ in 0..16_000 {
                w.write_sample(val).unwrap();
                w.write_sample(-val).unwrap();
            }
            w.finalize().unwrap();
        }

        assert_eq!(append_stereo_16k_wav(&base_path, &part1_path).unwrap(), 2);
        assert_eq!(append_stereo_16k_wav(&base_path, &part2_path).unwrap(), 3);

        let reader = WavReader::open(&base_path).unwrap();
        assert_eq!(reader.duration(), 48_000);
        let samples: Vec<i16> = reader.into_samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!((samples[0], samples[1]), (10, -10));
        assert_eq!((samples[32_000], samples[32_001]), (20, -20));
        assert_eq!((samples[64_000], samples[64_001]), (30, -30));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
