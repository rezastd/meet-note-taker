pub mod notion;
pub mod notion_blocks;
pub mod webhook;

use crate::db::{
    sync_secret_slot, ActionItem, Database, MeetingDetail, MeetingSyncState, SyncTarget,
};
use crate::error::{AppError, AppResult};
use crate::export::format_duration;
use crate::security::{enforce_network_policy, get_api_key};
use chrono::{Duration as ChronoDuration, Utc};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};

const MAX_RETRY_ATTEMPTS: i64 = 5;

#[derive(Debug, Clone)]
pub struct SyncPayload {
    pub meeting_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub duration_secs: i64,
    pub duration_formatted: String,
    pub template_id: String,
    pub template_name: String,
    pub tags: Vec<String>,
    pub speakers: Vec<String>,
    pub enhanced_notes: String,
    pub action_items_markdown: String,
    pub action_items: Vec<ActionItem>,
}

#[derive(Debug, Clone)]
pub struct SyncOutcome {
    pub remote_id: Option<String>,
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SyncAttemptError {
    pub message: String,
    pub retryable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotionSearchTarget {
    pub id: String,
    pub target_type: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTestResult {
    pub ok: bool,
    pub message: String,
    pub target_type: Option<String>,
    pub target_title: Option<String>,
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSyncUpdatedPayload {
    pub meeting_id: String,
    pub target_id: String,
    pub state: Option<MeetingSyncState>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBatchSummary {
    pub total: usize,
    pub synced: usize,
    pub already_up_to_date: usize,
    pub skipped: usize,
    pub failed: usize,
    pub first_error: Option<String>,
}

pub fn target_matches_meeting_tags(filter_tags: &[String], meeting_tags: &[String]) -> bool {
    if filter_tags.is_empty() {
        return true;
    }
    filter_tags.iter().any(|ft| {
        let f = ft.trim().to_ascii_lowercase();
        !f.is_empty()
            && meeting_tags
                .iter()
                .any(|mt| mt.trim().to_ascii_lowercase() == f)
    })
}

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

pub fn compute_content_hash(payload: &SyncPayload, target: &SyncTarget) -> String {
    let mut h1: u64 = 14695981039346656037;
    let mut h2: u64 = 7809847782465536322;

    let parts = [
        payload.title.as_str(),
        payload.created_at.as_str(),
        &payload.duration_secs.to_string(),
        &payload.tags.join("|"),
        &payload.speakers.join("|"),
        payload.template_name.as_str(),
        payload.enhanced_notes.as_str(),
        payload.action_items_markdown.as_str(),
        target.kind.as_str(),
        &target.config.to_string(),
    ];

    for p in parts {
        h1 = fnv1a_update(h1, p.as_bytes());
        h1 = fnv1a_update(h1, b"\x1f");
        h2 = fnv1a_update(h2 ^ 0x9e3779b97f4a7c15, p.as_bytes());
        h2 = fnv1a_update(h2, b"\x1e");
    }

    format!("{h1:016x}{h2:016x}")
}

fn build_sync_payload(db: &Database, meeting: &MeetingDetail) -> SyncPayload {
    let template_name = db
        .get_template(&meeting.template_id)
        .map(|t| t.name)
        .unwrap_or_else(|_| meeting.template_id.clone());
    let speakers: Vec<String> = meeting
        .speakers
        .iter()
        .map(|s| s.display_name.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    SyncPayload {
        meeting_id: meeting.id.clone(),
        title: meeting.title.clone(),
        created_at: meeting.created_at.clone(),
        updated_at: meeting.updated_at.clone(),
        duration_secs: meeting.duration_secs,
        duration_formatted: format_duration(meeting.duration_secs),
        template_id: meeting.template_id.clone(),
        template_name,
        tags: meeting.tags.clone(),
        speakers,
        enhanced_notes: meeting.enhanced_notes.clone(),
        action_items_markdown: crate::export::render_action_items_checklist(&meeting.action_items),
        action_items: meeting.action_items.clone(),
    }
}

fn retry_backoff_secs(retry_count: i64) -> i64 {
    match retry_count {
        1 => 30,
        2 => 120,
        3 => 600,
        4 => 1800,
        _ => 3600,
    }
}

pub fn destination_endpoint_for_policy(target: &SyncTarget) -> Option<String> {
    match target.kind.as_str() {
        "notion" => Some("https://api.notion.com/v1".to_string()),
        "webhook" => target
            .config
            .get("url")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        _ => None,
    }
}

pub fn check_sync_network_policy(target: &SyncTarget, strict_local: bool) -> AppResult<()> {
    if let Some(url) = destination_endpoint_for_policy(target) {
        enforce_network_policy(&url, strict_local)?;
    }
    Ok(())
}

pub struct SyncManager {
    debounces: Mutex<HashMap<String, JoinHandle<()>>>,
    in_flight: Mutex<HashSet<(String, String)>>,
}

impl Default for SyncManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncManager {
    pub fn new() -> Self {
        Self {
            debounces: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashSet::new()),
        }
    }

    pub fn schedule_auto_sync(
        self: &Arc<Self>,
        app: AppHandle,
        db: Arc<Database>,
        meeting_id: String,
        debounce_ms: u64,
    ) {
        let mut guard = self.debounces.lock().unwrap();
        if let Some(prev) = guard.remove(&meeting_id) {
            prev.abort();
        }
        let manager = Arc::clone(self);
        let mid = meeting_id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            if debounce_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(debounce_ms)).await;
            }
            manager.debounces.lock().unwrap().remove(&mid);
            manager.sync_meeting_auto(&app, &db, &mid).await;
        });
        guard.insert(meeting_id, handle);
    }

    pub async fn sync_meeting_auto(
        self: &Arc<Self>,
        app: &AppHandle,
        db: &Database,
        meeting_id: &str,
    ) {
        self.sync_meeting_auto_with(Some(app), db, meeting_id).await;
    }

    async fn sync_meeting_auto_with(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        db: &Database,
        meeting_id: &str,
    ) {
        let Ok(meeting) = db.get_meeting(meeting_id) else {
            return;
        };
        // Recording is allowed: live notes update mid-meeting and sync as they
        // land (DESIGN.md §10, Q1-C/Q3). Toggle, tag filter, local-only, and
        // content-hash dedup gates still apply in sync_meeting_to_target_inner.
        if meeting.enhanced_notes.trim().is_empty() {
            return;
        }
        let Ok(targets) = db.list_sync_targets() else {
            return;
        };
        for target in targets {
            if !target.enabled || !target.auto_sync {
                continue;
            }
            if !target_matches_meeting_tags(&target.filter_tags, &meeting.tags) {
                continue;
            }
            let _ = self
                .sync_meeting_to_target_with(app, db, meeting_id, &target.id, false)
                .await;
        }
    }

    pub async fn sync_meeting_now(
        self: &Arc<Self>,
        app: &AppHandle,
        db: &Database,
        meeting_id: &str,
        target_id: Option<&str>,
    ) -> AppResult<Vec<MeetingSyncState>> {
        let meeting = db.get_meeting(meeting_id)?;
        if meeting.enhanced_notes.trim().is_empty() {
            let msg = if meeting.status == "recording" {
                "Wait for live notes or finish recording and generate enhanced notes before syncing."
            } else {
                "Generate enhanced notes first before syncing."
            };
            return Err(AppError::InvalidState(msg.into()));
        }

        if let Some(tid) = target_id {
            let target = db.get_sync_target(tid)?;
            if !target.enabled {
                return Err(AppError::InvalidState(format!(
                    "Sync destination \"{}\" is disabled.",
                    target.name
                )));
            }
            self.sync_meeting_to_target(app, db, meeting_id, tid, true)
                .await?;
        } else {
            let targets = db.list_sync_targets()?;
            let matching: Vec<SyncTarget> = targets
                .into_iter()
                .filter(|t| t.enabled && target_matches_meeting_tags(&t.filter_tags, &meeting.tags))
                .collect();
            if matching.is_empty() {
                return Err(AppError::InvalidState(
                    "No enabled sync destinations match this meeting's tags.".into(),
                ));
            }
            for target in matching {
                let _ = self
                    .sync_meeting_to_target(app, db, meeting_id, &target.id, true)
                    .await;
            }
        }

        db.list_meeting_sync_states(meeting_id)
    }

    pub async fn sync_all_meetings_for_target(
        self: &Arc<Self>,
        app: &AppHandle,
        db: &Database,
        target_id: &str,
        force: bool,
    ) -> AppResult<SyncBatchSummary> {
        let target = db.get_sync_target(target_id)?;
        if !target.enabled {
            return Err(AppError::InvalidState(format!(
                "Sync destination \"{}\" is disabled.",
                target.name
            )));
        }

        let ids = db.list_syncable_meeting_ids()?;
        let mut summary = SyncBatchSummary {
            total: 0,
            synced: 0,
            already_up_to_date: 0,
            skipped: 0,
            failed: 0,
            first_error: None,
        };

        for meeting_id in ids {
            let Ok(meeting) = db.get_meeting(&meeting_id) else {
                continue;
            };
            if !target_matches_meeting_tags(&target.filter_tags, &meeting.tags) {
                continue;
            }
            summary.total += 1;

            if !force {
                let payload = build_sync_payload(db, &meeting);
                let hash = compute_content_hash(&payload, &target);
                if let Ok(Some(existing)) = db.get_meeting_sync_state(&meeting_id, target_id) {
                    if existing.status == "synced"
                        && existing.content_hash.as_deref() == Some(hash.as_str())
                    {
                        summary.already_up_to_date += 1;
                        continue;
                    }
                }
            }

            match self
                .sync_meeting_to_target(app, db, &meeting_id, target_id, force)
                .await
            {
                Ok(Some(st)) => match st.status.as_str() {
                    "synced" => summary.synced += 1,
                    "skipped_local" => summary.skipped += 1,
                    "error" => {
                        summary.failed += 1;
                        if summary.first_error.is_none() {
                            summary.first_error = st.last_error;
                        }
                    }
                    _ => {}
                },
                Ok(None) => {}
                Err(e) => {
                    summary.failed += 1;
                    if summary.first_error.is_none() {
                        summary.first_error = Some(e.to_string());
                    }
                }
            }
        }

        Ok(summary)
    }

    pub async fn sync_meeting_to_target(
        self: &Arc<Self>,
        app: &AppHandle,
        db: &Database,
        meeting_id: &str,
        target_id: &str,
        force: bool,
    ) -> AppResult<Option<MeetingSyncState>> {
        self.sync_meeting_to_target_with(Some(app), db, meeting_id, target_id, force)
            .await
    }

    async fn sync_meeting_to_target_with(
        self: &Arc<Self>,
        app: Option<&AppHandle>,
        db: &Database,
        meeting_id: &str,
        target_id: &str,
        force: bool,
    ) -> AppResult<Option<MeetingSyncState>> {
        let key = (meeting_id.to_string(), target_id.to_string());
        {
            let mut guard = self.in_flight.lock().unwrap();
            if guard.contains(&key) {
                return db.get_meeting_sync_state(meeting_id, target_id);
            }
            guard.insert(key.clone());
        }

        let res = self
            .sync_meeting_to_target_inner(app, db, meeting_id, target_id, force)
            .await;

        self.in_flight.lock().unwrap().remove(&key);
        res
    }

    async fn sync_meeting_to_target_inner(
        &self,
        app: Option<&AppHandle>,
        db: &Database,
        meeting_id: &str,
        target_id: &str,
        force: bool,
    ) -> AppResult<Option<MeetingSyncState>> {
        let meeting = db.get_meeting(meeting_id)?;
        // No recording-state refusal: live notes sync mid-meeting on the auto
        // path (DESIGN.md §10). `force` only bypasses content-hash dedup.
        if meeting.enhanced_notes.trim().is_empty() {
            return Ok(None);
        }

        let target = db.get_sync_target(target_id)?;
        if !target.enabled {
            return Ok(None);
        }

        let settings = db.get_settings()?;
        let strict_local = settings.strict_local_only || meeting.local_only;
        let payload = build_sync_payload(db, &meeting);
        let content_hash = compute_content_hash(&payload, &target);
        let existing = db.get_meeting_sync_state(meeting_id, target_id)?;

        if !force {
            if let Some(ref st) = existing {
                if st.status == "synced"
                    && st.content_hash.as_deref() == Some(content_hash.as_str())
                {
                    return Ok(Some(st.clone()));
                }
            }
        }

        if let Err(policy_err) = check_sync_network_policy(&target, strict_local) {
            let reason = if meeting.local_only {
                "Skipped: meeting is marked Local-Only.".to_string()
            } else {
                policy_err.to_string()
            };
            let state = db.upsert_meeting_sync_state(
                meeting_id,
                target_id,
                "skipped_local",
                None,
                None,
                Some(&content_hash),
                None,
                Some(&reason),
                0,
                None,
            )?;
            emit_sync_updated(app, meeting_id, target_id, Some(state.clone()));
            return Ok(Some(state));
        }

        let prev_remote_id = existing.as_ref().and_then(|s| s.remote_id.clone());
        let prev_retry_count = existing.as_ref().map(|s| s.retry_count).unwrap_or(0);

        let syncing_state = db.upsert_meeting_sync_state(
            meeting_id,
            target_id,
            "syncing",
            None,
            None,
            Some(&content_hash),
            None,
            None,
            prev_retry_count,
            None,
        )?;
        emit_sync_updated(app, meeting_id, target_id, Some(syncing_state));

        let outcome_res = match get_api_key(&sync_secret_slot(target_id)) {
            Err(e) => Err(SyncAttemptError {
                message: format!("Keychain error reading sync credentials: {e}"),
                retryable: false,
            }),
            Ok(secret) => match target.kind.as_str() {
                "notion" => {
                    let token = secret.unwrap_or_default();
                    notion::sync_meeting(
                        &token,
                        &target.config,
                        &payload,
                        prev_remote_id.as_deref(),
                        strict_local,
                    )
                    .await
                }
                "webhook" => {
                    let is_update = prev_remote_id.is_some()
                        || existing
                            .as_ref()
                            .and_then(|s| s.last_synced_at.as_ref())
                            .is_some();
                    webhook::sync_meeting(
                        &target.config,
                        secret.as_deref(),
                        &payload,
                        is_update,
                        strict_local,
                    )
                    .await
                }
                other => Err(SyncAttemptError {
                    message: format!("Unsupported sync target kind '{other}'"),
                    retryable: false,
                }),
            },
        };

        match outcome_res {
            Ok(outcome) => {
                let now = Utc::now().to_rfc3339();
                let state = db.upsert_meeting_sync_state(
                    meeting_id,
                    target_id,
                    "synced",
                    outcome.remote_id.as_deref(),
                    outcome.remote_url.as_deref(),
                    Some(&content_hash),
                    Some(&now),
                    None,
                    0,
                    None,
                )?;
                emit_sync_updated(app, meeting_id, target_id, Some(state.clone()));
                Ok(Some(state))
            }
            Err(err) => {
                let next_count = if err.retryable {
                    prev_retry_count.saturating_add(1)
                } else {
                    MAX_RETRY_ATTEMPTS
                };
                let next_retry_at = if err.retryable && next_count < MAX_RETRY_ATTEMPTS {
                    Some(
                        (Utc::now() + ChronoDuration::seconds(retry_backoff_secs(next_count)))
                            .to_rfc3339(),
                    )
                } else {
                    None
                };
                let state = db.upsert_meeting_sync_state(
                    meeting_id,
                    target_id,
                    "error",
                    None,
                    None,
                    Some(&content_hash),
                    None,
                    Some(&err.message),
                    next_count,
                    next_retry_at.as_deref(),
                )?;
                emit_sync_updated(app, meeting_id, target_id, Some(state.clone()));
                Ok(Some(state))
            }
        }
    }
}

fn emit_sync_updated(
    app: Option<&AppHandle>,
    meeting_id: &str,
    target_id: &str,
    state: Option<MeetingSyncState>,
) {
    if let Some(app) = app {
        let _ = app.emit(
            "meeting-sync-updated",
            MeetingSyncUpdatedPayload {
                meeting_id: meeting_id.to_string(),
                target_id: target_id.to_string(),
                state,
            },
        );
    }
}

pub fn spawn_retry_worker(app: AppHandle, db: Arc<Database>, sync_manager: Arc<SyncManager>) {
    let _ = db.reset_interrupted_syncing_states();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        loop {
            let now = Utc::now().to_rfc3339();
            if let Ok(due) = db.list_due_retry_sync_states(&now) {
                for (meeting_id, target_id) in due {
                    let _ = sync_manager
                        .sync_meeting_to_target(&app, &db, &meeting_id, &target_id, false)
                        .await;
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
    });
}

pub async fn test_sync_target_connection(
    db: &Database,
    kind: &str,
    target_id: Option<&str>,
    config: &Value,
    secret_override: Option<&str>,
) -> AppResult<SyncTestResult> {
    let settings = db.get_settings()?;
    let secret = match secret_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Some(s.to_string()),
        None => match target_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => get_api_key(&sync_secret_slot(id))?,
            None => None,
        },
    };

