use crate::error::{AppError, AppResult};
use crate::models::manager::{resolve_diarization_models, resolve_sherpa_diarize_cli};
use crate::stt::align::DiarizedTurn;
use std::path::Path;
use std::process::Command;

/// Returns `true` when both the `sherpa-onnx` diarization binary and its
/// segmentation + speaker-embedding ONNX models are installed locally.
pub fn is_local_diarization_ready(app_data_dir: &Path) -> bool {
    resolve_sherpa_diarize_cli(app_data_dir).is_some()
        && resolve_diarization_models(app_data_dir).is_some()
}

/// Runs offline multi-speaker diarization using managed `sherpa-onnx-offline-speaker-diarization`
/// with downloaded pyannote-segmentation-3.0 and 3dspeaker ONNX models.
/// If diarization binaries/models are not installed yet, returns `Ok(Vec::new())` cleanly so
/// transcription still completes with a `"Remote"` fallback.
pub fn diarize_wav_local(app_data_dir: &Path, wav_path: &Path) -> AppResult<Vec<DiarizedTurn>> {
    let Some(cli) = resolve_sherpa_diarize_cli(app_data_dir) else {
        return Ok(Vec::new());
    };
    let Some((seg_model, emb_model)) = resolve_diarization_models(app_data_dir) else {
        return Ok(Vec::new());
    };

    let mut cmd = Command::new(&cli);
    if let Some(cli_dir) = cli.parent() {
        cmd.current_dir(cli_dir);
        let mut search_paths = vec![cli_dir.to_path_buf()];
        if let Some(parent) = cli_dir.parent() {
            let lib_dir = parent.join("lib");
            if lib_dir.is_dir() {
                search_paths.push(lib_dir);
            }
        }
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

    let output = cmd
        .args([
            &format!(
                "--segmentation.pyannote-model={}",
                seg_model.to_string_lossy()
            ),
            &format!("--embedding.model={}", emb_model.to_string_lossy()),
            "--clustering.threshold=0.5",
            &wav_path.to_string_lossy(),
        ])
        .output()
        .map_err(|e| AppError::Stt(format!("Failed to launch sherpa-onnx diarizer: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(AppError::Stt(format!(
            "sherpa-onnx diarization failed ({}): stderr=[{}] stdout=[{}]",
            output.status,
            stderr.trim(),
            stdout.trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}");
    Ok(parse_sherpa_diarization_output(&combined))
}

/// Parses sherpa-onnx diarization lines like:
/// `0.120 -- 3.450 speaker_0` or `0.12 -- 3.45 speaker_01`
pub fn parse_sherpa_diarization_output(text: &str) -> Vec<DiarizedTurn> {
    let mut turns = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.contains("--") || !trimmed.contains("speaker_") {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 4 || parts[1] != "--" {
            continue;
        }
        let Ok(start_sec) = parts[0].parse::<f64>() else {
            continue;
        };
        let Ok(end_sec) = parts[2].parse::<f64>() else {
            continue;
        };
        let sp_str = parts[3].trim_start_matches("speaker_");
        let Ok(speaker_num) = sp_str.parse::<usize>() else {
            continue;
        };
        turns.push(DiarizedTurn {
            start_ms: (start_sec * 1000.0).round() as i64,
            end_ms: (end_sec * 1000.0).round() as i64,
            speaker_num,
        });
    }
    turns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sherpa_diarization_lines() {
        let sample = "\
Started diarization...
0.000 -- 2.850 speaker_0
2.900 -- 6.420 speaker_1
6.500 -- 9.100 speaker_0
";
        let turns = parse_sherpa_diarization_output(sample);
        assert_eq!(turns.len(), 3);
        assert_eq!(turns[0].start_ms, 0);
        assert_eq!(turns[0].end_ms, 2850);
        assert_eq!(turns[0].speaker_num, 0);
        assert_eq!(turns[1].speaker_num, 1);
    }
}
