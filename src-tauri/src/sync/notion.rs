use crate::error::{AppError, AppResult};
use crate::security::enforce_network_policy;
use crate::sync::notion_blocks::{
    build_metadata_callout, build_notion_action_items_blocks, markdown_to_notion_blocks,
    parse_inline_rich_text, strip_markdown_action_items_section,
};
use crate::sync::{NotionSearchTarget, SyncAttemptError, SyncOutcome, SyncPayload, SyncTestResult};
use chrono::DateTime;
use serde_json::{json, Map, Value};
use std::time::Duration;

const NOTION_API_BASE: &str = "https://api.notion.com/v1";
const NOTION_VERSION: &str = "2022-06-28";
const MAX_BLOCKS_PER_REQUEST: usize = 100;

fn format_hyphenated_uuid(hex32: &str) -> Option<String> {
    if hex32.len() != 32 || !hex32.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let lower = hex32.to_ascii_lowercase();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &lower[0..8],
        &lower[8..12],
        &lower[12..16],
        &lower[16..20],
        &lower[20..32]
    ))
}

fn try_parse_hyphenated_uuid(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    if bytes.len() < 36 {
        return None;
    }
    // Scan from right to left so page-slug-<uuid> picks the trailing UUID
    for start in (0..=bytes.len() - 36).rev() {
        let slice = &segment[start..start + 36];
        let b = slice.as_bytes();
        if b[8] == b'-' && b[13] == b'-' && b[18] == b'-' && b[23] == b'-' {
            let compact: String = slice.chars().filter(|&c| c != '-').collect();
            if let Some(uuid) = format_hyphenated_uuid(&compact) {
                return Some(uuid);
            }
        }
    }
    None
}

/// Extracts a canonical hyphenated Notion UUID from a pasted Notion URL or raw ID.
/// Strips `?query` and `#fragment` first so `?v=<view_id>` on database URLs is ignored.
pub fn extract_notion_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_query = trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches('/');
    let last_segment = without_query.rsplit('/').next().unwrap_or(without_query);

    if let Some(uuid) = try_parse_hyphenated_uuid(last_segment) {
        return Some(uuid);
    }
    if last_segment.len() >= 32 {
        let tail = &last_segment[last_segment.len() - 32..];
        if let Some(uuid) = format_hyphenated_uuid(tail) {
            return Some(uuid);
        }
    }
    try_parse_hyphenated_uuid(without_query)
}

fn notion_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(Into::into)
}

fn apply_notion_headers(req: reqwest::RequestBuilder, token: &str) -> reqwest::RequestBuilder {
    req.bearer_auth(token.trim())
        .header("Notion-Version", NOTION_VERSION)
        .header("Content-Type", "application/json")
}

async fn send_notion_request<F>(
    mut build: F,
) -> Result<(reqwest::StatusCode, String), SyncAttemptError>
where
    F: FnMut() -> reqwest::RequestBuilder,
{
    const MAX_RATE_LIMIT_RETRIES: usize = 3;
    for attempt in 0..=MAX_RATE_LIMIT_RETRIES {
        let resp = build().send().await.map_err(|e| SyncAttemptError {
            message: e.to_string(),
            retryable: true,
        })?;
        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS && attempt < MAX_RATE_LIMIT_RETRIES {
            let delay_secs = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(1)
                .clamp(1, 10);
            let _ = resp.text().await;
            tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            continue;
        }
        let text = resp.text().await.unwrap_or_default();
        return Ok((status, text));
    }
    unreachable!()
}

fn extract_rich_text_plain(arr: Option<&Vec<Value>>) -> String {
    let Some(items) = arr else {
        return String::new();
    };
    items
        .iter()
        .filter_map(|item| {
            item.get("plain_text").and_then(|v| v.as_str()).or_else(|| {
                item.get("text")
                    .and_then(|t| t.get("content"))
                    .and_then(|v| v.as_str())
            })
        })
        .collect::<Vec<_>>()
        .join("")
}

