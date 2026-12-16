use crate::error::{AppError, AppResult};
use crate::security::{enforce_network_policy, get_api_key};
use crate::stt::align::RawTranscriptPiece;
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::path::Path;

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

pub async fn transcribe_wav_openai_compat(
    base_url: &str,
    model: &str,
    wav_path: &Path,
    language: &str,
    strict_local_only: bool,
) -> AppResult<Vec<RawTranscriptPiece>> {
    let endpoint = format!("{}/audio/transcriptions", base_url.trim_end_matches('/'));
    enforce_network_policy(&endpoint, strict_local_only)?;

    let api_key = get_api_key("stt_api_key")?.unwrap_or_default();
    let bytes = tokio::fs::read(wav_path).await?;
    let filename = wav_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("audio.wav")
        .to_string();

    let file_part = Part::bytes(bytes)
        .file_name(filename)
        .mime_str("audio/wav")
        .map_err(|e| AppError::Stt(e.to_string()))?;

    let mut form = Form::new()
        .part("file", file_part)
        .text("model", model.to_string())
        .text("response_format", "verbose_json");

    if !language.trim().is_empty() && language != "auto" {
        form = form.text("language", language.trim().to_string());
    }

    let client = reqwest::Client::new();
    let mut req = client.post(&endpoint).multipart(form);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req.send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::Stt(format!(
            "Transcription API error ({status}): {body}"
        )));
    }

    let parsed: VerboseTranscription = resp.json().await?;
    if let Some(segs) = parsed.segments {
        let mut out = Vec::new();
        for s in segs {
            let txt = s.text.trim().to_string();
            if txt.is_empty() {
                continue;
            }
            out.push(RawTranscriptPiece {
                start_ms: (s.start * 1000.0).round() as i64,
                end_ms: (s.end * 1000.0).round() as i64,
                text: txt,
            });
        }
        return Ok(out);
    }

    if let Some(full_text) = parsed.text {
        let trimmed = full_text.trim();
        if !trimmed.is_empty() {
            return Ok(vec![RawTranscriptPiece {
                start_ms: 0,
                end_ms: 0,
                text: trimmed.to_string(),
            }]);
        }
    }

    Ok(Vec::new())
}
