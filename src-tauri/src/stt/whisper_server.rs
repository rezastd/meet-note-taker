use crate::error::{AppError, AppResult};
use crate::models::manager::{
    is_whisper_gpu_runtime_installed, resolve_whisper_model_path, resolve_whisper_server,
};
use crate::stt::align::RawTranscriptPiece;
use crate::stt::local_whisper::filter_whisper_hallucination;
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
struct ServerVerboseResponse {
    text: Option<String>,
    segments: Option<Vec<ServerSegment>>,
}

#[derive(Debug, Deserialize)]
struct ServerSegment {
    start: f64,
    end: f64,
    text: String,
}

/// Manages a persistent `whisper-server` child process on localhost so live and post-meeting
/// transcriptions reuse the loaded GPU/CPU model without cold-spawning per chunk.
pub struct WhisperServerHandle {
    child: Child,
    port: u16,
    model_id: String,
    using_gpu: bool,
    client: reqwest::Client,
}

impl Drop for WhisperServerHandle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn pick_free_port() -> AppResult<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| AppError::Stt(format!("Failed to bind ephemeral localhost port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| AppError::Stt(format!("Failed to inspect ephemeral port: {e}")))?
        .port();
    Ok(port)
}

fn spawn_server_process(
    bin: &Path,
    model: &Path,
    port: u16,
    no_gpu: bool,
    tuned_flags: bool,
) -> AppResult<Child> {
    let mut cmd = Command::new(bin);
    if let Some(bin_dir) = bin.parent() {
        cmd.current_dir(bin_dir);
        let mut search_paths = vec![bin_dir.to_path_buf()];
        if let Some(existing) = std::env::var_os("PATH") {
            search_paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(search_paths) {
            cmd.env("PATH", joined);
        }
        #[cfg(target_os = "macos")]
        {
            let mut dyld = vec![bin_dir.to_path_buf()];
            if let Some(parent) = bin_dir.parent() {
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

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let port_str = port.to_string();
    cmd.args([
        "-m",
        &model.to_string_lossy(),
        "--host",
        "127.0.0.1",
        "--port",
        &port_str,
    ]);
    if tuned_flags {
        cmd.args(["-bs", "5", "-et", "2.4", "-mc", "64"]);
    }
    if no_gpu {
        cmd.arg("--no-gpu");
    }

    cmd.spawn()
        .map_err(|e| AppError::Stt(format!("Failed to start whisper-server: {e}")))
}

struct ChildDropGuard(Option<Child>);

impl Drop for ChildDropGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl WhisperServerHandle {
    pub async fn start(app_data_dir: &Path, model_id: &str) -> AppResult<Self> {
        let bin = resolve_whisper_server(app_data_dir).ok_or_else(|| {
            AppError::Stt("whisper-server binary is not installed.".into())
        })?;
        let model = resolve_whisper_model_path(app_data_dir, model_id).ok_or_else(|| {
            AppError::Stt(format!("Whisper model '{model_id}' is not installed."))
        })?;

        let has_gpu_runtime = is_whisper_gpu_runtime_installed(app_data_dir);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()?;

        let attempts = [
            (false, true),
            (false, false),
            (true, false),
        ];

        let mut last_err = String::new();
        for (no_gpu, tuned_flags) in attempts {
            let port = pick_free_port()?;
            let child = match spawn_server_process(&bin, &model, port, no_gpu, tuned_flags) {
                Ok(c) => c,
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };
            let mut child_guard = ChildDropGuard(Some(child));

            let health_url = format!("http://127.0.0.1:{port}/health");
            let root_url = format!("http://127.0.0.1:{port}/");
            let deadline = Instant::now() + Duration::from_secs(25);
            let mut ready = false;

            while Instant::now() < deadline {
                if let Some(ref mut child) = child_guard.0 {
                    if let Ok(Some(status)) = child.try_wait() {
                        last_err = format!("whisper-server exited early ({status})");
                        break;
                    }
                }

                if let Ok(resp) = client.get(&health_url).send().await {
                    if resp.status().is_success() {
                        ready = true;
                        break;
                    }
                    // Older whisper-server builds without /health return 404 on /health but 200 on /
                    if resp.status().as_u16() == 404 {
                        if let Ok(root_resp) = client.get(&root_url).send().await {
                            if root_resp.status().is_success() {
                                ready = true;
                                break;
                            }
                        }
                    }
                }

                tokio::time::sleep(Duration::from_millis(150)).await;
            }

            if ready {
                return Ok(Self {
                    child: child_guard.0.take().unwrap(),
                    port,
                    model_id: model_id.to_string(),
                    using_gpu: !no_gpu && has_gpu_runtime,
                    client,
                });
            }

            drop(child_guard);
            if last_err.is_empty() {
                last_err = "whisper-server timed out waiting for readiness".to_string();
            }
        }

        Err(AppError::Stt(last_err))
    }

    pub fn model_id(&self) -> &str {
        &self.model_id
    }

    pub fn using_gpu(&self) -> bool {
        self.using_gpu
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn transcribe_wav_bytes(
        &self,
        wav_bytes: Vec<u8>,
        language: &str,
        prompt: &str,
    ) -> AppResult<Vec<RawTranscriptPiece>> {
        if wav_bytes.len() <= 44 {
            return Ok(Vec::new());
        }

        let lang_arg = if language.trim().is_empty() || language == "auto" {
            "auto"
        } else {
            language.trim()
        };

        let file_part = Part::bytes(wav_bytes)
            .file_name("chunk.wav")
            .mime_str("audio/wav")
            .map_err(|e| AppError::Stt(e.to_string()))?;

        let mut form = Form::new()
            .part("file", file_part)
            .text("response_format", "verbose_json")
            .text("temperature", "0.0")
            .text("temperature_inc", "0.2")
            .text("language", lang_arg.to_string());

        let trimmed_prompt = prompt.trim();
        if !trimmed_prompt.is_empty() {
            form = form.text("prompt", trimmed_prompt.to_string());
        }

        let url = format!("http://127.0.0.1:{}/inference", self.port);
        let resp = self.client.post(&url).multipart(form).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(AppError::Stt(format!(
                "whisper-server inference failed ({status}): {body}"
            )));
        }

        let parsed: ServerVerboseResponse = resp.json().await.map_err(|e| {
            AppError::Stt(format!("Failed to parse whisper-server response: {e}"))
        })?;

        let mut pieces = Vec::new();
        let had_segments = parsed.segments.as_ref().is_some_and(|s| !s.is_empty());
        if let Some(segs) = parsed.segments {
            for s in segs {
                if let Some(clean) = filter_whisper_hallucination(&s.text, trimmed_prompt) {
                    let start_ms = (s.start.max(0.0) * 1000.0).round() as i64;
                    let end_ms = ((s.end.max(s.start) * 1000.0).round() as i64).max(start_ms + 200);
                    pieces.push(RawTranscriptPiece {
                        start_ms,
                        end_ms,
                        text: clean,
                    });
                }
            }
        }

        if !had_segments {
            if let Some(full_text) = parsed.text {
                if let Some(clean) = filter_whisper_hallucination(&full_text, trimmed_prompt) {
                    pieces.push(RawTranscriptPiece {
                        start_ms: 0,
                        end_ms: 2000,
                        text: clean,
                    });
                }
            }
        }

        Ok(pieces)
    }
}
