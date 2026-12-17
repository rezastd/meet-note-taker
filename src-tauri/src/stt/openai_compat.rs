use crate::error::{AppError, AppResult};
use crate::security::{enforce_network_policy, get_api_key};
use crate::stt::align::RawTranscriptPiece;
use crate::stt::local_whisper::{build_whisper_prompt, filter_whisper_hallucination};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

const DEFAULT_TARGET_CHUNK_SECS: usize = 540; // 9 min (~17.3 MB at 16 kHz mono 16-bit)
const DEFAULT_WINDOW_SECS: usize = 60; // search +/- 30s around target for silence
const DEFAULT_MAX_CHUNK_SECS: usize = 600; // 10 min hard cap (~19.2 MB, safely under 25 MB limit)

#[derive(Debug, Clone)]
pub struct WavChunkData {
    pub offset_ms: i64,
    pub duration_ms: i64,
    pub wav_bytes: Vec<u8>,
}

#[derive(Debug, Deserialize)]
struct VerboseTranscription {
    text: Option<String>,
    segments: Option<Vec<VerboseSegment>>,
}

#[derive(Debug, Deserialize)]
struct VerboseSegment {
    start: f64,
    end: f64,
    text: String,
}

fn encode_mono_i16_wav(samples: &[i16], sample_rate: u32) -> AppResult<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    {
        let mut writer =
            WavWriter::new(&mut cursor, spec).map_err(|e| AppError::Audio(e.to_string()))?;
        for &s in samples {
            writer
                .write_sample(s)
                .map_err(|e| AppError::Audio(e.to_string()))?;
        }
        writer
            .finalize()
            .map_err(|e| AppError::Audio(e.to_string()))?;
    }
    Ok(cursor.into_inner())
}

fn mean_abs_amplitude(samples: &[i16]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64).abs()).sum();
    sum / samples.len() as f64
}

