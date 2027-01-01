use super::Database;
use crate::error::AppResult;
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingBookmark {
    pub id: String,
    pub meeting_id: String,
    pub timestamp_ms: i64,
    pub label: String,
    pub created_at: String,
}

pub(super) fn list_bookmarks_conn(
    conn: &Connection,
    meeting_id: &str,
) -> AppResult<Vec<MeetingBookmark>> {
    let mut stmt = conn.prepare(
        "SELECT id, meeting_id, timestamp_ms, label, created_at
         FROM meeting_bookmarks WHERE meeting_id = ?1 ORDER BY timestamp_ms ASC, created_at ASC",
    )?;
    let rows = stmt.query_map(params![meeting_id], |r| {
        Ok(MeetingBookmark {
            id: r.get(0)?,
            meeting_id: r.get(1)?,
            timestamp_ms: r.get(2)?,
            label: r.get(3)?,
            created_at: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

impl Database {
    pub fn list_bookmarks(&self, meeting_id: &str) -> AppResult<Vec<MeetingBookmark>> {
        self.with_read(|conn| list_bookmarks_conn(conn, meeting_id))
    }

    pub fn add_bookmark(
        &self,
        meeting_id: &str,
        timestamp_ms: i64,
        label: Option<&str>,
    ) -> AppResult<MeetingBookmark> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let clean_ms = timestamp_ms.max(0);
        let clean_label = label.unwrap_or("").trim().to_string();
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO meeting_bookmarks (id, meeting_id, timestamp_ms, label, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, meeting_id, clean_ms, clean_label, now],
            )?;
            Ok(MeetingBookmark {
                id,
                meeting_id: meeting_id.to_string(),
                timestamp_ms: clean_ms,
                label: clean_label,
                created_at: now,
            })
        })
    }

    pub fn update_bookmark(&self, id: &str, label: &str) -> AppResult<MeetingBookmark> {
        let clean_label: String = label.trim().chars().take(160).collect();
        self.with_write(|conn| {
            let changed = conn.execute(
                "UPDATE meeting_bookmarks SET label = ?1 WHERE id = ?2",
                params![clean_label, id],
            )?;
            if changed == 0 {
                return Err(crate::error::AppError::NotFound(format!(
                    "Bookmark {id} not found"
                )));
            }
            let updated = conn.query_row(
                "SELECT id, meeting_id, timestamp_ms, label, created_at
                 FROM meeting_bookmarks WHERE id = ?1",
                params![id],
                |r| {
                    Ok(MeetingBookmark {
                        id: r.get(0)?,
                        meeting_id: r.get(1)?,
                        timestamp_ms: r.get(2)?,
                        label: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                },
            )?;
            Ok(updated)
        })
    }

    pub fn delete_bookmark(&self, id: &str) -> AppResult<bool> {
        self.with_write(|conn| {
            let changed =
                conn.execute("DELETE FROM meeting_bookmarks WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
    }
}
