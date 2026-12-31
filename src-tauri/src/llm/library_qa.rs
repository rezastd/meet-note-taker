//! Cross-meeting retrieval and QA prompt construction (P1-7).
//!
//! Chunks are built from transcript segments (45-second windows aligned to
//! segment boundaries) and from the finalized notes (~1500-char windows with
//! overlap). Retrieval fuses BM25 keyword hits with optional provider
//! embedding cosine ranking via reciprocal-rank fusion. Embeddings are
//! best-effort: any failure simply means keyword-only retrieval.
//!
//! Privacy: chunks from `local_only` meetings are excluded whenever the
//! configured provider is not loopback (mirrors the `ask_meeting_ai` rule).

use chrono::{DateTime, Utc};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

use crate::db::{ChunkDraft, ChunkHit, Database, LibraryCitation, MeetingDetail};

const TRANSCRIPT_WINDOW_MS: i64 = 45_000;
const NOTES_CHUNK_CHARS: usize = 1500;
const NOTES_CHUNK_OVERLAP: usize = 200;
const MAX_PROMPT_CHARS: usize = 24_000;
const RRF_K: f64 = 60.0;

/// Builds chunk drafts for one meeting from its detail record, attaching
/// embeddings when the caller computed them (same order as the drafts).
pub fn build_chunks(detail: &MeetingDetail, embeddings: Option<Vec<Vec<f32>>>) -> Vec<ChunkDraft> {
    let speaker_map: HashMap<&str, &str> = detail
        .speakers
        .iter()
        .map(|s| (s.speaker_key.as_str(), s.display_name.as_str()))
        .collect();
    let segments: Vec<(i64, i64, String)> = detail
        .segments
        .iter()
        .map(|s| {
            let name = speaker_map
                .get(s.speaker_key.as_str())
                .copied()
                .unwrap_or(s.speaker_key.as_str());
            (
                s.start_ms.max(0),
                s.end_ms.max(0),
                format!("{}: {}", name, s.text.trim()),
            )
        })
        .collect();
    let notes = if !detail.enhanced_notes.trim().is_empty() {
        detail.enhanced_notes.clone()
    } else {
        detail.manual_notes.clone()
    };
    let mut drafts = build_chunks_from(MeetingChunksInput {
        segments,
        notes,
        summary: String::new(),
    });
    if let Some(vectors) = embeddings {
        for (draft, vector) in drafts.iter_mut().zip(vectors) {
            if !vector.is_empty() {
                draft.embedding = Some(vector);
            }
        }
    }
    drafts
}

#[derive(Debug, Clone)]
pub struct MeetingChunksInput {
    pub segments: Vec<(i64, i64, String)>,
    pub notes: String,
    pub summary: String,
}

/// Pure chunking (unit-testable without a database).
pub fn build_chunks_from(input: MeetingChunksInput) -> Vec<ChunkDraft> {
    let mut drafts = Vec::new();

    // Transcript windows aligned to segment boundaries.
    let mut window_started: Option<(i64, String)> = None;
    let mut last_end = 0_i64;
    for (start, end, line) in &input.segments {
        match &mut window_started {
            None => window_started = Some((*start, line.clone())),
            Some((window_start, text)) => {
                if *start - *window_start >= TRANSCRIPT_WINDOW_MS {
                    drafts.push(ChunkDraft {
                        kind: "transcript".into(),
                        start_ms: Some(*window_start),
                        end_ms: Some(last_end),
                        text: text.trim().to_string(),
                        embedding: None,
                    });
                    *window_start = *start;
                    text.clear();
                }
                text.push('\n');
                text.push_str(line);
            }
        }
        last_end = *end;
    }
    if let Some((window_start, text)) = window_started {
        if !text.trim().is_empty() {
            drafts.push(ChunkDraft {
                kind: "transcript".into(),
                start_ms: Some(window_start),
                end_ms: Some(last_end),
                text: text.trim().to_string(),
                embedding: None,
            });
        }
    }

    // Notes windows with overlap; summary prepended to the first chunk.
    let mut notes_text = String::new();
    if !input.summary.trim().is_empty() {
        notes_text.push_str(&input.summary);
        notes_text.push_str("\n\n");
    }
    notes_text.push_str(&input.notes);
    let chars: Vec<char> = notes_text.chars().collect();
    if !chars.is_empty() {
        let step = NOTES_CHUNK_CHARS.saturating_sub(NOTES_CHUNK_OVERLAP).max(1);
        let mut offset = 0_usize;
        while offset < chars.len() {
            let end = (offset + NOTES_CHUNK_CHARS).min(chars.len());
            let text: String = chars[offset..end].iter().collect();
            if !text.trim().is_empty() {
                drafts.push(ChunkDraft {
                    kind: "notes".into(),
                    start_ms: None,
                    end_ms: None,
                    text: text.trim().to_string(),
                    embedding: None,
                });
            }
            if end == chars.len() {
                break;
            }
            offset += step;
        }
    }

    drafts
}

