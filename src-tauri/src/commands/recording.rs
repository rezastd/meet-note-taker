use crate::audio::capture::{list_audio_devices, start_dual_capture, AudioDeviceInfo};
use crate::audio::import::decode_audio_to_16k_mono_wav_with_progress;
use crate::audio::wav_repair::{append_stereo_16k_wav, inspect_wav_frames_16k};
use crate::calendar;
use crate::db::{Database, MeetingBookmark, MeetingDetail};
use crate::error::{AppError, AppResult};
use crate::export::format_timestamp_ms;
use crate::llm::live_notes::spawn_live_notes_worker;
use crate::stt::pipeline::{
    run_post_meeting_transcription, run_post_meeting_transcription_slice, spawn_live_stt_worker,
};
use crate::sync::SyncManager;
use crate::{AppState, RecordingStatus};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioImportProgressPayload {
    pub job_id: String,
    pub file_name: String,
    pub stage: String,
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkAddedPayload {
    pub meeting_id: String,
    pub bookmark: MeetingBookmark,
    pub formatted_line: String,
}

#[tauri::command]
pub fn get_audio_devices() -> Vec<AudioDeviceInfo> {
    list_audio_devices()
}

#[tauri::command]
pub fn get_recording_status(state: State<'_, AppState>) -> RecordingStatus {
    let guard = state.recording.lock().unwrap();
    RecordingStatus {
        is_recording: guard.is_some(),
        is_paused: guard.as_ref().is_some_and(|h| h.is_paused()),
        meeting_id: guard.as_ref().map(|h| h.meeting_id.clone()),
    }
}

#[tauri::command]
pub fn pause_recording(app: AppHandle, state: State<'_, AppState>) -> AppResult<RecordingStatus> {
    let guard = state.recording.lock().unwrap();
    let handle = guard
        .as_ref()
        .ok_or_else(|| AppError::InvalidState("No recording in progress".into()))?;
    handle.set_paused(true);
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some("Folio by Za-Labs — Recording paused"));
    }
    let _ = app.emit("recording-paused-changed", true);
    Ok(RecordingStatus {
        is_recording: true,
        is_paused: true,
        meeting_id: Some(handle.meeting_id.clone()),
    })
}

#[tauri::command]
pub fn resume_recording(app: AppHandle, state: State<'_, AppState>) -> AppResult<RecordingStatus> {
    let guard = state.recording.lock().unwrap();
    let handle = guard
        .as_ref()
        .ok_or_else(|| AppError::InvalidState("No recording in progress".into()))?;
    handle.set_paused(false);
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some("Folio by Za-Labs — Recording in progress"));
    }
    let _ = app.emit("recording-paused-changed", false);
    Ok(RecordingStatus {
        is_recording: true,
        is_paused: false,
        meeting_id: Some(handle.meeting_id.clone()),
    })
}

