use super::meetings::normalize_tags;
use super::Database;
use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

fn normalized_target_destination(kind: &str, config: &serde_json::Value) -> String {
    match kind {
        "notion" => {
            let raw = config
                .get("targetId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            crate::sync::notion::extract_notion_id(raw).unwrap_or_else(|| raw.to_ascii_lowercase())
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

impl Database {
    pub fn list_sync_targets(&self) -> AppResult<Vec<SyncTarget>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, kind, name, enabled, auto_sync, filter_tags, config_json, created_at, updated_at
                 FROM sync_targets
                 ORDER BY created_at ASC",
            )?;
            let rows = stmt.query_map([], map_sync_target)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn get_sync_target(&self, id: &str) -> AppResult<SyncTarget> {
        self.with_read(|conn| {
            conn.query_row(
                "SELECT id, kind, name, enabled, auto_sync, filter_tags, config_json, created_at, updated_at
                 FROM sync_targets WHERE id = ?1",
                params![id],
                map_sync_target,
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("Sync target '{id}' not found")))
        })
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
                || normalized_target_destination(&prev.kind, &prev.config)
                    != normalized_target_destination(&kind, &input.config)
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

        self.with_write(|conn| {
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
            if destination_changed {
                conn.execute(
                    "DELETE FROM meeting_sync_states WHERE target_id = ?1",
                    params![tid],
                )?;
            }
            Ok(())
        })?;

        self.get_sync_target(&tid)
    }

    pub fn list_syncable_meeting_ids(&self) -> AppResult<Vec<String>> {
        self.with_read(|conn| {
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
        })
    }

    pub fn clear_meeting_sync_states_for_target(&self, target_id: &str) -> AppResult<()> {
        self.with_write(|conn| {
            conn.execute(
                "DELETE FROM meeting_sync_states WHERE target_id = ?1",
                params![target_id],
            )?;
            Ok(())
        })
    }

    pub fn delete_sync_target(&self, id: &str) -> AppResult<()> {
        self.with_write(|conn| {
            {
                conn.execute("DELETE FROM sync_targets WHERE id = ?1", params![id])?;
            }
            let _ = crate::security::set_api_key(&sync_secret_slot(id), "");
            Ok(())
        })
    }

    pub fn list_meeting_sync_states(&self, meeting_id: &str) -> AppResult<Vec<MeetingSyncState>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT s.meeting_id, s.target_id, t.name, t.kind, s.status, s.remote_id, s.remote_url,
                        s.content_hash, s.last_synced_at, s.last_error, s.retry_count, s.next_retry_at, s.updated_at
                 FROM meeting_sync_states s
                 INNER JOIN sync_targets t ON t.id = s.target_id
                 WHERE s.meeting_id = ?1
                 ORDER BY t.created_at ASC",
            )?;
            let rows = stmt.query_map(params![meeting_id], map_meeting_sync_state)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn get_meeting_sync_state(
        &self,
        meeting_id: &str,
        target_id: &str,
    ) -> AppResult<Option<MeetingSyncState>> {
        self.with_read(|conn| {
            conn.query_row(
                "SELECT s.meeting_id, s.target_id, t.name, t.kind, s.status, s.remote_id, s.remote_url,
                        s.content_hash, s.last_synced_at, s.last_error, s.retry_count, s.next_retry_at, s.updated_at
                 FROM meeting_sync_states s
                 INNER JOIN sync_targets t ON t.id = s.target_id
                 WHERE s.meeting_id = ?1 AND s.target_id = ?2",
                params![meeting_id, target_id],
                map_meeting_sync_state,
            )
            .optional()
            .map_err(Into::into)
        })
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
        self.with_write(|conn| {
            let now = Utc::now().to_rfc3339();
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
            Ok(())
        })?;
        self.get_meeting_sync_state(meeting_id, target_id)?
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "Sync state missing for meeting '{meeting_id}' and target '{target_id}'"
                ))
            })
    }

    pub fn list_due_retry_sync_states(
        &self,
        now_rfc3339: &str,
    ) -> AppResult<Vec<(String, String)>> {
        self.with_read(|conn| {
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
        })
    }

    pub fn reset_interrupted_syncing_states(&self) -> AppResult<()> {
        self.with_write(|conn| {
            conn.execute(
                "UPDATE meeting_sync_states
                 SET status = 'pending', next_retry_at = NULL
                 WHERE status = 'syncing'",
                [],
            )?;
            Ok(())
        })
    }
}
