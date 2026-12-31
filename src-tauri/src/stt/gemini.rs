use crate::error::{AppError, AppResult};
use crate::security::{enforce_network_policy, get_api_key};
use crate::stt::align::{DiarizedTurn, RawTranscriptPiece};
use base64::Engine;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const INLINE_THRESHOLD_BYTES: u64 = 12 * 1024 * 1024; // 12 MB; Files API handles up to 2 GB / 9.5 hr

#[derive(Debug, Clone, Deserialize)]
struct GeminiSegment {
    start_sec: f64,
    end_sec: f64,
    #[serde(default)]
    speaker: String,
    text: String,
}

#[derive(Debug, Clone)]
pub struct GeminiTranscriptResult {
    pub pieces: Vec<RawTranscriptPiece>,
    pub turns: Vec<DiarizedTurn>,
    pub speaker_names: Vec<(usize, String)>,
}

#[derive(Debug, Deserialize)]
struct GenerateContentResponse {
    candidates: Option<Vec<Candidate>>,
}

#[derive(Debug, Deserialize)]
struct Candidate {
    content: Option<CandidateContent>,
}

#[derive(Debug, Deserialize)]
struct CandidateContent {
    parts: Option<Vec<CandidatePart>>,
}

#[derive(Debug, Deserialize)]
struct CandidatePart {
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UploadedFileEnvelope {
    file: Option<UploadedFileInfo>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    uri: String,
    #[serde(default)]
    state: String,
}

#[derive(Debug, Deserialize)]
struct UploadedFileInfo {
    name: String,
    uri: String,
    #[serde(default)]
    state: String,
}

pub fn parse_gemini_transcript_json(raw_json: &str) -> AppResult<GeminiTranscriptResult> {
    let trimmed = raw_json.trim();
    let cleaned = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed)
        .trim()
        .strip_suffix("```")
        .unwrap_or(trimmed)
        .trim();

    let segs: Vec<GeminiSegment> = serde_json::from_str(cleaned)
        .map_err(|e| AppError::Stt(format!("Failed to parse Gemini transcript JSON: {e}")))?;

    let mut pieces = Vec::new();
    let mut turns = Vec::new();
    let mut speaker_idx_by_name: HashMap<String, usize> = HashMap::new();
    let mut speaker_names: Vec<(usize, String)> = Vec::new();

    for s in segs {
        let txt = s.text.trim();
        if txt.is_empty() {
            continue;
        }
        let start_ms = (s.start_sec.max(0.0) * 1000.0).round() as i64;
        let end_ms = ((s.end_sec.max(s.start_sec) * 1000.0).round() as i64).max(start_ms + 200);

        let sp_raw = s.speaker.trim();
        let sp_label = if sp_raw.is_empty() {
            "Speaker 1".to_string()
        } else {
            sp_raw.to_string()
        };

        let sp_num = if let Some(&idx) = speaker_idx_by_name.get(&sp_label) {
            idx
        } else {
            let idx = speaker_names.len();
            speaker_idx_by_name.insert(sp_label.clone(), idx);
            speaker_names.push((idx, sp_label));
            idx
        };

        pieces.push(RawTranscriptPiece {
            start_ms,
            end_ms,
            text: txt.to_string(),
        });
        turns.push(DiarizedTurn {
            start_ms,
            end_ms,
            speaker_num: sp_num,
        });
    }

    Ok(GeminiTranscriptResult {
        pieces,
        turns,
        speaker_names,
    })
}

fn gemini_root_and_version(base_url: &str) -> (String, String) {
    let trimmed = base_url.trim().trim_end_matches('/');
    let without_openai = trimmed.strip_suffix("/openai").unwrap_or(trimmed);
    if let Some(root) = without_openai.strip_suffix("/v1beta") {
        (root.to_string(), "v1beta".to_string())
    } else if let Some(root) = without_openai.strip_suffix("/v1") {
        (root.to_string(), "v1".to_string())
    } else if without_openai.is_empty() {
        (
            "https://generativelanguage.googleapis.com".to_string(),
            "v1beta".to_string(),
        )
    } else {
        (without_openai.to_string(), "v1beta".to_string())
    }
}

