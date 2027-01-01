use super::Database;
use crate::error::AppResult;
use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One chunk to store during a rebuild (embedding computed by the caller).
#[derive(Debug, Clone)]
pub struct ChunkDraft {
    pub kind: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub text: String,
    pub embedding: Option<Vec<f32>>,
    pub embedding_model: Option<String>,
    pub embedding_dim: Option<i64>,
}

/// A retrieved chunk with its meeting context for prompting/citations.
#[derive(Debug, Clone)]
pub struct ChunkHit {
    pub chunk_id: String,
    pub meeting_id: String,
    pub meeting_title: String,
    pub meeting_created_at: String,
    pub local_only: bool,
    pub kind: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub text: String,
    pub embedding: Option<Vec<f32>>,
    pub embedding_model: Option<String>,
    pub embedding_dim: Option<i64>,
    pub folder_id: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCitation {
    pub meeting_id: String,
    pub meeting_title: String,
    pub start_ms: Option<i64>,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryQaMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub citations: Vec<LibraryCitation>,
    pub created_at: String,
}

pub(super) fn embedding_from_blob(blob: Option<Vec<u8>>) -> Option<Vec<f32>> {
    blob.map(|bytes| {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    })
}

pub(super) fn embedding_to_blob(embedding: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(embedding.len() * 4);
    for value in embedding {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn chunk_hit_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChunkHit> {
    let local_only_int: i64 = row.get(4)?;
    let tags_json: String = row.get(13)?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
    Ok(ChunkHit {
        chunk_id: row.get(0)?,
        meeting_id: row.get(1)?,
        meeting_title: row.get(2)?,
        meeting_created_at: row.get(3)?,
        local_only: local_only_int != 0,
        kind: row.get(5)?,
        start_ms: row.get(6)?,
        end_ms: row.get(7)?,
        text: row.get(8)?,
        embedding: embedding_from_blob(row.get(9)?),
        embedding_model: row.get(10)?,
        embedding_dim: row.get(11)?,
        folder_id: row.get(12)?,
        tags,
    })
}

const CHUNK_HIT_COLUMNS: &str =
    "c.id, c.meeting_id, m.title, m.created_at, m.local_only, c.kind, c.start_ms, c.end_ms, c.text, c.embedding, c.embedding_model, c.embedding_dim, m.folder_id, m.tags";

impl Database {
    /// Atomically replaces a meeting's chunks (and their FTS rows).
    pub fn replace_chunks(&self, meeting_id: &str, chunks: &[ChunkDraft]) -> AppResult<()> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "DELETE FROM chunks_fts WHERE meeting_id = ?1",
                params![meeting_id],
            )?;
            tx.execute("DELETE FROM chunks WHERE meeting_id = ?1", params![meeting_id])?;
            let now = Utc::now().to_rfc3339();
            for chunk in chunks {
                let id = Uuid::new_v4().to_string();
                let embedding_blob = chunk.embedding.as_deref().map(embedding_to_blob);
                let embedding_dim = chunk
                    .embedding_dim
                    .or_else(|| chunk.embedding.as_ref().map(|v| v.len() as i64));
                tx.execute(
                    "INSERT INTO chunks (id, meeting_id, kind, start_ms, end_ms, text, embedding, embedding_model, embedding_dim, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        id,
                        meeting_id,
                        chunk.kind,
                        chunk.start_ms,
                        chunk.end_ms,
                        chunk.text,
                        embedding_blob,
                        chunk.embedding_model,
                        embedding_dim,
                        now
                    ],
                )?;
                tx.execute(
                    "INSERT INTO chunks_fts (chunk_id, meeting_id, text) VALUES (?1, ?2, ?3)",
                    params![id, meeting_id, chunk.text],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// BM25-ranked chunk search over the FTS index.
    pub fn search_chunks_bm25(&self, fts_expr: &str, limit: usize) -> AppResult<Vec<ChunkHit>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT {CHUNK_HIT_COLUMNS} FROM chunks_fts \
                 JOIN chunks c ON c.id = chunks_fts.chunk_id \
                 JOIN meetings m ON m.id = c.meeting_id \
                 WHERE chunks_fts MATCH ?1 ORDER BY bm25(chunks_fts) LIMIT ?2"
            ))?;
            let rows = stmt.query_map(params![fts_expr, limit as i64], chunk_hit_from_row)?;
            let mut hits = Vec::new();
            for row in rows {
                hits.push(row?);
            }
            Ok(hits)
        })
    }

    /// Every chunk with its embedding (for in-Rust cosine ranking).
    pub fn list_all_chunks(&self) -> AppResult<Vec<ChunkHit>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT {CHUNK_HIT_COLUMNS} FROM chunks c JOIN meetings m ON m.id = c.meeting_id"
            ))?;
            let rows = stmt.query_map([], chunk_hit_from_row)?;
            let mut hits = Vec::new();
            for row in rows {
                hits.push(row?);
            }
            Ok(hits)
        })
    }

    pub fn add_library_qa_message(
        &self,
        role: &str,
        content: &str,
        citations: &[LibraryCitation],
    ) -> AppResult<LibraryQaMessage> {
        self.with_write(|conn| {
            let message = LibraryQaMessage {
                id: Uuid::new_v4().to_string(),
                role: role.to_string(),
                content: content.to_string(),
                citations: citations.to_vec(),
                created_at: Utc::now().to_rfc3339(),
            };
            conn.execute(
                "INSERT INTO library_qa_messages (id, role, content, citations_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    message.id,
                    message.role,
                    message.content,
                    serde_json::to_string(&message.citations).unwrap_or_else(|_| "[]".into()),
                    message.created_at
                ],
            )?;
            Ok(message)
        })
    }

    pub fn list_library_qa_messages(&self) -> AppResult<Vec<LibraryQaMessage>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, role, content, citations_json, created_at FROM library_qa_messages ORDER BY created_at DESC, rowid DESC LIMIT 50",
            )?;
            let rows = stmt.query_map([], |r| {
                let citations_json: String = r.get(3)?;
                Ok(LibraryQaMessage {
                    id: r.get(0)?,
                    role: r.get(1)?,
                    content: r.get(2)?,
                    citations: serde_json::from_str(&citations_json).unwrap_or_default(),
                    created_at: r.get(4)?,
                })
            })?;
            let mut messages = Vec::new();
            for row in rows {
                messages.push(row?);
            }
            messages.reverse();
            Ok(messages)
        })
    }

    pub fn clear_library_qa_messages(&self) -> AppResult<()> {
        self.with_write(|conn| {
            conn.execute("DELETE FROM library_qa_messages", [])?;
            Ok(())
        })
    }
}
