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
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

use crate::db::{ChunkDraft, ChunkHit, Database, LibraryCitation, MeetingDetail};
use crate::error::AppResult;
use crate::llm::local_embed::{embed_with_local_model, EmbedKind, LOCAL_EMBED_TAG};
use crate::models::manager::resolve_local_embedding_dir;

const TRANSCRIPT_WINDOW_MS: i64 = 45_000;
const NOTES_CHUNK_CHARS: usize = 1500;
const NOTES_CHUNK_OVERLAP: usize = 200;
const MAX_PROMPT_CHARS: usize = 24_000;
const RRF_K: f64 = 60.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbeddingStrategy {
    LocalCandle {
        model_dir: PathBuf,
        model_tag: String,
    },
    ProviderApi {
        model: String,
        model_tag: String,
    },
    Bm25Only,
}

impl EmbeddingStrategy {
    pub fn backend_label(&self) -> &'static str {
        match self {
            EmbeddingStrategy::LocalCandle { .. } => "local",
            EmbeddingStrategy::ProviderApi { .. } => "provider",
            EmbeddingStrategy::Bm25Only => "bm25",
        }
    }

    pub fn model_tag(&self) -> Option<&str> {
        match self {
            EmbeddingStrategy::LocalCandle { model_tag, .. }
            | EmbeddingStrategy::ProviderApi { model_tag, .. } => Some(model_tag.as_str()),
            EmbeddingStrategy::Bm25Only => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReindexSummary {
    pub total_meetings: usize,
    pub indexed_meetings: usize,
    pub skipped_meetings: usize,
    pub backend_used: String,
    pub model_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReindexProgressPayload {
    pub current: usize,
    pub total: usize,
    pub meeting_title: String,
    pub backend_used: String,
}

/// Resolves which embedding backend to use for indexing or querying.
/// `"auto"` prefers the downloaded pure-Rust Candle model, then falls back to
/// the configured provider API (when allowed by `strict_local_only`), else BM25.
pub fn resolve_embedding_strategy(
    app_data_dir: &Path,
    embedding_backend: &str,
    provider: &str,
    base_url: &str,
    configured_model: &str,
    strict_local_only: bool,
) -> EmbeddingStrategy {
    let local_dir = resolve_local_embedding_dir(app_data_dir);
    let backend = embedding_backend.trim().to_ascii_lowercase();
    let allow_provider = !strict_local_only || provider_is_loopback(provider, base_url);
    let provider_strategy = || {
        if !allow_provider {
            return EmbeddingStrategy::Bm25Only;
        }
        match embedding_model_for(provider, "", configured_model) {
            Some(model) => EmbeddingStrategy::ProviderApi {
                model_tag: format!("{provider}:{model}"),
                model,
            },
            None => EmbeddingStrategy::Bm25Only,
        }
    };

    match backend.as_str() {
        "off" => EmbeddingStrategy::Bm25Only,
        "local" => match local_dir {
            Some(model_dir) => EmbeddingStrategy::LocalCandle {
                model_dir,
                model_tag: LOCAL_EMBED_TAG.to_string(),
            },
            None => EmbeddingStrategy::Bm25Only,
        },
        "provider" => provider_strategy(),
        _ => match local_dir {
            Some(model_dir) => EmbeddingStrategy::LocalCandle {
                model_dir,
                model_tag: LOCAL_EMBED_TAG.to_string(),
            },
            None => provider_strategy(),
        },
    }
}

/// Builds chunk drafts for one meeting from its detail record, attaching
/// embeddings and model metadata when the caller computed them (same order as the drafts).
pub fn build_chunks(
    detail: &MeetingDetail,
    embeddings: Option<Vec<Vec<f32>>>,
    embedding_model_tag: Option<&str>,
) -> Vec<ChunkDraft> {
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
                draft.embedding_dim = Some(vector.len() as i64);
                draft.embedding_model = embedding_model_tag.map(str::to_string);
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
                        embedding_model: None,
                        embedding_dim: None,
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
                embedding_model: None,
                embedding_dim: None,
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
                    embedding_model: None,
                    embedding_dim: None,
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
    strict_local_only: bool,
) -> Option<Vec<Vec<f32>>> {
    if texts.is_empty() {
        return Some(Vec::new());
    }
    let url = format!("{}/embeddings", base_url.trim_end_matches('/'));
    crate::security::enforce_network_policy(&url, strict_local_only).ok()?;
    let client = Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .ok()?;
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFilter {
    pub folder_id: Option<String>,
    pub tag: Option<String>,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
}

impl LibraryFilter {
    pub fn is_empty(&self) -> bool {
        let non_empty = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
        !non_empty(&self.folder_id)
            && !non_empty(&self.tag)
            && !non_empty(&self.from_date)
            && !non_empty(&self.to_date)
    }

    pub fn matches(&self, hit: &ChunkHit) -> bool {
        if let Some(raw_fid) = self
            .folder_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if raw_fid == "__unfiled__" {
                if hit.folder_id.is_some() {
                    return false;
                }
            } else if hit.folder_id.as_deref() != Some(raw_fid) {
                return false;
            }
        }

        if let Some(raw_tag) = self
            .tag
            .as_deref()
            .map(|s| s.trim().trim_start_matches('#').trim())
            .filter(|s| !s.is_empty())
        {
            if !hit.tags.iter().any(|t| t.eq_ignore_ascii_case(raw_tag)) {
                return false;
            }
        }

        let from_date = self
            .from_date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let to_date = self
            .to_date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if from_date.is_some() || to_date.is_some() {
            let hit_date = meeting_date_label(&hit.meeting_created_at, "UTC");
            if let Some(from) = from_date {
                if hit_date.as_str() < from {
                    return false;
                }
            }
            if let Some(to) = to_date {
                if hit_date.as_str() > to {
                    return false;
                }
            }
        }

        true
    }
}

/// Ranks stored chunks against `query_vector` while strictly isolating vectors
/// to the exact same `embedding_model` tag and vector dimension.
pub fn rank_semantic_hits(
    db: &Database,
    query_vector: &[f32],
    active_model_tag: &str,
    limit: usize,
) -> Option<Vec<ChunkHit>> {
    rank_semantic_hits_filtered(db, query_vector, active_model_tag, limit, |_| true)
}

fn rank_semantic_hits_filtered<F>(
    db: &Database,
    query_vector: &[f32],
    active_model_tag: &str,
    limit: usize,
    allow_hit: F,
) -> Option<Vec<ChunkHit>>
where
    F: Fn(&ChunkHit) -> bool,
{
    let query_dim = query_vector.len() as i64;
    if query_dim == 0 {
        return Some(Vec::new());
    }
    let mut scored: Vec<(f32, ChunkHit)> = db
        .list_all_chunks()
        .ok()?
        .into_iter()
        .filter_map(|hit| {
            if !allow_hit(&hit) {
                return None;
            }
            if hit.embedding_model.as_deref() != Some(active_model_tag) {
                return None;
            }
            if hit.embedding_dim != Some(query_dim) {
                return None;
            }
            let emb = hit.embedding.as_deref()?;
            if emb.len() != query_vector.len() {
                return None;
            }
            let score = cosine(query_vector, emb);
            if score.is_finite() {
                Some((score, hit))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    Some(scored.into_iter().take(limit).map(|(_, hit)| hit).collect())
}

/// Retrieves the best chunks for a question, honoring the privacy rule and
/// strict embedding model/dimension isolation.
#[allow(clippy::too_many_arguments)]
pub fn retrieve(
    db: &Database,
    app_data_dir: &Path,
    question: &str,
    embedding_backend: &str,
    provider: &str,
    base_url: &str,
    api_key: Option<&str>,
    configured_embedding_model: &str,
    strict_local_only: bool,
    include_local_only: bool,
    limit: usize,
) -> Vec<ChunkHit> {
    retrieve_filtered(
        db,
        app_data_dir,
        question,
        embedding_backend,
        provider,
        base_url,
        api_key,
        configured_embedding_model,
        strict_local_only,
        include_local_only,
        None,
        limit,
    )
}

/// Retrieves chunks matching optional folder/tag/date filters and privacy policy.
/// Both privacy and scope filters are applied before top-k truncation.
#[allow(clippy::too_many_arguments)]
pub fn retrieve_filtered(
    db: &Database,
    app_data_dir: &Path,
    question: &str,
    embedding_backend: &str,
    provider: &str,
    base_url: &str,
    api_key: Option<&str>,
    configured_embedding_model: &str,
    strict_local_only: bool,
    include_local_only: bool,
    filter: Option<&LibraryFilter>,
    limit: usize,
) -> Vec<ChunkHit> {
    let loopback = provider_is_loopback(provider, base_url);
    let has_scope = filter.is_some_and(|f| !f.is_empty());
    let allowed = |hit: &ChunkHit| {
        (include_local_only || loopback || !hit.local_only) && filter.is_none_or(|f| f.matches(hit))
    };

    let bm25_pool = if has_scope {
        (limit * 20).max(200)
    } else {
        (limit * 4).max(40)
    };
    let bm25: Vec<ChunkHit> = match fts_query(question) {
        expr if expr.is_empty() => Vec::new(),
        expr => db
            .search_chunks_bm25(&expr, bm25_pool)
            .unwrap_or_default()
            .into_iter()
            .filter(allowed)
            .take(limit * 2)
            .collect(),
    };

    let strategy = resolve_embedding_strategy(
        app_data_dir,
        embedding_backend,
        provider,
        base_url,
        configured_embedding_model,
        strict_local_only,
    );

    let semantic = match strategy {
        EmbeddingStrategy::LocalCandle {
            model_dir,
            model_tag,
        } => {
            let query_vec =
                embed_with_local_model(&model_dir, &[question.to_string()], EmbedKind::Query)
                    .ok()
                    .and_then(|v| v.into_iter().next());
            query_vec
                .and_then(|qv| rank_semantic_hits_filtered(db, &qv, &model_tag, limit * 2, allowed))
        }
        EmbeddingStrategy::ProviderApi { model, model_tag } => {
            let query_vec = embed_texts(
                base_url,
                api_key,
                &model,
                &[question.to_string()],
                strict_local_only,
            )
            .and_then(|v| v.into_iter().next());
            query_vec
                .and_then(|qv| rank_semantic_hits_filtered(db, &qv, &model_tag, limit * 2, allowed))
        }
        EmbeddingStrategy::Bm25Only => None,
    };

    fuse_ranks(&bm25, semantic.as_deref().unwrap_or(&[]), limit)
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
pub fn rebuild_meeting_chunks_by_id(db: &Database, app_data_dir: &Path, meeting_id: &str) {
    let Ok(detail) = db.get_meeting(meeting_id) else {
        return;
    };
    let Ok(settings) = db.get_settings() else {
        return;
    };
    let strategy = resolve_embedding_strategy(
        app_data_dir,
        &settings.embedding_backend,
        &settings.llm_provider,
        &settings.llm_base_url,
        &settings.embedding_model,
        settings.strict_local_only,
    );
    let api_key = if matches!(strategy, EmbeddingStrategy::ProviderApi { .. }) {
        crate::security::get_api_key("llm_api_key").ok().flatten()
    } else {
        None
    };
    rebuild_meeting_chunks_with_strategy(
        db,
        &detail,
        &strategy,
        &settings.llm_provider,
        &settings.llm_base_url,
        api_key.as_deref(),
        settings.strict_local_only,
    );
}

/// Re-indexes all non-recording meetings using the active embedding strategy,
/// emitting `"reindex-progress"` events when an `AppHandle` is supplied.
pub fn reindex_all_meetings(
    app: Option<&AppHandle>,
    db: &Database,
    app_data_dir: &Path,
) -> AppResult<ReindexSummary> {
    let settings = db.get_settings()?;
    let meetings = db.list_meetings(None)?;
    let strategy = resolve_embedding_strategy(
        app_data_dir,
        &settings.embedding_backend,
        &settings.llm_provider,
        &settings.llm_base_url,
        &settings.embedding_model,
        settings.strict_local_only,
    );
    let api_key = if matches!(strategy, EmbeddingStrategy::ProviderApi { .. }) {
        crate::security::get_api_key("llm_api_key").ok().flatten()
    } else {
        None
    };

    let total = meetings.len();
    let backend_used = strategy.backend_label().to_string();
    let mut indexed = 0usize;
    let mut skipped = 0usize;

    for (idx, summary) in meetings.iter().enumerate() {
        if let Some(handle) = app {
            let _ = handle.emit(
                "reindex-progress",
                ReindexProgressPayload {
                    current: idx + 1,
                    total,
                    meeting_title: summary.title.clone(),
                    backend_used: backend_used.clone(),
                },
            );
        }
        let Ok(detail) = db.get_meeting(&summary.id) else {
            skipped += 1;
            continue;
        };
        if detail.status == "recording" {
            skipped += 1;
            continue;
        }
        rebuild_meeting_chunks_with_strategy(
            db,
            &detail,
            &strategy,
            &settings.llm_provider,
            &settings.llm_base_url,
            api_key.as_deref(),
            settings.strict_local_only,
        );
        indexed += 1;
    }

    Ok(ReindexSummary {
        total_meetings: total,
        indexed_meetings: indexed,
        skipped_meetings: skipped,
        backend_used,
        model_tag: strategy.model_tag().map(str::to_string),
    })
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
        app_data_dir: PathBuf,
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
                rebuild_meeting_chunks_by_id(&db, &app_data_dir, &mid);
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

pub fn rebuild_meeting_chunks_with_strategy(
    db: &Database,
    detail: &MeetingDetail,
    strategy: &EmbeddingStrategy,
    provider: &str,
    base_url: &str,
    api_key: Option<&str>,
    strict_local_only: bool,
) {
    let drafts = build_chunks(detail, None, None);
    let texts: Vec<String> = drafts.iter().map(|d| d.text.clone()).collect();
    let (embeddings, model_tag) = match strategy {
        EmbeddingStrategy::LocalCandle {
            model_dir,
            model_tag,
        } => (
            embed_with_local_model(model_dir, &texts, EmbedKind::Passage).ok(),
            Some(model_tag.as_str()),
        ),
        EmbeddingStrategy::ProviderApi { model, model_tag } => {
            if should_embed_remotely(provider, base_url, strict_local_only, detail.local_only) {
                (
                    embed_texts(base_url, api_key, model, &texts, strict_local_only),
                    Some(model_tag.as_str()),
                )
            } else {
                (None, None)
            }
        }
        EmbeddingStrategy::Bm25Only => (None, None),
    };
    let drafts = build_chunks(detail, embeddings, model_tag);
    let _ = db.replace_chunks(&detail.id, &drafts);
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
    let strategy = match embedding_model {
        Some(model) => EmbeddingStrategy::ProviderApi {
            model: model.to_string(),
            model_tag: format!("{provider}:{model}"),
        },
        None => EmbeddingStrategy::Bm25Only,
    };
    rebuild_meeting_chunks_with_strategy(
        db,
        detail,
        &strategy,
        provider,
        base_url,
        api_key,
        strict_local_only,
    );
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
            embedding_model: None,
            embedding_dim: None,
            folder_id: None,
            tags: Vec::new(),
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
    fn embedding_strategy_auto_fallback_and_local_zero_network() {
        let empty_dir = std::env::temp_dir().join(format!(
            "folio_embed_strategy_empty_{}",
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::create_dir_all(&empty_dir);

        // "local" without downloaded model strictly stays BM25 (never calls remote provider).
        assert_eq!(
            resolve_embedding_strategy(
                &empty_dir,
                "local",
                "openai",
                "https://api.openai.com/v1",
                "",
                false
            ),
            EmbeddingStrategy::Bm25Only
        );

        // "auto" without local model falls back to provider when allowed, else BM25 under strict_local_only.
        assert_eq!(
            resolve_embedding_strategy(
                &empty_dir,
                "auto",
                "openai",
                "https://api.openai.com/v1",
                "",
                false
            ),
            EmbeddingStrategy::ProviderApi {
                model: "text-embedding-3-small".into(),
                model_tag: "openai:text-embedding-3-small".into(),
            }
        );
        assert_eq!(
            resolve_embedding_strategy(
                &empty_dir,
                "auto",
                "openai",
                "https://api.openai.com/v1",
                "",
                true
            ),
            EmbeddingStrategy::Bm25Only
        );

        // "off" always stays BM25 even when model files exist.
        let model_dir = empty_dir
            .join("models")
            .join("embeddings")
            .join("multilingual-e5-small");
        std::fs::create_dir_all(&model_dir).unwrap();
        std::fs::write(model_dir.join("config.json"), "{}").unwrap();
        std::fs::write(model_dir.join("tokenizer.json"), "{}").unwrap();
        std::fs::write(model_dir.join("model.safetensors"), "stub").unwrap();
        assert_eq!(
            resolve_embedding_strategy(
                &empty_dir,
                "off",
                "openai",
                "https://api.openai.com/v1",
                "",
                false
            ),
            EmbeddingStrategy::Bm25Only
        );
        assert!(matches!(
            resolve_embedding_strategy(
                &empty_dir,
                "auto",
                "openai",
                "https://api.openai.com/v1",
                "",
                true
            ),
            EmbeddingStrategy::LocalCandle { model_tag, .. } if model_tag == LOCAL_EMBED_TAG
        ));

        let _ = std::fs::remove_dir_all(&empty_dir);
    }

    #[test]
    fn semantic_ranking_isolates_model_and_dimension() {
        let db = Database::open_in_memory().unwrap();
        let m1 = db
            .create_meeting(Some("Local Vec".into()), "live", true, None, None, None)
            .unwrap();
        let m2 = db
            .create_meeting(Some("OpenAI Vec".into()), "live", false, None, None, None)
            .unwrap();
        let m3 = db
            .create_meeting(Some("Wrong Dim".into()), "live", false, None, None, None)
            .unwrap();

        db.replace_chunks(
            &m1.id,
            &[ChunkDraft {
                kind: "notes".into(),
                start_ms: None,
                end_ms: None,
                text: "local match".into(),
                embedding: Some(vec![1.0, 0.0, 0.0, 0.0]),
                embedding_model: Some(LOCAL_EMBED_TAG.into()),
                embedding_dim: Some(4),
            }],
        )
        .unwrap();
        db.replace_chunks(
            &m2.id,
            &[ChunkDraft {
                kind: "notes".into(),
                start_ms: None,
                end_ms: None,
                text: "openai same dim".into(),
                embedding: Some(vec![1.0, 0.0, 0.0, 0.0]),
                embedding_model: Some("openai:text-embedding-3-small".into()),
                embedding_dim: Some(4),
            }],
        )
        .unwrap();
        db.replace_chunks(
            &m3.id,
            &[ChunkDraft {
                kind: "notes".into(),
                start_ms: None,
                end_ms: None,
                text: "same tag wrong dim".into(),
                embedding: Some(vec![1.0, 0.0]),
                embedding_model: Some(LOCAL_EMBED_TAG.into()),
                embedding_dim: Some(2),
            }],
        )
        .unwrap();

        let ranked = rank_semantic_hits(&db, &[1.0, 0.0, 0.0, 0.0], LOCAL_EMBED_TAG, 10).unwrap();
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].meeting_id, m1.id);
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

    #[test]
    fn scoped_filter_and_privacy_apply_before_limit() {
        let db = Database::open_in_memory().unwrap();
        let eng = db
            .upsert_folder(None, "Engineering".into(), Some("#1F5E4B".into()), None)
            .unwrap();
        let sales = db
            .upsert_folder(None, "Sales".into(), Some("#8C5E3B".into()), None)
            .unwrap();
        let tmp = std::env::temp_dir().join("folio_test_library_filter");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // Seed 6 dominant Sales meetings mentioning "pricing" so they fill a small raw top-k.
        for i in 0..6 {
            let m = db
                .create_meeting(
                    Some(format!("Sales Call {i}")),
                    "live",
                    false,
                    None,
                    None,
                    None,
                )
                .unwrap();
            db.set_meeting_folder(&m.id, Some(&sales.id)).unwrap();
            let updated = db
                .update_meeting_fields(
                    &m.id,
                    None,
                    Some("pricing pricing pricing pricing tier".into()),
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(vec!["sales".into()]),
                )
                .unwrap();
            rebuild_meeting_chunks(
                &db,
                &updated,
                "openai",
                "https://api.openai.com/v1",
                None,
                None,
                true,
            );
        }

        // One Engineering meeting (public) and one local_only Engineering meeting.
        let eng_pub = db
            .create_meeting(Some("Eng Arch".into()), "live", false, None, None, None)
            .unwrap();
        db.set_meeting_folder(&eng_pub.id, Some(&eng.id)).unwrap();
        let eng_pub = db
            .update_meeting_fields(
                &eng_pub.id,
                None,
                Some("pricing API note".into()),
                None,
                None,
                None,
                None,
                None,
                Some(vec!["backend".into()]),
            )
            .unwrap();
        rebuild_meeting_chunks(
            &db,
            &eng_pub,
            "openai",
            "https://api.openai.com/v1",
            None,
            None,
            true,
        );

        let eng_priv = db
            .create_meeting(Some("Eng Secret".into()), "live", true, None, None, None)
            .unwrap();
        db.set_meeting_folder(&eng_priv.id, Some(&eng.id)).unwrap();
        let eng_priv = db
            .update_meeting_fields(
                &eng_priv.id,
                None,
                Some("pricing secret note".into()),
                None,
                None,
                None,
                None,
                None,
                Some(vec!["backend".into()]),
            )
            .unwrap();
        rebuild_meeting_chunks(
            &db,
            &eng_priv,
            "openai",
            "https://api.openai.com/v1",
            None,
            None,
            true,
        );

        // One unfiled meeting.
        let unfiled = db
            .create_meeting(Some("Unfiled Chat".into()), "live", false, None, None, None)
            .unwrap();
        let unfiled = db
            .update_meeting_fields(
                &unfiled.id,
                None,
                Some("pricing unfiled".into()),
                None,
                None,
                None,
                None,
                None,
                Some(vec!["misc".into()]),
            )
            .unwrap();
        rebuild_meeting_chunks(
            &db,
            &unfiled,
            "openai",
            "https://api.openai.com/v1",
            None,
            None,
            true,
        );

        let eng_filter = LibraryFilter {
            folder_id: Some(eng.id.clone()),
            tag: Some("#Backend".into()),
            from_date: None,
            to_date: None,
        };
        let remote_hits = retrieve_filtered(
            &db,
            &tmp,
            "pricing",
            "off",
            "openai",
            "https://api.openai.com/v1",
            None,
            "",
            false,
            false,
            Some(&eng_filter),
            2,
        );
        assert_eq!(remote_hits.len(), 1);
        assert_eq!(remote_hits[0].meeting_id, eng_pub.id);

        let local_hits = retrieve_filtered(
            &db,
            &tmp,
            "pricing",
            "off",
            "openai",
            "https://api.openai.com/v1",
            None,
            "",
            false,
            true,
            Some(&eng_filter),
            5,
        );
        assert_eq!(local_hits.len(), 2);

        let unfiled_hits = retrieve_filtered(
            &db,
            &tmp,
            "pricing",
            "off",
            "openai",
            "https://api.openai.com/v1",
            None,
            "",
            false,
            false,
            Some(&LibraryFilter {
                folder_id: Some("__unfiled__".into()),
                ..Default::default()
            }),
            5,
        );
        assert_eq!(unfiled_hits.len(), 1);
        assert_eq!(unfiled_hits[0].meeting_id, unfiled.id);

        let future_hits = retrieve_filtered(
            &db,
            &tmp,
            "pricing",
            "off",
            "openai",
            "https://api.openai.com/v1",
            None,
            "",
            false,
            true,
            Some(&LibraryFilter {
                from_date: Some("2099-01-01".into()),
                ..Default::default()
            }),
            5,
        );
        assert!(future_hits.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
