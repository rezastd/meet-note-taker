use crate::error::{AppError, AppResult};
use crate::security::{enforce_network_policy, get_api_key};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmStreamChunkPayload {
    pub stream_id: String,
    pub meeting_id: String,
    pub delta: String,
    pub done: bool,
}

#[derive(Debug, Deserialize)]
struct ModelsListResponse {
    data: Option<Vec<ModelEntry>>,
}

#[derive(Debug, Deserialize)]
struct ModelEntry {
    id: String,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionChunk {
    choices: Option<Vec<ChunkChoice>>,
}

#[derive(Debug, Deserialize)]
struct ChunkChoice {
    delta: Option<ChunkDelta>,
}

#[derive(Debug, Deserialize)]
struct ChunkDelta {
    content: Option<String>,
}

pub async fn discover_models(
    base_url: &str,
    api_key_override: Option<&str>,
    strict_local_only: bool,
) -> AppResult<Vec<String>> {
    let endpoint = format!("{}/models", base_url.trim_end_matches('/'));
    enforce_network_policy(&endpoint, strict_local_only)?;

    let api_key = match api_key_override {
        Some(k) if !k.trim().is_empty() => Some(k.trim().to_string()),
        _ => get_api_key("llm_api_key")?,
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()?;
    let mut req = client.get(&endpoint);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }

    let resp = req.send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::Llm(format!(
            "Failed to fetch models ({status}): {body}"
        )));
    }

    let parsed: ModelsListResponse = resp.json().await?;
    let mut ids: Vec<String> = parsed
        .data
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.id)
        .collect();
    ids.sort();
    Ok(ids)
}

pub async fn stream_chat_completion(
    app: &AppHandle,
    stream_id: &str,
    meeting_id: &str,
    base_url: &str,
    model: &str,
    messages: Vec<ChatMessage>,
    strict_local_only: bool,
) -> AppResult<String> {
    let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    enforce_network_policy(&endpoint, strict_local_only)?;

    let api_key = get_api_key("llm_api_key")?;
    let client = reqwest::Client::new();

    let body = serde_json::json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "temperature": 0.3
    });

    let mut req = client.post(&endpoint).json(&body);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }

    let resp = req.send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        return Err(AppError::Llm(format!(
            "LLM provider returned HTTP {status}: {txt}"
        )));
    }

    let mut full = String::new();
    let mut sse_buf = String::new();
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        sse_buf.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(newline_idx) = sse_buf.find('\n') {
            let line = sse_buf[..newline_idx].trim().to_string();
            sse_buf.drain(..=newline_idx);

            if line.is_empty() || !line.starts_with("data:") {
                continue;
            }
            let data = line.trim_start_matches("data:").trim();
            if data == "[DONE]" {
                continue;
            }
            if let Ok(parsed) = serde_json::from_str::<ChatCompletionChunk>(data) {
                if let Some(choices) = parsed.choices {
                    for ch in choices {
                        if let Some(delta) = ch.delta.and_then(|d| d.content) {
                            if !delta.is_empty() {
                                full.push_str(&delta);
                                let _ = app.emit(
                                    "llm-stream-chunk",
                                    LlmStreamChunkPayload {
                                        stream_id: stream_id.to_string(),
                                        meeting_id: meeting_id.to_string(),
                                        delta,
                                        done: false,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    let _ = app.emit(
        "llm-stream-chunk",
        LlmStreamChunkPayload {
            stream_id: stream_id.to_string(),
            meeting_id: meeting_id.to_string(),
            delta: String::new(),
            done: true,
        },
    );

    Ok(full)
}
