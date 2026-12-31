use crate::error::{AppError, AppResult};
use crate::security::enforce_network_policy;
use crate::sync::{SyncAttemptError, SyncOutcome, SyncPayload, SyncTestResult};
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{json, Value};
use std::time::Duration;

fn split_chunks(s: &str, max_chars: usize) -> Vec<String> {
    if s.is_empty() {
        return vec![];
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    let mut count = 0usize;
    for (idx, _) in s.char_indices() {
        if idx > start && count >= max_chars {
            chunks.push(s[start..idx].to_string());
            start = idx;
            count = 0;
        }
        count += 1;
    }
    if start < s.len() {
        chunks.push(s[start..].to_string());
    }
    chunks
}

pub fn build_webhook_payload(format: &str, payload: &SyncPayload, is_update: bool) -> Value {
    let action = if is_update { "updated" } else { "created" };
    match format.trim().to_ascii_lowercase().as_str() {
        "slack" => {
            let mut meta_parts = vec![format!("*Duration:* {}", payload.duration_formatted)];
            if !payload.speakers.is_empty() {
                meta_parts.push(format!("*Speakers:* {}", payload.speakers.join(", ")));
            }
            if !payload.tags.is_empty() {
                let tags: Vec<String> = payload.tags.iter().map(|t| format!("#{t}")).collect();
                meta_parts.push(format!("*Tags:* {}", tags.join(" ")));
            }
            let mut blocks = vec![
                json!({
                    "type": "header",
                    "text": {
                        "type": "plain_text",
                        "text": payload.title.chars().take(150).collect::<String>(),
                        "emoji": true
                    }
                }),
                json!({
                    "type": "context",
                    "elements": [{
                        "type": "mrkdwn",
                        "text": meta_parts.join("  •  ")
                    }]
                }),
                json!({ "type": "divider" }),
            ];
            for chunk in split_chunks(payload.enhanced_notes.trim(), 2900)
                .into_iter()
                .take(40)
            {
                blocks.push(json!({
                    "type": "section",
                    "text": {
                        "type": "mrkdwn",
                        "text": chunk
                    }
                }));
            }
            if !payload.action_items_markdown.trim().is_empty() {
                for chunk in split_chunks(payload.action_items_markdown.trim(), 2900)
                    .into_iter()
                    .take(5)
                {
                    blocks.push(json!({
                        "type": "section",
                        "text": {
                            "type": "mrkdwn",
                            "text": chunk
                        }
                    }));
                }
            }
            json!({
                "text": format!("{}: {}", payload.title, payload.duration_formatted),
                "blocks": blocks
            })
        }
        "discord" => {
            let description: String = if payload.action_items_markdown.trim().is_empty() {
                payload.enhanced_notes.trim().chars().take(4000).collect()
            } else {
                format!(
                    "{}\n\n{}",
                    payload.enhanced_notes.trim(),
                    payload.action_items_markdown.trim()
                )
                .chars()
                .take(4000)
                .collect()
            };
            let mut fields = vec![json!({
                "name": "Duration",
                "value": payload.duration_formatted,
                "inline": true
            })];
            if !payload.speakers.is_empty() {
                fields.push(json!({
                    "name": "Speakers",
                    "value": payload.speakers.join(", ").chars().take(1024).collect::<String>(),
                    "inline": true
                }));
            }
            if !payload.tags.is_empty() {
                let tags: Vec<String> = payload.tags.iter().map(|t| format!("#{t}")).collect();
                fields.push(json!({
                    "name": "Tags",
                    "value": tags.join(" ").chars().take(1024).collect::<String>(),
                    "inline": true
                }));
            }
            json!({
                "embeds": [{
                    "title": payload.title.chars().take(256).collect::<String>(),
                    "description": description,
                    "color": 2055755,
                    "fields": fields,
                    "timestamp": payload.created_at
                }]
            })
        }
        _ => json!({
            "event": "meeting.synced",
            "action": action,
            "syncedAt": Utc::now().to_rfc3339(),
            "meeting": {
                "id": payload.meeting_id,
                "title": payload.title,
                "createdAt": payload.created_at,
                "updatedAt": payload.updated_at,
                "durationSecs": payload.duration_secs,
                "durationFormatted": payload.duration_formatted,
                "templateId": payload.template_id,
                "templateName": payload.template_name,
                "tags": payload.tags,
                "speakers": payload.speakers,
                "enhancedNotes": payload.enhanced_notes,
                "actionItemsMarkdown": payload.action_items_markdown,
            }
        }),
    }
}

fn build_auth_headers(config: &Value, secret: Option<&str>) -> Result<HeaderMap, SyncAttemptError> {
    let mut headers = HeaderMap::new();
    let auth_type = config
        .get("authType")
        .and_then(|v| v.as_str())
        .unwrap_or("none")
        .trim()
        .to_ascii_lowercase();

    let Some(secret_val) = secret.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(headers);
    };

    match auth_type.as_str() {
        "bearer" => {
            let val = HeaderValue::from_str(&format!("Bearer {secret_val}")).map_err(|e| {
                SyncAttemptError {
                    message: format!("Invalid bearer secret header: {e}"),
                    retryable: false,
                }
            })?;
            headers.insert(reqwest::header::AUTHORIZATION, val);
        }
        "header" => {
            let raw_name = config
                .get("authHeaderName")
                .and_then(|v| v.as_str())
                .unwrap_or("X-Webhook-Secret")
                .trim();
            let name =
                HeaderName::from_bytes(raw_name.as_bytes()).map_err(|e| SyncAttemptError {
                    message: format!("Invalid custom header name '{raw_name}': {e}"),
                    retryable: false,
                })?;
            let val = HeaderValue::from_str(secret_val).map_err(|e| SyncAttemptError {
                message: format!("Invalid custom header value: {e}"),
                retryable: false,
            })?;
            headers.insert(name, val);
        }
        _ => {}
    }

    Ok(headers)
}