fn extract_page_title(page: &Value) -> String {
    if let Some(props) = page.get("properties").and_then(|p| p.as_object()) {
        for prop in props.values() {
            if prop.get("type").and_then(|t| t.as_str()) == Some("title") {
                let text = extract_rich_text_plain(prop.get("title").and_then(|t| t.as_array()));
                if !text.trim().is_empty() {
                    return text.trim().to_string();
                }
            }
        }
    }
    "Untitled Page".to_string()
}

fn extract_database_title(db: &Value) -> String {
    let text = extract_rich_text_plain(db.get("title").and_then(|t| t.as_array()));
    if text.trim().is_empty() {
        "Untitled Database".to_string()
    } else {
        text.trim().to_string()
    }
}

fn classify_http_error(status: reqwest::StatusCode, body: &str) -> SyncAttemptError {
    let code = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(240).collect());
    let retryable = status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
    SyncAttemptError {
        message: format!("Notion API {status}: {code}"),
        retryable,
    }
}

fn is_not_found_or_archived(status: reqwest::StatusCode, body: &str) -> bool {
    if status == reqwest::StatusCode::NOT_FOUND {
        return true;
    }
    if let Ok(val) = serde_json::from_str::<Value>(body) {
        if val.get("code").and_then(|c| c.as_str()) == Some("object_not_found") {
            return true;
        }
        if let Some(msg) = val.get("message").and_then(|m| m.as_str()) {
            let lower = msg.to_ascii_lowercase();
            if lower.contains("archived")
                || lower.contains("could not find")
                || lower.contains("in trash")
            {
                return true;
            }
        }
    }
    false
}

pub async fn search_targets(
    token: &str,
    query: Option<&str>,
    strict_local_only: bool,
) -> AppResult<Vec<NotionSearchTarget>> {
    let endpoint = format!("{NOTION_API_BASE}/search");
    enforce_network_policy(&endpoint, strict_local_only)?;

    if token.trim().is_empty() {
        return Err(AppError::Sync(
            "Notion integration token is required.".into(),
        ));
    }

    let mut body = json!({
        "page_size": 50,
        "sort": {
            "direction": "descending",
            "timestamp": "last_edited_time"
        }
    });
    if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        body["query"] = Value::String(q.to_string());
    }

    let client = notion_client()?;
    let resp = apply_notion_headers(client.post(&endpoint), token)
        .json(&body)
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let err = classify_http_error(status, &text);
        return Err(AppError::Sync(err.message));
    }

    let parsed: Value = serde_json::from_str(&text)?;
    let results = parsed
        .get("results")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in results {
        let archived = item
            .get("archived")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || item
                .get("in_trash")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        if archived {
            continue;
        }
        let obj = item.get("object").and_then(|v| v.as_str()).unwrap_or("");
        let Some(id) = item.get("id").and_then(|v| v.as_str()).map(str::to_string) else {
            continue;
        };
        let url = item
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        match obj {
            "database" => {
                out.push(NotionSearchTarget {
                    id,
                    target_type: "database".into(),
                    title: extract_database_title(&item),
                    url,
                });
            }
            "page" => {
                out.push(NotionSearchTarget {
                    id,
                    target_type: "page".into(),
                    title: extract_page_title(&item),
                    url,
                });
            }
            _ => {}
        }
    }

    Ok(out)
}

enum ResolvedNotionTarget {
    Database {
        id: String,
        title: String,
        url: String,
        properties: Map<String, Value>,
    },
    Page {
        id: String,
        title: String,
        url: String,
    },
}

