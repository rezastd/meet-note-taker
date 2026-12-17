use crate::error::{AppError, AppResult};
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
}