/// Splits a PCM WAV into silence-aware chunks <= `max_secs` (with `target_secs` nominal length)
/// so every upload stays safely below the 25 MB OpenAI/Groq audio upload limit.
pub fn split_wav_into_chunks(
    wav_path: &Path,
    target_secs: usize,
    window_secs: usize,
    max_secs: usize,
) -> AppResult<Vec<WavChunkData>> {
    let mut reader = WavReader::open(wav_path)
        .map_err(|e| AppError::Audio(format!("Failed to open WAV {}: {e}", wav_path.display())))?;
    let spec = reader.spec();
    let sample_rate = spec.sample_rate.max(1);
    let channels = spec.channels.max(1) as usize;

    let mut mono_samples: Vec<i16> = Vec::new();
    match spec.sample_format {
        SampleFormat::Int => {
            let raw: Vec<i16> = reader
                .samples::<i16>()
                .map(|r| r.unwrap_or(0))
                .collect();
            if channels == 1 {
                mono_samples = raw;
            } else {
                for frame in raw.chunks_exact(channels) {
                    let sum: i32 = frame.iter().map(|&x| x as i32).sum();
                    mono_samples.push((sum / channels as i32) as i16);
                }
            }
        }
        SampleFormat::Float => {
            let raw: Vec<f32> = reader
                .samples::<f32>()
                .map(|r| r.unwrap_or(0.0))
                .collect();
            for frame in raw.chunks_exact(channels) {
                let avg: f32 = frame.iter().sum::<f32>() / channels as f32;
                mono_samples.push((avg.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16);
            }
        }
    }

    if mono_samples.is_empty() {
        return Ok(Vec::new());
    }

    let sr = sample_rate as usize;
    let target_samples = target_secs.max(1) * sr;
    let half_win_samples = (window_secs / 2) * sr;
    let max_samples = max_secs.max(target_secs).max(1) * sr;
    let frame_len = (sr / 10).max(1); // 100 ms energy analysis frames

    let mut chunks = Vec::new();
    let mut start_idx = 0usize;

    while start_idx < mono_samples.len() {
        let remaining = mono_samples.len() - start_idx;
        let end_idx = if remaining <= max_samples {
            mono_samples.len()
        } else {
            let nominal = start_idx + target_samples;
            let search_lo = nominal.saturating_sub(half_win_samples).max(start_idx + frame_len);
            let search_hi = (nominal + half_win_samples)
                .min(start_idx + max_samples)
                .min(mono_samples.len());

            if search_lo + frame_len >= search_hi {
                (start_idx + target_samples).min(start_idx + max_samples)
            } else {
                let mut best_cut = nominal.min(search_hi);
                let mut best_rms = f64::INFINITY;
                let mut pos = search_lo;
                while pos + frame_len <= search_hi {
                    let slice = &mono_samples[pos..pos + frame_len];
                    let sum_sq: f64 = slice.iter().map(|&s| (s as f64) * (s as f64)).sum();
                    let rms = (sum_sq / slice.len() as f64).sqrt();
                    if rms < best_rms {
                        best_rms = rms;
                        best_cut = pos + frame_len / 2;
                    }
                    pos += frame_len;
                }
                best_cut
            }
        };

        let slice = &mono_samples[start_idx..end_idx];
        if mean_abs_amplitude(slice) > 2.0 {
            let offset_ms = ((start_idx as u64 * 1000) / sample_rate as u64) as i64;
            let duration_ms = ((slice.len() as u64 * 1000) / sample_rate as u64) as i64;
            let wav_bytes = encode_mono_i16_wav(slice, sample_rate)?;
            chunks.push(WavChunkData {
                offset_ms,
                duration_ms,
                wav_bytes,
            });
        }

        start_idx = end_idx;
    }

    Ok(chunks)
}

fn extract_filtered_pieces(
    parsed: VerboseTranscription,
    offset_ms: i64,
    duration_ms: i64,
    prompt_context: &str,
) -> (Vec<RawTranscriptPiece>, String) {
    let mut pieces = Vec::new();
    let mut chunk_text = String::new();
    let had_segments = parsed.segments.as_ref().is_some_and(|s| !s.is_empty());

    if let Some(segs) = parsed.segments {
        for s in segs {
            let Some(clean) = filter_whisper_hallucination(&s.text, prompt_context) else {
                continue;
            };
            if !chunk_text.is_empty() {
                chunk_text.push(' ');
            }
            chunk_text.push_str(&clean);
            let start_ms = offset_ms + (s.start.max(0.0) * 1000.0).round() as i64;
            let end_ms = offset_ms + ((s.end.max(s.start) * 1000.0).round() as i64).max(start_ms - offset_ms + 200);
            pieces.push(RawTranscriptPiece {
                start_ms,
                end_ms,
                text: clean,
            });
        }
    }

    if !had_segments {
        if let Some(full_text) = parsed.text {
            if let Some(clean) = filter_whisper_hallucination(&full_text, prompt_context) {
                chunk_text = clean.clone();
                pieces.push(RawTranscriptPiece {
                    start_ms: offset_ms,
                    end_ms: offset_ms + duration_ms,
                    text: clean,
                });
            }
        }
    }

    (pieces, chunk_text)
}

async fn send_chunk_request(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: &str,
    model: &str,
    language: &str,
    prompt_context: &str,
    response_format: &str,
    chunk_bytes: &[u8],
    chunk_idx: usize,
) -> Result<VerboseTranscription, (u16, String)> {
    let file_part = Part::bytes(chunk_bytes.to_vec())
        .file_name(format!("chunk_{chunk_idx}.wav"))
        .mime_str("audio/wav")
        .map_err(|e| (0u16, e.to_string()))?;

    let mut form = Form::new()
        .part("file", file_part)
        .text("model", model.to_string())
        .text("response_format", response_format.to_string());

    if !language.trim().is_empty() && language != "auto" {
        form = form.text("language", language.trim().to_string());
    }
    if !prompt_context.trim().is_empty() {
        form = form.text("prompt", prompt_context.to_string());
    }

    let mut req = client.post(endpoint).multipart(form);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req.send().await.map_err(|e| (0u16, e.to_string()))?;
    let status = resp.status();
    if !status.is_success() {
        let code = status.as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err((code, body));
    }

    resp.json::<VerboseTranscription>()
        .await
        .map_err(|e| (0u16, format!("Failed to parse transcription response: {e}")))
}

async fn transcribe_single_chunk(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: &str,
    model: &str,
    language: &str,
    prompt_context: &str,
    chunk: &WavChunkData,
    chunk_idx: usize,
) -> AppResult<(Vec<RawTranscriptPiece>, String)> {
    let mut format = "verbose_json";
    let mut attempt = 0u8;

    let parsed = loop {
        match send_chunk_request(
            client,
            endpoint,
            api_key,
            model,
            language,
            prompt_context,
            format,
            &chunk.wav_bytes,
            chunk_idx,
        )
        .await
        {
            Ok(v) => break v,
            Err((400, ref body))
                if format == "verbose_json"
                    && (body.contains("verbose_json") || body.contains("response_format")) =>
            {
                format = "json";
                continue;
            }
            Err((code, body)) if (code == 429 || code >= 500 || code == 0) && attempt == 0 => {
                attempt += 1;
                let _ = body;
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            Err((code, body)) => {
                return Err(AppError::Stt(format!(
                    "Transcription API error (HTTP {code}): {body}"
                )));
            }
        }
    };

    Ok(extract_filtered_pieces(
        parsed,
        chunk.offset_ms,
        chunk.duration_ms,
        prompt_context,
    ))
}

pub async fn transcribe_wav_openai_compat(
    base_url: &str,
    model: &str,
    wav_path: &Path,
    language: &str,
    strict_local_only: bool,
) -> AppResult<Vec<RawTranscriptPiece>> {
    transcribe_wav_openai_compat_with_progress(
        base_url,
        model,
        wav_path,
        language,
        strict_local_only,
        None,
    )
    .await
}

pub async fn transcribe_wav_openai_compat_with_progress(
    base_url: &str,
    model: &str,
    wav_path: &Path,
    language: &str,
    strict_local_only: bool,
    on_progress: Option<&(dyn Fn(usize, usize) + Send + Sync)>,
) -> AppResult<Vec<RawTranscriptPiece>> {
    transcribe_wav_openai_compat_with_prompt(
        base_url,
        model,
        wav_path,
        language,
        "",
        strict_local_only,
        on_progress,
    )
    .await
}

pub async fn transcribe_wav_openai_compat_with_prompt(
    base_url: &str,
    model: &str,
    wav_path: &Path,
    language: &str,
    initial_prompt: &str,
    strict_local_only: bool,
    on_progress: Option<&(dyn Fn(usize, usize) + Send + Sync)>,
) -> AppResult<Vec<RawTranscriptPiece>> {
    let endpoint = format!("{}/audio/transcriptions", base_url.trim_end_matches('/'));
    enforce_network_policy(&endpoint, strict_local_only)?;

    let api_key = get_api_key("stt_api_key")?.unwrap_or_default();
    let wav_clone = wav_path.to_path_buf();
    let chunks = tokio::task::spawn_blocking(move || {
        split_wav_into_chunks(
            &wav_clone,
            DEFAULT_TARGET_CHUNK_SECS,
            DEFAULT_WINDOW_SECS,
            DEFAULT_MAX_CHUNK_SECS,
        )
    })
    .await
    .map_err(|e| AppError::Stt(e.to_string()))??;

    if chunks.is_empty() {
        return Ok(Vec::new());
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?;

    let total = chunks.len();
    let mut all_pieces = Vec::new();
    let mut prev_prompt = initial_prompt.trim().to_string();

    for (idx, chunk) in chunks.iter().enumerate() {
        if let Some(cb) = on_progress {
            cb(idx + 1, total);
        }
        let (pieces, chunk_text) = transcribe_single_chunk(
            &client,
            &endpoint,
            &api_key,
            model,
            language,
            &prev_prompt,
            chunk,
            idx,
        )
        .await?;
        all_pieces.extend(pieces);
        if !chunk_text.is_empty() {
            prev_prompt = build_whisper_prompt(initial_prompt, &chunk_text);
        }
    }

    Ok(all_pieces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn chunks_long_wav_at_quiet_boundary_with_accurate_offsets() {
        let tmp = std::env::temp_dir().join("folio_test_chunking");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let wav_path = tmp.join("long_12s.wav");

        let spec = WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&wav_path, spec).unwrap();
            for i in 0..(16_000 * 12) {
                // Create a 0.5s silence gap between 4.5s and 5.0s inside the search window [4s, 6s]
                let sample = if (72_000..80_000).contains(&i) {
                    0i16
                } else {
                    ((2.0 * PI * 440.0 * (i as f32) / 16_000.0).sin() * 8000.0) as i16
                };
                w.write_sample(sample).unwrap();
            }
            w.finalize().unwrap();
        }

        let chunks = split_wav_into_chunks(&wav_path, 5, 2, 6).unwrap();
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].offset_ms, 0);
        // Cut should land inside the [4500ms, 5000ms] silence window
        assert!(
            chunks[0].duration_ms >= 4500 && chunks[0].duration_ms <= 5000,
            "unexpected first chunk duration: {}",
            chunks[0].duration_ms
        );
        assert_eq!(chunks[1].offset_ms, chunks[0].duration_ms);
        assert_eq!(
            chunks[2].offset_ms + chunks[2].duration_ms,
            12_000
        );

        for c in &chunks {
            let reader = WavReader::new(Cursor::new(&c.wav_bytes)).unwrap();
            assert_eq!(reader.spec().sample_rate, 16_000);
            assert_eq!(reader.spec().channels, 1);
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn skips_pure_silence_chunks() {
        let tmp = std::env::temp_dir().join("folio_test_silent_chunk");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let wav_path = tmp.join("silence.wav");

        let spec = WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&wav_path, spec).unwrap();
            for _ in 0..(16_000 * 3) {
                w.write_sample(0i16).unwrap();
            }
            w.finalize().unwrap();
        }

        let chunks = split_wav_into_chunks(&wav_path, 5, 2, 6).unwrap();
        assert!(chunks.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn filters_prompt_echo_and_hallucination_segments_without_text_fallback() {
        let prompt = "Masalah satu. Minta aja bilangin mereka, eh IDR ini yang ini doang. Cek sebelah dulu deh bentar. Di breakout room beda pak. Gimana sih? Oke.";
        let parsed = VerboseTranscription {
            text: Some(prompt.to_string()),
            segments: Some(vec![
                VerboseSegment {
                    start: 0.0,
                    end: 2.5,
                    text: prompt.to_string(),
                },
                VerboseSegment {
                    start: 2.5,
                    end: 4.0,
                    text: "[BLANK_AUDIO]".to_string(),
                },
            ]),
        };

        let (pieces, chunk_text) = extract_filtered_pieces(parsed, 10_000, 5_000, prompt);
        assert!(pieces.is_empty());
        assert!(chunk_text.is_empty());
    }

    #[test]
    fn filters_plain_json_prompt_echo_and_preserves_real_segments() {
        let prompt = "Masalah satu. Minta aja bilangin mereka, eh IDR ini yang ini doang.";
        let plain_echo = VerboseTranscription {
            text: Some(prompt.to_string()),
            segments: None,
        };
        let (echo_pieces, _) = extract_filtered_pieces(plain_echo, 0, 3_000, prompt);
        assert!(echo_pieces.is_empty());

        let valid = VerboseTranscription {
            text: Some("Oke lanjut ke topik berikutnya ya.".to_string()),
            segments: Some(vec![VerboseSegment {
                start: 1.0,
                end: 3.5,
                text: "Oke lanjut ke topik berikutnya ya.".to_string(),
            }]),
        };
        let (valid_pieces, valid_text) = extract_filtered_pieces(valid, 5_000, 4_000, prompt);
        assert_eq!(valid_pieces.len(), 1);
        assert_eq!(valid_pieces[0].start_ms, 6_000);
        assert_eq!(valid_pieces[0].end_ms, 8_500);
        assert_eq!(valid_text, "Oke lanjut ke topik berikutnya ya.");
    }
}