fn extract_webhook_url(config: &Value) -> Result<String, SyncAttemptError> {
    config
        .get("url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| SyncAttemptError {
            message: "Webhook URL is required.".into(),
            retryable: false,
        })
}

pub async fn test_connection(
    config: &Value,
    secret: Option<&str>,
    strict_local_only: bool,
) -> AppResult<SyncTestResult> {
    let url = extract_webhook_url(config).map_err(|e| AppError::Sync(e.message))?;
    enforce_network_policy(&url, strict_local_only)?;

    let format = config
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("json");
    let sample = SyncPayload {
        meeting_id: "folio-connection-test".into(),
        title: "Folio Webhook Test".into(),
        created_at: Utc::now().to_rfc3339(),
        updated_at: Utc::now().to_rfc3339(),
        duration_secs: 60,
        duration_formatted: "1m 0s".into(),
        template_id: "tpl-general".into(),
        template_name: "General Meeting".into(),
        tags: vec!["test".into()],
        speakers: vec!["You".into()],
        enhanced_notes: "## Overview\nConnection test from Folio by Za-Labs.".into(),
        action_items_markdown: String::new(),
        action_items: vec![],
    };
    let body = build_webhook_payload(format, &sample, false);
    let headers = build_auth_headers(config, secret).map_err(|e| AppError::Sync(e.message))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;
    let resp = client
        .post(&url)
        .headers(headers)
        .json(&body)
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        let preview: String = err_body.chars().take(200).collect();
        return Err(AppError::Sync(format!(
            "Webhook returned HTTP {status}: {preview}"
        )));
    }

    Ok(SyncTestResult {
        ok: true,
        message: format!("Webhook responded HTTP {status}."),
        target_type: Some(format.to_string()),
        target_title: None,
        remote_url: None,
    })
}

pub async fn sync_meeting(
    config: &Value,
    secret: Option<&str>,
    payload: &SyncPayload,
    is_update: bool,
    strict_local_only: bool,
) -> Result<SyncOutcome, SyncAttemptError> {
    let url = extract_webhook_url(config)?;
    enforce_network_policy(&url, strict_local_only).map_err(|e| SyncAttemptError {
        message: e.to_string(),
        retryable: false,
    })?;

    let format = config
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("json");
    let body = build_webhook_payload(format, payload, is_update);
    let headers = build_auth_headers(config, secret)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| SyncAttemptError {
            message: e.to_string(),
            retryable: false,
        })?;

    let resp = client
        .post(&url)
        .headers(headers)
        .json(&body)
        .send()
        .await
        .map_err(|e| SyncAttemptError {
            message: e.to_string(),
            retryable: true,
        })?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let preview: String = text.chars().take(220).collect();
        let retryable =
            status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
        return Err(SyncAttemptError {
            message: format!("Webhook HTTP {status}: {preview}"),
            retryable,
        });
    }

    let parsed = serde_json::from_str::<Value>(&text).ok();
    let remote_id = parsed
        .as_ref()
        .and_then(|v| v.get("id").and_then(|x| x.as_str()).map(str::to_string));
    let remote_url = parsed
        .as_ref()
        .and_then(|v| v.get("url").and_then(|x| x.as_str()).map(str::to_string));

    Ok(SyncOutcome {
        remote_id,
        remote_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_payload() -> SyncPayload {
        SyncPayload {
            meeting_id: "m-123".into(),
            title: "Design Review".into(),
            created_at: "2026-12-18T10:00:00Z".into(),
            updated_at: "2026-12-18T10:30:00Z".into(),
            duration_secs: 900,
            duration_formatted: "15m 0s".into(),
            template_id: "tpl-design-review".into(),
            template_name: "Technical Design Review".into(),
            tags: vec!["eng".into(), "arch".into()],
            speakers: vec!["You".into(), "Elena".into()],
            enhanced_notes: "## Decisions\nUse Rust reqwest.".into(),
            action_items_markdown: "## Action Items\n\n- [ ] **Elena:** Ship it".into(),
            action_items: vec![],
        }
    }

    #[test]
    fn json_slack_discord_payloads_contain_enhanced_notes_and_never_transcript() {
        let p = sample_payload();
        let json_body = build_webhook_payload("json", &p, false);
        assert_eq!(json_body["event"], "meeting.synced");
        assert_eq!(json_body["action"], "created");
        assert_eq!(
            json_body["meeting"]["enhancedNotes"],
            "## Decisions\nUse Rust reqwest."
        );
        assert!(json_body["meeting"].get("manualNotes").is_none());
        assert!(json_body["meeting"].get("segments").is_none());

        let slack_body = build_webhook_payload("slack", &p, true);
        assert!(slack_body["blocks"].as_array().unwrap().len() >= 4);

        let discord_body = build_webhook_payload("discord", &p, true);
        assert_eq!(discord_body["embeds"][0]["title"], "Design Review");
    }
}
