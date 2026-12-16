use crate::error::{AppError, AppResult};
use crate::models::manager::{resolve_whisper_cli, resolve_whisper_model_path};
use crate::stt::align::RawTranscriptPiece;
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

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
    let mut mic_writer = WavWriter::create(&mic_path, mono_spec)
        .map_err(|e| AppError::Audio(e.to_string()))?;
    let mut sys_writer = WavWriter::create(&sys_path, mono_spec)
        .map_err(|e| AppError::Audio(e.to_string()))?;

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

fn run_whisper_cli(
    cli: &Path,
    model: &Path,
    wav_path: &Path,
    lang_arg: &str,
    out_prefix: &Path,
    no_gpu: bool,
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

    let mut output = run_whisper_cli(&cli, &model, wav_path, lang_arg, &out_prefix, false)?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&json_path);
        output = run_whisper_cli(&cli, &model, wav_path, lang_arg, &out_prefix, true)?;
    }

    if !output.status.success() {
        let stderr = tail_chars(&String::from_utf8_lossy(&output.stderr), 600);
        let stdout = tail_chars(&String::from_utf8_lossy(&output.stdout), 600);
        let cli_name = cli.file_name().and_then(|s| s.to_str()).unwrap_or("whisper-cli");
        let model_name = model.file_name().and_then(|s| s.to_str()).unwrap_or(model_id);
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

    let mut pieces = Vec::new();
    if let Some(segs) = parsed.transcription {
        for seg in segs {
            let text = seg.text.trim().to_string();
            if text.is_empty() || text == "[BLANK_AUDIO]" {
                continue;
            }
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