/// Resolves the embedding model: explicit setting, else provider heuristic.
/// Provider ids mirror the frontend presets (`local_ollama`, `openai`, …).
pub fn embedding_model_for(provider: &str, _llm_model: &str, configured: &str) -> Option<String> {
    if !configured.trim().is_empty() {
        return Some(configured.trim().to_string());
    }
    match provider {
        "local_ollama" => Some("nomic-embed-text".into()),
        "openai" => Some("text-embedding-3-small".into()),
        "gemini" => Some("gemini-embedding-001".into()),
        _ => None, // other endpoints: keyword search only (set embedding_model to override)
    }
}

/// Whether the provider endpoint is loopback (local_only chunks may leave).
pub fn provider_is_loopback(provider: &str, base_url: &str) -> bool {
    if provider.starts_with("local_") {
        return true;
    }
    let lowered = base_url.to_lowercase();
    lowered.contains("://localhost")
        || lowered.contains("://127.0.0.1")
        || lowered.contains("://[::1]")
}

/// FTS5 MATCH expression: OR of quoted alphanumeric tokens (never errors on
/// punctuation-heavy queries).
pub fn fts_query(question: &str) -> String {
    let tokens: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .map(|t| format!("\"{t}\""))
        .collect();
    tokens.join(" OR ")
}

/// Reciprocal-rank fusion of two ranked lists (deduped by chunk id).
pub fn fuse_ranks(bm25: &[ChunkHit], semantic: &[ChunkHit], limit: usize) -> Vec<ChunkHit> {
    let mut scores: HashMap<String, f64> = HashMap::new();
    let mut by_id: HashMap<String, ChunkHit> = HashMap::new();
    for (rank, hit) in bm25.iter().enumerate() {
        *scores.entry(hit.chunk_id.clone()).or_default() += 1.0 / (RRF_K + rank as f64 + 1.0);
        by_id
            .entry(hit.chunk_id.clone())
            .or_insert_with(|| hit.clone());
    }
    for (rank, hit) in semantic.iter().enumerate() {
        *scores.entry(hit.chunk_id.clone()).or_default() += 1.0 / (RRF_K + rank as f64 + 1.0);
        by_id
            .entry(hit.chunk_id.clone())
            .or_insert_with(|| hit.clone());
    }
    let mut ranked: Vec<(String, f64)> = scores.into_iter().collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    ranked
        .into_iter()
        .take(limit)
        .filter_map(|(id, _)| by_id.remove(&id))
        .collect()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || b.is_empty() || a.len() != b.len() {
        return f32::NEG_INFINITY;
    }
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a == 0.0 || norm_b == 0.0 {
        return f32::NEG_INFINITY;
    }
    dot / (norm_a * norm_b)
}

#[derive(Debug, Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingItem>,
}

#[derive(Debug, Deserialize)]
struct EmbeddingItem {
    index: usize,
    embedding: Vec<f32>,
}