async fn resolve_target(
    client: &reqwest::Client,
    token: &str,
    raw_target: &str,
) -> Result<ResolvedNotionTarget, SyncAttemptError> {
    let Some(target_id) = extract_notion_id(raw_target) else {
        return Err(SyncAttemptError {
            message: "Invalid Notion page or database URL/ID.".into(),
            retryable: false,
        });
    };

    // 1. Try Database
    let db_url = format!("{NOTION_API_BASE}/databases/{target_id}");
    let (db_status, db_text) =
        send_notion_request(|| apply_notion_headers(client.get(&db_url), token)).await?;
    if db_status.is_success() {
        let val: Value = serde_json::from_str(&db_text).map_err(|e| SyncAttemptError {
            message: e.to_string(),
            retryable: false,
        })?;
        let archived = val
            .get("archived")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || val
                .get("in_trash")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        if archived {
            return Err(SyncAttemptError {
                message: "Selected Notion database is archived or in trash.".into(),
                retryable: false,
            });
        }
        let properties = val
            .get("properties")
            .and_then(|p| p.as_object())
            .cloned()
            .unwrap_or_default();
        return Ok(ResolvedNotionTarget::Database {
            id: val
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or(&target_id)
                .to_string(),
            title: extract_database_title(&val),
            url: val
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            properties,
        });
    }

    if !is_not_found_or_archived(db_status, &db_text)
        && db_status != reqwest::StatusCode::BAD_REQUEST
    {
        return Err(classify_http_error(db_status, &db_text));
    }

    // 2. Fallback to Page
    let page_url = format!("{NOTION_API_BASE}/pages/{target_id}");
    let (page_status, page_text) =
        send_notion_request(|| apply_notion_headers(client.get(&page_url), token)).await?;
    if !page_status.is_success() {
        return Err(classify_http_error(page_status, &page_text));
    }

    let val: Value = serde_json::from_str(&page_text).map_err(|e| SyncAttemptError {
        message: e.to_string(),
        retryable: false,
    })?;
    let archived = val
        .get("archived")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || val
            .get("in_trash")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    if archived {
        return Err(SyncAttemptError {
            message: "Selected Notion parent page is archived or in trash.".into(),
            retryable: false,
        });
    }

    Ok(ResolvedNotionTarget::Page {
        id: val
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(&target_id)
            .to_string(),
        title: extract_page_title(&val),
        url: val
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

pub async fn test_connection(
    token: &str,
    target_id_or_url: Option<&str>,
    strict_local_only: bool,
) -> AppResult<SyncTestResult> {
    let users_url = format!("{NOTION_API_BASE}/users/me");
    enforce_network_policy(&users_url, strict_local_only)?;

    if token.trim().is_empty() {
        return Err(AppError::Sync(
            "Notion integration token is required.".into(),
        ));
    }

    let client = notion_client()?;
    let me_resp = apply_notion_headers(client.get(&users_url), token)
        .send()
        .await?;
    let me_status = me_resp.status();
    let me_text = me_resp.text().await.unwrap_or_default();
    if !me_status.is_success() {
        let err = classify_http_error(me_status, &me_text);
        return Err(AppError::Sync(err.message));
    }

    let bot_name = serde_json::from_str::<Value>(&me_text)
        .ok()
        .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_string))
        .unwrap_or_else(|| "Notion Integration".into());

    let Some(raw_target) = target_id_or_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(SyncTestResult {
            ok: true,
            message: format!("Authenticated as {bot_name}."),
            target_type: None,
            target_title: None,
            remote_url: None,
        });
    };

    match resolve_target(&client, token, raw_target).await {
        Ok(ResolvedNotionTarget::Database { title, url, .. }) => Ok(SyncTestResult {
            ok: true,
            message: format!("Connected to database \"{title}\" via {bot_name}."),
            target_type: Some("database".into()),
            target_title: Some(title),
            remote_url: (!url.is_empty()).then_some(url),
        }),
        Ok(ResolvedNotionTarget::Page { title, url, .. }) => Ok(SyncTestResult {
            ok: true,
            message: format!("Connected to parent page \"{title}\" via {bot_name}."),
            target_type: Some("page".into()),
            target_title: Some(title),
            remote_url: (!url.is_empty()).then_some(url),
        }),
        Err(e) => Err(AppError::Sync(e.message)),
    }
}

fn clean_notion_option(s: &str) -> String {
    s.replace(',', "-")
        .trim()
        .chars()
        .take(100)
        .collect::<String>()
}

