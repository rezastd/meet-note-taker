use super::meetings::seed_builtin_templates;
use super::settings::seed_default_settings;
use super::Database;
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection};
use std::path::PathBuf;

/// Current SQLite schema version, stored in `PRAGMA user_version`.
/// Bump when adding a migration in `apply_migrations`.
pub const SCHEMA_VERSION: i64 = 10;

/// v1 baseline schema (shared by fresh installs and legacy `user_version = 0`
/// upgrades before `apply_migrations` runs 1 -> 2 -> ... -> SCHEMA_VERSION).
/// Keep `meetings` at its original 15 columns so later migrations remain the
/// single source of truth for added columns such as `calendar_event_id`.
pub(super) const V1_SCHEMA_SQL: &str = "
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
pub(super) const CHUNKS_TABLE_SQL: &str = "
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
pub(super) const CALENDAR_EVENTS_TABLE_SQL: &str = "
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
pub(super) const ACTION_ITEMS_TABLE_SQL: &str = "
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

/// Live call moment bookmarks introduced in schema v6.
pub(super) const BOOKMARKS_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS meeting_bookmarks (
                id TEXT PRIMARY KEY,
                meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
                timestamp_ms INTEGER NOT NULL,
                label TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_bookmarks_meeting_time
                ON meeting_bookmarks(meeting_id, timestamp_ms);
";

/// Cross-meeting speaker voiceprint profiles introduced in schema v7.
pub(super) const VOICE_PROFILES_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS voice_profiles (
                id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                embedding BLOB NOT NULL,
                sample_count INTEGER NOT NULL DEFAULT 1,
                updated_at TEXT NOT NULL
            );
            CREATE UNIQUE INDEX IF NOT EXISTS idx_voice_profiles_name_nocase
                ON voice_profiles(display_name COLLATE NOCASE);
";

/// Folders/series organization introduced in schema v8.
pub(super) const FOLDERS_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS folders (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                color TEXT NOT NULL DEFAULT '#1F5E4B',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_folders_name ON folders(name COLLATE NOCASE);
";

/// Custom transcript glossary and auto-replace rules introduced in schema v8.
pub(super) const GLOSSARY_TERMS_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS glossary_terms (
                id TEXT PRIMARY KEY,
                wrong_pattern TEXT NOT NULL,
                replacement TEXT NOT NULL,
                case_sensitive INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_glossary_wrong ON glossary_terms(wrong_pattern COLLATE NOCASE);
";

/// Enhanced note revision snapshots introduced in schema v9.
pub(super) const MEETING_NOTE_REVISIONS_TABLE_SQL: &str = "
            CREATE TABLE IF NOT EXISTS meeting_note_revisions (
                id TEXT PRIMARY KEY,
                meeting_id TEXT NOT NULL,
                content TEXT NOT NULL,
                template_id TEXT NOT NULL DEFAULT 'tpl-general',
                source TEXT NOT NULL DEFAULT 'enhance',
                created_at TEXT NOT NULL,
                FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_revisions_meeting
                ON meeting_note_revisions(meeting_id, created_at DESC);
";

impl Database {
    pub(super) fn schema_version(conn: &Connection) -> AppResult<i64> {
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

    fn ensure_column(
        conn: &Connection,
        table: &str,
        column: &str,
        alter_sql: &str,
    ) -> AppResult<()> {
        let has_column = {
            let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
            let cols = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<Result<Vec<String>, _>>()?;
            cols.iter().any(|c| c == column)
        };
        if !has_column {
            conn.execute_batch(alter_sql)?;
        }
        Ok(())
    }

    fn ensure_calendar_event_id_column(conn: &Connection) -> AppResult<()> {
        Self::ensure_column(
            conn,
            "meetings",
            "calendar_event_id",
            "ALTER TABLE meetings ADD COLUMN calendar_event_id TEXT REFERENCES calendar_events(id) ON DELETE SET NULL;",
        )
    }

    pub(super) fn init_schema(&self) -> AppResult<()> {
        let path = self.current_path();
        self.with_write(|conn| Self::init_schema_locked(path.as_deref(), conn))
    }

    fn init_schema_locked(db_path: Option<&std::path::Path>, conn: &Connection) -> AppResult<()> {
        let version = Self::schema_version(conn)?;
        if version > SCHEMA_VERSION {
            return Err(AppError::InvalidState(format!(
                "Database schema v{version} is newer than this app supports (v{SCHEMA_VERSION}); refusing to open."
            )));
        }
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;",
        )?;
        if version == 0 {
            let is_legacy = Self::has_table(conn, "meetings")?;
            if is_legacy {
                Self::backup_before_migration(db_path, conn, 0)?;
            }
            conn.execute_batch(V1_SCHEMA_SQL)?;
            conn.pragma_update(None, "user_version", 1)?;
            Self::apply_migrations(conn, 1)?;
        } else if version < SCHEMA_VERSION {
            Self::backup_before_migration(db_path, conn, version)?;
            Self::apply_migrations(conn, version)?;
        }
        seed_builtin_templates(conn)?;
        seed_default_settings(conn)?;
        Ok(())
    }

    /// Snapshots the database file to `<name>.pre-migration-v<N>` next to it
    /// before a migration runs. An existing snapshot is never overwritten.
    pub(super) fn backup_before_migration(
        db_path: Option<&std::path::Path>,
        conn: &Connection,
        from_version: i64,
    ) -> AppResult<Option<PathBuf>> {
        let Some(path) = db_path else {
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
                    conn.execute_batch(CALENDAR_EVENTS_TABLE_SQL)?;
                    Self::ensure_calendar_event_id_column(conn)?;
                    conn.pragma_update(None, "user_version", 5)?;
                    version = 5;
                }
                5 => {
                    conn.execute_batch(BOOKMARKS_TABLE_SQL)?;
                    conn.pragma_update(None, "user_version", 6)?;
                    version = 6;
                }
                6 => {
                    conn.execute_batch(VOICE_PROFILES_TABLE_SQL)?;
                    Self::ensure_column(
                        conn,
                        "speakers",
                        "suggested_speaker_name",
                        "ALTER TABLE speakers ADD COLUMN suggested_speaker_name TEXT;",
                    )?;
                    Self::ensure_column(
                        conn,
                        "speakers",
                        "suggested_confidence",
                        "ALTER TABLE speakers ADD COLUMN suggested_confidence REAL;",
                    )?;
                    Self::ensure_column(
                        conn,
                        "speakers",
                        "voice_embedding",
                        "ALTER TABLE speakers ADD COLUMN voice_embedding BLOB;",
                    )?;
                    Self::ensure_column(
                        conn,
                        "chunks",
                        "embedding_model",
                        "ALTER TABLE chunks ADD COLUMN embedding_model TEXT;",
                    )?;
                    Self::ensure_column(
                        conn,
                        "chunks",
                        "embedding_dim",
                        "ALTER TABLE chunks ADD COLUMN embedding_dim INTEGER;",
                    )?;
                    conn.pragma_update(None, "user_version", 7)?;
                    version = 7;
                }
                7 => {
                    conn.execute_batch(FOLDERS_TABLE_SQL)?;
                    conn.execute_batch(GLOSSARY_TERMS_TABLE_SQL)?;
                    Self::ensure_column(
                        conn,
                        "meetings",
                        "folder_id",
                        "ALTER TABLE meetings ADD COLUMN folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL;",
                    )?;
                    conn.execute_batch(
                        "CREATE INDEX IF NOT EXISTS idx_meetings_folder ON meetings(folder_id);",
                    )?;
                    conn.pragma_update(None, "user_version", 8)?;
                    version = 8;
                }
                8 => {
                    conn.execute_batch(MEETING_NOTE_REVISIONS_TABLE_SQL)?;
                    Self::ensure_column(
                        conn,
                        "folders",
                        "default_template_id",
                        "ALTER TABLE folders ADD COLUMN default_template_id TEXT REFERENCES templates(id) ON DELETE SET NULL;",
                    )?;
                    conn.pragma_update(None, "user_version", 9)?;
                    version = 9;
                }
                9 => {
                    Self::ensure_column(
                        conn,
                        "meetings",
                        "is_pinned",
                        "ALTER TABLE meetings ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0;",
                    )?;
                    conn.execute_batch(
                        "CREATE INDEX IF NOT EXISTS idx_meetings_pinned ON meetings(is_pinned DESC, created_at DESC);",
                    )?;
                    conn.pragma_update(None, "user_version", 10)?;
                    version = 10;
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
}