/// Best-effort embedding call (OpenAI-compatible `/embeddings`); used for
/// both chunk text and the question. Returns None on any failure.
pub fn embed_texts(
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    texts: &[String],
) -> Option<Vec<Vec<f32>>> {
    if texts.is_empty() {
        return Some(Vec::new());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .ok()?;
    let url = format!("{}/embeddings", base_url.trim_end_matches('/'));
    let mut request = client
        .post(&url)
        .json(&serde_json::json!({ "model": model, "input": texts }));
    if let Some(key) = api_key {
        if !key.is_empty() {
            request = request.bearer_auth(key);
        }
    }
    let response = request.send().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let parsed: EmbeddingResponse = response.json().ok()?;
    let mut by_index: Vec<(usize, Vec<f32>)> = parsed
        .data
        .into_iter()
        .map(|item| (item.index, item.embedding))
        .collect();
    by_index.sort_by_key(|(index, _)| *index);
    Some(by_index.into_iter().map(|(_, emb)| emb).collect())
}

/// Retrieves the best chunks for a question, honoring the privacy rule.
#[allow(clippy::too_many_arguments)]
pub fn retrieve(
    db: &Database,
    question: &str,
    provider: &str,
    base_url: &str,
    api_key: Option<&str>,
    embedding_model: Option<&str>,
    strict_local_only: bool,
    limit: usize,
) -> Vec<ChunkHit> {
    let loopback = provider_is_loopback(provider, base_url);
    let allow_remote_embed = !strict_local_only || loopback;
    let allowed = |hit: &ChunkHit| loopback || !hit.local_only;

    let bm25 = match fts_query(question) {
        expr if expr.is_empty() => Vec::new(),
        expr => db.search_chunks_bm25(&expr, limit * 2).unwrap_or_default(),
    };

    let semantic = embedding_model
        .filter(|_| allow_remote_embed)
        .and_then(|model| {
            let query_embedding = embed_texts(base_url, api_key, model, &[question.to_string()])?;
            let query_vector = query_embedding.into_iter().next()?;
            let mut scored: Vec<(f32, ChunkHit)> = db
                .list_all_chunks()
                .ok()?
                .into_iter()
                .filter_map(|hit| {
                    let emb = hit.embedding.as_deref()?;
                    let score = cosine(&query_vector, emb);
                    if score.is_finite() {
                        Some((score, hit))
                    } else {
                        None
                    }
                })
                .collect();
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            Some(
                scored
                    .into_iter()
                    .take(limit * 2)
                    .map(|(_, hit)| hit)
                    .collect::<Vec<_>>(),
            )
        });

    fuse_ranks(&bm25, semantic.as_deref().unwrap_or(&[]), limit)
        .into_iter()
        .filter(allowed)
        .collect()
}

fn meeting_date_label(created_at: &str, timezone: &str) -> String {
    match DateTime::parse_from_rfc3339(created_at) {
        Ok(parsed) => {
            let utc: DateTime<Utc> = parsed.with_timezone(&Utc);
            if timezone == "Local" {
                return utc
                    .with_timezone(&chrono::Local)
                    .format("%Y-%m-%d")
                    .to_string();
            }
            match timezone.parse::<chrono_tz::Tz>() {
                Ok(tz) => utc.with_timezone(&tz).format("%Y-%m-%d").to_string(),
                Err(_) => utc.format("%Y-%m-%d").to_string(),
            }
        }
        Err(_) => created_at.chars().take(10).collect(),
    }
}

/// Convenience wrapper: loads settings + meeting, then rebuilds its chunks.
pub fn rebuild_meeting_chunks_by_id(db: &Database, meeting_id: &str) {
    let Ok(detail) = db.get_meeting(meeting_id) else {
        return;
    };
    let Ok(settings) = db.get_settings() else {
        return;
    };
    let model = embedding_model_for(
        &settings.llm_provider,
        &settings.llm_model,
        &settings.embedding_model,
    );
    let api_key = crate::security::get_api_key("llm_api_key").ok().flatten();
    rebuild_meeting_chunks(
        db,
        &detail,
        &settings.llm_provider,
        &settings.llm_base_url,
        api_key.as_deref(),
        model.as_deref(),
        settings.strict_local_only,
    );
}

/// Per-meeting debounced chunk rebuilder so manual note, speaker, and
/// transcript edits keep BM25/semantic search fresh without thrashing HTTP
/// embedding calls on every keystroke.
pub struct ChunkRebuildManager {
    debounces: std::sync::Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>,
}

impl Default for ChunkRebuildManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkRebuildManager {
    pub fn new() -> Self {
        Self {
            debounces: std::sync::Mutex::new(HashMap::new()),
        }
    }

    pub fn schedule_rebuild(
        self: &std::sync::Arc<Self>,
        db: std::sync::Arc<Database>,
        meeting_id: String,
        debounce_ms: u64,
    ) {
        let mut guard = self.debounces.lock().unwrap();
        if let Some(prev) = guard.remove(&meeting_id) {
            prev.abort();
        }
        let manager = std::sync::Arc::clone(self);
        let mid = meeting_id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            if debounce_ms > 0 {
                tokio::time::sleep(Duration::from_millis(debounce_ms)).await;
            }
            manager.debounces.lock().unwrap().remove(&mid);
            let _ = tokio::task::spawn_blocking(move || {
                let Ok(detail) = db.get_meeting(&mid) else {
                    return;
                };
                if detail.status == "recording" {
                    return;
                }
                rebuild_meeting_chunks_by_id(&db, &mid);
            })
            .await;
        });
        guard.insert(meeting_id, handle);
    }
}