async fn upload_via_files_api(
    client: &reqwest::Client,
    root: &str,
    version: &str,
    api_key: &str,
    wav_bytes: Vec<u8>,
    strict_local_only: bool,
) -> AppResult<(String, String)> {
    let start_url = format!("{root}/upload/{version}/files");
    enforce_network_policy(&start_url, strict_local_only)?;

    let total_len = wav_bytes.len();
    let start_resp = client
        .post(&start_url)
        .header("x-goog-api-key", api_key)
        .header("X-Goog-Upload-Protocol", "resumable")
        .header("X-Goog-Upload-Command", "start")
        .header("X-Goog-Upload-Header-Content-Length", total_len.to_string())
        .header("X-Goog-Upload-Header-Content-Type", "audio/wav")
        .json(&serde_json::json!({
            "file": { "display_name": "folio_meeting_audio.wav" }
        }))
        .send()
        .await?;

    if !start_resp.status().is_success() {
        let status = start_resp.status();
        let body = start_resp.text().await.unwrap_or_default();
        return Err(AppError::Stt(format!(
            "Gemini Files upload init failed ({status}): {body}"
        )));
    }

    let upload_url = start_resp
        .headers()
        .get("x-goog-upload-url")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Stt("Gemini Files API did not return upload URL".into()))?
        .to_string();
    enforce_network_policy(&upload_url, strict_local_only)?;

    let finish_resp = client
        .post(&upload_url)
        .header("X-Goog-Upload-Offset", "0")
        .header("X-Goog-Upload-Command", "upload, finalize")
        .header("Content-Type", "audio/wav")
        .body(wav_bytes)
        .send()
        .await?;

    if !finish_resp.status().is_success() {
        let status = finish_resp.status();
        let body = finish_resp.text().await.unwrap_or_default();
        return Err(AppError::Stt(format!(
            "Gemini Files upload failed ({status}): {body}"
        )));
    }

    let env: UploadedFileEnvelope = finish_resp.json().await?;
    let (name, uri, mut state) = if let Some(f) = env.file {
        (f.name, f.uri, f.state)
    } else {
        (env.name, env.uri, env.state)
    };

    if name.is_empty() || uri.is_empty() {
        return Err(AppError::Stt(
            "Gemini Files API returned empty file metadata".into(),
        ));
    }

    // Poll until file state becomes ACTIVE (if PROCESSING)
    let mut attempts = 0;
    while state == "PROCESSING" && attempts < 30 {
        attempts += 1;
        tokio::time::sleep(Duration::from_secs(2)).await;
        let poll_url = format!("{root}/{version}/{name}");
        enforce_network_policy(&poll_url, strict_local_only)?;
        let poll_resp = client
            .get(&poll_url)
            .header("x-goog-api-key", api_key)
            .send()
            .await?;
        if poll_resp.status().is_success() {
            let info: UploadedFileInfo = poll_resp.json().await?;
            state = info.state;
            if state == "FAILED" {
                return Err(AppError::Stt(
                    "Gemini Files API failed to process uploaded audio".into(),
                ));
            }
        }
    }

    Ok((name, uri))
}

async fn delete_remote_file(
    client: &reqwest::Client,
    root: &str,
    version: &str,
    api_key: &str,
    file_name: &str,
    strict_local_only: bool,
) {
    let url = format!("{root}/{version}/{file_name}");
    if enforce_network_policy(&url, strict_local_only).is_ok() {
        let _ = client
            .delete(&url)
            .header("x-goog-api-key", api_key)
            .send()
            .await;
    }
}