/// Maps meeting metadata into a Notion database's properties schema.
/// Always populates the database's `title` property and opportunistically populates matching
/// optional properties (`Date`, `Tags`, `Speakers`, `Duration`, `Template`).
pub fn build_database_properties(
    schema_props: &Map<String, Value>,
    payload: &SyncPayload,
) -> (Value, bool) {
    let mut out = Map::new();
    let mut mapped_extra = false;
    let effective_title = if payload.title.trim().is_empty() {
        "Untitled Meeting"
    } else {
        payload.title.trim()
    };

    for (prop_name, prop_def) in schema_props {
        let Some(prop_type) = prop_def.get("type").and_then(|v| v.as_str()) else {
            continue;
        };
        let lower = prop_name.trim().to_ascii_lowercase();

        if prop_type == "title" {
            out.insert(
                prop_name.clone(),
                json!({ "title": parse_inline_rich_text(effective_title) }),
            );
            continue;
        }

        match lower.as_str() {
            "date" | "meeting date" | "created" if prop_type == "date" => {
                out.insert(
                    prop_name.clone(),
                    json!({ "date": { "start": payload.created_at } }),
                );
                mapped_extra = true;
            }
            "tags" | "labels" | "topics" if prop_type == "multi_select" => {
                let options: Vec<Value> = payload
                    .tags
                    .iter()
                    .map(|t| clean_notion_option(t))
                    .filter(|t| !t.is_empty())
                    .map(|t| json!({ "name": t }))
                    .collect();
                out.insert(prop_name.clone(), json!({ "multi_select": options }));
                mapped_extra = true;
            }
            "speakers" | "participants" | "attendees" if prop_type == "multi_select" => {
                let options: Vec<Value> = payload
                    .speakers
                    .iter()
                    .map(|s| clean_notion_option(s))
                    .filter(|s| !s.is_empty())
                    .map(|s| json!({ "name": s }))
                    .collect();
                out.insert(prop_name.clone(), json!({ "multi_select": options }));
                mapped_extra = true;
            }
            "speakers" | "participants" | "attendees" if prop_type == "rich_text" => {
                let joined = payload.speakers.join(", ");
                out.insert(
                    prop_name.clone(),
                    json!({ "rich_text": parse_inline_rich_text(&joined) }),
                );
                mapped_extra = true;
            }
            "duration" if prop_type == "rich_text" => {
                out.insert(
                    prop_name.clone(),
                    json!({ "rich_text": parse_inline_rich_text(&payload.duration_formatted) }),
                );
                mapped_extra = true;
            }
            "duration" | "duration (min)" | "minutes" if prop_type == "number" => {
                let mins = ((payload.duration_secs as f64 / 60.0) * 10.0).round() / 10.0;
                out.insert(prop_name.clone(), json!({ "number": mins }));
                mapped_extra = true;
            }
            "template" if prop_type == "select" => {
                let name = clean_notion_option(&payload.template_name);
                if !name.is_empty() {
                    out.insert(prop_name.clone(), json!({ "select": { "name": name } }));
                    mapped_extra = true;
                }
            }
            "template" if prop_type == "rich_text" => {
                out.insert(
                    prop_name.clone(),
                    json!({ "rich_text": parse_inline_rich_text(&payload.template_name) }),
                );
                mapped_extra = true;
            }
            _ => {}
        }
    }

    if !out.values().any(|v| v.get("title").is_some()) {
        out.insert(
            "Name".into(),
            json!({ "title": parse_inline_rich_text(effective_title) }),
        );
    }

    (Value::Object(out), mapped_extra)
}

fn format_date_human(rfc3339: &str) -> String {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|_| rfc3339.to_string())
}

fn build_page_blocks(payload: &SyncPayload, include_metadata_callout: bool) -> Vec<Value> {
    let mut blocks = Vec::new();
    if include_metadata_callout {
        blocks.push(build_metadata_callout(
            &format_date_human(&payload.created_at),
            &payload.duration_formatted,
            &payload.template_name,
            &payload.speakers,
            &payload.tags,
        ));
        blocks.push(json!({
            "object": "block",
            "type": "divider",
            "divider": {}
        }));
    }
    let action_blocks = build_notion_action_items_blocks(&payload.action_items);
    let notes_md = if !action_blocks.is_empty() || !payload.action_items_markdown.trim().is_empty()
    {
        strip_markdown_action_items_section(&payload.enhanced_notes)
    } else {
        payload.enhanced_notes.clone()
    };
    blocks.extend(markdown_to_notion_blocks(&notes_md));
    if !action_blocks.is_empty() {
        blocks.extend(action_blocks);
    } else if !payload.action_items_markdown.trim().is_empty() {
        blocks.extend(markdown_to_notion_blocks(&payload.action_items_markdown));
    }
    blocks
}