/// Builds the library QA prompt and its citation list.
pub fn build_library_prompt(
    question: &str,
    hits: &[ChunkHit],
    timezone: &str,
) -> (String, Vec<LibraryCitation>) {
    let mut context = String::new();
    let mut citations = Vec::new();
    for hit in hits {
        if context.chars().count() > MAX_PROMPT_CHARS {
            break;
        }
        let date = meeting_date_label(&hit.meeting_created_at, timezone);
        let when = match (hit.start_ms, hit.kind.as_str()) {
            (Some(ms), "transcript") => format!(" at {}", format_timestamp_ms(ms)),
            _ => String::new(),
        };
        context.push_str(&format!(
            "[Meeting: {} on {}{}]\n{}\n\n",
            hit.meeting_title, date, when, hit.text
        ));
        citations.push(LibraryCitation {
            meeting_id: hit.meeting_id.clone(),
            meeting_title: hit.meeting_title.clone(),
            start_ms: hit.start_ms,
            kind: hit.kind.clone(),
        });
    }
    let prompt = format!(
        "You are Folio's assistant. Answer the user's question using ONLY the meeting excerpts below. \
Cite the meeting title (and timestamp when given) for each fact. If the excerpts do not contain the answer, say so briefly.\n\n\
=== MEETING EXCERPTS ===\n{context}\n=== END EXCERPTS ===\n\nQuestion: {question}"
    );
    (prompt, citations)
}

/// Formats milliseconds as m:ss (mirrors the transcript timestamp style).
pub fn format_timestamp_ms(ms: i64) -> String {
    let total_seconds = (ms.max(0) / 1000) as u64;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{minutes}:{seconds:02}")
}

/// Rebuilds one meeting's chunks (best-effort embeddings) and stores them.
/// Embedding `local_only` content (or anything under global `strict_local_only`)
/// is skipped for non-loopback providers while still refreshing local BM25 chunks.
pub fn should_embed_remotely(
    provider: &str,
    base_url: &str,
    strict_local_only: bool,
    meeting_local_only: bool,
) -> bool {
    if provider_is_loopback(provider, base_url) {
        return true;
    }
    !(strict_local_only || meeting_local_only)
}

#[allow(clippy::too_many_arguments)]
pub fn rebuild_meeting_chunks(
    db: &Database,
    detail: &MeetingDetail,
    provider: &str,
    base_url: &str,
    api_key: Option<&str>,
    embedding_model: Option<&str>,
    strict_local_only: bool,
) {
    let drafts = build_chunks(detail, None);
    let embeddings = embedding_model
        .filter(|_| should_embed_remotely(provider, base_url, strict_local_only, detail.local_only))
        .and_then(|model| {
            let texts: Vec<String> = drafts.iter().map(|d| d.text.clone()).collect();
            embed_texts(base_url, api_key, model, &texts)
        });
    let drafts = build_chunks(detail, embeddings);
    let _ = db.replace_chunks(&detail.id, &drafts);
}

/// A semantic-search result row for the sidebar search.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticHit {
    pub meeting_id: String,
    pub meeting_title: String,
    pub snippet: String,
    pub start_ms: Option<i64>,
    pub kind: String,
}