#[tauri::command]
pub async fn start_recording(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: Option<String>,
) -> AppResult<MeetingDetail> {
    {
        let guard = state.recording.lock().unwrap();
        if guard.is_some() {
            return Err(AppError::InvalidState(
                "A recording is already in progress".into(),
            ));
        }
    }

    let settings = state.db.get_settings()?;
    let is_new_meeting = meeting_id.is_none();
    let meeting = match meeting_id {
        Some(id) => {
            let m = state.db.get_meeting(&id)?;
            if m.status == "transcribing" || m.status == "recording" {
                return Err(AppError::InvalidState(
                    "Wait for the current transcription or recording to finish before resuming."
                        .into(),
                ));
            }
            m
        }
        None => {
            state
                .db
                .create_meeting(None, "live", settings.strict_local_only, None, None, None)?
        }
    };

    if is_new_meeting {
        if let Some(event) = calendar::find_event_for_time(&state.db, chrono::Utc::now()) {
            let _ = state
                .db
                .set_meeting_calendar_event(&meeting.id, Some(&event.id));
            if crate::llm::prompts::is_default_meeting_title(&meeting.title) {
                let _ = state.db.update_meeting_fields(
                    &meeting.id,
                    Some(event.title.clone()),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
            }
        }
    }

    let recordings_dir = state.app_data_dir.join("recordings");
    std::fs::create_dir_all(&recordings_dir)?;

    let is_resume = meeting.status == "ready"
        || meeting.duration_secs > 0
        || !meeting.segments.is_empty()
        || meeting
            .audio_path
            .as_deref()
            .is_some_and(|p| Path::new(p).is_file());

    let (capture_wav_path, base_wav_path, initial_frames) = if is_resume {
        let base_path = meeting
            .audio_path
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| recordings_dir.join(format!("{}.wav", meeting.id)));

        let base_has_audio = base_path.is_file()
            && std::fs::metadata(&base_path)
                .map(|m| m.len() > 44)
                .unwrap_or(false);
        let init_frames = if base_has_audio {
            inspect_wav_frames_16k(&base_path)
                .unwrap_or_else(|_| (meeting.duration_secs.max(0) as u64) * 16_000)
        } else {
            let max_seg_ms = meeting.segments.iter().map(|s| s.end_ms).max().unwrap_or(0);
            let prev_ms = (meeting.duration_secs.max(0) * 1000).max(max_seg_ms);
            (prev_ms as u64) * 16
        };
        let part_path =
            recordings_dir.join(format!("{}.resume-{}.wav", meeting.id, Uuid::new_v4()));
        state
            .db
            .set_meeting_audio_and_status(&meeting.id, None, None, "recording")?;
        (part_path, base_path, init_frames)
    } else {
        let wav_path = recordings_dir.join(format!("{}.wav", meeting.id));
        state.db.set_meeting_audio_and_status(
            &meeting.id,
            Some(&wav_path.to_string_lossy()),
            None,
            "recording",
        )?;
        (wav_path.clone(), wav_path, 0)
    };

    let (vad_tx, vad_rx) = mpsc::unbounded_channel();
    spawn_live_stt_worker(
        app.clone(),
        state.db.clone(),
        state.app_data_dir.clone(),
        meeting.id.clone(),
        vad_rx,
        state.config_tx.subscribe(),
    );

    let handle = start_dual_capture(
        app.clone(),
        meeting.id.clone(),
        capture_wav_path,
        base_wav_path,
        is_resume,
        initial_frames,
        settings.mic_device_id,
        settings.loopback_device_id,
        vad_tx,
    )?;

    spawn_live_notes_worker(
        app.clone(),
        state.db.clone(),
        state.sync_manager.clone(),
        meeting.id.clone(),
        handle.stop_flag(),
        handle.pause_flag(),
        state.config_tx.subscribe(),
    );

    {
        let mut guard = state.recording.lock().unwrap();
        *guard = Some(handle);
    }
    state.is_recording.store(true, Ordering::SeqCst);
    let _ = app.emit("recording-state-changed", true);
    crate::call_pill::sync_call_pill_visibility(&app);

    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some("Folio by Za-Labs — Recording in progress"));
    }

    state.db.get_meeting(&meeting.id)
}

fn schedule_sync_if_notes_exist(
    app: AppHandle,
    db: Arc<Database>,
    sync_manager: Arc<SyncManager>,
    meeting_id: String,
) {
    if let Ok(m) = db.get_meeting(&meeting_id) {
        if m.status != "recording" && !m.enhanced_notes.trim().is_empty() {
            sync_manager.schedule_auto_sync(app, db, meeting_id, 0);
        }
    }
}

