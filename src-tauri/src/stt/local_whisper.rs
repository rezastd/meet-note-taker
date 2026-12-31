use crate::audio::resample::{extract_speech_spans, f32_to_i16};
use crate::error::{AppError, AppResult};
use crate::models::manager::{resolve_whisper_cli, resolve_whisper_model_path};
use crate::stt::align::RawTranscriptPiece;
use crate::stt::whisper_server::WhisperServerHandle;
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use serde::Deserialize;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct WhisperJsonOutput {
    transcription: Option<Vec<WhisperJsonSeg>>,
}

#[derive(Debug, Deserialize)]
struct WhisperJsonSeg {
    offsets: Option<WhisperOffsets>,
    text: String,
}

#[derive(Debug, Deserialize)]
struct WhisperOffsets {
    from: i64,
    to: i64,
}

/// Splits a 16 kHz stereo WAV (Left = Mic, Right = System) into two 16 kHz mono WAVs.
/// Returns `(mic_wav, sys_wav)`. If the source is already mono, returns `(source_copy, None)`.
pub fn split_stereo_wav_channels(
    src_wav: &Path,
    work_dir: &Path,
) -> AppResult<(Option<PathBuf>, Option<PathBuf>)> {
    std::fs::create_dir_all(work_dir)?;
    let mut reader = WavReader::open(src_wav)
        .map_err(|e| AppError::Audio(format!("Failed to open WAV {}: {e}", src_wav.display())))?;
    let spec = reader.spec();

    if spec.channels == 1 {
        let out_mono = work_dir.join("imported_mono.wav");
        std::fs::copy(src_wav, &out_mono)?;
        return Ok((None, Some(out_mono)));
    }

    let mono_spec = WavSpec {
        channels: 1,
        sample_rate: spec.sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };

    let mic_path = work_dir.join("ch_mic.wav");
    let sys_path = work_dir.join("ch_sys.wav");
    let mut mic_writer =
        WavWriter::create(&mic_path, mono_spec).map_err(|e| AppError::Audio(e.to_string()))?;
    let mut sys_writer =
        WavWriter::create(&sys_path, mono_spec).map_err(|e| AppError::Audio(e.to_string()))?;

    let mut samples = reader.samples::<i16>();
    let mut mic_energy: f64 = 0.0;
    let mut sys_energy: f64 = 0.0;
    let mut count: u64 = 0;

    while let (Some(l), Some(r)) = (samples.next(), samples.next()) {
        let ls = l.unwrap_or(0);
        let rs = r.unwrap_or(0);
        mic_energy += (ls as f64).abs();
        sys_energy += (rs as f64).abs();
        count += 1;
        mic_writer
            .write_sample(ls)
            .map_err(|e| AppError::Audio(e.to_string()))?;
        sys_writer
            .write_sample(rs)
            .map_err(|e| AppError::Audio(e.to_string()))?;
    }

    mic_writer
        .finalize()
        .map_err(|e| AppError::Audio(e.to_string()))?;
    sys_writer
        .finalize()
        .map_err(|e| AppError::Audio(e.to_string()))?;

    let mic_has_audio = count > 0 && (mic_energy / count as f64) > 2.0;
    let sys_has_audio = count > 0 && (sys_energy / count as f64) > 2.0;

    Ok((
        if mic_has_audio { Some(mic_path) } else { None },
        if sys_has_audio { Some(sys_path) } else { None },
    ))
}