/// Snippet around the first `/question tokens/ occurrence, else the head.
pub fn snippet_for(text: &str, question: &str) -> String {
    let lower_text = text.to_lowercase();
    let mut best: Option<usize> = None;
    for token in question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 3)
    {
        if let Some(pos) = lower_text.find(&token.to_lowercase()) {
            best = Some(match best {
                None => pos,
                Some(current) => current.min(pos),
            });
        }
    }
    match best {
        None => text.chars().take(160).collect(),
        Some(pos) => {
            let start = pos.saturating_sub(60);
            let snippet: String = text.chars().skip(start).take(160).collect();
            format!("…{snippet}…")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(id: &str, meeting: &str, text: &str) -> ChunkHit {
        ChunkHit {
            chunk_id: id.into(),
            meeting_id: meeting.into(),
            meeting_title: format!("Meeting {meeting}"),
            meeting_created_at: "2026-07-01T10:00:00Z".into(),
            local_only: false,
            kind: "transcript".into(),
            start_ms: Some(61000),
            end_ms: Some(90000),
            text: text.into(),
            embedding: None,
        }
    }

    #[test]
    fn transcript_windows_align_to_segments() {
        let input = MeetingChunksInput {
            segments: vec![
                (0, 10_000, "A: one".into()),
                (10_000, 20_000, "B: two".into()),
                (50_000, 60_000, "A: three".into()),
            ],
            notes: String::new(),
            summary: String::new(),
        };
        let drafts = build_chunks_from(input);
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts[0].start_ms, Some(0));
        assert_eq!(drafts[0].end_ms, Some(20_000));
        assert_eq!(drafts[1].start_ms, Some(50_000));
        assert!(drafts[0].text.contains("A: one"));
        assert!(drafts[0].text.contains("B: two"));
    }

    #[test]
    fn notes_windows_overlap_and_include_summary() {
        let long = "word ".repeat(600); // 3000 chars
        let input = MeetingChunksInput {
            segments: Vec::new(),
            notes: long.clone(),
            summary: "Short summary.".into(),
        };
        let drafts = build_chunks_from(input);
        assert!(drafts.len() >= 2);
        assert!(drafts[0].text.starts_with("Short summary."));
        assert_eq!(drafts[0].kind, "notes");
    }

    #[test]
    fn fts_query_quotes_tokens_and_ignores_short() {
        assert_eq!(
            fts_query("what about the Q3-* launch?"),
            "\"what\" OR \"about\" OR \"the\" OR \"Q3\" OR \"launch\""
        );
        assert_eq!(fts_query("a b"), "");
    }

    #[test]
    fn fuse_dedupes_and_ranks() {
        let a = hit("a", "m1", "alpha");
        let b = hit("b", "m2", "beta");
        let merged = fuse_ranks(&[a.clone(), b.clone()], &[a, b], 5);
        assert_eq!(merged.len(), 2);
        // Present in both lists → outranks a single-list hit.
        assert_eq!(merged[0].chunk_id, "a");
    }

    #[test]
    fn loopback_detection() {
        assert!(provider_is_loopback(
            "local_ollama",
            "http://localhost:11434/v1"
        ));
        assert!(provider_is_loopback("custom", "http://127.0.0.1:8000/v1"));
        assert!(!provider_is_loopback("openai", "https://api.openai.com/v1"));
    }

    #[test]
    fn embedding_model_heuristic() {
        assert_eq!(
            embedding_model_for("local_ollama", "llama3.2", "").unwrap(),
            "nomic-embed-text"
        );
        assert_eq!(
            embedding_model_for("openai", "gpt-4o-mini", "").unwrap(),
            "text-embedding-3-small"
        );
        assert_eq!(
            embedding_model_for("openai", "gpt-4o-mini", "custom-emb").unwrap(),
            "custom-emb"
        );
        assert!(embedding_model_for("custom", "my-model", "").is_none());
        assert!(embedding_model_for("groq", "x", "").is_none());
    }

    #[test]
    fn prompt_contains_citations_and_question() {
        let hits = vec![hit("a", "m1", "We launch Friday")];
        let (prompt, citations) = build_library_prompt("When do we launch?", &hits, "UTC");
        assert!(prompt.contains("Meeting m1 on 2026-07-01 at 1:01"));
        assert!(prompt.contains("Question: When do we launch?"));
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].start_ms, Some(61_000));
    }

    #[test]
    fn loopback_excludes_local_only() {
        let mut local = hit("l", "m9", "secret");
        local.local_only = true;
        let hits = vec![hit("a", "m1", "public"), local];
        let filtered: Vec<_> = hits
            .into_iter()
            .filter(|h| provider_is_loopback("openai", "https://api.openai.com") || !h.local_only)
            .collect();
        assert_eq!(filtered.len(), 1);
    }

    #[test]
    fn strict_local_only_blocks_remote_embedding_but_allows_loopback() {
        assert!(!should_embed_remotely(
            "openai",
            "https://api.openai.com/v1",
            true,
            false
        ));
        assert!(!should_embed_remotely(
            "openai",
            "https://api.openai.com/v1",
            false,
            true
        ));
        assert!(should_embed_remotely(
            "openai",
            "https://api.openai.com/v1",
            false,
            false
        ));
        assert!(should_embed_remotely(
            "local_ollama",
            "http://localhost:11434/v1",
            true,
            true
        ));
    }

    #[test]
    fn edited_notes_and_segments_refresh_bm25_chunks() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(
                Some("Freshness Call".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let updated = db
            .update_meeting_fields(
                &m.id,
                None,
                Some("Original banana discussion".into()),
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        rebuild_meeting_chunks(
            &db,
            &updated,
            "openai",
            "https://api.openai.com/v1",
            None,
            Some("text-embedding-3-small"),
            true,
        );
        assert_eq!(db.search_chunks_bm25("\"banana\"", 5).unwrap().len(), 1);

        let edited = db
            .update_meeting_fields(
                &m.id,
                None,
                Some("Updated pomegranate decision".into()),
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        rebuild_meeting_chunks(
            &db,
            &edited,
            "openai",
            "https://api.openai.com/v1",
            None,
            Some("text-embedding-3-small"),
            true,
        );
        assert!(db.search_chunks_bm25("\"banana\"", 5).unwrap().is_empty());
        assert_eq!(
            db.search_chunks_bm25("\"pomegranate\"", 5).unwrap().len(),
            1
        );
    }
}