#[tauri::command]
pub async fn stop_recording(
    app: AppHandle,
    state: State<'_, AppState>,
    run_final_pass: Option<bool>,
) -> AppResult<MeetingDetail> {
    let handle = {
        let mut guard = state.recording.lock().unwrap();
        guard
            .take()
            .ok_or_else(|| AppError::InvalidState("No recording in progress".into()))?
    };
    state.is_recording.store(false, Ordering::SeqCst);
    state.pill_manual_open.store(false, Ordering::SeqCst);
    crate::call_pill::sync_call_pill_visibility(&app);

    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some("Folio by Za-Labs — Local Meeting Notes"));
    }

    let meeting_id = handle.meeting_id.clone();
    let is_resume = handle.is_resume;
    let base_wav_path = handle.base_wav_path.clone();
    let resume_offset_ms = handle.resume_offset_ms;
    let stop_res = tokio::task::spawn_blocking(move || handle.stop())
        .await
        .map_err(|e| AppError::Audio(e.to_string()));
    let (wav_path, duration_secs) = match stop_res {
        Ok(v) => v,
        Err(e) => {
            let _ = state
                .db
                .set_meeting_audio_and_status(&meeting_id, None, None, "ready");
            let _ = app.emit("recording-state-changed", false);
            return Err(e);
        }
    };

    if is_resume {
        let part_has_audio = std::fs::metadata(&wav_path)
            .map(|m| m.is_file() && m.len() > 44)
            .unwrap_or(false);

        let merged_secs = if part_has_audio {
            let base_c = base_wav_path.clone();
            let part_c = wav_path.clone();
            let merge_res =
                tokio::task::spawn_blocking(move || append_stereo_16k_wav(&base_c, &part_c))
                    .await
                    .map_err(|e| AppError::Audio(e.to_string()))
                    .and_then(|r| r);
            match merge_res {
                Ok(secs) => secs,
                Err(e) => {
                    let _ = state
                        .db
                        .set_meeting_audio_and_status(&meeting_id, None, None, "ready");
                    let _ = app.emit("recording-state-changed", false);
                    return Err(e);
                }
            }
        } else {
            let _ = std::fs::remove_file(&wav_path);
            duration_secs
        };

        let audio_str = if base_wav_path.is_file() {
            Some(base_wav_path.to_string_lossy().into_owned())
        } else {
            None
        };
        if let Err(e) = state.db.set_meeting_audio_and_status(
            &meeting_id,
            audio_str.as_deref(),
            Some(merged_secs.max(duration_secs)),
            "ready",
        ) {
            let _ = app.emit("recording-state-changed", false);
            return Err(e);
        }
        let _ = app.emit("recording-state-changed", false);

        if run_final_pass.unwrap_or(true) && part_has_audio {
            let app_clone = app.clone();
            let db_clone = state.db.clone();
            let data_dir = state.app_data_dir.clone();
            let streams_clone = state.active_streams.clone();
            let sync_clone = state.sync_manager.clone();
            let mid = meeting_id.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = run_post_meeting_transcription_slice(
                    &app_clone,
                    &db_clone,
                    &data_dir,
                    &mid,
                    Some(streams_clone),
                    Some(sync_clone.clone()),
                    true,
                    Some((wav_path, resume_offset_ms)),
                )
                .await
                {
                    let _ = db_clone.set_meeting_audio_and_status(&mid, None, None, "ready");
                    let _ = app_clone.emit(
                        "transcription-progress",
                        serde_json::json!({
                            "meetingId": mid,
                            "stage": "error",
                            "message": e.to_string()
                        }),
                    );
                    schedule_sync_if_notes_exist(app_clone, db_clone, sync_clone, mid);
                }
            });
        } else {
            if part_has_audio {
                let _ = std::fs::remove_file(&wav_path);
            }
            schedule_sync_if_notes_exist(
                app.clone(),
                state.db.clone(),
                state.sync_manager.clone(),
                meeting_id.clone(),
            );
        }
    } else {
        if let Err(e) = state.db.set_meeting_audio_and_status(
            &meeting_id,
            Some(&wav_path.to_string_lossy()),
            Some(duration_secs),
            "ready",
        ) {
            let _ = app.emit("recording-state-changed", false);
            return Err(e);
        }
        let _ = app.emit("recording-state-changed", false);

        if run_final_pass.unwrap_or(true) {
            let app_clone = app.clone();
            let db_clone = state.db.clone();
            let data_dir = state.app_data_dir.clone();
            let streams_clone = state.active_streams.clone();
            let sync_clone = state.sync_manager.clone();
            let mid = meeting_id.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = run_post_meeting_transcription(
                    &app_clone,
                    &db_clone,
                    &data_dir,
                    &mid,
                    Some(streams_clone),
                    Some(sync_clone.clone()),
                    true,
                )
                .await
                {
                    let _ = db_clone.set_meeting_audio_and_status(&mid, None, None, "ready");
                    let _ = app_clone.emit(
                        "transcription-progress",
                        serde_json::json!({
                            "meetingId": mid,
                            "stage": "error",
                            "message": e.to_string()
                        }),
                    );
                    schedule_sync_if_notes_exist(app_clone, db_clone, sync_clone, mid);
                }
            });
        } else {
            schedule_sync_if_notes_exist(
                app.clone(),
                state.db.clone(),
                state.sync_manager.clone(),
                meeting_id.clone(),
            );
        }
    }

    state.db.get_meeting(&meeting_id)
}