pub(crate) fn normalize_for_filter(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

fn tail_char_slice(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if max_chars == 0 {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let count = chars.len();
    if count <= max_chars {
        return trimmed.to_string();
    }

    let mut start = count - max_chars;
    if start > 0 && chars[start - 1].is_alphanumeric() && chars[start].is_alphanumeric() {
        let mut word_end = start;
        while word_end < count && chars[word_end].is_alphanumeric() {
            word_end += 1;
        }
        while word_end < count && !chars[word_end].is_alphanumeric() {
            word_end += 1;
        }
        if word_end < count {
            start = word_end;
        }
    }

    chars[start..].iter().collect::<String>().trim().to_string()
}

/// Builds a concise prompt combining user vocabulary/glossary terms with the trailing
/// tail of the prior utterance. Never includes meta-instructions so Whisper doesn't echo them.
pub fn build_whisper_prompt(user_prompt: &str, prev_tail: &str) -> String {
    let u = user_prompt.trim();
    let p = prev_tail.trim();
    let u_part = if u.chars().count() > 120 {
        u.chars().take(120).collect::<String>()
    } else {
        u.to_string()
    };
    let p_part = tail_char_slice(p, 140);
    let combined = match (u_part.is_empty(), p_part.is_empty()) {
        (true, true) => String::new(),
        (false, true) => u_part,
        (true, false) => p_part,
        (false, false) => format!("{u_part} {p_part}"),
    };
    tail_char_slice(&combined, 220)
}

fn longest_common_token_run(a: &[&str], b: &[&str]) -> usize {
    let mut best = 0usize;
    for i in 0..a.len() {
        for j in 0..b.len() {
            let mut k = 0usize;
            while i + k < a.len() && j + k < b.len() && a[i + k] == b[j + k] {
                k += 1;
            }
            if k > best {
                best = k;
            }
        }
    }
    best
}

/// Filters out common Whisper silence hallucinations, pure non-speech tags,
/// prompt echoes, and n-gram repetition loops while preserving ID/EN speech.
pub fn filter_whisper_hallucination(text: &str, prompt_used: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Pure bracketed/parenthesized/asterisk/music-note non-speech annotations
    let is_tag = (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('(') && trimmed.ends_with(')'))
        || (trimmed.starts_with('*') && trimmed.ends_with('*') && trimmed.len() >= 2)
        || trimmed.chars().all(|c| !c.is_alphanumeric());
    if is_tag {
        return None;
    }

    let norm_text = normalize_for_filter(trimmed);
    if norm_text.is_empty() {
        return None;
    }

    let text_tokens: Vec<&str> = norm_text.split_whitespace().collect();

    // Prompt echo rejection
    let norm_prompt = normalize_for_filter(prompt_used);
    if !norm_prompt.is_empty() {
        if norm_text.len() >= 10 && (norm_text == norm_prompt || norm_prompt.contains(&norm_text)) {
            return None;
        }
        if norm_prompt.len() >= 20
            && norm_text.contains(&norm_prompt)
            && norm_prompt.len() * 100 >= norm_text.len() * 70
        {
            return None;
        }
        let prompt_tokens: Vec<&str> = norm_prompt.split_whitespace().collect();
        if text_tokens.len() >= 5 && prompt_tokens.len() >= 5 {
            let run = longest_common_token_run(&text_tokens, &prompt_tokens);
            if run >= 5 && run * 100 >= text_tokens.len() * 70 {
                return None;
            }
        }
    }

    // Unambiguous YouTube / subtitle outro hallucinations (EN & ID)
    const BLOCKED_PHRASES: &[&str] = &[
        "thank you for watching",
        "thanks for watching",
        "please subscribe",
        "subscribe to my channel",
        "subtitles by",
        "amara org",
        "terima kasih sudah menonton",
        "terima kasih telah menonton",
        "jangan lupa subscribe",
        "jangan lupa like",
        "selamat menonton",
        "mbc news",
        "transcribed by",
    ];
    for phrase in BLOCKED_PHRASES {
        if norm_text == *phrase || norm_text.starts_with(&format!("{phrase} ")) {
            return None;
        }
    }

    // Repetition loop detection: 1-4 word n-gram repeated >= 4 times consecutively covering >= 60% of tokens
    if text_tokens.len() >= 4 {
        for n in 1..=4 {
            if text_tokens.len() < n * 4 {
                continue;
            }
            let mut idx = 0usize;
            while idx + n <= text_tokens.len() {
                let pat = &text_tokens[idx..idx + n];
                let mut reps = 1usize;
                let mut cur = idx + n;
                while cur + n <= text_tokens.len() && &text_tokens[cur..cur + n] == pat {
                    reps += 1;
                    cur += n;
                }
                if reps >= 4 && (reps * n * 100) / text_tokens.len() >= 60 {
                    return None;
                }
                idx += 1;
            }
        }
    }

    Some(trimmed.to_string())
}

pub fn encode_i16_mono_wav_bytes(samples: &[i16], sample_rate: u32) -> AppResult<Vec<u8>> {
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

pub fn encode_f32_mono_wav_bytes(samples: &[f32], sample_rate: u32) -> AppResult<Vec<u8>> {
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
                .write_sample(f32_to_i16(s))
                .map_err(|e| AppError::Audio(e.to_string()))?;
        }
        writer
            .finalize()
            .map_err(|e| AppError::Audio(e.to_string()))?;
    }
    Ok(cursor.into_inner())
}

#[allow(clippy::too_many_arguments)]
fn run_whisper_cli(
    cli: &Path,
    model: &Path,
    wav_path: &Path,
    lang_arg: &str,
    out_prefix: &Path,
    no_gpu: bool,
    prompt: Option<&str>,
    tuned_flags: bool,
) -> AppResult<std::process::Output> {
    let mut cmd = Command::new(cli);
    if let Some(cli_dir) = cli.parent() {
        cmd.current_dir(cli_dir);
        let mut search_paths = vec![cli_dir.to_path_buf()];
        if let Some(existing) = std::env::var_os("PATH") {
            search_paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(search_paths) {
            cmd.env("PATH", joined);
        }
        #[cfg(target_os = "macos")]
        {
            let mut dyld = vec![cli_dir.to_path_buf()];
            if let Some(parent) = cli_dir.parent() {
                let lib_dir = parent.join("lib");
                if lib_dir.is_dir() {
                    dyld.push(lib_dir);
                }
            }
            if let Some(existing) = std::env::var_os("DYLD_LIBRARY_PATH") {
                dyld.extend(std::env::split_paths(&existing));
            }
            if let Ok(joined) = std::env::join_paths(dyld) {
                cmd.env("DYLD_LIBRARY_PATH", joined);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    cmd.args([
        "-m",
        &model.to_string_lossy(),
        "-f",
        &wav_path.to_string_lossy(),
        "-l",
        lang_arg,
        "-oj",
        "-of",
        &out_prefix.to_string_lossy(),
    ]);
    if tuned_flags {
        cmd.args(["-bs", "5", "-et", "2.4", "-lpt", "-1.0", "-mc", "64"]);
        if let Some(p) = prompt {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                cmd.args(["--prompt", trimmed]);
            }
        }
    }
    if no_gpu {
        cmd.arg("--no-gpu");
    }

    cmd.output()
        .map_err(|e| AppError::Stt(format!("Failed to launch whisper-cli: {e}")))
}

fn tail_chars(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        trimmed.to_string()
    } else {
        trimmed.chars().skip(count - max_chars).collect()
    }
}

pub fn transcribe_wav_local(
    app_data_dir: &Path,
    wav_path: &Path,
    model_id: &str,
    language: &str,
) -> AppResult<Vec<RawTranscriptPiece>> {
    transcribe_wav_local_with_prompt(app_data_dir, wav_path, model_id, language, None)
}

pub fn transcribe_wav_local_with_prompt(
    app_data_dir: &Path,
    wav_path: &Path,
    model_id: &str,
    language: &str,
    prompt: Option<&str>,
) -> AppResult<Vec<RawTranscriptPiece>> {
    let meta = std::fs::metadata(wav_path)?;
    if meta.len() <= 44 {
        return Ok(Vec::new());
    }

    let cli = resolve_whisper_cli(app_data_dir).ok_or_else(|| {
        AppError::Stt(
            "whisper.cpp CLI binary not installed. Open Model Manager to download the local Whisper runtime.".into(),
        )
    })?;
    let model = resolve_whisper_model_path(app_data_dir, model_id).ok_or_else(|| {
        AppError::Stt(format!(
            "Whisper model '{model_id}' is not installed. Open Model Manager to download it."
        ))
    })?;

    let out_prefix = wav_path.with_extension("whisper_out");
    let json_path = PathBuf::from(format!("{}.json", out_prefix.display()));
    let _ = std::fs::remove_file(&json_path);

    let lang_arg = if language.trim().is_empty() || language == "auto" {
        "auto"
    } else {
        language.trim()
    };

    let mut output = run_whisper_cli(
        &cli,
        &model,
        wav_path,
        lang_arg,
        &out_prefix,
        false,
        prompt,
        true,
    )?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&json_path);
        output = run_whisper_cli(
            &cli,
            &model,
            wav_path,
            lang_arg,
            &out_prefix,
            true,
            prompt,
            true,
        )?;
    }
    if !output.status.success() {
        let _ = std::fs::remove_file(&json_path);
        output = run_whisper_cli(
            &cli,
            &model,
            wav_path,
            lang_arg,
            &out_prefix,
            true,
            None,
            false,
        )?;
    }

    if !output.status.success() {
        let stderr = tail_chars(&String::from_utf8_lossy(&output.stderr), 600);
        let stdout = tail_chars(&String::from_utf8_lossy(&output.stdout), 600);
        let cli_name = cli
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("whisper-cli");
        let model_name = model
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(model_id);
        return Err(AppError::Stt(format!(
            "{cli_name} ({model_name}) failed with {}: stderr=[{stderr}] stdout=[{stdout}]",
            output.status
        )));
    }

    if !json_path.is_file() {
        return Ok(Vec::new());
    }

    let raw = std::fs::read_to_string(&json_path)?;
    let _ = std::fs::remove_file(&json_path);
    let parsed: WhisperJsonOutput = serde_json::from_str(&raw)?;

    let prompt_str = prompt.unwrap_or("");
    let mut pieces = Vec::new();
    if let Some(segs) = parsed.transcription {
        for seg in segs {
            let Some(text) = filter_whisper_hallucination(&seg.text, prompt_str) else {
                continue;
            };
            let (from, to) = match seg.offsets {
                Some(o) => (o.from, o.to),
                None => (0, 0),
            };
            pieces.push(RawTranscriptPiece {
                start_ms: from,
                end_ms: to,
                text,
            });
        }
    }
    Ok(pieces)
}

/// Runs VAD pre-segmentation on a mono WAV track and transcribes only speech spans <= 28s,
/// chaining rolling tail context and reusing a persistent `WhisperServerHandle` if available.
pub async fn transcribe_wav_local_vad(
    app_data_dir: &Path,
    wav_path: &Path,
    model_id: &str,
    language: &str,
    user_prompt: &str,
    server: Option<&WhisperServerHandle>,
) -> AppResult<Vec<RawTranscriptPiece>> {
    let wav_clone = wav_path.to_path_buf();
    type SpeechSpansResult = (u32, Vec<(i64, Vec<i16>)>);
    let (sample_rate, spans) =
        tokio::task::spawn_blocking(move || -> AppResult<SpeechSpansResult> {
            let mut reader = WavReader::open(&wav_clone).map_err(|e| {
                AppError::Audio(format!("Failed to open WAV {}: {e}", wav_clone.display()))
            })?;
            let spec = reader.spec();
            let samples: Vec<i16> = reader.samples::<i16>().map(|r| r.unwrap_or(0)).collect();
            let spans = extract_speech_spans(&samples, spec.sample_rate);
            Ok((spec.sample_rate, spans))
        })
        .await
        .map_err(|e| AppError::Stt(e.to_string()))??;

    if spans.is_empty() {
        return Ok(Vec::new());
    }

    let mut all_pieces = Vec::new();
    let mut prev_tail = String::new();
    let tmp_dir = wav_path.parent().unwrap_or(app_data_dir);

    for (offset_ms, span_samples) in spans {
        let prompt = build_whisper_prompt(user_prompt, &prev_tail);

        let span_pieces = if let Some(srv) = server {
            let wav_bytes = encode_i16_mono_wav_bytes(&span_samples, sample_rate)?;
            srv.transcribe_wav_bytes(wav_bytes, language, &prompt)
                .await?
        } else {
            let span_wav = tmp_dir.join(format!("vad_{}.wav", Uuid::new_v4()));
            let wav_bytes = encode_i16_mono_wav_bytes(&span_samples, sample_rate)?;
            tokio::fs::write(&span_wav, &wav_bytes).await?;

            let data_dir = app_data_dir.to_path_buf();
            let span_wav_c = span_wav.clone();
            let model_c = model_id.to_string();
            let lang_c = language.to_string();
            let prompt_c = prompt.clone();
            let res = tokio::task::spawn_blocking(move || {
                transcribe_wav_local_with_prompt(
                    &data_dir,
                    &span_wav_c,
                    &model_c,
                    &lang_c,
                    Some(&prompt_c),
                )
            })
            .await
            .map_err(|e| AppError::Stt(e.to_string()))?;
            let _ = std::fs::remove_file(&span_wav);
            res?
        };

        for p in span_pieces {
            if !prev_tail.is_empty() {
                prev_tail.push(' ');
            }
            prev_tail.push_str(&p.text);
            prev_tail = tail_char_slice(&prev_tail, 160);

            all_pieces.push(RawTranscriptPiece {
                start_ms: offset_ms + p.start_ms,
                end_ms: offset_ms + p.end_ms.max(p.start_ms + 200),
                text: p.text,
            });
        }
    }

    Ok(all_pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_whisper_hallucinations_and_preserves_id_en_speech() {
        assert_eq!(filter_whisper_hallucination("[BLANK_AUDIO]", ""), None);
        assert_eq!(filter_whisper_hallucination("(musik)", ""), None);
        assert_eq!(filter_whisper_hallucination("♪ ♪", ""), None);
        assert_eq!(
            filter_whisper_hallucination("Terima kasih sudah menonton.", ""),
            None
        );
        assert_eq!(
            filter_whisper_hallucination("Thank you for watching!", ""),
            None
        );
        assert_eq!(
            filter_whisper_hallucination("oke oke oke oke oke oke", ""),
            None
        );
        assert_eq!(
            filter_whisper_hallucination(
                "sprint planning dan deployment",
                "Istilah: sprint planning dan deployment kemarin"
            ),
            None
        );

        let valid = "Oke, jadi untuk deployment minggu ini kita push ke staging dulu ya.";
        assert_eq!(
            filter_whisper_hallucination(valid, "Folio staging"),
            Some(valid.to_string())
        );
    }

    #[test]
    fn builds_concise_prompt_without_exceeding_limit() {
        let user = "Folio, Supabase, Bahasa Indonesia, deploy";
        let tail = "kemarin kita sudah bahas arsitektur backend dan latency audio capture.";
        let p = build_whisper_prompt(user, tail);
        assert!(p.contains("Folio"));
        assert!(p.contains("latency audio capture."));
        assert!(p.chars().count() <= 220);
    }

    #[test]
    fn tail_char_slice_respects_word_boundaries() {
        let long_text = "Pertama kita bahas integrasi pembayaran lalu cek breakout room sebelah dulu bentar sebelum lanjut ke deploy.";
        let sliced = tail_char_slice(long_text, 45);
        assert!(sliced.chars().count() <= 45);
        assert!(!sliced.starts_with("ebelah"));
        assert_eq!(sliced, "sebelah dulu bentar sebelum lanjut ke deploy.");

        // Degenerate single long token with no whitespace still returns non-empty tail
        let giant = "a".repeat(200);
        let giant_slice = tail_char_slice(&giant, 50);
        assert_eq!(giant_slice.len(), 50);
    }

    #[test]
    fn rejects_prompt_echo_with_prefix_or_minor_drift() {
        let prompt = "Masalah satu. Minta aja bilangin mereka, eh IDR ini yang ini doang. Cek sebelah dulu deh bentar. Di breakout room beda pak. Gimana sih? Oke.";
        // Exact 140-char echo
        assert_eq!(filter_whisper_hallucination(prompt, prompt), None);

        // Whisper completes a slightly truncated leading word or appends a word
        let truncated_prompt = "lah satu. Minta aja bilangin mereka, eh IDR ini yang ini doang. Cek sebelah dulu deh bentar. Di breakout room beda pak. Gimana sih? Oke.";
        assert_eq!(filter_whisper_hallucination(prompt, truncated_prompt), None);

        // Legitimate utterance that happens to use 1-2 user glossary words must be kept
        let legit = "Untuk IDR ini nanti kita verifikasi lagi setelah meeting selesai.";
        assert_eq!(
            filter_whisper_hallucination(legit, "IDR, breakout room, KYB"),
            Some(legit.to_string())
        );
    }
}
