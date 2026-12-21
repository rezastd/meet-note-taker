use crate::db::{AppSettings, Database, MeetingDetail};
use crate::error::AppError;
use crate::llm::client::stream_chat_completion_cancelable;
use crate::llm::prompts::build_live_update_messages;
use crate::sync::SyncManager;
use crate::ConfigRevisions;
use chrono::Utc;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{oneshot, watch};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveNotesStatusPayload {
    pub meeting_id: String,
    pub status: String, // "idle" | "updating" | "updated" | "paused" | "error"
    pub updated_at: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveNotesUpdatedPayload {
    pub meeting_id: String,
    pub enhanced_notes: String,
    pub updated_at: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LiveLlmKey {
    llm_provider: String,
    llm_base_url: String,
    llm_model: String,
    strict_local: bool,
    template_id: String,
    summary_language: String,
    llm_api_key_rev: u64,
}

impl LiveLlmKey {
    fn from_state(settings: &AppSettings, meeting: &MeetingDetail, revs: ConfigRevisions) -> Self {
        Self {
            llm_provider: settings.llm_provider.clone(),
            llm_base_url: settings.llm_base_url.clone(),
            llm_model: settings.llm_model.clone(),
            strict_local: settings.strict_local_only || meeting.local_only,
            template_id: meeting.template_id.clone(),
            summary_language: meeting.summary_language.clone(),
            llm_api_key_rev: revs.llm_api_key,
        }
    }
}

/// Periodically synthesizes live transcript + rough notes into rolling enhanced notes
/// while recording is active (default every 60 seconds), pausing if recording is paused
/// or if the user manually edits the Enhanced notes pane.
pub fn spawn_live_notes_worker(
    app: AppHandle,
    db: Arc<Database>,
    sync_manager: Arc<SyncManager>,
    meeting_id: String,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    mut config_rx: watch::Receiver<ConfigRevisions>,
) {
    tauri::async_runtime::spawn(async move {
        let mut last_run = Instant::now();
        let mut force_immediate = false;
        let mut last_fingerprint: Option<(usize, usize)> = None;
        let mut last_llm_key: Option<LiveLlmKey> = None;
        let mut prev_llm_key: Option<LiveLlmKey> = None;
        let mut prev_enabled: Option<bool> = None;
        let mut last_written_notes: Option<String> = None;

        if let Ok(initial) = db.get_meeting(&meeting_id) {
            if !initial.enhanced_notes.trim().is_empty() {
                last_written_notes = Some(initial.enhanced_notes.clone());
                last_fingerprint = Some((
                    initial.segments.len(),
                    initial.manual_notes.trim().len(),
                ));
                if let Ok(settings) = db.get_settings() {
                    let revs = *config_rx.borrow_and_update();
                    let key = LiveLlmKey::from_state(&settings, &initial, revs);
                    last_llm_key = Some(key.clone());
                    prev_llm_key = Some(key);
                    prev_enabled = Some(settings.live_notes_enabled);
                }
            }
        }

        while !stop_flag.load(Ordering::Relaxed) {
            if !force_immediate {
                tokio::select! {
                    biased;
                    changed = config_rx.changed() => {
                        if changed.is_ok() {
                            let _ = config_rx.borrow_and_update();
                        }
                    }
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
            }
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }

            if pause_flag.load(Ordering::Relaxed) {
                last_run = Instant::now();
                continue;
            }

            let Ok(settings) = db.get_settings() else {
                continue;
            };
            let Ok(meeting) = db.get_meeting(&meeting_id) else {
                break;
            };
            if meeting.status != "recording" {
                break;
            }

            let revs = *config_rx.borrow_and_update();
            let llm_key = LiveLlmKey::from_state(&settings, &meeting, revs);
            if prev_llm_key.is_some() && prev_llm_key.as_ref() != Some(&llm_key) {
                force_immediate = true;
                last_fingerprint = None;
            }
            prev_llm_key = Some(llm_key.clone());

            if prev_enabled == Some(false) && settings.live_notes_enabled {
                force_immediate = true;
            }
            prev_enabled = Some(settings.live_notes_enabled);

            if !settings.live_notes_enabled {
                last_run = Instant::now();
                force_immediate = false;
                continue;
            }

            let interval =
                Duration::from_secs(settings.live_notes_interval_secs.clamp(15, 600) as u64);
            if !force_immediate && last_run.elapsed() < interval {
                continue;
            }

            // Do not overwrite user's manual edits to Enhanced notes during a live call
            if !meeting.enhanced_notes.trim().is_empty()
                && last_written_notes.as_deref() != Some(meeting.enhanced_notes.as_str())
            {
                force_immediate = false;
                last_run = Instant::now();
                let _ = app.emit(
                    "live-notes-status",
                    LiveNotesStatusPayload {
                        meeting_id: meeting_id.clone(),
                        status: "paused".into(),
                        updated_at: None,
                        message: Some("Paused (manual edits)".into()),
                    },
                );
                continue;
            }

            let fingerprint = (meeting.segments.len(), meeting.manual_notes.trim().len());
            if meeting.segments.is_empty() && meeting.manual_notes.trim().is_empty() {
                if force_immediate {
                    force_immediate = false;
                    let _ = app.emit(
                        "live-notes-status",
                        LiveNotesStatusPayload {
                            meeting_id: meeting_id.clone(),
                            status: "idle".into(),
                            updated_at: None,
                            message: None,
                        },
                    );
                }
                continue;
            }
            if last_fingerprint == Some(fingerprint) && last_llm_key.as_ref() == Some(&llm_key) {
                force_immediate = false;
                last_run = Instant::now();
                continue;
            }

            let Ok(template) = db.get_template(&meeting.template_id) else {
                force_immediate = false;
                last_run = Instant::now();
                continue;
            };

            force_immediate = false;
            last_run = Instant::now();
            let strict_local = llm_key.strict_local;
            let stream_id = format!("live-notes-{meeting_id}");

            let _ = app.emit(
                "live-notes-status",
                LiveNotesStatusPayload {
                    meeting_id: meeting_id.clone(),
                    status: "updating".into(),
                    updated_at: None,
                    message: Some("Updating live notes...".into()),
                },
            );

            let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
            let stop_watch = stop_flag.clone();
            let cancelled_for_config = Arc::new(AtomicBool::new(false));
            let cancelled_for_config_w = cancelled_for_config.clone();
            let mut watch_config_rx = config_rx.clone();
            let db_watch = db.clone();
            let mid_watch = meeting_id.clone();
            let active_llm_key = llm_key.clone();
            let watcher = tauri::async_runtime::spawn(async move {
                loop {
                    if stop_watch.load(Ordering::Relaxed) {
                        let _ = cancel_tx.send(());
                        break;
                    }
                    tokio::select! {
                        biased;
                        changed = watch_config_rx.changed() => {
                            if changed.is_err() {
                                break;
                            }
                            let revs = *watch_config_rx.borrow_and_update();
                            if let (Ok(s), Ok(m)) = (db_watch.get_settings(), db_watch.get_meeting(&mid_watch)) {
                                if !s.live_notes_enabled
                                    || LiveLlmKey::from_state(&s, &m, revs) != active_llm_key
                                {
                                    cancelled_for_config_w.store(true, Ordering::SeqCst);
                                    let _ = cancel_tx.send(());
                                    break;
                                }
                            }
                        }
                        _ = tokio::time::sleep(Duration::from_millis(150)) => {}
                    }
                }
            });

            let messages = build_live_update_messages(&meeting, &template);
            let stream_res = stream_chat_completion_cancelable(
                &app,
                &stream_id,
                &meeting_id,
                &settings.llm_base_url,
                &settings.llm_model,
                messages,
                strict_local,
                Some(cancel_rx),
            )
            .await;

            watcher.abort();

            match stream_res {
                Ok(generated) if !generated.trim().is_empty() => {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    if cancelled_for_config.load(Ordering::SeqCst) {
                        force_immediate = true;
                        continue;
                    }
                    let Ok(fresh) = db.get_meeting(&meeting_id) else {
                        break;
                    };
                    if fresh.status != "recording" {
                        break;
                    }
                    if !fresh.enhanced_notes.trim().is_empty()
                        && last_written_notes.as_deref() != Some(fresh.enhanced_notes.as_str())
                    {
                        continue;
                    }

                    let updated_title = db
                        .update_meeting_fields(
                            &meeting_id,
                            None,
                            None,
                            Some(generated.clone()),
                            None,
                            None,
                            None,
                            None,
                            None,
                        )
                        .ok()
                        .map(|d| d.title);
                    last_written_notes = Some(generated.clone());
                    last_fingerprint = Some(fingerprint);
                    last_llm_key = Some(llm_key);
                    let now_iso = Utc::now().to_rfc3339();
                    let _ = app.emit(
                        "live-notes-updated",
                        LiveNotesUpdatedPayload {
                            meeting_id: meeting_id.clone(),
                            enhanced_notes: generated,
                            updated_at: now_iso.clone(),
                            title: updated_title,
                        },
                    );
                    let _ = app.emit(
                        "live-notes-status",
                        LiveNotesStatusPayload {
                            meeting_id: meeting_id.clone(),
                            status: "updated".into(),
                            updated_at: Some(now_iso),
                            message: None,
                        },
                    );
                    // Mid-meeting auto-sync: push fresh live notes to Auto-sync
                    // destinations now (DESIGN.md §10, Q1-C/Q3). Debounce 0 —
                    // the live-notes interval is the cadence and content-hash
                    // dedup skips unchanged notes.
                    sync_manager.schedule_auto_sync(app.clone(), db.clone(), meeting_id.clone(), 0);
                }
                Ok(_) => {}
                Err(AppError::Cancelled) => {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    if cancelled_for_config.load(Ordering::SeqCst) {
                        let _ = app.emit(
                            "live-notes-status",
                            LiveNotesStatusPayload {
                                meeting_id: meeting_id.clone(),
                                status: "idle".into(),
                                updated_at: None,
                                message: None,
                            },
                        );
                        force_immediate = true;
                        continue;
                    }
                    break;
                }
                Err(e) => {
                    if cancelled_for_config.load(Ordering::SeqCst) {
                        force_immediate = true;
                        continue;
                    }
                    let _ = app.emit(
                        "live-notes-status",
                        LiveNotesStatusPayload {
                            meeting_id: meeting_id.clone(),
                            status: "error".into(),
                            updated_at: None,
                            message: Some(e.to_string()),
                        },
                    );
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_llm_key_detects_provider_api_key_and_local_only_changes() {
        let db = Database::open_in_memory().unwrap();
        let mut settings = db.get_settings().unwrap();
        let mut meeting = db
            .create_meeting(None, "live", false, None, None, None)
            .unwrap();
        let revs = ConfigRevisions::default();

        let key_local = LiveLlmKey::from_state(&settings, &meeting, revs);
        assert!(!key_local.strict_local);

        // Switching from local Ollama to OpenAI produces a distinct key
        settings.llm_provider = "openai".into();
        settings.llm_base_url = "https://api.openai.com/v1".into();
        settings.llm_model = "gpt-4o-mini".into();
        let key_openai = LiveLlmKey::from_state(&settings, &meeting, revs);
        assert_ne!(key_local, key_openai);

        // Bumping llm_api_key revision produces a distinct key
        let mut revs_key = revs;
        revs_key.llm_api_key = 1;
        let key_after_secret = LiveLlmKey::from_state(&settings, &meeting, revs_key);
        assert_ne!(key_openai, key_after_secret);

        // Toggling meeting.local_only produces a distinct key with strict_local=true
        meeting.local_only = true;
        let key_locked = LiveLlmKey::from_state(&settings, &meeting, revs_key);
        assert!(key_locked.strict_local);
        assert_ne!(key_after_secret, key_locked);
    }
}
