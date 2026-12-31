use super::Database;
use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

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
pub struct ActionItemWithMeeting {
    pub id: String,
    pub meeting_id: String,
    pub meeting_title: String,
    pub meeting_created_at: String,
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

fn action_item_with_meeting_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<ActionItemWithMeeting> {
    Ok(ActionItemWithMeeting {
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
        meeting_title: row.get(11)?,
        meeting_created_at: row.get(12)?,
    })
}

pub(super) fn list_action_items_conn(
    conn: &Connection,
    meeting_id: &str,
) -> AppResult<Vec<ActionItem>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ACTION_ITEM_COLUMNS} FROM action_items WHERE meeting_id = ?1 {ACTION_ITEM_ORDER}"
    ))?;
    let rows = stmt.query_map(params![meeting_id], action_item_from_row)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

impl Database {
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
        let mut stmt =
            conn.prepare("SELECT speaker_key, display_name FROM speakers WHERE meeting_id = ?1")?;
        let rows = stmt.query_map(params![meeting_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let speakers: Vec<(String, String)> = rows.collect::<Result<Vec<_>, _>>()?;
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
        self.with_read(|conn| {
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
        })
    }

    pub fn list_action_items_with_meetings(
        &self,
        status: Option<&str>,
    ) -> AppResult<Vec<ActionItemWithMeeting>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT ai.id, ai.meeting_id, ai.title, ai.owner_speaker_key, ai.owner_name,
                        ai.due_date, ai.status, ai.evidence_start_ms, ai.source,
                        ai.created_at, ai.updated_at, m.title, m.created_at
                 FROM action_items ai
                 JOIN meetings m ON m.id = ai.meeting_id
                 ORDER BY CASE WHEN ai.status = 'open' THEN 0 WHEN ai.status = 'done' THEN 1 ELSE 2 END,
                          ai.due_date IS NULL, ai.due_date ASC, ai.created_at DESC",
            )?;
            let rows = stmt.query_map([], action_item_with_meeting_from_row)?;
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
        })
    }

    pub fn get_action_item(&self, id: &str) -> AppResult<ActionItem> {
        self.with_read(|conn| {
            conn.query_row(
                &format!("SELECT {ACTION_ITEM_COLUMNS} FROM action_items WHERE id = ?1"),
                params![id],
                action_item_from_row,
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("Action item {id} not found")))
        })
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
        let id = self.with_write(|conn| {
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
                Some(name) => Self::resolve_owner_speaker_key(conn, &input.meeting_id, name)?,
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
            Ok(id)
        })?;
        self.get_action_item(&id)
    }

    pub fn update_action_item(&self, id: &str, patch: &ActionItemPatch) -> AppResult<ActionItem> {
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
                Some(raw) if !raw.trim().is_empty() => Some(Self::validate_due_date(raw)?),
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
        self.with_write(|conn| {
            item.owner_speaker_key = match item.owner_name.as_deref() {
                Some(name) => Self::resolve_owner_speaker_key(conn, &item.meeting_id, name)?,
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
            Ok(())
        })?;
        self.get_action_item(id)
    }

    pub fn delete_action_item(&self, id: &str) -> AppResult<bool> {
        self.with_write(|conn| {
            let changed = conn.execute("DELETE FROM action_items WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
    }

    pub fn count_open_overdue_action_items(&self) -> AppResult<i64> {
        self.with_read(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM action_items WHERE status = 'open' AND due_date IS NOT NULL AND due_date < date('now', 'localtime')",
                [],
                |row| row.get(0),
            )?;
            Ok(count)
        })
    }

    /// Returns `(due_today_count, overdue_count)` for open action items relative to `today_iso` (`YYYY-MM-DD`).
    pub fn count_open_due_summary(&self, today_iso: &str) -> AppResult<(i64, i64)> {
        self.with_read(|conn| {
            let due_today: i64 = conn.query_row(
                "SELECT COUNT(*) FROM action_items WHERE status = 'open' AND due_date = ?1",
                params![today_iso],
                |row| row.get(0),
            )?;
            let overdue: i64 = conn.query_row(
                "SELECT COUNT(*) FROM action_items WHERE status = 'open' AND due_date IS NOT NULL AND due_date < ?1",
                params![today_iso],
                |row| row.get(0),
            )?;
            Ok((due_today, overdue))
        })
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
        self.with_write(|conn| {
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
        })
    }
}
