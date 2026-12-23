use crate::error::{AppError, AppResult};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use uuid::Uuid;

pub struct Database {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
}

/// Current SQLite schema version, stored in `PRAGMA user_version`.
/// Bump when adding a migration in `apply_migrations`.
pub const SCHEMA_VERSION: i64 = 5;

/// v1 baseline schema (shared by fresh installs and legacy `user_version = 0`
/// upgrades before `apply_migrations` runs 1 -> 2 -> ... -> SCHEMA_VERSION).
/// Keep `meetings` at its original 15 columns so later migrations remain the
/// single source of truth for added columns such as `calendar_event_id`.
const V1_SCHEMA_SQL: &str = "
            CREATE TABLE IF NOT EXISTS meetings (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                duration_secs INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'draft',
                audio_path TEXT,
                local_only INTEGER NOT NULL DEFAULT 0,
                language TEXT NOT NULL DEFAULT 'auto',
                summary_language TEXT NOT NULL DEFAULT 'same',
                template_id TEXT NOT NULL DEFAULT 'tpl-general',
                manual_notes TEXT NOT NULL DEFAULT '',
                enhanced_notes TEXT NOT NULL DEFAULT '',
                source_type TEXT NOT NULL DEFAULT 'live',
                tags TEXT NOT NULL DEFAULT '[]'
            );

            CREATE TABLE IF NOT EXISTS speakers (
                id TEXT PRIMARY KEY,
                meeting_id TEXT NOT NULL,
                speaker_key TEXT NOT NULL,
                display_name TEXT NOT NULL,
                color TEXT NOT NULL,
                UNIQUE(meeting_id, speaker_key),
                FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS transcript_segments (
                id TEXT PRIMARY KEY,
                meeting_id TEXT NOT NULL,
                channel TEXT NOT NULL,
                speaker_key TEXT NOT NULL,
                start_ms INTEGER NOT NULL,
                end_ms INTEGER NOT NULL,
                text TEXT NOT NULL,
                is_final INTEGER NOT NULL DEFAULT 1,
                pass TEXT NOT NULL DEFAULT 'final',
                FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_segments_meeting_time
                ON transcript_segments(meeting_id, start_ms);

            CREATE TABLE IF NOT EXISTS templates (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT NOT NULL,
                system_prompt TEXT NOT NULL,
                is_builtin INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS qa_messages (
                id TEXT PRIMARY KEY,
                meeting_id TEXT NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sync_targets (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                auto_sync INTEGER NOT NULL DEFAULT 1,
                filter_tags TEXT NOT NULL DEFAULT '[]',
                config_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS meeting_sync_states (
                meeting_id TEXT NOT NULL,
                target_id TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'pending',
                remote_id TEXT,
                remote_url TEXT,
                content_hash TEXT,
                last_synced_at TEXT,
                last_error TEXT,
                retry_count INTEGER NOT NULL DEFAULT 0,
                next_retry_at TEXT,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (meeting_id, target_id),
                FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE,
                FOREIGN KEY (target_id) REFERENCES sync_targets(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_sync_states_retry
                ON meeting_sync_states(status, next_retry_at);

            CREATE VIRTUAL TABLE IF NOT EXISTS meetings_fts USING fts5(
                meeting_id UNINDEXED,
                title,
                manual_notes,
                enhanced_notes,
                transcript_text
            );
";

/// Retrieval index introduced in schema v4: transcript/notes chunks with a
/// standalone FTS5 table (manually synced in `replace_chunks` since the
/// standalone table does not cascade) plus cross-meeting QA history.
const CHUNKS_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                start_ms INTEGER,
                end_ms INTEGER,
                text TEXT NOT NULL,
                embedding BLOB,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_chunks_meeting
                ON chunks(meeting_id, start_ms);
            CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
                chunk_id UNINDEXED,
                meeting_id UNINDEXED,
                text
            );
            CREATE TABLE IF NOT EXISTS library_qa_messages (
                id TEXT PRIMARY KEY,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                citations_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL
            );
";

/// Calendar events introduced in schema v3 (used by the v2 -> v3 migration
/// and the v4 -> v5 repair migration, which also ensure the
/// `meetings.calendar_event_id` column exists).
const CALENDAR_EVENTS_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS calendar_events (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                start_at TEXT NOT NULL,
                end_at TEXT NOT NULL,
                attendees_json TEXT NOT NULL DEFAULT '[]',
                location TEXT,
                url TEXT,
                source TEXT NOT NULL,
                external_id TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE UNIQUE INDEX IF NOT EXISTS idx_calendar_events_source_ext
                ON calendar_events(source, external_id);
            CREATE INDEX IF NOT EXISTS idx_calendar_events_start
                ON calendar_events(start_at);
";

/// Structured action items introduced in schema v2 (used by both the
/// baseline schema and the v1 -> v2 migration).
const ACTION_ITEMS_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS action_items (
                id TEXT PRIMARY KEY,
                meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
                title TEXT NOT NULL,
                owner_speaker_key TEXT,
                owner_name TEXT,
                due_date TEXT,
                status TEXT NOT NULL DEFAULT 'open',
                evidence_start_ms INTEGER,
                fingerprint TEXT NOT NULL,
                source TEXT NOT NULL DEFAULT 'llm',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_action_items_open
                ON action_items(status, due_date);
            CREATE INDEX IF NOT EXISTS idx_action_items_meeting
                ON action_items(meeting_id);
";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub duration_secs: i64,
    pub status: String,
    pub local_only: bool,
    pub source_type: String,
    pub preview: String,
    pub speaker_count: i64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Speaker {
    pub id: String,
    pub meeting_id: String,
    pub speaker_key: String,
    pub display_name: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSegment {
    pub id: String,
    pub meeting_id: String,
    pub channel: String,
    pub speaker_key: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub is_final: bool,
    pub pass: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QaMessage {
    pub id: String,
    pub meeting_id: String,
    pub role: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetail {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub duration_secs: i64,
    pub status: String,
    pub audio_path: Option<String>,
    pub local_only: bool,
    pub language: String,
    pub summary_language: String,
    pub template_id: String,
    pub manual_notes: String,
    pub enhanced_notes: String,
    pub source_type: String,
    pub tags: Vec<String>,
    pub speakers: Vec<Speaker>,
    pub segments: Vec<TranscriptSegment>,
    pub qa_messages: Vec<QaMessage>,
    pub action_items: Vec<ActionItem>,
    pub calendar_event_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    pub attendees: Vec<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub source: String,
    pub external_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct CalendarEventInput {
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    pub attendees: Vec<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub source: String,
    pub external_id: String,
}

fn calendar_event_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CalendarEvent> {
    let attendees_json: String = row.get(4)?;
    Ok(CalendarEvent {
        id: row.get(0)?,
        title: row.get(1)?,
        start_at: row.get(2)?,
        end_at: row.get(3)?,
        attendees: serde_json::from_str(&attendees_json).unwrap_or_default(),
        location: row.get(5)?,
        url: row.get(6)?,
        source: row.get(7)?,
        external_id: row.get(8)?,
        created_at: row.get(9)?,
    })
}

const CALENDAR_EVENT_COLUMNS: &str =
    "id, title, start_at, end_at, attendees_json, location, url, source, external_id, created_at";

/// One chunk to store during a rebuild (embedding computed by the caller).
#[derive(Debug, Clone)]
pub struct ChunkDraft {
    pub kind: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub text: String,
    pub embedding: Option<Vec<f32>>,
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

fn embedding_from_blob(blob: Option<Vec<u8>>) -> Option<Vec<f32>> {
    blob.map(|bytes| {
        bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect()
    })
}

fn embedding_to_blob(embedding: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(embedding.len() * 4);
    for value in embedding {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn chunk_hit_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChunkHit> {
    let local_only_int: i64 = row.get(4)?;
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
    })
}

const CHUNK_HIT_COLUMNS: &str =
    "c.id, c.meeting_id, m.title, m.created_at, m.local_only, c.kind, c.start_ms, c.end_ms, c.text, c.embedding";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionItem {
    pub id: String,
    pub meeting_id: String,
    pub title: String,
    pub owner_speaker_key: Option<String>,
    pub owner_name: Option<String>,
    pub due_date: Option<String>,
    pub status: String,
    pub evidence_start_ms: Option<i64>,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
}

/// One extracted commitment before reconciliation (see `prompts.rs` parser).
#[derive(Debug, Clone)]
pub struct ActionItemDraft {
    pub title: String,
    pub owner_speaker_key: Option<String>,
    pub owner_name: Option<String>,
    pub due_date: Option<String>,
    pub evidence_start_ms: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionItemInput {
    pub meeting_id: String,
    pub title: String,
    pub owner_name: Option<String>,
    pub due_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionItemPatch {
    pub title: Option<String>,
    pub owner_name: Option<Option<String>>,
    pub due_date: Option<Option<String>>,
    pub status: Option<String>,
}

fn action_item_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ActionItem> {
    Ok(ActionItem {
        id: row.get(0)?,
        meeting_id: row.get(1)?,
        title: row.get(2)?,
        owner_speaker_key: row.get(3)?,
        owner_name: row.get(4)?,
        due_date: row.get(5)?,
        status: row.get(6)?,
        evidence_start_ms: row.get(7)?,
        source: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

const ACTION_ITEM_COLUMNS: &str =
    "id, meeting_id, title, owner_speaker_key, owner_name, due_date, status, evidence_start_ms, source, created_at, updated_at";
const ACTION_ITEM_ORDER: &str =
    "ORDER BY CASE WHEN status = 'done' THEN 1 ELSE 0 END, due_date IS NULL, due_date ASC, created_at ASC";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub is_builtin: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTarget {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    pub auto_sync: bool,
    pub filter_tags: Vec<String>,
    pub config: serde_json::Value,
    pub has_secret: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTargetInput {
    pub id: Option<String>,
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    pub auto_sync: bool,
    pub filter_tags: Vec<String>,
    pub config: serde_json::Value,
    pub secret: Option<String>,
    pub clear_secret: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSyncState {
    pub meeting_id: String,
    pub target_id: String,
    pub target_name: String,
    pub target_kind: String,
    pub status: String,
    pub remote_id: Option<String>,
    pub remote_url: Option<String>,
    pub content_hash: Option<String>,
    pub last_synced_at: Option<String>,
    pub last_error: Option<String>,
    pub retry_count: i64,
    pub next_retry_at: Option<String>,
    pub updated_at: String,
}

pub fn sync_secret_slot(target_id: &str) -> String {
    format!("sync_target_secret_{target_id}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub stt_provider: String,
    pub stt_base_url: String,
    pub stt_model: String,
    pub stt_live_model: String,
    pub stt_prompt: String,
    pub stt_has_api_key: bool,
    pub llm_provider: String,
    pub llm_base_url: String,
    pub llm_model: String,
    pub llm_has_api_key: bool,
    pub strict_local_only: bool,
    pub theme: String,
    pub audio_retention: String,
    pub obsidian_vault_path: String,
    pub meeting_detection_enabled: bool,
    pub default_language: String,
    pub default_summary_language: String,
    pub onboarding_completed: bool,
    pub mic_device_id: String,
    pub loopback_device_id: String,
    pub diarization_enabled: bool,
    pub live_stt_use_local: bool,
    pub live_notes_enabled: bool,
    pub live_notes_interval_secs: i64,
    pub auto_enhance_after_transcription: bool,
    pub auto_title_enabled: bool,
    pub backup_folder: String,
    /// "manual" | "daily" | "weekly"
    pub backup_interval: String,
    /// Whether a secret iCal subscription URL is stored in the keychain.
    pub calendar_has_ics_url: bool,
    /// Optional explicit embedding model override; empty = provider heuristic.
    pub embedding_model: String,
    /// RFC3339 timestamp of the last successful backup; empty if never.
    pub backup_last_at: String,
}

const SPEAKER_COLORS: &[&str] = &[
    "#1F5E4B", "#3B6E8C", "#8C5E3B", "#6D4C7D", "#4E7A51", "#915362", "#4B6478",
];

pub fn format_default_meeting_title(dt: DateTime<chrono::Local>) -> String {
    format!("Meeting {}", dt.format("%b %d, %H:%M"))
}

pub fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in tags {
        let stripped = raw.trim().trim_start_matches('#').trim();
        if stripped.is_empty() {
            continue;
        }
        let collapsed: String = stripped
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let truncated: String = collapsed.chars().take(32).collect();
        let clean = truncated.trim().to_string();
        if clean.is_empty() || !seen.insert(clean.clone()) {
            continue;
        }
        out.push(clean);
        if out.len() >= 20 {
            break;
        }
    }
    out
}

pub fn speaker_color_for_key(key: &str) -> String {
    if key == "you" {
        return SPEAKER_COLORS[0].to_string();
    }
    let hash: usize = key.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize));
    SPEAKER_COLORS[1 + (hash % (SPEAKER_COLORS.len() - 1))].to_string()
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self {
            conn: Mutex::new(conn),
            path: Some(path.to_path_buf()),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Mutex::new(conn),
            path: None,
        };
        db.init_schema()?;
        Ok(db)
    }

    fn schema_version(conn: &Connection) -> AppResult<i64> {
        Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
    }

    fn has_table(conn: &Connection, table: &str) -> AppResult<bool> {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            params![table],
            |row| row.get(0),
        )?;
        Ok(exists)
    }

    fn ensure_calendar_event_id_column(conn: &Connection) -> AppResult<()> {
        let has_column = {
            let mut stmt = conn.prepare("PRAGMA table_info(meetings)")?;
            let cols = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<Result<Vec<String>, _>>()?;
            cols.iter().any(|c| c == "calendar_event_id")
        };
        if !has_column {
            conn.execute_batch(
                "ALTER TABLE meetings ADD COLUMN calendar_event_id TEXT REFERENCES calendar_events(id) ON DELETE SET NULL;",
            )?;
        }
        Ok(())
    }

    fn init_schema(&self) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        self.init_schema_locked(&conn)
    }

    fn init_schema_locked(&self, conn: &Connection) -> AppResult<()> {
        let version = Self::schema_version(conn)?;
        if version > SCHEMA_VERSION {
            return Err(AppError::InvalidState(format!(
                "Database schema v{version} is newer than this app supports (v{SCHEMA_VERSION}); refusing to open."
            )));
        }
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;\nPRAGMA foreign_keys = ON;",
        )?;
        if version == 0 {
            // Legacy (`meetings` already exists) or fresh database: `user_version`
            // 0 predates the migration runner. Always apply v1 DDL and run
            // `apply_migrations` so legacy tables receive every later ALTER TABLE.
            let is_legacy = Self::has_table(conn, "meetings")?;
            if is_legacy {
                self.backup_before_migration(conn, 0)?;
            }
            conn.execute_batch(V1_SCHEMA_SQL)?;
            conn.pragma_update(None, "user_version", 1)?;
            Self::apply_migrations(conn, 1)?;
        } else if version < SCHEMA_VERSION {
            self.backup_before_migration(conn, version)?;
            Self::apply_migrations(conn, version)?;
        }
        Self::seed_builtin_templates(conn)?;
        Self::seed_default_settings(conn)?;
        Ok(())
    }

    /// Snapshots the database file to `<name>.pre-migration-v<N>` next to it
    /// before a migration runs. An existing snapshot is never overwritten.
    /// In-memory databases have nothing to back up.
    fn backup_before_migration(
        &self,
        conn: &Connection,
        from_version: i64,
    ) -> AppResult<Option<PathBuf>> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        let (Some(parent), Some(file_name)) = (path.parent(), path.file_name()) else {
            return Ok(None);
        };
        let dest = parent.join(format!(
            "{}.pre-migration-v{from_version}",
            file_name.to_string_lossy()
        ));
        if dest.exists() {
            return Ok(Some(dest));
        }
        let escaped = dest.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
        Ok(Some(dest))
    }

    fn apply_migrations(conn: &Connection, from_version: i64) -> AppResult<()> {
        let mut version = from_version;
        while version < SCHEMA_VERSION {
            match version {
                1 => {
                    conn.execute_batch(ACTION_ITEMS_TABLE_SQL)?;
                    conn.pragma_update(None, "user_version", 2)?;
                    version = 2;
                }
                2 => {
                    conn.execute_batch(CALENDAR_EVENTS_TABLE_SQL)?;
                    // Idempotent: an interrupted earlier run may have added
                    // the column without bumping `user_version` yet.
                    Self::ensure_calendar_event_id_column(conn)?;
                    conn.pragma_update(None, "user_version", 3)?;
                    version = 3;
                }
                3 => {
                    conn.execute_batch(CHUNKS_TABLE_SQL)?;
                    conn.pragma_update(None, "user_version", 4)?;
                    version = 4;
                }
                4 => {
                    // Repair legacy databases that were stamped straight to v3/v4 when
                    // `version == 0` previously bypassed `apply_migrations` and skipped
                    // adding `meetings.calendar_event_id`.
                    conn.execute_batch(CALENDAR_EVENTS_TABLE_SQL)?;
                    Self::ensure_calendar_event_id_column(conn)?;
                    conn.pragma_update(None, "user_version", 5)?;
                    version = 5;
                }
                _ => {
                    return Err(AppError::InvalidState(format!(
                        "No migration path from schema v{version} to v{SCHEMA_VERSION}."
                    )))
                }
            }
        }
        Ok(())
    }

    /// Writes a consistent single-file snapshot via `VACUUM INTO`
    /// (WAL-safe; never copy the live `-wal`/`-shm` files directly).
    pub fn snapshot_to(&self, dest: &Path) -> AppResult<()> {
        if dest.exists() {
            std::fs::remove_file(dest)?;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = self.conn.lock().unwrap();
        let escaped = dest.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
        Ok(())
    }

    /// Releases the underlying database file by swapping in an in-memory
    /// connection. Backup restore needs this so the file can be moved on
    /// Windows, where open files are locked.
    pub fn detach_file(&self) {
        let mut conn = self.conn.lock().unwrap();
        *conn = Connection::open_in_memory().expect("in-memory database connection");
    }

    /// Reopens the database at `path` and runs schema init/migrations.
    pub fn reattach_file(&self, path: &Path) -> AppResult<()> {
        *self.conn.lock().unwrap() = Connection::open(path)?;
        let conn = self.conn.lock().unwrap();
        self.init_schema_locked(&conn)
    }

    /// Rewrites `audio_path` for the given meetings (backup restore points
    /// them at the restored recordings directory).
    pub fn set_audio_paths(&self, updates: &[(String, Option<String>)]) -> AppResult<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        for (id, path) in updates {
            tx.execute(
                "UPDATE meetings SET audio_path = ?2 WHERE id = ?1",
                params![id, path.as_deref()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn has_transcribing_meetings(&self) -> AppResult<bool> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM meetings WHERE status = 'transcribing'",
            [],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// Stable identity for reconciliation: sha256 of the normalized title
    /// plus owner name, so re-extraction matches rows across sessions.
    fn action_item_fingerprint(title: &str, owner_name: Option<&str>) -> String {
        use sha2::Digest;
        let normalize = |s: &str| -> String {
            s.to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let material = format!(
            "{}|{}",
            normalize(title),
            normalize(owner_name.unwrap_or(""))
        );
        let digest = sha2::Sha256::digest(material.as_bytes());
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn validate_due_date(due_date: &str) -> AppResult<String> {
        let trimmed = due_date.trim();
        chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
            .map(|d| d.format("%Y-%m-%d").to_string())
            .map_err(|_| {
                AppError::InvalidState(format!(
                    "Invalid due date '{due_date}'; expected YYYY-MM-DD."
                ))
            })
    }

    fn resolve_owner_speaker_key(
        conn: &Connection,
        meeting_id: &str,
        owner_name: &str,
    ) -> AppResult<Option<String>> {
        let owner = owner_name.trim();
        if owner.is_empty() {
            return Ok(None);
        }
        let mut stmt = conn.prepare(
            "SELECT speaker_key, display_name FROM speakers WHERE meeting_id = ?1",
        )?;
        let rows = stmt.query_map(params![meeting_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let speakers: Vec<(String, String)> =
            rows.collect::<Result<Vec<_>, _>>()?;
        if let Some((key, _)) = speakers.iter().find(|(_, name)| name == owner) {
            return Ok(Some(key.clone()));
        }
        if let Some((key, _)) = speakers
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(owner))
        {
            return Ok(Some(key.clone()));
        }
        Ok(None)
    }

    pub fn list_action_items(
        &self,
        meeting_id: Option<&str>,
        status: Option<&str>,
    ) -> AppResult<Vec<ActionItem>> {
        let conn = self.conn.lock().unwrap();
        let sql = match meeting_id {
            Some(_) => format!(
                "SELECT {ACTION_ITEM_COLUMNS} FROM action_items WHERE meeting_id = ?1 {ACTION_ITEM_ORDER}"
            ),
            None => format!(
                "SELECT {ACTION_ITEM_COLUMNS} FROM action_items {ACTION_ITEM_ORDER}"
            ),
        };
        let mut stmt = conn.prepare(&sql)?;
        let rows = match meeting_id {
            Some(id) => stmt.query_map(params![id], action_item_from_row)?,
            None => stmt.query_map([], action_item_from_row)?,
        };
        let mut items = Vec::new();
        for row in rows {
            let item = row?;
            if let Some(wanted) = status {
                if item.status != wanted {
                    continue;
                }
            }
            items.push(item);
        }
        Ok(items)
    }

    pub fn get_action_item(&self, id: &str) -> AppResult<ActionItem> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            &format!("SELECT {ACTION_ITEM_COLUMNS} FROM action_items WHERE id = ?1"),
            params![id],
            action_item_from_row,
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("Action item {id} not found")))
    }

    pub fn add_action_item(&self, input: &ActionItemInput) -> AppResult<ActionItem> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(AppError::InvalidState(
                "Action item title cannot be empty.".into(),
            ));
        }
        let due_date = match input.due_date.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(Self::validate_due_date(raw)?),
            _ => None,
        };
        let owner_name = input
            .owner_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let conn = self.conn.lock().unwrap();
        let meeting_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM meetings WHERE id = ?1)",
            params![input.meeting_id],
            |r| r.get(0),
        )?;
        if !meeting_exists {
            return Err(AppError::NotFound(format!(
                "Meeting {} not found",
                input.meeting_id
            )));
        }
        let owner_key = match owner_name.as_deref() {
            Some(name) => Self::resolve_owner_speaker_key(&conn, &input.meeting_id, name)?,
            None => None,
        };
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let fingerprint = Self::action_item_fingerprint(&title, owner_name.as_deref());
        conn.execute(
            "INSERT INTO action_items (id, meeting_id, title, owner_speaker_key, owner_name, due_date, status, evidence_start_ms, fingerprint, source, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', NULL, ?7, 'user', ?8, ?8)",
            params![
                id,
                input.meeting_id,
                title,
                owner_key,
                owner_name,
                due_date,
                fingerprint,
                now
            ],
        )?;
        drop(conn);
        self.get_action_item(&id)
    }

    pub fn update_action_item(
        &self,
        id: &str,
        patch: &ActionItemPatch,
    ) -> AppResult<ActionItem> {
        let mut item = self.get_action_item(id)?;
        let mut content_edited = false;
        if let Some(title) = &patch.title {
            let trimmed = title.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::InvalidState(
                    "Action item title cannot be empty.".into(),
                ));
            }
            item.title = trimmed;
            content_edited = true;
        }
        if let Some(owner_name) = &patch.owner_name {
            item.owner_name = owner_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            content_edited = true;
        }
        if let Some(due_date) = &patch.due_date {
            item.due_date = match due_date.as_deref() {
                Some(raw) if !raw.trim().is_empty() => {
                    Some(Self::validate_due_date(raw)?)
                }
                _ => None,
            };
            content_edited = true;
        }
        if let Some(status) = &patch.status {
            if !matches!(status.as_str(), "open" | "done" | "dropped") {
                return Err(AppError::InvalidState(format!(
                    "Invalid action item status '{status}'."
                )));
            }
            item.status = status.clone();
        }
        if content_edited {
            item.source = "user".to_string();
        }
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().unwrap();
            item.owner_speaker_key = match item.owner_name.as_deref() {
                Some(name) => {
                    Self::resolve_owner_speaker_key(&conn, &item.meeting_id, name)?
                }
                None => None,
            };
            let fingerprint =
                Self::action_item_fingerprint(&item.title, item.owner_name.as_deref());
            conn.execute(
                "UPDATE action_items SET title = ?2, owner_speaker_key = ?3, owner_name = ?4, due_date = ?5, status = ?6, fingerprint = ?7, source = ?8, updated_at = ?9 WHERE id = ?1",
                params![
                    item.id,
                    item.title,
                    item.owner_speaker_key,
                    item.owner_name,
                    item.due_date,
                    item.status,
                    fingerprint,
                    item.source,
                    now
                ],
            )?;
        }
        self.get_action_item(id)
    }

    pub fn delete_action_item(&self, id: &str) -> AppResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute("DELETE FROM action_items WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn count_open_overdue_action_items(&self) -> AppResult<i64> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM action_items WHERE status = 'open' AND due_date IS NOT NULL AND due_date < date('now', 'localtime')",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    /// Inserts or updates a calendar event keyed by `(source, external_id)`
    /// and returns its stable id (existing id preserved on conflict).
    pub fn upsert_calendar_event(&self, input: &CalendarEventInput) -> AppResult<String> {
        let conn = self.conn.lock().unwrap();
        let attendees_json = serde_json::to_string(&input.attendees).unwrap_or_else(|_| "[]".into());
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO calendar_events (id, title, start_at, end_at, attendees_json, location, url, source, external_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(source, external_id) DO UPDATE SET
                 title = excluded.title,
                 start_at = excluded.start_at,
                 end_at = excluded.end_at,
                 attendees_json = excluded.attendees_json,
                 location = excluded.location,
                 url = excluded.url",
            params![
                Uuid::new_v4().to_string(),
                input.title,
                input.start_at,
                input.end_at,
                attendees_json,
                input.location,
                input.url,
                input.source,
                input.external_id,
                now
            ],
        )?;
        let id: String = conn.query_row(
            "SELECT id FROM calendar_events WHERE source = ?1 AND external_id = ?2",
            params![input.source, input.external_id],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn list_calendar_events_between(
        &self,
        from_rfc3339: &str,
        to_rfc3339: &str,
    ) -> AppResult<Vec<CalendarEvent>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {CALENDAR_EVENT_COLUMNS} FROM calendar_events WHERE start_at >= ?1 AND start_at < ?2 ORDER BY start_at ASC LIMIT 500"
        ))?;
        let rows = stmt.query_map(params![from_rfc3339, to_rfc3339], calendar_event_from_row)?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    pub fn get_calendar_event(&self, id: &str) -> AppResult<Option<CalendarEvent>> {
        let conn = self.conn.lock().unwrap();
        let event = conn
            .query_row(
                &format!("SELECT {CALENDAR_EVENT_COLUMNS} FROM calendar_events WHERE id = ?1"),
                params![id],
                calendar_event_from_row,
            )
            .optional()?;
        Ok(event)
    }

    pub fn delete_calendar_event(&self, id: &str) -> AppResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed =
            conn.execute("DELETE FROM calendar_events WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    /// Finds the calendar event whose window `[start, end]` surrounds `at`
    /// (with the caller-supplied tolerance already applied to the bounds):
    /// the latest-starting event with `start_at <= at_upper` and
    /// `end_at >= at_lower`.
    pub fn find_calendar_event_for_window(
        &self,
        at_lower_rfc3339: &str,
        at_upper_rfc3339: &str,
    ) -> AppResult<Option<CalendarEvent>> {
        let conn = self.conn.lock().unwrap();
        let event = conn
            .query_row(
                &format!(
                    "SELECT {CALENDAR_EVENT_COLUMNS} FROM calendar_events \
                     WHERE start_at <= ?1 AND end_at >= ?2 \
                     ORDER BY start_at DESC LIMIT 1"
                ),
                params![at_upper_rfc3339, at_lower_rfc3339],
                calendar_event_from_row,
            )
            .optional()?;
        Ok(event)
    }

    pub fn set_meeting_calendar_event(
        &self,
        meeting_id: &str,
        calendar_event_id: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE meetings SET calendar_event_id = ?2 WHERE id = ?1",
            params![meeting_id, calendar_event_id],
        )?;
        Ok(())
    }

    /// Atomically replaces a meeting's chunks (and their FTS rows).
    pub fn replace_chunks(&self, meeting_id: &str, chunks: &[ChunkDraft]) -> AppResult<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM chunks_fts WHERE meeting_id = ?1",
            params![meeting_id],
        )?;
        tx.execute("DELETE FROM chunks WHERE meeting_id = ?1", params![meeting_id])?;
        let now = Utc::now().to_rfc3339();
        for chunk in chunks {
            let id = Uuid::new_v4().to_string();
            let embedding_blob = chunk
                .embedding
                .as_deref()
                .map(embedding_to_blob);
            tx.execute(
                "INSERT INTO chunks (id, meeting_id, kind, start_ms, end_ms, text, embedding, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    meeting_id,
                    chunk.kind,
                    chunk.start_ms,
                    chunk.end_ms,
                    chunk.text,
                    embedding_blob,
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
    }

    /// BM25-ranked chunk search over the FTS index.
    pub fn search_chunks_bm25(&self, fts_expr: &str, limit: usize) -> AppResult<Vec<ChunkHit>> {
        let conn = self.conn.lock().unwrap();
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
    }

    /// Every chunk with its embedding (for in-Rust cosine ranking).
    pub fn list_all_chunks(&self) -> AppResult<Vec<ChunkHit>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {CHUNK_HIT_COLUMNS} FROM chunks c JOIN meetings m ON m.id = c.meeting_id"
        ))?;
        let rows = stmt.query_map([], chunk_hit_from_row)?;
        let mut hits = Vec::new();
        for row in rows {
            hits.push(row?);
        }
        Ok(hits)
    }

    pub fn add_library_qa_message(
        &self,
        role: &str,
        content: &str,
        citations: &[LibraryCitation],
    ) -> AppResult<LibraryQaMessage> {
        let conn = self.conn.lock().unwrap();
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
    }

    pub fn list_library_qa_messages(&self) -> AppResult<Vec<LibraryQaMessage>> {
        let conn = self.conn.lock().unwrap();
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
    }

    pub fn clear_library_qa_messages(&self) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM library_qa_messages", [])?;
        Ok(())
    }

    /// Merges one extraction pass into the stored items by fingerprint.
    /// User-edited and completed rows are never overwritten or deleted;
    /// stale open LLM rows absent from this pass are removed. Returns the
    /// number of open items afterwards.
    pub fn reconcile_action_items(
        &self,
        meeting_id: &str,
        drafts: &[ActionItemDraft],
    ) -> AppResult<usize> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;

        let existing: Vec<(String, String, String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, fingerprint, status, source FROM action_items WHERE meeting_id = ?1",
            )?;
            let rows = stmt.query_map(params![meeting_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut by_fingerprint: HashMap<String, (String, String, String)> = HashMap::new();
        for (id, fingerprint, status, source) in &existing {
            by_fingerprint
                .entry(fingerprint.clone())
                .or_insert_with(|| (id.clone(), status.clone(), source.clone()));
        }

        let now = Utc::now().to_rfc3339();
        let mut extracted_fingerprints: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for draft in drafts {
            let title = draft.title.trim().to_string();
            if title.is_empty() {
                continue;
            }
            let fingerprint =
                Self::action_item_fingerprint(&title, draft.owner_name.as_deref());
            if !extracted_fingerprints.insert(fingerprint.clone()) {
                continue;
            }
            match by_fingerprint.get(&fingerprint) {
                Some((existing_id, status, source)) => {
                    if source == "llm" && status == "open" {
                        tx.execute(
                            "UPDATE action_items SET title = ?2, owner_speaker_key = ?3, owner_name = ?4, due_date = ?5, evidence_start_ms = ?6, updated_at = ?7 WHERE id = ?1",
                            params![
                                existing_id,
                                title,
                                draft.owner_speaker_key,
                                draft.owner_name,
                                draft.due_date,
                                draft.evidence_start_ms,
                                now
                            ],
                        )?;
                    }
                }
                None => {
                    tx.execute(
                        "INSERT INTO action_items (id, meeting_id, title, owner_speaker_key, owner_name, due_date, status, evidence_start_ms, fingerprint, source, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7, ?8, 'llm', ?9, ?9)",
                        params![
                            Uuid::new_v4().to_string(),
                            meeting_id,
                            title,
                            draft.owner_speaker_key,
                            draft.owner_name,
                            draft.due_date,
                            draft.evidence_start_ms,
                            fingerprint,
                            now
                        ],
                    )?;
                }
            }
        }

        for (id, fingerprint, status, source) in &existing {
            if source == "llm"
                && status == "open"
                && !extracted_fingerprints.contains(fingerprint)
            {
                tx.execute("DELETE FROM action_items WHERE id = ?1", params![id])?;
            }
        }
        tx.commit()?;

        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM action_items WHERE meeting_id = ?1 AND status = 'open'",
            params![meeting_id],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    fn seed_builtin_templates(conn: &Connection) -> AppResult<()> {
        let now = Utc::now().to_rfc3339();
        let builtins = [
            (
                "tpl-general",
                "General Meeting",
                "Balanced executive summary, key topics, decisions, and action items.",
                "Structure the notes into:\n1. **Overview** (2-3 crisp sentences)\n2. **Key Discussion Points** (grouped by topic)\n3. **Decisions Made**\n4. **Action Items** (with owner and deadline if mentioned)",
            ),
            (
                "tpl-standup",
                "Daily Standup",
                "Per-person updates: completed, in-progress, and blockers.",
                "Organize by participant:\n- **Yesterday / Completed**\n- **Today / Next**\n- **Blockers & Help Needed**\nClose with a short **Team Coordination** callout if dependencies came up.",
            ),
            (
                "tpl-one-on-one",
                "1:1 Check-in",
                "Coaching, priorities, feedback, and mutual commitments.",
                "Structure into:\n1. **Pulse & Wins**\n2. **Priorities & Challenges**\n3. **Feedback & Growth**\n4. **Next Steps** (split clearly by person)",
            ),
            (
                "tpl-discovery",
                "Client / Discovery Call",
                "Customer context, pain points, requirements, objections, and follow-ups.",
                "Structure into:\n1. **Account / Context**\n2. **Pain Points & Goals**\n3. **Requirements & Constraints** (timeline, budget, stakeholders)\n4. **Objections / Open Questions**\n5. **Agreed Next Steps**",
            ),
            (
                "tpl-design-review",
                "Technical Design Review",
                "Architecture context, trade-offs evaluated, decisions, and risks.",
                "Structure into:\n1. **Problem & Goals**\n2. **Proposed Architecture & Alternatives Discussed**\n3. **Trade-offs & Open Risks**\n4. **Final Decisions & Follow-up Tasks**",
            ),
        ];

        for (id, name, desc, prompt) in builtins {
            conn.execute(
                "INSERT OR IGNORE INTO templates (id, name, description, system_prompt, is_builtin, created_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5)",
                params![id, name, desc, prompt, now],
            )?;
        }
        Ok(())
    }

    fn seed_default_settings(conn: &Connection) -> AppResult<()> {
        let default_live_model = if cfg!(not(test)) {
            let hw = crate::models::catalog::detect_hardware();
            if hw.vram_mb.unwrap_or(0) >= 4000 || (hw.os == "macos" && hw.arch == "aarch64") {
                "whisper-large-v3-turbo-q5_0"
            } else {
                "whisper-small"
            }
        } else {
            "whisper-small"
        };

        let defaults = [
            ("stt_provider", "local"),
            ("stt_base_url", "https://api.openai.com/v1"),
            ("stt_model", "whisper-large-v3-turbo-q5_0"),
            ("stt_live_model", default_live_model),
            ("stt_prompt", ""),
            ("llm_provider", "local_ollama"),
            ("llm_base_url", "http://localhost:11434/v1"),
            ("llm_model", "llama3.2"),
            ("strict_local_only", "false"),
            ("theme", "system"),
            ("audio_retention", "keep_forever"),
            ("obsidian_vault_path", ""),
            ("meeting_detection_enabled", "true"),
            ("default_language", "auto"),
            ("default_summary_language", "same"),
            ("onboarding_completed", "false"),
            ("mic_device_id", ""),
            ("loopback_device_id", ""),
            ("diarization_enabled", "true"),
            ("live_stt_use_local", "false"),
            ("live_notes_enabled", "true"),
            ("live_notes_interval_secs", "60"),
            ("auto_enhance_after_transcription", "true"),
            ("auto_title_enabled", "true"),
            ("backup_folder", ""),
            ("backup_interval", "manual"),
            ("backup_last_at", ""),
            ("embedding_model", ""),
        ];

        for (k, v) in defaults {
            conn.execute(
                "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
                params![k, v],
            )?;
        }
        Ok(())
    }

    pub fn get_settings(&self) -> AppResult<AppSettings> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        let get = |k: &str, default: &str| map.get(k).cloned().unwrap_or_else(|| default.into());
        let get_bool = |k: &str, default: bool| match map.get(k).map(|s| s.as_str()) {
            Some("true") => true,
            Some("false") => false,
            _ => default,
        };

        Ok(AppSettings {
            stt_provider: get("stt_provider", "local"),
            stt_base_url: get("stt_base_url", "https://api.openai.com/v1"),
            stt_model: get("stt_model", "whisper-large-v3-turbo-q5_0"),
            stt_live_model: get("stt_live_model", "whisper-small"),
            stt_prompt: get("stt_prompt", ""),
            stt_has_api_key: crate::security::has_api_key("stt_api_key"),
            llm_provider: get("llm_provider", "local_ollama"),
            llm_base_url: get("llm_base_url", "http://localhost:11434/v1"),
            llm_model: get("llm_model", "llama3.2"),
            llm_has_api_key: crate::security::has_api_key("llm_api_key"),
            strict_local_only: get_bool("strict_local_only", false),
            theme: get("theme", "system"),
            audio_retention: get("audio_retention", "keep_forever"),
            obsidian_vault_path: get("obsidian_vault_path", ""),
            meeting_detection_enabled: get_bool("meeting_detection_enabled", true),
            default_language: get("default_language", "auto"),
            default_summary_language: get("default_summary_language", "same"),
            onboarding_completed: get_bool("onboarding_completed", false),
            mic_device_id: get("mic_device_id", ""),
            loopback_device_id: get("loopback_device_id", ""),
            diarization_enabled: get_bool("diarization_enabled", true),
            live_stt_use_local: get_bool("live_stt_use_local", false),
            live_notes_enabled: get_bool("live_notes_enabled", true),
            live_notes_interval_secs: get("live_notes_interval_secs", "60")
                .parse::<i64>()
                .unwrap_or(60)
                .clamp(15, 600),
            auto_enhance_after_transcription: get_bool("auto_enhance_after_transcription", true),
            auto_title_enabled: get_bool("auto_title_enabled", true),
            backup_folder: get("backup_folder", ""),
            backup_interval: get("backup_interval", "manual"),
            calendar_has_ics_url: crate::security::has_api_key("calendar_ics_url"),
            backup_last_at: get("backup_last_at", ""),
            embedding_model: get("embedding_model", ""),
        })
    }

    pub fn update_settings(&self, patch: HashMap<String, String>) -> AppResult<AppSettings> {
        {
            let conn = self.conn.lock().unwrap();
            for (k, v) in patch {
                if k == "stt_api_key" || k == "llm_api_key" {
                    crate::security::set_api_key(&k, &v)?;
                    continue;
                }
                conn.execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![k, v],
                )?;
            }
        }
        self.get_settings()
    }

    pub fn create_meeting(
        &self,
        title: Option<String>,
        source_type: &str,
        local_only: bool,
        language: Option<String>,
        summary_language: Option<String>,
        template_id: Option<String>,
    ) -> AppResult<MeetingDetail> {
        let settings = self.get_settings()?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let final_title =
            title.unwrap_or_else(|| format_default_meeting_title(chrono::Local::now()));
        let lang = language.unwrap_or(settings.default_language);
        let sum_lang = summary_language.unwrap_or(settings.default_summary_language);
        let tpl = template_id.unwrap_or_else(|| "tpl-general".to_string());
        let is_local = local_only || settings.strict_local_only;

        {
            let conn = self.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO meetings (id, title, created_at, updated_at, duration_secs, status, local_only, language, summary_language, template_id, source_type)
                 VALUES (?1, ?2, ?3, ?3, 0, 'draft', ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    final_title,
                    now,
                    if is_local { 1 } else { 0 },
                    lang,
                    sum_lang,
                    tpl,
                    source_type
                ],
            )?;
            Self::rebuild_fts_conn(&conn, &id)?;
        }

        self.get_meeting(&id)
    }

    pub fn list_meetings(&self, search_query: Option<&str>) -> AppResult<Vec<MeetingSummary>> {
        let conn = self.conn.lock().unwrap();
        let q = search_query.unwrap_or("").trim();

        let sql_all = r#"
            SELECT m.id, m.title, m.created_at, m.updated_at, m.duration_secs, m.status, m.local_only,
                   m.source_type, m.enhanced_notes, m.manual_notes,
                   (SELECT COUNT(*) FROM speakers s WHERE s.meeting_id = m.id) as speaker_count,
                   m.tags
            FROM meetings m
            ORDER BY m.created_at DESC
        "#;

        let mut results = Vec::new();
        if q.is_empty() {
            let mut stmt = conn.prepare(sql_all)?;
            let rows = stmt.query_map([], Self::map_meeting_summary)?;
            for r in rows {
                results.push(r?);
            }
        } else {
            // Build safe FTS prefix query tokens
            let tokens: Vec<String> = q
                .split_whitespace()
                .map(|t| {
                    let clean: String = t.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
                    if clean.is_empty() {
                        String::new()
                    } else {
                        format!("\"{clean}\"*")
                    }
                })
                .filter(|t| !t.is_empty())
                .collect();

            if tokens.is_empty() {
                let mut stmt = conn.prepare(sql_all)?;
                let rows = stmt.query_map([], Self::map_meeting_summary)?;
                for r in rows {
                    results.push(r?);
                }
            } else {
                let fts_expr = tokens.join(" AND ");
                let sql_fts = r#"
                    SELECT m.id, m.title, m.created_at, m.updated_at, m.duration_secs, m.status, m.local_only,
                           m.source_type, m.enhanced_notes, m.manual_notes,
                           (SELECT COUNT(*) FROM speakers s WHERE s.meeting_id = m.id) as speaker_count,
                           m.tags
                    FROM meetings m
                    JOIN meetings_fts f ON f.meeting_id = m.id
                    WHERE meetings_fts MATCH ?1
                    ORDER BY rank, m.created_at DESC
                "#;
                let mut stmt = conn.prepare(sql_fts)?;
                let rows = stmt.query_map(params![fts_expr], Self::map_meeting_summary)?;
                for r in rows {
                    results.push(r?);
                }
            }
        }

        Ok(results)
    }

    fn map_meeting_summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<MeetingSummary> {
        let enhanced: String = r.get(8)?;
        let manual: String = r.get(9)?;
        let source = if !enhanced.trim().is_empty() {
            enhanced
        } else {
            manual
        };
        let preview: String = source
            .lines()
            .map(|l| l.trim().trim_start_matches('#').trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(140)
            .collect();

        let tags_json: String = r.get(11)?;
        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();

        Ok(MeetingSummary {
            id: r.get(0)?,
            title: r.get(1)?,
            created_at: r.get(2)?,
            updated_at: r.get(3)?,
            duration_secs: r.get(4)?,
            status: r.get(5)?,
            local_only: r.get::<_, i64>(6)? != 0,
            source_type: r.get(7)?,
            preview,
            speaker_count: r.get(10)?,
            tags,
        })
    }

    pub fn get_meeting(&self, id: &str) -> AppResult<MeetingDetail> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT id, title, created_at, updated_at, duration_secs, status, audio_path, local_only,
                        language, summary_language, template_id, manual_notes, enhanced_notes, source_type, tags,
                        calendar_event_id
                 FROM meetings WHERE id = ?1",
                params![id],
                |r| {
                    let tags_json: String = r.get(14)?;
                    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
                    Ok(MeetingDetail {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        created_at: r.get(2)?,
                        updated_at: r.get(3)?,
                        duration_secs: r.get(4)?,
                        status: r.get(5)?,
                        audio_path: r.get(6)?,
                        local_only: r.get::<_, i64>(7)? != 0,
                        language: r.get(8)?,
                        summary_language: r.get(9)?,
                        template_id: r.get(10)?,
                        manual_notes: r.get(11)?,
                        enhanced_notes: r.get(12)?,
                        source_type: r.get(13)?,
                        tags,
                        speakers: Vec::new(),
                        segments: Vec::new(),
                        qa_messages: Vec::new(),
                        action_items: Vec::new(),
                        calendar_event_id: r.get(15)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("Meeting {id} not found")))?;

        let mut detail = row;

        let mut sp_stmt = conn.prepare(
            "SELECT id, meeting_id, speaker_key, display_name, color FROM speakers WHERE meeting_id = ?1 ORDER BY speaker_key ASC",
        )?;
        let sp_rows = sp_stmt.query_map(params![id], |r| {
            Ok(Speaker {
                id: r.get(0)?,
                meeting_id: r.get(1)?,
                speaker_key: r.get(2)?,
                display_name: r.get(3)?,
                color: r.get(4)?,
            })
        })?;
        for s in sp_rows {
            detail.speakers.push(s?);
        }

        let mut seg_stmt = conn.prepare(
            "SELECT id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass
             FROM transcript_segments WHERE meeting_id = ?1 ORDER BY start_ms ASC, id ASC",
        )?;
        let seg_rows = seg_stmt.query_map(params![id], |r| {
            Ok(TranscriptSegment {
                id: r.get(0)?,
                meeting_id: r.get(1)?,
                channel: r.get(2)?,
                speaker_key: r.get(3)?,
                start_ms: r.get(4)?,
                end_ms: r.get(5)?,
                text: r.get(6)?,
                is_final: r.get::<_, i64>(7)? != 0,
                pass: r.get(8)?,
            })
        })?;
        for seg in seg_rows {
            detail.segments.push(seg?);
        }

        let mut qa_stmt = conn.prepare(
            "SELECT id, meeting_id, role, content, created_at FROM qa_messages WHERE meeting_id = ?1 ORDER BY created_at ASC",
        )?;
        let qa_rows = qa_stmt.query_map(params![id], |r| {
            Ok(QaMessage {
                id: r.get(0)?,
                meeting_id: r.get(1)?,
                role: r.get(2)?,
                content: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        for m in qa_rows {
            detail.qa_messages.push(m?);
        }

        let mut item_stmt = conn.prepare(&format!(
            "SELECT {ACTION_ITEM_COLUMNS} FROM action_items WHERE meeting_id = ?1 {ACTION_ITEM_ORDER}"
        ))?;
        let item_rows = item_stmt.query_map(params![id], action_item_from_row)?;
        for item in item_rows {
            detail.action_items.push(item?);
        }

        Ok(detail)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_meeting_fields(
        &self,
        id: &str,
        title: Option<String>,
        manual_notes: Option<String>,
        enhanced_notes: Option<String>,
        local_only: Option<bool>,
        language: Option<String>,
        summary_language: Option<String>,
        template_id: Option<String>,
        tags: Option<Vec<String>>,
    ) -> AppResult<MeetingDetail> {
        let now_local = chrono::Local::now();
        let now = now_local.with_timezone(&Utc).to_rfc3339();
        let explicit_title = title.is_some();
        let notes_updated = manual_notes.is_some() || enhanced_notes.is_some();
        {
            let conn = self.conn.lock().unwrap();
            if let Some(v) = title {
                conn.execute(
                    "UPDATE meetings SET title = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = manual_notes {
                conn.execute(
                    "UPDATE meetings SET manual_notes = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = enhanced_notes {
                conn.execute(
                    "UPDATE meetings SET enhanced_notes = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = local_only {
                conn.execute(
                    "UPDATE meetings SET local_only = ?1, updated_at = ?2 WHERE id = ?3",
                    params![if v { 1 } else { 0 }, now, id],
                )?;
            }
            if let Some(v) = language {
                conn.execute(
                    "UPDATE meetings SET language = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = summary_language {
                conn.execute(
                    "UPDATE meetings SET summary_language = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = template_id {
                conn.execute(
                    "UPDATE meetings SET template_id = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = tags {
                let normalized = normalize_tags(v);
                let json = serde_json::to_string(&normalized)?;
                conn.execute(
                    "UPDATE meetings SET tags = ?1, updated_at = ?2 WHERE id = ?3",
                    params![json, now, id],
                )?;
            }
            if notes_updated && !explicit_title {
                let current_title: Option<String> = conn
                    .query_row(
                        "SELECT title FROM meetings WHERE id = ?1",
                        params![id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(cur) = current_title {
                    if crate::llm::prompts::is_default_meeting_title(&cur) {
                        let refreshed = format_default_meeting_title(now_local);
                        if refreshed != cur {
                            conn.execute(
                                "UPDATE meetings SET title = ?1, updated_at = ?2 WHERE id = ?3",
                                params![refreshed, now, id],
                            )?;
                        }
                    }
                }
            }
            Self::rebuild_fts_conn(&conn, id)?;
        }
        self.get_meeting(id)
    }

    pub fn set_meeting_audio_and_status(
        &self,
        id: &str,
        audio_path: Option<&str>,
        duration_secs: Option<i64>,
        status: &str,
    ) -> AppResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        if let Some(path) = audio_path {
            conn.execute(
                "UPDATE meetings SET audio_path = ?1, updated_at = ?2 WHERE id = ?3",
                params![path, now, id],
            )?;
        }
        if let Some(dur) = duration_secs {
            conn.execute(
                "UPDATE meetings SET duration_secs = ?1, updated_at = ?2 WHERE id = ?3",
                params![dur, now, id],
            )?;
        }
        conn.execute(
            "UPDATE meetings SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status, now, id],
        )?;
        Ok(())
    }

    pub fn clear_meeting_audio(&self, id: &str) -> AppResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE meetings SET audio_path = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }

    pub fn delete_meeting(&self, id: &str) -> AppResult<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let audio_path: Option<String> = conn
            .query_row(
                "SELECT audio_path FROM meetings WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();

        conn.execute("DELETE FROM meetings_fts WHERE meeting_id = ?1", params![id])?;
        conn.execute("DELETE FROM chunks_fts WHERE meeting_id = ?1", params![id])?;
        conn.execute("DELETE FROM meetings WHERE id = ?1", params![id])?;
        Ok(audio_path)
    }

    pub fn ensure_speaker(
        &self,
        meeting_id: &str,
        speaker_key: &str,
        default_display_name: &str,
    ) -> AppResult<Speaker> {
        let conn = self.conn.lock().unwrap();
        if let Some(existing) = conn
            .query_row(
                "SELECT id, meeting_id, speaker_key, display_name, color FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                params![meeting_id, speaker_key],
                |r| {
                    Ok(Speaker {
                        id: r.get(0)?,
                        meeting_id: r.get(1)?,
                        speaker_key: r.get(2)?,
                        display_name: r.get(3)?,
                        color: r.get(4)?,
                    })
                },
            )
            .optional()?
        {
            return Ok(existing);
        }

        let sp = Speaker {
            id: Uuid::new_v4().to_string(),
            meeting_id: meeting_id.to_string(),
            speaker_key: speaker_key.to_string(),
            display_name: default_display_name.to_string(),
            color: speaker_color_for_key(speaker_key),
        };
        conn.execute(
            "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sp.id, sp.meeting_id, sp.speaker_key, sp.display_name, sp.color],
        )?;
        Ok(sp)
    }

    pub fn rename_speaker(
        &self,
        meeting_id: &str,
        speaker_key: &str,
        new_name: &str,
    ) -> AppResult<Vec<Speaker>> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidState("Speaker name cannot be empty".into()));
        }
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE speakers SET display_name = ?1 WHERE meeting_id = ?2 AND speaker_key = ?3",
            params![trimmed, meeting_id, speaker_key],
        )?;
        let mut stmt = conn.prepare(
            "SELECT id, meeting_id, speaker_key, display_name, color FROM speakers WHERE meeting_id = ?1 ORDER BY speaker_key ASC",
        )?;
        let rows = stmt.query_map(params![meeting_id], |r| {
            Ok(Speaker {
                id: r.get(0)?,
                meeting_id: r.get(1)?,
                speaker_key: r.get(2)?,
                display_name: r.get(3)?,
                color: r.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_all_tags(&self) -> AppResult<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT tags FROM meetings")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut set = BTreeSet::new();
        for row in rows {
            let json = row?;
            let tags: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
            for tag in tags {
                let trimmed = tag.trim();
                if !trimmed.is_empty() {
                    set.insert(trimmed.to_string());
                }
            }
        }
        Ok(set.into_iter().collect())
    }

    pub fn add_speaker(&self, meeting_id: &str, display_name: &str) -> AppResult<Speaker> {
        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidState(
                "Speaker name cannot be empty".into(),
            ));
        }
        let conn = self.conn.lock().unwrap();
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM meetings WHERE id = ?1",
                params![meeting_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(AppError::NotFound(format!(
                "Meeting {meeting_id} not found"
            )));
        }

        let short_id = Uuid::new_v4().to_string();
        let speaker_key = format!("custom_{}", &short_id[..8]);
        let sp = Speaker {
            id: Uuid::new_v4().to_string(),
            meeting_id: meeting_id.to_string(),
            speaker_key: speaker_key.clone(),
            display_name: trimmed.to_string(),
            color: speaker_color_for_key(&speaker_key),
        };
        conn.execute(
            "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sp.id, sp.meeting_id, sp.speaker_key, sp.display_name, sp.color],
        )?;
        Ok(sp)
    }

    pub fn merge_speakers(
        &self,
        meeting_id: &str,
        from_speaker_key: &str,
        into_speaker_key: &str,
    ) -> AppResult<MeetingDetail> {
        if from_speaker_key == into_speaker_key {
            return Err(AppError::InvalidState(
                "Cannot merge a speaker into itself.".into(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        {
            let mut conn = self.conn.lock().unwrap();
            let tx = conn.transaction()?;

            let from_exists: Option<String> = tx
                .query_row(
                    "SELECT id FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                    params![meeting_id, from_speaker_key],
                    |r| r.get(0),
                )
                .optional()?;
            if from_exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Speaker {from_speaker_key} not found"
                )));
            }

            let into_exists: Option<String> = tx
                .query_row(
                    "SELECT id FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                    params![meeting_id, into_speaker_key],
                    |r| r.get(0),
                )
                .optional()?;
            if into_exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Speaker {into_speaker_key} not found"
                )));
            }

            tx.execute(
                "UPDATE transcript_segments SET speaker_key = ?1 WHERE meeting_id = ?2 AND speaker_key = ?3",
                params![into_speaker_key, meeting_id, from_speaker_key],
            )?;
            tx.execute(
                "DELETE FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                params![meeting_id, from_speaker_key],
            )?;
            tx.execute(
                "UPDATE meetings SET updated_at = ?1 WHERE id = ?2",
                params![now, meeting_id],
            )?;
            tx.commit()?;
        }
        self.get_meeting(meeting_id)
    }

    pub fn update_transcript_segment(
        &self,
        meeting_id: &str,
        segment_id: &str,
        text: Option<String>,
        speaker_key: Option<String>,
    ) -> AppResult<TranscriptSegment> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM transcript_segments WHERE id = ?1 AND meeting_id = ?2",
                params![segment_id, meeting_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(AppError::NotFound(format!(
                "Transcript segment {segment_id} not found"
            )));
        }

        if let Some(ref t) = text {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return Err(AppError::InvalidState(
                    "Transcript text cannot be empty.".into(),
                ));
            }
            conn.execute(
                "UPDATE transcript_segments SET text = ?1 WHERE id = ?2 AND meeting_id = ?3",
                params![trimmed, segment_id, meeting_id],
            )?;
        }

        if let Some(ref sk) = speaker_key {
            let sp_exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                    params![meeting_id, sk],
                    |r| r.get(0),
                )
                .optional()?;
            if sp_exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Speaker {sk} not found for meeting {meeting_id}"
                )));
            }
            conn.execute(
                "UPDATE transcript_segments SET speaker_key = ?1 WHERE id = ?2 AND meeting_id = ?3",
                params![sk, segment_id, meeting_id],
            )?;
        }

        conn.execute(
            "UPDATE meetings SET updated_at = ?1 WHERE id = ?2",
            params![now, meeting_id],
        )?;
        Self::rebuild_fts_conn(&conn, meeting_id)?;

        let seg = conn.query_row(
            "SELECT id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass
             FROM transcript_segments WHERE id = ?1 AND meeting_id = ?2",
            params![segment_id, meeting_id],
            |r| {
                Ok(TranscriptSegment {
                    id: r.get(0)?,
                    meeting_id: r.get(1)?,
                    channel: r.get(2)?,
                    speaker_key: r.get(3)?,
                    start_ms: r.get(4)?,
                    end_ms: r.get(5)?,
                    text: r.get(6)?,
                    is_final: r.get::<_, i64>(7)? != 0,
                    pass: r.get(8)?,
                })
            },
        )?;
        Ok(seg)
    }

    pub fn append_segment(&self, seg: &TranscriptSegment) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO transcript_segments (id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                seg.id,
                seg.meeting_id,
                seg.channel,
                seg.speaker_key,
                seg.start_ms,
                seg.end_ms,
                seg.text,
                if seg.is_final { 1 } else { 0 },
                seg.pass
            ],
        )?;
        Self::rebuild_fts_conn(&conn, &seg.meeting_id)?;
        Ok(())
    }

    pub fn replace_final_segments(
        &self,
        meeting_id: &str,
        speakers: &[(String, String)],
        segments: &[TranscriptSegment],
    ) -> AppResult<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;

        // Preserve user-renamed speaker display names if speaker_key already exists
        let mut existing_names: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = tx.prepare(
                "SELECT speaker_key, display_name FROM speakers WHERE meeting_id = ?1",
            )?;
            let rows = stmt.query_map(params![meeting_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for r in rows {
                let (k, name) = r?;
                existing_names.insert(k, name);
            }
        }

        tx.execute(
            "DELETE FROM transcript_segments WHERE meeting_id = ?1",
            params![meeting_id],
        )?;
        tx.execute(
            "DELETE FROM speakers WHERE meeting_id = ?1",
            params![meeting_id],
        )?;

        for (key, default_name) in speakers {
            let name = existing_names
                .get(key)
                .cloned()
                .unwrap_or_else(|| default_name.clone());
            tx.execute(
                "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    Uuid::new_v4().to_string(),
                    meeting_id,
                    key,
                    name,
                    speaker_color_for_key(key)
                ],
            )?;
        }

        for seg in segments {
            tx.execute(
                "INSERT INTO transcript_segments (id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    seg.id,
                    meeting_id,
                    seg.channel,
                    seg.speaker_key,
                    seg.start_ms,
                    seg.end_ms,
                    seg.text,
                    if seg.is_final { 1 } else { 0 },
                    seg.pass
                ],
            )?;
        }

        tx.commit()?;

        // Rebuild FTS after commit
        Self::rebuild_fts_conn(&conn, meeting_id)?;
        Ok(())
    }

    /// Replaces only temporary `pass = 'live'` segments from a resumed session while preserving
    /// prior finalized segments and speaker names, then appends the newly finalized segments.
    pub fn append_final_segments(
        &self,
        meeting_id: &str,
        speakers: &[(String, String)],
        segments: &[TranscriptSegment],
    ) -> AppResult<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;

        tx.execute(
            "DELETE FROM transcript_segments WHERE meeting_id = ?1 AND pass = 'live'",
            params![meeting_id],
        )?;

        for (key, default_name) in speakers {
            tx.execute(
                "INSERT OR IGNORE INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    Uuid::new_v4().to_string(),
                    meeting_id,
                    key,
                    default_name,
                    speaker_color_for_key(key)
                ],
            )?;
        }

        for seg in segments {
            tx.execute(
                "INSERT INTO transcript_segments (id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    seg.id,
                    meeting_id,
                    seg.channel,
                    seg.speaker_key,
                    seg.start_ms,
                    seg.end_ms,
                    seg.text,
                    if seg.is_final { 1 } else { 0 },
                    seg.pass
                ],
            )?;
        }

        tx.commit()?;
        Self::rebuild_fts_conn(&conn, meeting_id)?;
        Ok(())
    }

    pub fn add_qa_message(&self, meeting_id: &str, role: &str, content: &str) -> AppResult<QaMessage> {
        let msg = QaMessage {
            id: Uuid::new_v4().to_string(),
            meeting_id: meeting_id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            created_at: Utc::now().to_rfc3339(),
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO qa_messages (id, meeting_id, role, content, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![msg.id, msg.meeting_id, msg.role, msg.content, msg.created_at],
        )?;
        Ok(msg)
    }

    pub fn clear_qa_messages(&self, meeting_id: &str) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM qa_messages WHERE meeting_id = ?1",
            params![meeting_id],
        )?;
        Ok(())
    }

    pub fn list_templates(&self) -> AppResult<Vec<Template>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, description, system_prompt, is_builtin, created_at FROM templates ORDER BY is_builtin DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Template {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                system_prompt: r.get(3)?,
                is_builtin: r.get::<_, i64>(4)? != 0,
                created_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_template(&self, id: &str) -> AppResult<Template> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, name, description, system_prompt, is_builtin, created_at FROM templates WHERE id = ?1",
            params![id],
            |r| {
                Ok(Template {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    system_prompt: r.get(3)?,
                    is_builtin: r.get::<_, i64>(4)? != 0,
                    created_at: r.get(5)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("Template {id} not found")))
    }

    pub fn upsert_template(
        &self,
        id: Option<String>,
        name: String,
        description: String,
        system_prompt: String,
    ) -> AppResult<Template> {
        let tid = id.unwrap_or_else(|| format!("tpl-{}", Uuid::new_v4()));
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO templates (id, name, description, system_prompt, is_builtin, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, system_prompt = excluded.system_prompt",
            params![tid, name, description, system_prompt, now],
        )?;
        drop(conn);
        self.get_template(&tid)
    }

    pub fn delete_template(&self, id: &str) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        let is_builtin: Option<i64> = conn
            .query_row(
                "SELECT is_builtin FROM templates WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        if is_builtin == Some(1) {
            return Err(AppError::InvalidState(
                "Built-in templates cannot be deleted".into(),
            ));
        }
        conn.execute("DELETE FROM templates WHERE id = ?1", params![id])?;
        Ok(())
    }

    fn rebuild_fts_conn(conn: &Connection, meeting_id: &str) -> AppResult<()> {
        conn.execute(
            "DELETE FROM meetings_fts WHERE meeting_id = ?1",
            params![meeting_id],
        )?;
        let row: Option<(String, String, String, String)> = conn
            .query_row(
                "SELECT title, manual_notes, enhanced_notes, tags FROM meetings WHERE id = ?1",
                params![meeting_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        if let Some((title, manual, enhanced, tags_json)) = row {
            let mut stmt = conn.prepare(
                "SELECT text FROM transcript_segments WHERE meeting_id = ?1 ORDER BY start_ms ASC",
            )?;
            let texts: Vec<String> = stmt
                .query_map(params![meeting_id], |r| r.get(0))?
                .filter_map(|x| x.ok())
                .collect();
            let transcript_text = texts.join(" ");
            let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
            let title_with_tags = if tags.is_empty() {
                title
            } else {
                format!("{title} {}", tags.join(" "))
            };
            conn.execute(
                "INSERT INTO meetings_fts (meeting_id, title, manual_notes, enhanced_notes, transcript_text)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![meeting_id, title_with_tags, manual, enhanced, transcript_text],
            )?;
        }
        Ok(())
    }

    pub fn apply_audio_retention(&self) -> AppResult<usize> {
        let settings = self.get_settings()?;
        let max_age_days = match settings.audio_retention.as_str() {
            "7_days" => Some(7),
            "30_days" => Some(30),
            _ => None,
        };
        let Some(days) = max_age_days else {
            return Ok(0);
        };

        let cutoff = Utc::now() - Duration::days(days);
        let candidates: Vec<(String, String, String)> = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT id, audio_path, created_at FROM meetings WHERE audio_path IS NOT NULL AND status = 'ready'",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.filter_map(|r| r.ok()).collect()
        };

        let mut deleted = 0usize;
        for (id, path_str, created_at) in candidates {
            if let Ok(dt) = DateTime::parse_from_rfc3339(&created_at) {
                if dt.with_timezone(&Utc) < cutoff {
                    let p = Path::new(&path_str);
                    if p.exists() {
                        let _ = std::fs::remove_file(p);
                    }
                    self.clear_meeting_audio(&id)?;
                    deleted += 1;
                }
            }
        }
        Ok(deleted)
    }

    /// Recovers meetings left in `recording` or `transcribing` states after an unclean shutdown,
    /// repairing any unfinalized WAV headers (and merging any interrupted resume part files) on disk
    /// and returning recovered meeting titles.
    pub fn recover_interrupted_meetings(&self) -> AppResult<Vec<String>> {
        self.recover_interrupted_meetings_in(None)
    }

    pub fn recover_interrupted_meetings_in(
        &self,
        recordings_dir: Option<&Path>,
    ) -> AppResult<Vec<String>> {
        let stuck: Vec<(String, String, String, Option<String>)> = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT id, title, status, audio_path FROM meetings WHERE status IN ('recording', 'transcribing')",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            rows.filter_map(|r| r.ok()).collect()
        };

        let mut recovered = Vec::new();
        for (id, title, status, audio_path) in stuck {
            if status == "recording" {
                let search_dir = recordings_dir.map(|p| p.to_path_buf()).or_else(|| {
                    audio_path
                        .as_deref()
                        .and_then(|p| Path::new(p).parent().map(|d| d.to_path_buf()))
                });

                let mut resume_parts = Vec::new();
                if let Some(ref dir) = search_dir {
                    let prefix = format!("{id}.resume-");
                    if let Ok(entries) = std::fs::read_dir(dir) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                                if name.starts_with(&prefix) && name.ends_with(".wav") {
                                    resume_parts.push(path);
                                }
                            }
                        }
                    }
                    resume_parts.sort();
                }

                let has_segments = {
                    let conn = self.conn.lock().unwrap();
                    conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM transcript_segments WHERE meeting_id = ?1)",
                        params![id],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap_or(0)
                        != 0
                };

                if !resume_parts.is_empty() {
                    let base_path = audio_path
                        .as_deref()
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| {
                            search_dir
                                .as_ref()
                                .unwrap()
                                .join(format!("{id}.wav"))
                        });
                    let mut total_secs: Option<i64> = None;

                    for part_path in resume_parts {
                        let valid_part = std::fs::metadata(&part_path)
                            .map(|m| m.is_file() && m.len() > 44)
                            .unwrap_or(false);
                        if valid_part {
                            let _ = crate::audio::wav_repair::repair_unfinalized_wav(&part_path);
                            if let Ok(secs) =
                                crate::audio::wav_repair::append_stereo_16k_wav(&base_path, &part_path)
                            {
                                total_secs = Some(secs);
                            }
                        }
                        let _ = std::fs::remove_file(&part_path);
                    }

                    let base_valid = std::fs::metadata(&base_path)
                        .map(|m| m.is_file() && m.len() > 44)
                        .unwrap_or(false);
                    if base_valid {
                        if total_secs.is_none() {
                            total_secs = crate::audio::wav_repair::inspect_wav_frames_16k(&base_path)
                                .ok()
                                .map(|f| (f / 16_000) as i64);
                        }
                        self.set_meeting_audio_and_status(
                            &id,
                            Some(&base_path.to_string_lossy()),
                            total_secs,
                            "ready",
                        )?;
                    } else if has_segments {
                        self.set_meeting_audio_and_status(&id, None, None, "ready")?;
                    } else {
                        self.clear_meeting_audio(&id)?;
                        self.set_meeting_audio_and_status(&id, None, None, "draft")?;
                    }
                } else {
                    let valid_audio = audio_path.as_deref().and_then(|p| {
                        let path = Path::new(p);
                        let meta = std::fs::metadata(path).ok()?;
                        if meta.is_file() && meta.len() > 44 {
                            Some(p.to_string())
                        } else {
                            None
                        }
                    });

                    if let Some(wav) = valid_audio {
                        let repaired_secs =
                            crate::audio::wav_repair::repair_unfinalized_wav(Path::new(&wav)).ok();
                        self.set_meeting_audio_and_status(&id, None, repaired_secs, "ready")?;
                    } else if has_segments {
                        self.clear_meeting_audio(&id)?;
                        self.set_meeting_audio_and_status(&id, None, None, "ready")?;
                    } else {
                        self.clear_meeting_audio(&id)?;
                        self.set_meeting_audio_and_status(&id, None, None, "draft")?;
                    }
                }
            } else {
                // status == "transcribing"
                self.set_meeting_audio_and_status(&id, None, None, "ready")?;
            }
            recovered.push(title);
        }

        Ok(recovered)
    }

    fn map_sync_target(r: &rusqlite::Row<'_>) -> rusqlite::Result<SyncTarget> {
        let id: String = r.get(0)?;
        let filter_tags_json: String = r.get(5)?;
        let config_json: String = r.get(6)?;
        let filter_tags: Vec<String> = serde_json::from_str(&filter_tags_json).unwrap_or_default();
        let config: serde_json::Value =
            serde_json::from_str(&config_json).unwrap_or_else(|_| serde_json::json!({}));
        let has_secret = crate::security::has_api_key(&sync_secret_slot(&id));
        Ok(SyncTarget {
            id,
            kind: r.get(1)?,
            name: r.get(2)?,
            enabled: r.get::<_, i64>(3)? != 0,
            auto_sync: r.get::<_, i64>(4)? != 0,
            filter_tags,
            config,
            has_secret,
            created_at: r.get(7)?,
            updated_at: r.get(8)?,
        })
    }

    pub fn list_sync_targets(&self) -> AppResult<Vec<SyncTarget>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, kind, name, enabled, auto_sync, filter_tags, config_json, created_at, updated_at
             FROM sync_targets
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], Self::map_sync_target)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_sync_target(&self, id: &str) -> AppResult<SyncTarget> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, kind, name, enabled, auto_sync, filter_tags, config_json, created_at, updated_at
             FROM sync_targets WHERE id = ?1",
            params![id],
            Self::map_sync_target,
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("Sync target '{id}' not found")))
    }

    fn normalized_target_destination(kind: &str, config: &serde_json::Value) -> String {
        match kind {
            "notion" => {
                let raw = config
                    .get("targetId")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or("");
                crate::sync::notion::extract_notion_id(raw)
                    .unwrap_or_else(|| raw.to_ascii_lowercase())
            }
            "webhook" => config
                .get("url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("")
                .to_string(),
            _ => config.to_string(),
        }
    }

    pub fn upsert_sync_target(&self, input: SyncTargetInput) -> AppResult<SyncTarget> {
        let kind = input.kind.trim().to_ascii_lowercase();
        if kind != "notion" && kind != "webhook" {
            return Err(AppError::InvalidState(format!(
                "Unsupported sync target kind '{kind}'. Expected 'notion' or 'webhook'."
            )));
        }
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidState(
                "Sync destination name cannot be empty.".into(),
            ));
        }

        let tid = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("sync-{}", Uuid::new_v4()));

        let existing_target = self.get_sync_target(&tid).ok();
        let destination_changed = existing_target.as_ref().is_some_and(|prev| {
            prev.kind != kind
                || Self::normalized_target_destination(&prev.kind, &prev.config)
                    != Self::normalized_target_destination(&kind, &input.config)
        });

        let normalized_tags = normalize_tags(input.filter_tags);
        let tags_json = serde_json::to_string(&normalized_tags)?;
        let config_json = serde_json::to_string(&input.config)?;
        let now = Utc::now().to_rfc3339();

        if input.clear_secret == Some(true) {
            crate::security::set_api_key(&sync_secret_slot(&tid), "")?;
        } else if let Some(secret) = input.secret {
            if !secret.trim().is_empty() {
                crate::security::set_api_key(&sync_secret_slot(&tid), secret.trim())?;
            }
        }

        {
            let conn = self.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO sync_targets (id, kind, name, enabled, auto_sync, filter_tags, config_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    kind = excluded.kind,
                    name = excluded.name,
                    enabled = excluded.enabled,
                    auto_sync = excluded.auto_sync,
                    filter_tags = excluded.filter_tags,
                    config_json = excluded.config_json,
                    updated_at = excluded.updated_at",
                params![
                    tid,
                    kind,
                    name,
                    if input.enabled { 1 } else { 0 },
                    if input.auto_sync { 1 } else { 0 },
                    tags_json,
                    config_json,
                    now
                ],
            )?;
        }

        if destination_changed {
            self.clear_meeting_sync_states_for_target(&tid)?;
        }

        self.get_sync_target(&tid)
    }

    pub fn list_syncable_meeting_ids(&self) -> AppResult<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id FROM meetings
             WHERE status != 'recording'
               AND TRIM(enhanced_notes, ' ' || char(9) || char(10) || char(13)) != ''
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn clear_meeting_sync_states_for_target(&self, target_id: &str) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM meeting_sync_states WHERE target_id = ?1",
            params![target_id],
        )?;
        Ok(())
    }

    pub fn delete_sync_target(&self, id: &str) -> AppResult<()> {
        {
            let conn = self.conn.lock().unwrap();
            conn.execute("DELETE FROM sync_targets WHERE id = ?1", params![id])?;
        }
        let _ = crate::security::set_api_key(&sync_secret_slot(id), "");
        Ok(())
    }

    fn map_meeting_sync_state(r: &rusqlite::Row<'_>) -> rusqlite::Result<MeetingSyncState> {
        Ok(MeetingSyncState {
            meeting_id: r.get(0)?,
            target_id: r.get(1)?,
            target_name: r.get(2)?,
            target_kind: r.get(3)?,
            status: r.get(4)?,
            remote_id: r.get(5)?,
            remote_url: r.get(6)?,
            content_hash: r.get(7)?,
            last_synced_at: r.get(8)?,
            last_error: r.get(9)?,
            retry_count: r.get(10)?,
            next_retry_at: r.get(11)?,
            updated_at: r.get(12)?,
        })
    }

    pub fn list_meeting_sync_states(&self, meeting_id: &str) -> AppResult<Vec<MeetingSyncState>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT s.meeting_id, s.target_id, t.name, t.kind, s.status, s.remote_id, s.remote_url,
                    s.content_hash, s.last_synced_at, s.last_error, s.retry_count, s.next_retry_at, s.updated_at
             FROM meeting_sync_states s
             INNER JOIN sync_targets t ON t.id = s.target_id
             WHERE s.meeting_id = ?1
             ORDER BY t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![meeting_id], Self::map_meeting_sync_state)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_meeting_sync_state(
        &self,
        meeting_id: &str,
        target_id: &str,
    ) -> AppResult<Option<MeetingSyncState>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT s.meeting_id, s.target_id, t.name, t.kind, s.status, s.remote_id, s.remote_url,
                    s.content_hash, s.last_synced_at, s.last_error, s.retry_count, s.next_retry_at, s.updated_at
             FROM meeting_sync_states s
             INNER JOIN sync_targets t ON t.id = s.target_id
             WHERE s.meeting_id = ?1 AND s.target_id = ?2",
            params![meeting_id, target_id],
            Self::map_meeting_sync_state,
        )
        .optional()
        .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_meeting_sync_state(
        &self,
        meeting_id: &str,
        target_id: &str,
        status: &str,
        remote_id: Option<&str>,
        remote_url: Option<&str>,
        content_hash: Option<&str>,
        last_synced_at: Option<&str>,
        last_error: Option<&str>,
        retry_count: i64,
        next_retry_at: Option<&str>,
    ) -> AppResult<MeetingSyncState> {
        let now = Utc::now().to_rfc3339();
        {
            let conn = self.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO meeting_sync_states (
                    meeting_id, target_id, status, remote_id, remote_url, content_hash,
                    last_synced_at, last_error, retry_count, next_retry_at, updated_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(meeting_id, target_id) DO UPDATE SET
                    status = excluded.status,
                    remote_id = COALESCE(excluded.remote_id, meeting_sync_states.remote_id),
                    remote_url = COALESCE(excluded.remote_url, meeting_sync_states.remote_url),
                    content_hash = excluded.content_hash,
                    last_synced_at = COALESCE(excluded.last_synced_at, meeting_sync_states.last_synced_at),
                    last_error = excluded.last_error,
                    retry_count = excluded.retry_count,
                    next_retry_at = excluded.next_retry_at,
                    updated_at = excluded.updated_at",
                params![
                    meeting_id,
                    target_id,
                    status,
                    remote_id,
                    remote_url,
                    content_hash,
                    last_synced_at,
                    last_error,
                    retry_count,
                    next_retry_at,
                    now
                ],
            )?;
        }
        self.get_meeting_sync_state(meeting_id, target_id)?
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "Sync state missing for meeting '{meeting_id}' and target '{target_id}'"
                ))
            })
    }

    pub fn list_due_retry_sync_states(&self, now_rfc3339: &str) -> AppResult<Vec<(String, String)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT s.meeting_id, s.target_id
             FROM meeting_sync_states s
             INNER JOIN sync_targets t ON t.id = s.target_id
             WHERE t.enabled = 1
               AND s.status IN ('pending', 'error')
               AND s.retry_count < 5
               AND (s.next_retry_at IS NULL OR s.next_retry_at <= ?1)
             ORDER BY s.updated_at ASC",
        )?;
        let rows = stmt.query_map(params![now_rfc3339], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn reset_interrupted_syncing_states(&self) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE meeting_sync_states
             SET status = 'pending', next_retry_at = NULL
             WHERE status = 'syncing'",
            [],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_searches_and_renames_speakers() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(
                Some("Q4 Roadmap Sync".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        assert!(m.local_only);

        db.update_meeting_fields(
            &m.id,
            None,
            Some("Check GPU latency budget for whisper".into()),
            Some("## Decisions\nShip local diarization first.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        db.replace_final_segments(
            &m.id,
            &[
                ("you".into(), "You".into()),
                ("remote_0".into(), "Speaker 1".into()),
            ],
            &[TranscriptSegment {
                id: "seg1".into(),
                meeting_id: m.id.clone(),
                channel: "system".into(),
                speaker_key: "remote_0".into(),
                start_ms: 1000,
                end_ms: 4200,
                text: "Let's finalize the WASAPI loopback buffer.".into(),
                is_final: true,
                pass: "final".into(),
            }],
        )
        .unwrap();

        // FTS5 search matches title, notes, and transcript
        assert_eq!(db.list_meetings(Some("Roadmap")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("latency")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("WASAPI")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("nonexistentxyz")).unwrap().len(), 0);

        // Speaker rename persists
        let speakers = db.rename_speaker(&m.id, "remote_0", "Elena").unwrap();
        assert_eq!(
            speakers
                .iter()
                .find(|s| s.speaker_key == "remote_0")
                .unwrap()
                .display_name,
            "Elena"
        );
    }

    #[test]
    fn seeds_builtin_templates_and_protects_from_delete() {
        let db = Database::open_in_memory().unwrap();
        let tpls = db.list_templates().unwrap();
        assert!(tpls.len() >= 5);
        assert!(db.delete_template("tpl-general").is_err());

        let custom = db
            .upsert_template(
                None,
                "Board Update".into(),
                "Concise board summary".into(),
                "List metrics and risks.".into(),
            )
            .unwrap();
        assert!(!custom.is_builtin);
        db.delete_template(&custom.id).unwrap();
    }

    #[test]
    fn recovers_interrupted_recording_and_transcribing_meetings() {
        use hound::{SampleFormat, WavSpec, WavWriter};
        use std::fs::OpenOptions;
        use std::io::{Seek, SeekFrom, Write};

        let tmp = std::env::temp_dir().join("folio_test_db_recovery");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let wav_path = tmp.join("unfinalized.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&wav_path, spec).unwrap();
            for _ in 0..32_000 {
                w.write_sample(100i16).unwrap();
                w.write_sample(-100i16).unwrap();
            }
            w.finalize().unwrap();
        }
        {
            let mut f = OpenOptions::new().read(true).write(true).open(&wav_path).unwrap();
            f.seek(SeekFrom::Start(4)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.seek(SeekFrom::Start(40)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.flush().unwrap();
        }

        let db = Database::open_in_memory().unwrap();

        // 1. Stuck recording with unfinalized WAV -> repaired + status 'ready' + duration 2s
        let m_wav = db
            .create_meeting(Some("Interrupted Call".into()), "live", true, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(
            &m_wav.id,
            Some(&wav_path.to_string_lossy()),
            Some(0),
            "recording",
        )
        .unwrap();

        // 2. Stuck recording with missing WAV -> cleared audio + status 'draft'
        let missing_wav = tmp.join("missing.wav");
        let m_missing = db
            .create_meeting(Some("Empty Recording".into()), "live", true, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(
            &m_missing.id,
            Some(&missing_wav.to_string_lossy()),
            Some(0),
            "recording",
        )
        .unwrap();

        // 3. Stuck transcribing -> status 'ready'
        let m_trans = db
            .create_meeting(Some("Interrupted Import".into()), "import", true, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(&m_trans.id, None, Some(45), "transcribing")
            .unwrap();

        let recovered = db.recover_interrupted_meetings().unwrap();
        assert_eq!(recovered.len(), 3);

        let d_wav = db.get_meeting(&m_wav.id).unwrap();
        assert_eq!(d_wav.status, "ready");
        assert_eq!(d_wav.duration_secs, 2);
        assert!(d_wav.audio_path.is_some());

        let d_missing = db.get_meeting(&m_missing.id).unwrap();
        assert_eq!(d_missing.status, "draft");
        assert!(d_missing.audio_path.is_none());

        let d_trans = db.get_meeting(&m_trans.id).unwrap();
        assert_eq!(d_trans.status, "ready");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn normalizes_lists_and_searches_tags_in_fts() {
        let db = Database::open_in_memory().unwrap();
        let m1 = db
            .create_meeting(Some("Sprint Review".into()), "live", true, None, None, None)
            .unwrap();
        let m2 = db
            .create_meeting(Some("Design Sync".into()), "live", true, None, None, None)
            .unwrap();

        let updated = db
            .update_meeting_fields(
                &m1.id,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(vec![
                    " #Q4-Planning ".into(),
                    "q4-planning".into(),
                    "Engineering".into(),
                    "   ".into(),
                ]),
            )
            .unwrap();
        assert_eq!(updated.tags, vec!["q4-planning", "engineering"]);

        db.update_meeting_fields(
            &m2.id,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(vec!["design".into(), "engineering".into()]),
        )
        .unwrap();

        assert_eq!(
            db.list_all_tags().unwrap(),
            vec!["design", "engineering", "q4-planning"]
        );

        let all = db.list_meetings(None).unwrap();
        assert_eq!(all.len(), 2);
        let m1_sum = all.iter().find(|m| m.id == m1.id).unwrap();
        assert_eq!(m1_sum.tags, vec!["q4-planning", "engineering"]);

        // FTS5 search matches tag
        let matched = db.list_meetings(Some("planning")).unwrap();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].id, m1.id);
    }

    #[test]
    fn updates_transcript_segment_and_merges_speakers() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Sync".into()), "live", true, None, None, None)
            .unwrap();

        db.replace_final_segments(
            &m.id,
            &[
                ("you".into(), "You".into()),
                ("remote_0".into(), "Speaker 1".into()),
                ("remote_1".into(), "Speaker 2".into()),
            ],
            &[
                TranscriptSegment {
                    id: "seg1".into(),
                    meeting_id: m.id.clone(),
                    channel: "system".into(),
                    speaker_key: "remote_0".into(),
                    start_ms: 1000,
                    end_ms: 3000,
                    text: "We should use FOLA packets.".into(),
                    is_final: true,
                    pass: "final".into(),
                },
                TranscriptSegment {
                    id: "seg2".into(),
                    meeting_id: m.id.clone(),
                    channel: "system".into(),
                    speaker_key: "remote_1".into(),
                    start_ms: 4000,
                    end_ms: 6000,
                    text: "Agreed on the timeline.".into(),
                    is_final: true,
                    pass: "final".into(),
                },
            ],
        )
        .unwrap();

        // Empty text rejected
        assert!(db
            .update_transcript_segment(&m.id, "seg1", Some("   ".into()), None)
            .is_err());
        // Unknown speaker rejected
        assert!(db
            .update_transcript_segment(&m.id, "seg1", None, Some("ghost".into()))
            .is_err());

        // Add custom speaker and reassign seg1
        let custom = db.add_speaker(&m.id, "Alex").unwrap();
        let edited = db
            .update_transcript_segment(
                &m.id,
                "seg1",
                Some("We should use custom framing.".into()),
                Some(custom.speaker_key.clone()),
            )
            .unwrap();
        assert_eq!(edited.text, "We should use custom framing.");
        assert_eq!(edited.speaker_key, custom.speaker_key);

        // FTS updated with edited text
        assert_eq!(db.list_meetings(Some("framing")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("FOLA")).unwrap().len(), 0);

        // Self-merge rejected
        assert!(db
            .merge_speakers(&m.id, &custom.speaker_key, &custom.speaker_key)
            .is_err());

        // Merge remote_1 into custom speaker
        let merged = db
            .merge_speakers(&m.id, "remote_1", &custom.speaker_key)
            .unwrap();
        assert!(!merged.speakers.iter().any(|s| s.speaker_key == "remote_1"));
        assert!(merged
            .segments
            .iter()
            .all(|s| s.speaker_key == custom.speaker_key));
    }

    #[test]
    fn default_live_stt_use_local_is_false() {
        let db = Database::open_in_memory().unwrap();
        let settings = db.get_settings().unwrap();
        assert!(!settings.live_stt_use_local);
    }

    #[test]
    fn append_final_segments_preserves_prior_final_segments_and_speaker_names() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Resumed Sync".into()), "live", true, None, None, None)
            .unwrap();

        db.replace_final_segments(
            &m.id,
            &[("you".into(), "You".into()), ("remote_0".into(), "Remote".into())],
            &[TranscriptSegment {
                id: "seg-old".into(),
                meeting_id: m.id.clone(),
                channel: "system".into(),
                speaker_key: "remote_0".into(),
                start_ms: 1000,
                end_ms: 4000,
                text: "First session baseline.".into(),
                is_final: true,
                pass: "final".into(),
            }],
        )
        .unwrap();
        db.rename_speaker(&m.id, "remote_0", "Alice").unwrap();

        // Add temporary live segment from resumed session
        db.append_segment(&TranscriptSegment {
            id: "seg-live".into(),
            meeting_id: m.id.clone(),
            channel: "mic".into(),
            speaker_key: "you".into(),
            start_ms: 10_000,
            end_ms: 12_000,
            text: "Temporary live caption.".into(),
            is_final: false,
            pass: "live".into(),
        })
        .unwrap();

        db.append_final_segments(
            &m.id,
            &[("you".into(), "You".into()), ("remote_0".into(), "Speaker 1".into()), ("remote_1".into(), "Speaker 2".into())],
            &[TranscriptSegment {
                id: "seg-new".into(),
                meeting_id: m.id.clone(),
                channel: "system".into(),
                speaker_key: "remote_1".into(),
                start_ms: 10_000,
                end_ms: 13_500,
                text: "Second session follow-up.".into(),
                is_final: true,
                pass: "final".into(),
            }],
        )
        .unwrap();

        let detail = db.get_meeting(&m.id).unwrap();
        assert_eq!(detail.segments.len(), 2);
        assert_eq!(detail.segments[0].id, "seg-old");
        assert_eq!(detail.segments[1].id, "seg-new");
        // Renamed speaker preserved; new speaker added
        assert_eq!(
            detail.speakers.iter().find(|s| s.speaker_key == "remote_0").unwrap().display_name,
            "Alice"
        );
        assert_eq!(
            detail.speakers.iter().find(|s| s.speaker_key == "remote_1").unwrap().display_name,
            "Speaker 2"
        );
        // FTS updated: old live text removed, new final text searchable
        assert_eq!(db.list_meetings(Some("baseline")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("Second")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("Temporary")).unwrap().len(), 0);
    }

    #[test]
    fn recovers_interrupted_resumed_recording_by_merging_part_wav() {
        use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
        use std::io::{Seek, SeekFrom, Write};

        let tmp = std::env::temp_dir().join("folio_test_resume_recovery");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Interrupted Resume".into()), "live", true, None, None, None)
            .unwrap();

        let base_wav = tmp.join(format!("{}.wav", m.id));
        let part_wav = tmp.join(format!("{}.resume-part1.wav", m.id));

        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&base_wav, spec).unwrap();
            for _ in 0..16_000 {
                w.write_sample(100i16).unwrap();
                w.write_sample(-100i16).unwrap();
            }
            w.finalize().unwrap();
        }
        {
            let mut w = WavWriter::create(&part_wav, spec).unwrap();
            for _ in 0..32_000 {
                w.write_sample(200i16).unwrap();
                w.write_sample(-200i16).unwrap();
            }
            w.finalize().unwrap();
        }
        // Corrupt part WAV header as if killed mid-recording
        {
            let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&part_wav).unwrap();
            f.seek(SeekFrom::Start(4)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.seek(SeekFrom::Start(40)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.flush().unwrap();
        }

        db.set_meeting_audio_and_status(&m.id, Some(&base_wav.to_string_lossy()), Some(1), "recording")
            .unwrap();

        let recovered = db.recover_interrupted_meetings_in(Some(&tmp)).unwrap();
        assert_eq!(recovered.len(), 1);
        assert!(!part_wav.exists());

        let detail = db.get_meeting(&m.id).unwrap();
        assert_eq!(detail.status, "ready");
        assert_eq!(detail.duration_secs, 3);
        let reader = WavReader::open(&base_wav).unwrap();
        assert_eq!(reader.duration(), 48_000);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn refreshes_default_title_timestamp_on_note_updates_only() {
        let db = Database::open_in_memory().unwrap();

        // 1. Default title refreshes on manual_notes update
        let m1 = db
            .create_meeting(
                Some("Meeting Jan 01, 00:00".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u1 = db
            .update_meeting_fields(
                &m1.id,
                None,
                Some("Updated manual note".into()),
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_ne!(u1.title, "Meeting Jan 01, 00:00");
        assert!(crate::llm::prompts::is_default_meeting_title(&u1.title));

        // 2. Default title refreshes on enhanced_notes update
        let m2 = db
            .create_meeting(
                Some("Meeting Jan 02, 01:23".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u2 = db
            .update_meeting_fields(
                &m2.id,
                None,
                None,
                Some("## Overview\nUpdated summary.".into()),
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_ne!(u2.title, "Meeting Jan 02, 01:23");
        assert!(crate::llm::prompts::is_default_meeting_title(&u2.title));

        // 3. Custom title is left untouched on manual_notes and enhanced_notes updates
        let m3 = db
            .create_meeting(
                Some("Q4 Architecture Sync".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u3 = db
            .update_meeting_fields(
                &m3.id,
                None,
                Some("Rough notes".into()),
                Some("Enhanced notes".into()),
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_eq!(u3.title, "Q4 Architecture Sync");

        // 4. Simultaneous explicit rename + manual_notes update keeps the explicit title
        let m4 = db
            .create_meeting(
                Some("Meeting Jan 03, 04:05".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u4 = db
            .update_meeting_fields(
                &m4.id,
                Some("Custom Rename".into()),
                Some("Rough notes".into()),
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_eq!(u4.title, "Custom Rename");

        // 5. Non-note update (tags only) leaves default title unchanged
        let m5 = db
            .create_meeting(
                Some("Meeting Jan 04, 06:07".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u5 = db
            .update_meeting_fields(
                &m5.id,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(vec!["sync".into()]),
            )
            .unwrap();
        assert_eq!(u5.title, "Meeting Jan 04, 06:07");
    }

    #[test]
    fn sync_targets_and_states_crud_cascade_and_retry_queries() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Weekly Sync".into()), "live", false, None, None, None)
            .unwrap();

        let target = db
            .upsert_sync_target(SyncTargetInput {
                id: None,
                kind: "notion".into(),
                name: "Engineering Notes".into(),
                enabled: true,
                auto_sync: true,
                filter_tags: vec![" #Eng ".into(), "eng".into(), "Roadmap".into()],
                config: serde_json::json!({ "targetId": "1234", "targetType": "database" }),
                secret: None,
                clear_secret: None,
            })
            .unwrap();

        assert_eq!(target.kind, "notion");
        assert_eq!(target.filter_tags, vec!["eng", "roadmap"]);
        assert!(db.list_sync_targets().unwrap().len() == 1);

        // Update existing target
        let updated_target = db
            .upsert_sync_target(SyncTargetInput {
                id: Some(target.id.clone()),
                kind: "notion".into(),
                name: "Product & Eng".into(),
                enabled: true,
                auto_sync: false,
                filter_tags: vec![],
                config: serde_json::json!({ "targetId": "1234", "targetType": "database" }),
                secret: None,
                clear_secret: None,
            })
            .unwrap();
        assert_eq!(updated_target.name, "Product & Eng");
        assert!(!updated_target.auto_sync);
        assert!(updated_target.filter_tags.is_empty());

        // Sync state upsert & retry selection
        let past = (Utc::now() - Duration::minutes(2)).to_rfc3339();
        let future = (Utc::now() + Duration::minutes(10)).to_rfc3339();
        let now = Utc::now().to_rfc3339();

        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "syncing",
            None,
            None,
            Some("hash1"),
            None,
            None,
            0,
            None,
        )
        .unwrap();
        db.reset_interrupted_syncing_states().unwrap();
        let after_reset = db
            .get_meeting_sync_state(&m.id, &target.id)
            .unwrap()
            .unwrap();
        assert_eq!(after_reset.status, "pending");

        // Error with past retry time is due
        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "error",
            Some("page-1"),
            Some("https://notion.so/page-1"),
            Some("hash1"),
            None,
            Some("timeout"),
            1,
            Some(&past),
        )
        .unwrap();
        assert_eq!(db.list_due_retry_sync_states(&now).unwrap().len(), 1);

        // Error with future retry time is not due yet
        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "error",
            None,
            None,
            Some("hash1"),
            None,
            Some("timeout"),
            2,
            Some(&future),
        )
        .unwrap();
        assert_eq!(db.list_due_retry_sync_states(&now).unwrap().len(), 0);
        // Preserves prior remote_id/remote_url via COALESCE
        let preserved = db
            .get_meeting_sync_state(&m.id, &target.id)
            .unwrap()
            .unwrap();
        assert_eq!(preserved.remote_id.as_deref(), Some("page-1"));
        assert_eq!(preserved.remote_url.as_deref(), Some("https://notion.so/page-1"));

        // Maxed retries (>=5) excluded
        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "error",
            None,
            None,
            Some("hash1"),
            None,
            Some("timeout"),
            5,
            Some(&past),
        )
        .unwrap();
        assert_eq!(db.list_due_retry_sync_states(&now).unwrap().len(), 0);

        // Cascade delete on target removal
        db.delete_sync_target(&target.id).unwrap();
        assert!(db.list_meeting_sync_states(&m.id).unwrap().is_empty());
    }

    #[test]
    fn list_syncable_meetings_filters_recording_and_empty_and_clears_stale_states_on_destination_change() {
        let db = Database::open_in_memory().unwrap();

        let ready_with_notes = db
            .create_meeting(Some("Ready Meeting".into()), "live", false, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(&ready_with_notes.id, None, Some(120), "ready")
            .unwrap();
        db.update_meeting_fields(
            &ready_with_notes.id,
            None,
            None,
            Some("## Notes\nImportant decision.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let recording_with_notes = db
            .create_meeting(Some("Live Meeting".into()), "live", false, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(&recording_with_notes.id, None, None, "recording")
            .unwrap();
        db.update_meeting_fields(
            &recording_with_notes.id,
            None,
            None,
            Some("## Live Notes\nStill talking.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let ready_blank_notes = db
            .create_meeting(Some("Empty Meeting".into()), "live", false, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(&ready_blank_notes.id, None, Some(10), "ready")
            .unwrap();
        db.update_meeting_fields(
            &ready_blank_notes.id,
            None,
            None,
            Some("   \n  ".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let syncable = db.list_syncable_meeting_ids().unwrap();
        assert_eq!(syncable, vec![ready_with_notes.id.clone()]);

        let target = db
            .upsert_sync_target(SyncTargetInput {
                id: None,
                kind: "notion".into(),
                name: "Initial Name".into(),
                enabled: true,
                auto_sync: true,
                filter_tags: vec![],
                config: serde_json::json!({
                    "targetId": "1234567890abcdef1234567890abcdef",
                    "targetType": "page"
                }),
                secret: None,
                clear_secret: None,
            })
            .unwrap();

        db.upsert_meeting_sync_state(
            &ready_with_notes.id,
            &target.id,
            "synced",
            Some("remote-page-1"),
            Some("https://notion.so/remote-page-1"),
            Some("hash1"),
            Some("2026-12-18T00:00:00Z"),
            None,
            0,
            None,
        )
        .unwrap();

        // Renaming / changing URL format for the same Notion UUID preserves sync states
        db.upsert_sync_target(SyncTargetInput {
            id: Some(target.id.clone()),
            kind: "notion".into(),
            name: "Renamed Notion".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: serde_json::json!({
                "targetId": "https://www.notion.so/Team/12345678-90ab-cdef-1234-567890abcdef",
                "targetType": "page"
            }),
            secret: None,
            clear_secret: None,
        })
        .unwrap();
        assert!(db
            .get_meeting_sync_state(&ready_with_notes.id, &target.id)
            .unwrap()
            .is_some());

        // Changing targetId to a different Notion page clears stale sync states
        db.upsert_sync_target(SyncTargetInput {
            id: Some(target.id.clone()),
            kind: "notion".into(),
            name: "Renamed Notion".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: serde_json::json!({
                "targetId": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "targetType": "page"
            }),
            secret: None,
            clear_secret: None,
        })
        .unwrap();
        assert!(db
            .get_meeting_sync_state(&ready_with_notes.id, &target.id)
            .unwrap()
            .is_none());
    }

    fn temp_db_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn raw_user_version(path: &Path) -> i64 {
        let conn = Connection::open(path).unwrap();
        conn.pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    fn raw_meeting_count(path: &Path) -> i64 {
        let conn = Connection::open(path).unwrap();
        conn.query_row("SELECT COUNT(*) FROM meetings", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn fresh_database_stamps_current_schema_version() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(SCHEMA_VERSION, 5);
        drop(conn);
        let meeting = db
            .create_meeting(Some("Fresh Sync".into()), "live", false, None, None, None)
            .unwrap();
        assert!(db.get_meeting(&meeting.id).unwrap().calendar_event_id.is_none());
    }

    #[test]
    fn legacy_database_without_user_version_is_baselined_and_preserves_rows() {
        let dir = temp_db_dir("folio_test_db_legacy");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("Legacy Era Sync".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        // Simulate a true pre-migration-runner database file: no v2-v4 tables,
        // no `calendar_event_id` column, and `user_version` 0.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE action_items; DROP TABLE calendar_events; DROP TABLE chunks_fts; \
                 DROP TABLE chunks; DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 0).unwrap();
        }
        assert_eq!(raw_user_version(&path), 0);

        let db = Database::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v0").is_file());
        assert_eq!(db.list_meetings(None).unwrap().len(), 1);
        assert!(db.get_meeting(&meeting_id).unwrap().calendar_event_id.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopening_current_database_is_idempotent() {
        let dir = temp_db_dir("folio_test_db_reopen");
        let path = dir.join("folio.db");
        let template_count = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("Stable Sync".into()), "live", false, None, None, None)
                .unwrap();
            db.list_templates().unwrap().len()
        };
        assert!(!dir.join("folio.db.pre-migration-v0").exists());
        let db = Database::open(&path).unwrap();
        assert_eq!(db.list_meetings(None).unwrap().len(), 1);
        assert_eq!(db.list_templates().unwrap().len(), template_count);
        assert_eq!(raw_user_version(&path), SCHEMA_VERSION);
        assert!(!dir.join("folio.db.pre-migration-v0").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pre_migration_backup_snapshots_rows_and_never_overwrites() {
        let dir = temp_db_dir("folio_test_db_backup");
        let path = dir.join("folio.db");
        let db = Database::open(&path).unwrap();
        db.create_meeting(Some("Backup Sync".into()), "live", false, None, None, None)
            .unwrap();

        let dest = {
            let conn = db.conn.lock().unwrap();
            db.backup_before_migration(&conn, 1).unwrap().unwrap()
        };
        assert_eq!(dest, dir.join("folio.db.pre-migration-v1"));
        assert_eq!(raw_meeting_count(&dest), 1);

        db.create_meeting(Some("Second Sync".into()), "live", false, None, None, None)
            .unwrap();
        {
            let conn = db.conn.lock().unwrap();
            db.backup_before_migration(&conn, 1).unwrap().unwrap();
        }
        assert_eq!(raw_meeting_count(&dest), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn newer_schema_version_is_rejected() {
        let dir = temp_db_dir("folio_test_db_newer");
        let path = dir.join("folio.db");
        {
            let _db = Database::open(&path).unwrap();
        }
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }
        assert!(Database::open(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn draft(title: &str, owner: Option<&str>) -> ActionItemDraft {
        ActionItemDraft {
            title: title.to_string(),
            owner_speaker_key: None,
            owner_name: owner.map(str::to_string),
            due_date: None,
            evidence_start_ms: Some(252_000),
        }
    }

    #[test]
    fn migrates_v1_database_to_v2_with_pre_migration_backup() {
        let dir = temp_db_dir("folio_test_db_migrate_v2");
        let path = dir.join("folio.db");
        {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V1 Era Sync".into()), "live", false, None, None, None)
                .unwrap();
        }
        // Roll the file back to a v1 shape: no action_items/calendar
        // schema at all, version 1.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE action_items; DROP TABLE calendar_events; DROP TABLE chunks_fts; \
                 DROP TABLE chunks; DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert_eq!(db.list_meetings(None).unwrap().len(), 1);
        assert!(dir.join("folio.db.pre-migration-v1").is_file());
        let meeting = db.list_meetings(None).unwrap()[0].clone();
        assert!(db.get_meeting(&meeting.id).unwrap().calendar_event_id.is_none());
        let item = db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "Post-migration item".into(),
                owner_name: None,
                due_date: None,
            })
            .unwrap();
        assert_eq!(item.source, "user");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v2_database_to_v3_with_pre_migration_backup() {
        let dir = temp_db_dir("folio_test_db_migrate_v3");
        let path = dir.join("folio.db");
        {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V2 Era Sync".into()), "live", false, None, None, None)
                .unwrap();
        }
        // Roll the file back to a v2 shape: no calendar table/column, version 2.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE calendar_events; DROP TABLE chunks_fts; DROP TABLE chunks; \
                 DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 2).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        // v4 retrieval tables exist after migration.
        let table_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('chunks', 'chunks_fts', 'library_qa_messages')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(table_count, 3);
        drop(conn);
        let meetings = db.list_meetings(None).unwrap();
        assert_eq!(meetings.len(), 1);
        assert!(db.get_meeting(&meetings[0].id).unwrap().calendar_event_id.is_none());
        assert!(dir.join("folio.db.pre-migration-v2").is_file());
        assert!(db.list_calendar_events_between("2000-01-01", "2100-01-01").unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repairs_v4_database_missing_calendar_event_id() {
        let dir = temp_db_dir("folio_test_db_repair_v4");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V4 Broken Sync".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        // Simulate a legacy DB previously stamped to v4 without `calendar_event_id`.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE calendar_events; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.execute_batch(CALENDAR_EVENTS_TABLE_SQL).unwrap();
            conn.pragma_update(None, "user_version", 4).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v4").is_file());
        assert!(db.get_meeting(&meeting_id).unwrap().calendar_event_id.is_none());

        let event_id = db
            .upsert_calendar_event(&CalendarEventInput {
                title: "V4 Repair Event".into(),
                start_at: "2026-12-23T10:00:00Z".into(),
                end_at: "2026-12-23T11:00:00Z".into(),
                attendees: vec!["Alice".into()],
                location: None,
                url: None,
                source: "ics".into(),
                external_id: "repair-v4-evt-1".into(),
            })
            .unwrap();
        db.set_meeting_calendar_event(&meeting_id, Some(&event_id))
            .unwrap();
        assert_eq!(
            db.get_meeting(&meeting_id).unwrap().calendar_event_id.as_deref(),
            Some(event_id.as_str())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repairs_v3_database_missing_calendar_event_id() {
        let dir = temp_db_dir("folio_test_db_repair_v3");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V3 Broken Sync".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        // Simulate a legacy DB previously stamped to v3 without `calendar_event_id`.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE calendar_events; DROP TABLE chunks_fts; DROP TABLE chunks; \
                 DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.execute_batch(CALENDAR_EVENTS_TABLE_SQL).unwrap();
            conn.pragma_update(None, "user_version", 3).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v3").is_file());
        assert!(db.get_meeting(&meeting_id).unwrap().calendar_event_id.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chunks_replace_bm25_and_library_qa_round_trip() {
        let db = Database::open_in_memory().unwrap();
        let meeting = db
            .create_meeting(Some("Launch Review".into()), "live", false, None, None, None)
            .unwrap();
        db.replace_chunks(
            &meeting.id,
            &[
                ChunkDraft {
                    kind: "transcript".into(),
                    start_ms: Some(0),
                    end_ms: Some(45000),
                    text: "We will launch the pricing page on Friday".into(),
                    embedding: Some(vec![0.1, 0.2]),
                },
                ChunkDraft {
                    kind: "notes".into(),
                    start_ms: None,
                    end_ms: None,
                    text: "Decision: hiring freeze continues".into(),
                    embedding: None,
                },
            ],
        )
        .unwrap();
        let hits = db.search_chunks_bm25("\"pricing\"", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].embedding, Some(vec![0.1, 0.2]));
        // Replace drops the old chunks entirely.
        db.replace_chunks(&meeting.id, &[]).unwrap();
        assert!(db.search_chunks_bm25("\"pricing\"", 5).unwrap().is_empty());
        assert!(db.list_all_chunks().unwrap().is_empty());

        let msg = db
            .add_library_qa_message(
                "assistant",
                "Friday launch",
                &[LibraryCitation {
                    meeting_id: meeting.id.clone(),
                    meeting_title: "Launch Review".into(),
                    start_ms: Some(0),
                    kind: "transcript".into(),
                }],
            )
            .unwrap();
        assert_eq!(msg.citations.len(), 1);
        assert_eq!(db.list_library_qa_messages().unwrap().len(), 1);
        db.clear_library_qa_messages().unwrap();
        assert!(db.list_library_qa_messages().unwrap().is_empty());
    }

    #[test]
    fn reconcile_preserves_user_edited_and_completed_items() {
        let db = Database::open_in_memory().unwrap();
        let meeting = db
            .create_meeting(Some("Planning Sync".into()), "live", false, None, None, None)
            .unwrap();
        let open = db
            .reconcile_action_items(
                &meeting.id,
                &[
                    draft("Send pricing page", Some("Elena")),
                    draft("Book venue", Some("You")),
                ],
            )
            .unwrap();
        assert_eq!(open, 2);

        let items = db.list_action_items(Some(&meeting.id), None).unwrap();
        let pricing = items.iter().find(|i| i.title == "Send pricing page").unwrap().clone();
        let venue = items.iter().find(|i| i.title == "Book venue").unwrap().clone();

        // User completes the pricing item and edits the venue item's title.
        db.update_action_item(
            &pricing.id,
            &ActionItemPatch {
                title: None,
                owner_name: None,
                due_date: None,
                status: Some("done".into()),
            },
        )
        .unwrap();
        db.update_action_item(
            &venue.id,
            &ActionItemPatch {
                title: Some("Book the bigger venue".into()),
                owner_name: None,
                due_date: None,
                status: None,
            },
        )
        .unwrap();

        // Re-extraction: same pricing item, original venue wording, plus a new one.
        let open = db
            .reconcile_action_items(
                &meeting.id,
                &[
                    draft("Send pricing page", Some("Elena")),
                    draft("Book venue", Some("You")),
                    draft("Order lunch", None),
                ],
            )
            .unwrap();
        // The edited row keeps its fingerprint, so the re-extracted original
        // wording arrives as a new LLM row (user can delete the duplicate);
        // the completed pricing row is neither reopened nor overwritten.
        assert_eq!(open, 3);

        let items = db.list_action_items(Some(&meeting.id), None).unwrap();
        let pricing_after = items.iter().find(|i| i.title == "Send pricing page").unwrap();
        assert_eq!(pricing_after.status, "done");
        assert!(items.iter().any(|i| i.title == "Book the bigger venue"));
        assert!(items.iter().any(|i| i.title == "Book venue"));
        assert!(items.iter().any(|i| i.title == "Order lunch"));

        // A later pass that drops everything still keeps user/done rows,
        // but removes the stale open LLM row (lunch).
        let open = db.reconcile_action_items(&meeting.id, &[]).unwrap();
        assert_eq!(open, 1);
        let titles: Vec<String> = db
            .list_action_items(Some(&meeting.id), None)
            .unwrap()
            .iter()
            .map(|i| i.title.clone())
            .collect();
        assert_eq!(titles, vec!["Book the bigger venue", "Send pricing page"]);
    }

    #[test]
    fn action_item_validation_and_overdue_count() {
        let db = Database::open_in_memory().unwrap();
        let meeting = db
            .create_meeting(Some("Ops Sync".into()), "live", false, None, None, None)
            .unwrap();

        assert!(db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "   ".into(),
                owner_name: None,
                due_date: None,
            })
            .is_err());
        assert!(db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "Valid title".into(),
                owner_name: None,
                due_date: Some("next Friday".into()),
            })
            .is_err());

        let yesterday = (chrono::Local::now().date_naive() - chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        let item = db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "Overdue task".into(),
                owner_name: None,
                due_date: Some(yesterday),
            })
            .unwrap();
        assert_eq!(db.count_open_overdue_action_items().unwrap(), 1);

        db.update_action_item(
            &item.id,
            &ActionItemPatch {
                title: None,
                owner_name: None,
                due_date: None,
                status: Some("done".into()),
            },
        )
        .unwrap();
        assert_eq!(db.count_open_overdue_action_items().unwrap(), 0);

        assert!(db
            .update_action_item(
                &item.id,
                &ActionItemPatch {
                    title: None,
                    owner_name: None,
                    due_date: Some(Some("not-a-date".into())),
                    status: None,
                },
            )
            .is_err());
        assert!(db.delete_action_item(&item.id).unwrap());
        assert!(!db.delete_action_item(&item.id).unwrap());
    }
}
