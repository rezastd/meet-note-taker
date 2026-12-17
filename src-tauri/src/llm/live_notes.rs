use crate::db::Database;
use crate::error::AppError;
use crate::llm::client::stream_chat_completion_cancelable;
use crate::llm::prompts::build_live_update_messages;
use chrono::Utc;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveNotesStatusPayload {
    pub meeting_id: String,
    pub status: String, // "updating" | "updated" | "paused" | "error"
    pub updated_at: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveNotesUpdatedPayload {
    pub meeting_id: String,
    pub enhanced_notes: String,
    pub updated_at: String,
}

/// Periodically synthesizes live transcript + rough notes into rolling enhanced notes
/// while recording is active (default every 60 seconds), pausing if recording is paused
/// or if the user manually edits the Enhanced notes pane.
pub fn spawn_live_notes_worker(
    app: AppHandle,
    db: Arc<Database>,
    meeting_id: String,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
) {
    tauri::async_runtime::spawn(async move {
        let mut last_run = Instant::now();
        let mut last_fingerprint: Option<(usize, usize)> = None;
        let mut last_written_notes: Option<String> = None;

        while !stop_flag.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_secs(1)).await;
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
            if !settings.live_notes_enabled {
                last_run = Instant::now();
                continue;
            }

            let interval =
                Duration::from_secs(settings.live_notes_interval_secs.clamp(15, 600) as u64);
            if last_run.elapsed() < interval {
                continue;
            }
            last_run = Instant::now();

            let Ok(meeting) = db.get_meeting(&meeting_id) else {
                break;
            };
            if meeting.status != "recording" {
                break;
            }

            // Do not overwrite user's manual edits to Enhanced notes during a live call
            if !meeting.enhanced_notes.trim().is_empty()
                && last_written_notes.as_deref() != Some(meeting.enhanced_notes.as_str())
            {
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
                continue;
            }
            if last_fingerprint == Some(fingerprint) {
                continue;
            }

            let Ok(template) = db.get_template(&meeting.template_id) else {
                continue;
            };
            let strict_local = settings.strict_local_only || meeting.local_only;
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
            let watcher = tauri::async_runtime::spawn(async move {
                while !stop_watch.load(Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
                let _ = cancel_tx.send(());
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

                    let _ = db.update_meeting_fields(
                        &meeting_id,
                        None,
                        None,
                        Some(generated.clone()),
                        None,
                        None,
                        None,
                        None,
                        None,
                    );
                    last_written_notes = Some(generated.clone());
                    last_fingerprint = Some(fingerprint);
                    let now_iso = Utc::now().to_rfc3339();
                    let _ = app.emit(
                        "live-notes-updated",
                        LiveNotesUpdatedPayload {
                            meeting_id: meeting_id.clone(),
                            enhanced_notes: generated,
                            updated_at: now_iso.clone(),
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
                }
                Ok(_) => {}
                Err(AppError::Cancelled) => break,
                Err(e) => {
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