pub async fn transcribe_wav_gemini(
    base_url: &str,
    model: &str,
    wav_path: &Path,
    language: &str,
    strict_local_only: bool,
    on_progress: Option<&(dyn Fn(&str) + Send + Sync)>,
) -> AppResult<GeminiTranscriptResult> {
    let meta = tokio::fs::metadata(wav_path).await?;
    if meta.len() <= 44 {
        return Ok(GeminiTranscriptResult {
            pieces: Vec::new(),
            turns: Vec::new(),
            speaker_names: Vec::new(),
        });
    }

    let api_key = get_api_key("stt_api_key")?.ok_or_else(|| {
        AppError::Stt(
            "Gemini STT API key not configured. Add your Google Gemini API key in Settings.".into(),
        )
    })?;

    let (root, version) = gemini_root_and_version(base_url);
    let clean_model = model.trim().strip_prefix("models/").unwrap_or(model.trim());
    let model_name = if clean_model.is_empty() {
        "gemini-2.5-flash"
    } else {
        clean_model
    };
    let gen_url = format!("{root}/{version}/models/{model_name}:generateContent");
    enforce_network_policy(&gen_url, strict_local_only)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?;

    let wav_bytes = tokio::fs::read(wav_path).await?;
    let mut uploaded_file_name: Option<String> = None;

    let audio_part = if (wav_bytes.len() as u64) <= INLINE_THRESHOLD_BYTES {
        if let Some(cb) = on_progress {
            cb("Transcribing audio with Google Gemini...");
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(&wav_bytes);
        serde_json::json!({
            "inline_data": {
                "mime_type": "audio/wav",
                "data": b64
            }
        })
    } else {
        if let Some(cb) = on_progress {
            cb("Uploading long meeting audio to Gemini Files API...");
        }
        let (fname, furi) = upload_via_files_api(
            &client,
            &root,
            &version,
            &api_key,
            wav_bytes,
            strict_local_only,
        )
        .await?;
        uploaded_file_name = Some(fname);
        if let Some(cb) = on_progress {
            cb("Transcribing & diarizing with Google Gemini...");
        }
        serde_json::json!({
            "file_data": {
                "mime_type": "audio/wav",
                "file_uri": furi
            }
        })
    };

    let lang_hint = if language.trim().is_empty() || language == "auto" {
        "Detect the spoken language automatically (preserve multilingual/code-switching verbatim)."
            .to_string()
    } else {
        format!("Primary spoken language hint: {}.", language.trim())
    };

    let prompt = format!(
        "Produce an accurate, verbatim, timestamped transcript of this audio as a JSON array.\n\
         Each item must have:\n\
         - start_sec (number): segment start time in seconds\n\
         - end_sec (number): segment end time in seconds\n\
         - speaker (string): consistent speaker label such as 'Speaker 1', 'Speaker 2' (or the person's actual name if clearly stated)\n\
         - text (string): verbatim spoken words\n\
         Do not summarize, skip, or invent speech. If there is only silence or no intelligible speech, return [].\n\
         {lang_hint}"
    );

    let body = serde_json::json!({
        "contents": [{
            "role": "user",
            "parts": [
                { "text": prompt },
                audio_part
            ]
        }],
        "generationConfig": {
            "temperature": 0.0,
            "responseMimeType": "application/json",
            "responseSchema": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "start_sec": { "type": "NUMBER" },
                        "end_sec": { "type": "NUMBER" },
                        "speaker": { "type": "STRING" },
                        "text": { "type": "STRING" }
                    },
                    "required": ["start_sec", "end_sec", "speaker", "text"]
                }
            }
        }
    });

    let resp = client
        .post(&gen_url)
        .header("x-goog-api-key", &api_key)
        .json(&body)
        .send()
        .await;

    if let Some(fname) = uploaded_file_name {
        delete_remote_file(
            &client,
            &root,
            &version,
            &api_key,
            &fname,
            strict_local_only,
        )
        .await;
    }

    let resp = resp?;
    if !resp.status().is_success() {
        let status = resp.status();
        let err_body = resp.text().await.unwrap_or_default();
        return Err(AppError::Stt(format!(
            "Gemini transcription error ({status}): {err_body}"
        )));
    }

    let parsed: GenerateContentResponse = resp.json().await?;
    let raw_text = parsed
        .candidates
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| c.content)
        .flat_map(|c| c.parts.unwrap_or_default())
        .filter_map(|p| p.text)
        .collect::<Vec<_>>()
        .join("");

    if raw_text.trim().is_empty() {
        return Ok(GeminiTranscriptResult {
            pieces: Vec::new(),
            turns: Vec::new(),
            speaker_names: Vec::new(),
        });
    }

    parse_gemini_transcript_json(&raw_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gemini_structured_transcript_and_maps_speakers() {
        let sample = r#"```json
        [
          { "start_sec": 1.25, "end_sec": 4.5, "speaker": "Elena", "text": "Let's check latency." },
          { "start_sec": 4.8, "end_sec": 8.0, "speaker": "Speaker 2", "text": "Audio chunks look solid." },
          { "start_sec": 8.5, "end_sec": 10.2, "speaker": "Elena", "text": "Great, ship it." }
        ]
        ```"#;

        let res = parse_gemini_transcript_json(sample).unwrap();
        assert_eq!(res.pieces.len(), 3);
        assert_eq!(res.pieces[0].start_ms, 1250);
        assert_eq!(res.pieces[0].end_ms, 4500);
        assert_eq!(res.turns[0].speaker_num, 0);
        assert_eq!(res.turns[1].speaker_num, 1);
        assert_eq!(res.turns[2].speaker_num, 0);
        assert_eq!(
            res.speaker_names,
            vec![(0, "Elena".into()), (1, "Speaker 2".into())]
        );
    }
}
