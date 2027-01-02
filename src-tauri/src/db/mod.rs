mod action_items;
mod bookmarks;
mod calendar;
mod chunks;
mod folders;
mod glossary;
mod meetings;
mod migrations;
mod revisions;
mod settings;
mod sync;
mod voice_profiles;

#[cfg(test)]
mod tests;

pub use action_items::{
    ActionItem, ActionItemDraft, ActionItemInput, ActionItemPatch, ActionItemWithMeeting,
};
pub use bookmarks::MeetingBookmark;
pub(crate) use calendar::{format_attendee, is_plausible_email, split_attendee};
pub use calendar::{CalendarEvent, CalendarEventInput};
pub use chunks::{ChunkDraft, ChunkHit, LibraryCitation, LibraryQaMessage};
pub use folders::Folder;
pub use glossary::{
    apply_glossary_replacements, merge_glossary_into_prompt, GlossaryTerm, GlossaryTermInput,
};
pub use meetings::{
    format_default_meeting_title, normalize_tags, speaker_color_for_key, MeetingDetail,
    MeetingSummary, QaMessage, Speaker, Template, TranscriptSegment,
};
pub use migrations::SCHEMA_VERSION;
pub use revisions::NoteRevision;
pub use settings::AppSettings;
pub use sync::{sync_secret_slot, MeetingSyncState, SyncTarget, SyncTargetInput};
pub use voice_profiles::{VoiceProfile, VoiceProfileRecord};

use crate::error::AppResult;
use rusqlite::{params, Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::Duration;

const MAX_READERS: usize = 4;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Database {
    writer: Mutex<Connection>,
    readers: Mutex<Vec<Connection>>,
    active_path: RwLock<Option<PathBuf>>,
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let db = Self {
            writer: Mutex::new(conn),
            readers: Mutex::new(Vec::new()),
            active_path: RwLock::new(Some(path.to_path_buf())),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let db = Self {
            writer: Mutex::new(conn),
            readers: Mutex::new(Vec::new()),
            active_path: RwLock::new(None),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub(crate) fn current_path(&self) -> Option<PathBuf> {
        self.active_path.read().unwrap().clone()
    }

    pub(crate) fn with_write<T, F>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&mut Connection) -> AppResult<T>,
    {
        let mut conn = self.writer.lock().unwrap();
        f(&mut conn)
    }

    pub(crate) fn with_read<T, F>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&Connection) -> AppResult<T>,
    {
        let Some(path) = self.current_path() else {
            let conn = self.writer.lock().unwrap();
            return f(&conn);
        };

        let cached = self.readers.lock().unwrap().pop();
        let conn = match cached {
            Some(c) => c,
            None => {
                let c = Connection::open_with_flags(
                    &path,
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )?;
                c.busy_timeout(BUSY_TIMEOUT)?;
                c.execute_batch("PRAGMA foreign_keys = ON; PRAGMA query_only = ON;")?;
                c
            }
        };

        let res = f(&conn);

        if self.active_path.read().unwrap().as_ref() == Some(&path) {
            let mut pool = self.readers.lock().unwrap();
            if pool.len() < MAX_READERS {
                pool.push(conn);
            }
        }
        res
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
        self.with_write(|conn| {
            let escaped = dest.to_string_lossy().replace('\'', "''");
            conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
            Ok(())
        })
    }

    /// Releases the underlying database file (including all pooled readers) by
    /// swapping in an in-memory connection. Backup restore needs this so the
    /// file can be moved on Windows, where open files are locked.
    pub fn detach_file(&self) {
        *self.active_path.write().unwrap() = None;
        self.readers.lock().unwrap().clear();
        let mut conn = self.writer.lock().unwrap();
        *conn = Connection::open_in_memory().expect("in-memory database connection");
    }

    /// Reopens the database at `path` and runs schema init/migrations.
    pub fn reattach_file(&self, path: &Path) -> AppResult<()> {
        self.readers.lock().unwrap().clear();
        let conn = Connection::open(path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        *self.writer.lock().unwrap() = conn;
        *self.active_path.write().unwrap() = Some(path.to_path_buf());
        self.init_schema()
    }

    /// Rewrites `audio_path` for the given meetings (backup restore points
    /// them at the restored recordings directory).
    pub fn set_audio_paths(&self, updates: &[(String, Option<String>)]) -> AppResult<()> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            for (id, path) in updates {
                tx.execute(
                    "UPDATE meetings SET audio_path = ?2 WHERE id = ?1",
                    params![id, path.as_deref()],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn has_transcribing_meetings(&self) -> AppResult<bool> {
        self.with_read(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM meetings WHERE status = 'transcribing'",
                [],
                |row| row.get(0),
            )?;
            Ok(count > 0)
        })
    }
}