async fn append_block_chunks(
    client: &reqwest::Client,
    token: &str,
    page_id: &str,
    blocks: &[Value],
) -> Result<(), SyncAttemptError> {
    if blocks.is_empty() {
        return Ok(());
    }
    let endpoint = format!("{NOTION_API_BASE}/blocks/{page_id}/children");
    for chunk in blocks.chunks(MAX_BLOCKS_PER_REQUEST) {
        let body = json!({ "children": chunk });
        let (status, text) = send_notion_request(|| {
            apply_notion_headers(client.patch(&endpoint), token).json(&body)
        })
        .await?;
        if !status.is_success() {
            return Err(classify_http_error(status, &text));
        }
    }
    Ok(())
}

async fn list_child_block_ids(
    client: &reqwest::Client,
    token: &str,
    page_id: &str,
) -> Result<Vec<String>, SyncAttemptError> {
    let mut ids = Vec::new();
    let mut cursor: Option<String> = None;

    loop {
        let mut endpoint = format!("{NOTION_API_BASE}/blocks/{page_id}/children?page_size=100");
        if let Some(ref c) = cursor {
            endpoint.push_str(&format!("&start_cursor={c}"));
        }
        let (status, text) =
            send_notion_request(|| apply_notion_headers(client.get(&endpoint), token)).await?;
        if !status.is_success() {
            return Err(classify_http_error(status, &text));
        }

        let val: Value = serde_json::from_str(&text).map_err(|e| SyncAttemptError {
            message: e.to_string(),
            retryable: false,
        })?;
        if let Some(arr) = val.get("results").and_then(|r| r.as_array()) {
            for item in arr {
                if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                    ids.push(id.to_string());
                }
            }
        }
        let has_more = val
            .get("has_more")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        cursor = val
            .get("next_cursor")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if !has_more || cursor.is_none() {
            break;
        }
    }

    Ok(ids)
}

async fn delete_child_blocks(
    client: &reqwest::Client,
    token: &str,
    block_ids: &[String],
) -> Result<(), SyncAttemptError> {
    for block_id in block_ids {
        let endpoint = format!("{NOTION_API_BASE}/blocks/{block_id}");
        let (status, text) =
            send_notion_request(|| apply_notion_headers(client.delete(&endpoint), token)).await?;
        if status == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        if !status.is_success() {
            if is_not_found_or_archived(status, &text) {
                continue;
            }
            return Err(classify_http_error(status, &text));
        }
    }
    Ok(())
}

async fn update_existing_page(
    client: &reqwest::Client,
    token: &str,
    page_id: &str,
    properties: &Value,
    blocks: &[Value],
) -> Result<Option<SyncOutcome>, SyncAttemptError> {
    let endpoint = format!("{NOTION_API_BASE}/pages/{page_id}");
    let body = json!({ "properties": properties });
    let (status, text) =
        send_notion_request(|| apply_notion_headers(client.patch(&endpoint), token).json(&body))
            .await?;

    if !status.is_success() {
        if is_not_found_or_archived(status, &text) {
            return Ok(None);
        }
        return Err(classify_http_error(status, &text));
    }

    let val: Value = serde_json::from_str(&text).map_err(|e| SyncAttemptError {
        message: e.to_string(),
        retryable: false,
    })?;
    let archived = val
        .get("archived")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || val
            .get("in_trash")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    if archived {
        return Ok(None);
    }

    let remote_id = val
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(page_id)
        .to_string();
    let remote_url = val.get("url").and_then(|v| v.as_str()).map(str::to_string);

    let existing_children = list_child_block_ids(client, token, &remote_id).await?;
    delete_child_blocks(client, token, &existing_children).await?;
    append_block_chunks(client, token, &remote_id, blocks).await?;

    Ok(Some(SyncOutcome {
        remote_id: Some(remote_id),
        remote_url,
    }))
}