/// Decodes and validates the source media file into a temp WAV *before* creating
/// the SQLite meeting row, guaranteeing failed or cancelled imports never leave
/// orphan meeting rows behind.
#[tauri::command]
pub async fn import_audio_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_path: String,
    title: Option<String>,
    job_id: Option<String>,
) -> AppResult<MeetingDetail> {
    const ALLOWED_AUDIO_EXTS: &[&str] = &[
        "wav", "mp3", "m4a", "flac", "ogg", "opus", "mp4", "webm", "mkv",
    ];
    let src = crate::security::validate_readable_import_path(
        Path::new(&file_path),
        ALLOWED_AUDIO_EXTS,
        None,
    )?;

    let file_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("audio")
        .to_string();
    let inferred_title = title.unwrap_or_else(|| {
        src.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported Meeting")
            .to_string()
    });

    let effective_job_id = job_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let cancel_flag = Arc::new(AtomicBool::new(false));
    state
        .import_cancellations
        .lock()
        .unwrap()
        .insert(effective_job_id.clone(), cancel_flag.clone());

    let recordings_dir = state.app_data_dir.join("recordings");
    std::fs::create_dir_all(&recordings_dir)?;
    let pending_wav = recordings_dir.join(format!("{}.tmp.wav", Uuid::new_v4()));

    let app_prog = app.clone();
    let job_prog = effective_job_id.clone();
    let name_prog = file_name.clone();
    let tmp_wav_clone = pending_wav.clone();
    let cancel_clone = cancel_flag.clone();

    let decode_res = tokio::task::spawn_blocking(move || {
        decode_audio_to_16k_mono_wav_with_progress(
            &src,
            &tmp_wav_clone,
            Some(&cancel_clone),
            |percent| {
                let _ = app_prog.emit(
                    "audio-import-progress",
                    AudioImportProgressPayload {
                        job_id: job_prog.clone(),
                        file_name: name_prog.clone(),
                        stage: "decoding".into(),
                        percent,
                    },
                );
            },
        )
    })
    .await
    .map_err(|e| AppError::Audio(e.to_string()))
    .and_then(|r| r);

    state
        .import_cancellations
        .lock()
        .unwrap()
        .remove(&effective_job_id);

    let duration_secs = match decode_res {
        Ok(secs) => secs,
        Err(err) => {
            let _ = std::fs::remove_file(&pending_wav);
            let _ = app.emit(
                "audio-import-progress",
                AudioImportProgressPayload {
                    job_id: effective_job_id,
                    file_name,
                    stage: "error".into(),
                    percent: 0,
                },
            );
            return Err(err);
        }
    };

    let settings = state.db.get_settings()?;
    let meeting = state.db.create_meeting(
        Some(inferred_title),
        "import",
        settings.strict_local_only,
        None,
        None,
        None,
    )?;

    let final_wav = recordings_dir.join(format!("{}.wav", meeting.id));
    if let Err(err) = std::fs::rename(&pending_wav, &final_wav) {
        let _ = std::fs::remove_file(&pending_wav);
        let _ = state.db.delete_meeting(&meeting.id);
        return Err(err.into());
    }

    state.db.set_meeting_audio_and_status(
        &meeting.id,
        Some(&final_wav.to_string_lossy()),
        Some(duration_secs),
        "transcribing",
    )?;

    let _ = app.emit(
        "audio-import-progress",
        AudioImportProgressPayload {
            job_id: effective_job_id,
            file_name,
            stage: "completed".into(),
            percent: 100,
        },
    );

    let app_clone = app.clone();
    let db_clone = state.db.clone();
    let data_dir = state.app_data_dir.clone();
    let streams_clone = state.active_streams.clone();
    let sync_clone = state.sync_manager.clone();
    let mid = meeting.id.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run_post_meeting_transcription(
            &app_clone,
            &db_clone,
            &data_dir,
            &mid,
            Some(streams_clone),
            Some(sync_clone),
            true,
        )
        .await
        {
            let _ = db_clone.set_meeting_audio_and_status(&mid, None, None, "ready");
            let _ = app_clone.emit(
                "transcription-progress",
                serde_json::json!({
                    "meetingId": mid,
                    "stage": "error",
                    "message": e.to_string()
                }),
            );
        }
    });

    state.db.get_meeting(&meeting.id)
}