    match kind.trim().to_ascii_lowercase().as_str() {
        "notion" => {
            let token = secret.unwrap_or_default();
            let raw_target = config.get("targetId").and_then(|v| v.as_str());
            notion::test_connection(&token, raw_target, settings.strict_local_only).await
        }
        "webhook" => {
            webhook::test_connection(config, secret.as_deref(), settings.strict_local_only).await
        }
        other => Err(AppError::InvalidState(format!(
            "Unsupported sync target kind '{other}'"
        ))),
    }
}

pub async fn search_notion_targets_for_ui(
    db: &Database,
    target_id: Option<&str>,
    token_override: Option<&str>,
    query: Option<&str>,
) -> AppResult<Vec<NotionSearchTarget>> {
    let settings = db.get_settings()?;
    let token = match token_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => t.to_string(),
        None => match target_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => get_api_key(&sync_secret_slot(id))?.unwrap_or_default(),
            None => String::new(),
        },
    };
    notion::search_targets(&token, query, settings.strict_local_only).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tag_filter_matches_empty_or_intersecting_case_insensitively() {
        assert!(target_matches_meeting_tags(&[], &[]));
        assert!(target_matches_meeting_tags(&[], &["eng".into()]));
        assert!(target_matches_meeting_tags(
            &["Engineering".into(), "roadmap".into()],
            &["design".into(), "engineering".into()]
        ));
        assert!(!target_matches_meeting_tags(
            &["sales".into()],
            &["engineering".into()]
        ));
    }

    #[test]
    fn local_only_blocks_notion_and_external_webhook_but_allows_loopback_webhook() {
        let notion_target = SyncTarget {
            id: "n1".into(),
            kind: "notion".into(),
            name: "Notion".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: json!({ "targetId": "1234" }),
            has_secret: true,
            created_at: "".into(),
            updated_at: "".into(),
        };
        assert!(check_sync_network_policy(&notion_target, true).is_err());
        assert!(check_sync_network_policy(&notion_target, false).is_ok());

        let local_n8n = SyncTarget {
            id: "w1".into(),
            kind: "webhook".into(),
            name: "Local n8n".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: json!({ "url": "http://localhost:5678/webhook/folio" }),
            has_secret: false,
            created_at: "".into(),
            updated_at: "".into(),
        };
        assert!(check_sync_network_policy(&local_n8n, true).is_ok());

        let cloud_webhook = SyncTarget {
            id: "w2".into(),
            kind: "webhook".into(),
            name: "Zapier".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: json!({ "url": "https://hooks.zapier.com/hooks/catch/1/2" }),
            has_secret: false,
            created_at: "".into(),
            updated_at: "".into(),
        };
        assert!(check_sync_network_policy(&cloud_webhook, true).is_err());
        assert!(check_sync_network_policy(&cloud_webhook, false).is_ok());
    }

    fn recording_meeting_with_notes(db: &Database, local_only: bool) -> MeetingDetail {
        let m = db
            .create_meeting(
                Some("Live Meeting".into()),
                "live",
                local_only,
                None,
                None,
                None,
            )
            .unwrap();
        db.update_meeting_fields(
            &m.id,
            None,
            None,
            Some("# Live notes".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        db.set_meeting_audio_and_status(&m.id, None, Some(60), "recording")
            .unwrap();
        db.get_meeting(&m.id).unwrap()
    }

    fn notion_target(db: &Database, auto_sync: bool, filter_tags: Vec<String>) -> SyncTarget {
        db.upsert_sync_target(crate::db::SyncTargetInput {
            id: None,
            kind: "notion".into(),
            name: "Notion".into(),
            enabled: true,
            auto_sync,
            filter_tags,
            config: json!({ "targetId": "12345678-90ab-cdef-1234-567890abcdef" }),
            secret: None,
            clear_secret: None,
        })
        .unwrap()
    }

    #[tokio::test]
    async fn auto_sync_during_recording_reaches_policy_gate_for_local_only_meeting() {
        // Proves the recording-state refusal is gone on the auto path: the
        // local-only meeting gets a skipped_local state instead of silence.
        let db = Database::open_in_memory().unwrap();
        let m = recording_meeting_with_notes(&db, true);
        let target = notion_target(&db, true, vec![]);
        let sm = Arc::new(SyncManager::new());

        sm.sync_meeting_auto_with(None, &db, &m.id).await;

        let state = db
            .get_meeting_sync_state(&m.id, &target.id)
            .unwrap()
            .expect("recording auto-sync should reach the network-policy gate");
        assert_eq!(state.status, "skipped_local");
    }

    #[tokio::test]
    async fn auto_sync_during_recording_dedups_unchanged_notes() {
        // Unchanged content must short-circuit on the hash before any network
        // call, including while recording.
        let db = Database::open_in_memory().unwrap();
        let m = recording_meeting_with_notes(&db, false);
        let target = notion_target(&db, true, vec![]);
        let fresh_target = db.get_sync_target(&target.id).unwrap();
        let payload = build_sync_payload(&db, &m);
        let hash = compute_content_hash(&payload, &fresh_target);
        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "synced",
            Some("page-1"),
            Some("https://notion.so/page-1"),
            Some(&hash),
            Some("2026-01-01T00:00:00Z"),
            None,
            0,
            None,
        )
        .unwrap();

        let sm = Arc::new(SyncManager::new());
        let result = sm
            .sync_meeting_to_target_with(None, &db, &m.id, &target.id, false)
            .await
            .unwrap()
            .expect("dedup should return the existing synced state");

        assert_eq!(result.status, "synced");
        assert_eq!(result.remote_id.as_deref(), Some("page-1"));
    }

    #[tokio::test]
    async fn auto_sync_during_recording_skips_toggle_off_tag_mismatch_and_empty_notes() {
        let db = Database::open_in_memory().unwrap();
        let m = recording_meeting_with_notes(&db, false);
        let off = notion_target(&db, false, vec![]);
        let tagged = notion_target(&db, true, vec!["sales".into()]);
        let sm = Arc::new(SyncManager::new());

        sm.sync_meeting_auto_with(None, &db, &m.id).await;

        assert!(db.get_meeting_sync_state(&m.id, &off.id).unwrap().is_none());
        assert!(db
            .get_meeting_sync_state(&m.id, &tagged.id)
            .unwrap()
            .is_none());

        // No enhanced notes yet -> nothing to sync, recording or not.
        let empty = db
            .create_meeting(Some("Empty".into()), "live", false, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(&empty.id, None, Some(60), "recording")
            .unwrap();
        let on = notion_target(&db, true, vec![]);
        sm.sync_meeting_auto_with(None, &db, &empty.id).await;
        assert!(db
            .get_meeting_sync_state(&empty.id, &on.id)
            .unwrap()
            .is_none());
    }
}