async fn create_new_page(
    client: &reqwest::Client,
    token: &str,
    parent: Value,
    properties: Value,
    blocks: &[Value],
) -> Result<SyncOutcome, SyncAttemptError> {
    let endpoint = format!("{NOTION_API_BASE}/pages");
    let first_chunk_len = blocks.len().min(MAX_BLOCKS_PER_REQUEST);
    let first_chunk = &blocks[..first_chunk_len];
    let remaining = &blocks[first_chunk_len..];

    let body = json!({
        "parent": parent,
        "properties": properties,
        "children": first_chunk,
    });

    let (status, text) =
        send_notion_request(|| apply_notion_headers(client.post(&endpoint), token).json(&body))
            .await?;
    if !status.is_success() {
        return Err(classify_http_error(status, &text));
    }

    let val: Value = serde_json::from_str(&text).map_err(|e| SyncAttemptError {
        message: e.to_string(),
        retryable: false,
    })?;
    let remote_id = val
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| SyncAttemptError {
            message: "Notion response did not include a page id.".into(),
            retryable: false,
        })?
        .to_string();
    let remote_url = val.get("url").and_then(|v| v.as_str()).map(str::to_string);

    append_block_chunks(client, token, &remote_id, remaining).await?;

    Ok(SyncOutcome {
        remote_id: Some(remote_id),
        remote_url,
    })
}