#[tauri::command]
pub fn cancel_audio_import(state: State<'_, AppState>, job_id: String) -> AppResult<bool> {
    let guard = state.import_cancellations.lock().unwrap();
    if let Some(flag) = guard.get(&job_id) {
        flag.store(true, Ordering::SeqCst);
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
pub async fn retranscribe_meeting(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<()> {
    run_post_meeting_transcription(
        &app,
        &state.db,
        &state.app_data_dir,
        &meeting_id,
        Some(state.active_streams.clone()),
        Some(state.sync_manager.clone()),
        true,
    )
    .await
}

/// Shared bookmark creation helper used by both the IPC command and the global
/// OS shortcut handler so bookmarking works even while the main window is hidden.
pub fn create_bookmark_for_meeting(
    app: &AppHandle,
    db: &Database,
    meeting_id: &str,
    timestamp_ms: i64,
    label: Option<String>,
) -> AppResult<MeetingBookmark> {
    let bookmark = db.add_bookmark(meeting_id, timestamp_ms, label.as_deref())?;
    let ts = format_timestamp_ms(bookmark.timestamp_ms);
    let formatted_line = if bookmark.label.is_empty() {
        format!("- ★ [{ts}]")
    } else {
        format!("- ★ [{ts}] {}", bookmark.label)
    };
    let _ = db.append_manual_note_line(meeting_id, &formatted_line);
    let _ = app.emit(
        "meeting-bookmark-added",
        BookmarkAddedPayload {
            meeting_id: meeting_id.to_string(),
            bookmark: bookmark.clone(),
            formatted_line,
        },
    );
    Ok(bookmark)
}

#[tauri::command]
pub fn add_meeting_bookmark(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: Option<String>,
    timestamp_ms: Option<i64>,
    label: Option<String>,
) -> AppResult<MeetingBookmark> {
    let active_rec = {
        let guard = state.recording.lock().unwrap();
        guard
            .as_ref()
            .map(|h| (h.meeting_id.clone(), h.current_elapsed_ms()))
    };
    let (target_meeting_id, target_ms) = match (meeting_id, timestamp_ms, active_rec) {
        (Some(mid), Some(ms), _) => (mid, ms),
        (Some(mid), None, Some((rec_mid, rec_ms))) if rec_mid == mid => (mid, rec_ms),
        (None, _, Some((rec_mid, rec_ms))) => (rec_mid, timestamp_ms.unwrap_or(rec_ms)),
        _ => {
            return Err(AppError::InvalidState(
                "No active recording or target meeting/timestamp provided for bookmark.".into(),
            ));
        }
    };
    create_bookmark_for_meeting(&app, &state.db, &target_meeting_id, target_ms, label)
}

#[tauri::command]
pub fn update_meeting_bookmark(
    state: State<'_, AppState>,
    id: String,
    label: String,
) -> AppResult<MeetingBookmark> {
    state.db.update_bookmark(&id, &label)
}

#[tauri::command]
pub fn delete_meeting_bookmark(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    state.db.delete_bookmark(&id)
}

#[tauri::command]
pub fn get_audio_url(state: State<'_, AppState>, meeting_id: String) -> AppResult<Option<String>> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    if meeting.status == "recording" {
        return Ok(None);
    }
    let Some(path_str) = meeting.audio_path else {
        return Ok(None);
    };
    let path = std::path::Path::new(&path_str);
    let Ok(meta) = std::fs::metadata(path) else {
        return Ok(None);
    };
    if !meta.is_file() || meta.len() <= 44 {
        return Ok(None);
    }
    let ver = format!("{}-{}", meeting.duration_secs, meta.len());
    Ok(Some(format!(
        "http://127.0.0.1:{}/audio/{}/{}.wav?v={}",
        state.audio_server.port, state.audio_server.token, meeting.id, ver
    )))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteAddedPayload {
    pub meeting_id: String,
    pub formatted_line: String,
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) -> AppResult<()> {
    use tauri::Manager;
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub fn toggle_call_pill(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: Option<bool>,
) -> AppResult<bool> {
    if !state.is_recording.load(Ordering::SeqCst) {
        state.pill_manual_open.store(false, Ordering::SeqCst);
        crate::call_pill::sync_call_pill_visibility(&app);
        return Ok(false);
    }
    let next = match visible {
        Some(v) => v,
        None => !state.pill_manual_open.load(Ordering::SeqCst),
    };
    state.pill_manual_open.store(next, Ordering::SeqCst);
    crate::call_pill::sync_call_pill_visibility(&app);
    Ok(next)
}

#[tauri::command]
pub fn set_call_pill_expanded(app: AppHandle, expanded: bool) -> AppResult<()> {
    crate::call_pill::set_pill_expanded(&app, expanded)
}

#[tauri::command]
pub fn append_recording_quick_note(
    app: AppHandle,
    state: State<'_, AppState>,
    note: String,
) -> AppResult<String> {
    let trimmed = note.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidState("Quick note cannot be empty.".into()));
    }
    let meeting_id = {
        let guard = state.recording.lock().unwrap();
        guard
            .as_ref()
            .map(|h| h.meeting_id.clone())
            .ok_or_else(|| AppError::InvalidState("No recording in progress.".into()))?
    };
    let formatted_line = if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
        trimmed.to_string()
    } else {
        format!("- {trimmed}")
    };
    state
        .db
        .append_manual_note_line(&meeting_id, &formatted_line)?;
    let _ = app.emit(
        "meeting-quick-note-added",
        QuickNoteAddedPayload {
            meeting_id,
            formatted_line: formatted_line.clone(),
        },
    );
    Ok(formatted_line)
}
