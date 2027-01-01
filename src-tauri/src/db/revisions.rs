use super::meetings::rebuild_fts_conn;
use super::{Database, MeetingDetail};
use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_REVISIONS_PER_MEETING: i64 = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRevision {
    pub id: String,
    pub meeting_id: String,
    pub content: String,
    pub template_id: String,
    pub source: String,
    pub created_at: String,
}

impl Database {
    /// Saves a snapshot of `enhanced_notes` when non-empty and distinct from
    /// the most recent stored revision for `meeting_id`, pruning snapshots
    /// older than `MAX_REVISIONS_PER_MEETING`.
    pub fn save_note_revision(
        &self,
        meeting_id: &str,
        content: &str,
        template_id: &str,
        source: &str,
    ) -> AppResult<Option<NoteRevision>> {
        if content.trim().is_empty() {
            return Ok(None);
        }
        let now = Utc::now().to_rfc3339();
        let id = Uuid::new_v4().to_string();
        let clean_source = source.trim();
        let effective_source = if clean_source.is_empty() {
            "enhance"
        } else {
            clean_source
        };
        self.with_write(|conn| {
            let latest: Option<String> = conn
                .query_row(
                    "SELECT content FROM meeting_note_revisions
                     WHERE meeting_id = ?1
                     ORDER BY created_at DESC, rowid DESC
                     LIMIT 1",
                    params![meeting_id],
                    |r| r.get(0),
                )
                .optional()?;
            if latest.as_deref() == Some(content) {
                return Ok(None);
            }
            conn.execute(
                "INSERT INTO meeting_note_revisions (id, meeting_id, content, template_id, source, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, meeting_id, content, template_id, effective_source, now],
            )?;
            conn.execute(
                "DELETE FROM meeting_note_revisions
                 WHERE meeting_id = ?1
                   AND id NOT IN (
                     SELECT id FROM meeting_note_revisions
                     WHERE meeting_id = ?1
                     ORDER BY created_at DESC, rowid DESC
                     LIMIT ?2
                   )",
                params![meeting_id, MAX_REVISIONS_PER_MEETING],
            )?;
            Ok(Some(NoteRevision {
                id,
                meeting_id: meeting_id.to_string(),
                content: content.to_string(),
                template_id: template_id.to_string(),
                source: effective_source.to_string(),
                created_at: now,
            }))
        })
    }

    pub fn list_note_revisions(&self, meeting_id: &str) -> AppResult<Vec<NoteRevision>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, meeting_id, content, template_id, source, created_at
                 FROM meeting_note_revisions
                 WHERE meeting_id = ?1
                 ORDER BY created_at DESC, rowid DESC",
            )?;
            let rows = stmt.query_map(params![meeting_id], |r| {
                Ok(NoteRevision {
                    id: r.get(0)?,
                    meeting_id: r.get(1)?,
                    content: r.get(2)?,
                    template_id: r.get(3)?,
                    source: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    /// Restores a prior `enhanced_notes` snapshot after saving the current
    /// non-empty notes as a `"before_restore"` revision.
    pub fn restore_note_revision(
        &self,
        meeting_id: &str,
        revision_id: &str,
    ) -> AppResult<MeetingDetail> {
        let now = Utc::now().to_rfc3339();
        self.with_write(|conn| {
            let rev: NoteRevision = conn
                .query_row(
                    "SELECT id, meeting_id, content, template_id, source, created_at
                     FROM meeting_note_revisions
                     WHERE id = ?1 AND meeting_id = ?2",
                    params![revision_id, meeting_id],
                    |r| {
                        Ok(NoteRevision {
                            id: r.get(0)?,
                            meeting_id: r.get(1)?,
                            content: r.get(2)?,
                            template_id: r.get(3)?,
                            source: r.get(4)?,
                            created_at: r.get(5)?,
                        })
                    },
                )
                .optional()?
                .ok_or_else(|| AppError::NotFound(format!("Revision {revision_id} not found")))?;

            let (current_notes, current_tpl): (String, String) = conn
                .query_row(
                    "SELECT enhanced_notes, template_id FROM meetings WHERE id = ?1",
                    params![meeting_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or_else(|| AppError::NotFound(format!("Meeting {meeting_id} not found")))?;

            if !current_notes.trim().is_empty() {
                let latest: Option<String> = conn
                    .query_row(
                        "SELECT content FROM meeting_note_revisions
                         WHERE meeting_id = ?1
                         ORDER BY created_at DESC, rowid DESC
                         LIMIT 1",
                        params![meeting_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if latest.as_deref() != Some(current_notes.as_str()) {
                    let snap_id = Uuid::new_v4().to_string();
                    conn.execute(
                        "INSERT INTO meeting_note_revisions (id, meeting_id, content, template_id, source, created_at)
                         VALUES (?1, ?2, ?3, ?4, 'before_restore', ?5)",
                        params![snap_id, meeting_id, current_notes, current_tpl, now],
                    )?;
                    conn.execute(
                        "DELETE FROM meeting_note_revisions
                         WHERE meeting_id = ?1
                           AND id NOT IN (
                             SELECT id FROM meeting_note_revisions
                             WHERE meeting_id = ?1
                             ORDER BY created_at DESC, rowid DESC
                             LIMIT ?2
                           )",
                        params![meeting_id, MAX_REVISIONS_PER_MEETING],
                    )?;
                }
            }

            let tpl_exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM templates WHERE id = ?1)",
                    params![rev.template_id],
                    |r| r.get::<_, i64>(0),
                )
                .map(|v| v != 0)?;

            if tpl_exists {
                conn.execute(
                    "UPDATE meetings SET enhanced_notes = ?1, template_id = ?2, updated_at = ?3 WHERE id = ?4",
                    params![rev.content, rev.template_id, now, meeting_id],
                )?;
            } else {
                conn.execute(
                    "UPDATE meetings SET enhanced_notes = ?1, updated_at = ?2 WHERE id = ?3",
                    params![rev.content, now, meeting_id],
                )?;
            }
            rebuild_fts_conn(conn, meeting_id)?;
            Ok(())
        })?;
        self.get_meeting(meeting_id)
    }
}