pub async fn sync_meeting(
    token: &str,
    config: &Value,
    payload: &SyncPayload,
    existing_remote_id: Option<&str>,
    strict_local_only: bool,
) -> Result<SyncOutcome, SyncAttemptError> {
    enforce_network_policy(NOTION_API_BASE, strict_local_only).map_err(|e| SyncAttemptError {
        message: e.to_string(),
        retryable: false,
    })?;

    if token.trim().is_empty() {
        return Err(SyncAttemptError {
            message:
                "Notion integration token is missing. Add it in Settings → Sync & Integrations."
                    .into(),
            retryable: false,
        });
    }

    let raw_target = config
        .get("targetId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| SyncAttemptError {
            message: "Notion target page or database is not configured.".into(),
            retryable: false,
        })?;

    let client = notion_client().map_err(|e| SyncAttemptError {
        message: e.to_string(),
        retryable: false,
    })?;

    let resolved = resolve_target(&client, token, raw_target).await?;

    let (parent, properties, include_callout) = match resolved {
        ResolvedNotionTarget::Database {
            id,
            properties: schema,
            ..
        } => {
            let (props, mapped_extra) = build_database_properties(&schema, payload);
            (json!({ "database_id": id }), props, !mapped_extra)
        }
        ResolvedNotionTarget::Page { id, .. } => {
            let effective_title = if payload.title.trim().is_empty() {
                "Untitled Meeting"
            } else {
                payload.title.trim()
            };
            (
                json!({ "page_id": id }),
                json!({
                    "title": {
                        "title": parse_inline_rich_text(effective_title)
                    }
                }),
                true,
            )
        }
    };

    let blocks = build_page_blocks(payload, include_callout);

    if let Some(remote_id) = existing_remote_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(outcome) =
            update_existing_page(&client, token, remote_id, &properties, &blocks).await?
        {
            return Ok(outcome);
        }
    }

    create_new_page(&client, token, parent, properties, &blocks).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_notion_uuid_from_urls_and_raw_ids() {
        assert_eq!(
            extract_notion_id(
                "https://www.notion.so/myteam/Meeting-Notes-1234567890abcdef1234567890abcdef?v=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            )
            .as_deref(),
            Some("12345678-90ab-cdef-1234-567890abcdef")
        );
        assert_eq!(
            extract_notion_id("https://notion.so/12345678-90ab-cdef-1234-567890abcdef#block")
                .as_deref(),
            Some("12345678-90ab-cdef-1234-567890abcdef")
        );
        assert_eq!(
            extract_notion_id("ABCDEF1234567890ABCDEF1234567890").as_deref(),
            Some("abcdef12-3456-7890-abcd-ef1234567890")
        );
        assert!(extract_notion_id("https://notion.so/not-a-valid-id").is_none());
    }

    #[test]
    fn maps_database_properties_and_ignores_unknown_columns() {
        let mut schema = Map::new();
        schema.insert("Meeting".into(), json!({ "type": "title" }));
        schema.insert("Date".into(), json!({ "type": "date" }));
        schema.insert("Tags".into(), json!({ "type": "multi_select" }));
        schema.insert("Speakers".into(), json!({ "type": "multi_select" }));
        schema.insert("Duration".into(), json!({ "type": "number" }));
        schema.insert("Template".into(), json!({ "type": "select" }));
        schema.insert("CustomFormula".into(), json!({ "type": "formula" }));

        let payload = SyncPayload {
            meeting_id: "m1".into(),
            title: "Architecture Sync".into(),
            created_at: "2026-12-18T08:00:00Z".into(),
            updated_at: "2026-12-18T08:30:00Z".into(),
            duration_secs: 1830,
            duration_formatted: "30m 30s".into(),
            template_id: "tpl-general".into(),
            template_name: "General Meeting".into(),
            tags: vec!["eng".into(), "q4,plan".into()],
            speakers: vec!["You".into(), "Elena".into()],
            enhanced_notes: "## Overview\nDone.".into(),
            action_items_markdown: String::new(),
            action_items: vec![],
        };

        let (props, mapped_extra) = build_database_properties(&schema, &payload);
        assert!(mapped_extra);
        assert!(props.get("Meeting").is_some());
        assert_eq!(props["Date"]["date"]["start"], "2026-12-18T08:00:00Z");
        assert_eq!(props["Duration"]["number"], 30.5);
        assert_eq!(props["Template"]["select"]["name"], "General Meeting");
        assert_eq!(props["Tags"]["multi_select"][1]["name"], "q4-plan");
        assert!(props.get("CustomFormula").is_none());
    }

    #[test]
    fn builds_native_todo_blocks_and_strips_duplicate_markdown_section() {
        use crate::db::ActionItem;
        let payload = SyncPayload {
            meeting_id: "m1".into(),
            title: "Sync".into(),
            created_at: "2026-12-18T08:00:00Z".into(),
            updated_at: "2026-12-18T08:30:00Z".into(),
            duration_secs: 600,
            duration_formatted: "10m 0s".into(),
            template_id: "tpl-general".into(),
            template_name: "General Meeting".into(),
            tags: vec![],
            speakers: vec!["Alex".into()],
            enhanced_notes:
                "## Overview\nGreat call.\n\n## Action Items\n- Old bullet\n\n## Risks\nNone."
                    .into(),
            action_items_markdown: String::new(),
            action_items: vec![
                ActionItem {
                    id: "a1".into(),
                    meeting_id: "m1".into(),
                    title: "Send proposal".into(),
                    owner_speaker_key: Some("you".into()),
                    owner_name: Some("Alex".into()),
                    due_date: Some("2026-12-31".into()),
                    status: "open".into(),
                    evidence_start_ms: Some(125_000),
                    source: "llm".into(),
                    created_at: "".into(),
                    updated_at: "".into(),
                },
                ActionItem {
                    id: "a2".into(),
                    meeting_id: "m1".into(),
                    title: "Shipped patch".into(),
                    owner_speaker_key: None,
                    owner_name: None,
                    due_date: None,
                    status: "done".into(),
                    evidence_start_ms: None,
                    source: "user".into(),
                    created_at: "".into(),
                    updated_at: "".into(),
                },
                ActionItem {
                    id: "a3".into(),
                    meeting_id: "m1".into(),
                    title: "Ignored".into(),
                    owner_speaker_key: None,
                    owner_name: None,
                    due_date: None,
                    status: "dropped".into(),
                    evidence_start_ms: None,
                    source: "user".into(),
                    created_at: "".into(),
                    updated_at: "".into(),
                },
            ],
        };

        let blocks = build_page_blocks(&payload, false);
        let h2s: Vec<&str> = blocks
            .iter()
            .filter(|b| b["type"] == "heading_2")
            .filter_map(|b| b["heading_2"]["rich_text"][0]["text"]["content"].as_str())
            .collect();
        assert_eq!(h2s, vec!["Overview", "Risks", "Action Items"]);

        let todos: Vec<&Value> = blocks.iter().filter(|b| b["type"] == "to_do").collect();
        assert_eq!(todos.len(), 2);
        assert_eq!(todos[0]["to_do"]["checked"], false);
        assert_eq!(todos[1]["to_do"]["checked"], true);
    }
}
