pub mod audio;
pub mod backup;
pub mod calendar;
pub mod db;
pub mod error;
pub mod export;
pub mod llm;
pub mod models;
pub mod security;
pub mod stt;
pub mod sync;

use crate::audio::capture::{list_audio_devices, start_dual_capture, AudioDeviceInfo, RecordingHandle};
use crate::audio::import::decode_audio_to_16k_mono_wav;
use crate::audio::meeting_detect::spawn_meeting_detector;
use crate::audio::server::{start_audio_server, AudioServerInfo};
use crate::audio::wav_repair::{append_stereo_16k_wav, inspect_wav_frames_16k};
use crate::db::{
    ActionItem, ActionItemInput, ActionItemPatch, AppSettings, CalendarEvent, Database,
    LibraryQaMessage, MeetingDetail, MeetingSummary, MeetingSyncState, QaMessage, Speaker,
    SyncTarget, SyncTargetInput, Template, TranscriptSegment,
};
use crate::error::{AppError, AppResult};
use crate::export::{
    render_meeting_markdown, sync_to_obsidian, sync_to_obsidian_with_previous_title,
};
use crate::llm::client::{
    discover_models, stream_chat_completion_cancelable, StreamRegistry,
};
use crate::llm::library_qa;
use crate::llm::live_notes::spawn_live_notes_worker;
use crate::llm::prompts::{build_enhance_messages, build_qa_messages};
use crate::models::catalog::{detect_hardware, HardwareInfo, ModelStatus};
use crate::models::manager::{delete_artifact, download_artifact, list_model_statuses};
use crate::stt::pipeline::{
    run_post_meeting_transcription, run_post_meeting_transcription_slice, spawn_live_stt_worker,
};
use crate::sync::{
    search_notion_targets_for_ui, spawn_retry_worker, test_sync_target_connection,
    NotionSearchTarget, SyncBatchSummary, SyncManager, SyncTestResult,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConfigRevisions {
    pub settings: u64,
    pub stt_api_key: u64,
    pub llm_api_key: u64,
    pub meeting: u64,
}

pub struct AppState {
    pub db: Arc<Database>,
    pub app_data_dir: PathBuf,
    pub recording: Mutex<Option<RecordingHandle>>,
    pub is_recording: Arc<AtomicBool>,
    pub audio_server: AudioServerInfo,
    pub active_streams: StreamRegistry,
    pub recovered_meetings: Mutex<Vec<String>>,
    pub config_tx: tokio::sync::watch::Sender<ConfigRevisions>,
    pub sync_manager: Arc<SyncManager>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatus {
    pub is_recording: bool,
    pub is_paused: bool,
    pub meeting_id: Option<String>,
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    state.db.get_settings()
}

#[tauri::command]
fn update_settings(
    state: State<'_, AppState>,
    patch: HashMap<String, String>,
) -> AppResult<AppSettings> {
    let has_stt_key = patch.contains_key("stt_api_key");
    let has_llm_key = patch.contains_key("llm_api_key");
    let updated = state.db.update_settings(patch)?;
    state.config_tx.send_modify(|rev| {
        rev.settings = rev.settings.wrapping_add(1);
        if has_stt_key {
            rev.stt_api_key = rev.stt_api_key.wrapping_add(1);
        }
        if has_llm_key {
            rev.llm_api_key = rev.llm_api_key.wrapping_add(1);
        }
    });
    Ok(updated)
}

#[tauri::command]
fn list_meetings(
    state: State<'_, AppState>,
    query: Option<String>,
) -> AppResult<Vec<MeetingSummary>> {
    state.db.list_meetings(query.as_deref())
}

#[tauri::command]
fn get_meeting(state: State<'_, AppState>, id: String) -> AppResult<MeetingDetail> {
    state.db.get_meeting(&id)
}

#[tauri::command]
fn create_meeting(
    state: State<'_, AppState>,
    title: Option<String>,
    local_only: Option<bool>,
    language: Option<String>,
    summary_language: Option<String>,
    template_id: Option<String>,
) -> AppResult<MeetingDetail> {
    state.db.create_meeting(
        title,
        "live",
        local_only.unwrap_or(false),
        language,
        summary_language,
        template_id,
    )
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_meeting(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    title: Option<String>,
    manual_notes: Option<String>,
    enhanced_notes: Option<String>,
    local_only: Option<bool>,
    language: Option<String>,
    summary_language: Option<String>,
    template_id: Option<String>,
    tags: Option<Vec<String>>,
) -> AppResult<MeetingDetail> {
    let live_cfg_changed = local_only.is_some()
        || language.is_some()
        || summary_language.is_some()
        || template_id.is_some();
    let should_sync_fields = title.is_some()
        || enhanced_notes.is_some()
        || tags.is_some()
        || local_only == Some(false);
    let prev_title = state.db.get_meeting(&id).ok().map(|m| m.title);
    let detail = state.db.update_meeting_fields(
        &id,
        title,
        manual_notes,
        enhanced_notes,
        local_only,
        language,
        summary_language,
        template_id,
        tags,
    )?;

    if live_cfg_changed {
        state
            .config_tx
            .send_modify(|rev| rev.meeting = rev.meeting.wrapping_add(1));
    }

    if let Ok(settings) = state.db.get_settings() {
        if !settings.obsidian_vault_path.trim().is_empty() {
            let _ = sync_to_obsidian_with_previous_title(
                &detail,
                &settings.obsidian_vault_path,
                prev_title.as_deref(),
            );
        }
    }

    if should_sync_fields
        && detail.status != "recording"
        && !detail.enhanced_notes.trim().is_empty()
    {
        state
            .sync_manager
            .schedule_auto_sync(app, state.db.clone(), id, 3000);
    }

    Ok(detail)
}

#[tauri::command]
fn delete_meeting(state: State<'_, AppState>, id: String) -> AppResult<()> {
    {
        let guard = state.recording.lock().unwrap();
        if guard.as_ref().is_some_and(|h| h.meeting_id == id) {
            return Err(AppError::InvalidState(
                "Stop the active recording before deleting this meeting.".into(),
            ));
        }
    }
    if let Some(audio_path) = state.db.delete_meeting(&id)? {
        let p = PathBuf::from(audio_path);
        if p.is_file() {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(())
}

#[tauri::command]
fn rename_speaker(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    speaker_key: String,
    new_name: String,
) -> AppResult<Vec<Speaker>> {
    let speakers = state.db.rename_speaker(&meeting_id, &speaker_key, &new_name)?;
    if let Ok(detail) = state.db.get_meeting(&meeting_id) {
        if let Ok(settings) = state.db.get_settings() {
            if !settings.obsidian_vault_path.trim().is_empty() {
                let _ = sync_to_obsidian(&detail, &settings.obsidian_vault_path);
            }
        }
        if detail.status != "recording" && !detail.enhanced_notes.trim().is_empty() {
            state
                .sync_manager
                .schedule_auto_sync(app, state.db.clone(), meeting_id, 3000);
        }
    }
    Ok(speakers)
}

#[tauri::command]
fn list_all_tags(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    state.db.list_all_tags()
}

#[tauri::command]
fn add_speaker(
    state: State<'_, AppState>,
    meeting_id: String,
    display_name: String,
) -> AppResult<Speaker> {
    state.db.add_speaker(&meeting_id, &display_name)
}

#[tauri::command]
fn merge_speakers(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    from_speaker_key: String,
    into_speaker_key: String,
) -> AppResult<MeetingDetail> {
    let detail = state
        .db
        .merge_speakers(&meeting_id, &from_speaker_key, &into_speaker_key)?;
    if let Ok(settings) = state.db.get_settings() {
        if !settings.obsidian_vault_path.trim().is_empty() {
            let _ = sync_to_obsidian(&detail, &settings.obsidian_vault_path);
        }
    }
    if detail.status != "recording" && !detail.enhanced_notes.trim().is_empty() {
        state
            .sync_manager
            .schedule_auto_sync(app, state.db.clone(), meeting_id, 3000);
    }
    Ok(detail)
}

#[tauri::command]
fn update_transcript_segment(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    segment_id: String,
    text: Option<String>,
    speaker_key: Option<String>,
) -> AppResult<TranscriptSegment> {
    let seg = state
        .db
        .update_transcript_segment(&meeting_id, &segment_id, text, speaker_key)?;
    if let Ok(detail) = state.db.get_meeting(&meeting_id) {
        if let Ok(settings) = state.db.get_settings() {
            if !settings.obsidian_vault_path.trim().is_empty() {
                let _ = sync_to_obsidian(&detail, &settings.obsidian_vault_path);
            }
        }
        // Speaker/text fixes can change the sync payload; re-sync debounced.
        // During recording the next live-notes write syncs instead (same guard
        // as the other meeting-edit paths).
        if detail.status != "recording" && !detail.enhanced_notes.trim().is_empty() {
            state
                .sync_manager
                .schedule_auto_sync(app, state.db.clone(), meeting_id, 3000);
        }
    }
    Ok(seg)
}

#[tauri::command]
fn list_templates(state: State<'_, AppState>) -> AppResult<Vec<Template>> {
    state.db.list_templates()
}

#[tauri::command]
fn upsert_template(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    description: String,
    system_prompt: String,
) -> AppResult<Template> {
    state.db.upsert_template(id, name, description, system_prompt)
}

#[tauri::command]
fn delete_template(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.delete_template(&id)
}

#[tauri::command]
fn get_audio_devices() -> Vec<AudioDeviceInfo> {
    list_audio_devices()
}

#[tauri::command]
fn get_recording_status(state: State<'_, AppState>) -> RecordingStatus {
    let guard = state.recording.lock().unwrap();
    RecordingStatus {
        is_recording: guard.is_some(),
        is_paused: guard.as_ref().is_some_and(|h| h.is_paused()),
        meeting_id: guard.as_ref().map(|h| h.meeting_id.clone()),
    }
}

#[tauri::command]
fn pause_recording(app: AppHandle, state: State<'_, AppState>) -> AppResult<RecordingStatus> {
    let guard = state.recording.lock().unwrap();
    let handle = guard
        .as_ref()
        .ok_or_else(|| AppError::InvalidState("No recording in progress".into()))?;
    handle.set_paused(true);
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some("Folio by Za-Labs — Recording paused"));
    }
    Ok(RecordingStatus {
        is_recording: true,
        is_paused: true,
        meeting_id: Some(handle.meeting_id.clone()),
    })
}

#[tauri::command]
fn resume_recording(app: AppHandle, state: State<'_, AppState>) -> AppResult<RecordingStatus> {
    let guard = state.recording.lock().unwrap();
    let handle = guard
        .as_ref()
        .ok_or_else(|| AppError::InvalidState("No recording in progress".into()))?;
    handle.set_paused(false);
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some("Folio by Za-Labs — Recording in progress"));
    }
    Ok(RecordingStatus {
        is_recording: true,
        is_paused: false,
        meeting_id: Some(handle.meeting_id.clone()),
    })
}

#[tauri::command]
async fn start_recording(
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
        None => state
            .db
            .create_meeting(None, "live", settings.strict_local_only, None, None, None)?,
    };

    // Link a brand-new recording to the calendar event in progress (when
    // any) and adopt its title if the meeting still has a default one.
    if is_new_meeting {
        if let Some(event) = calendar::find_event_for_time(&state.db, chrono::Utc::now()) {
            let _ = state.db.set_meeting_calendar_event(&meeting.id, Some(&event.id));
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
        let part_path = recordings_dir.join(format!("{}.resume-{}.wav", meeting.id, Uuid::new_v4()));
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
async fn stop_recording(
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

#[tauri::command]
async fn import_audio_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_path: String,
    title: Option<String>,
) -> AppResult<MeetingDetail> {
    let src = PathBuf::from(&file_path);
    if !src.is_file() {
        return Err(AppError::NotFound(format!("File not found: {file_path}")));
    }

    let inferred_title = title.unwrap_or_else(|| {
        src.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported Meeting")
            .to_string()
    });

    let settings = state.db.get_settings()?;
    let meeting = state.db.create_meeting(
        Some(inferred_title),
        "import",
        settings.strict_local_only,
        None,
        None,
        None,
    )?;

    let recordings_dir = state.app_data_dir.join("recordings");
    std::fs::create_dir_all(&recordings_dir)?;
    let wav_path = recordings_dir.join(format!("{}.wav", meeting.id));

    let wav_clone = wav_path.clone();
    let duration_secs =
        tokio::task::spawn_blocking(move || decode_audio_to_16k_mono_wav(&src, &wav_clone))
            .await
            .map_err(|e| AppError::Audio(e.to_string()))??;

    state.db.set_meeting_audio_and_status(
        &meeting.id,
        Some(&wav_path.to_string_lossy()),
        Some(duration_secs),
        "transcribing",
    )?;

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
async fn retranscribe_meeting(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<()> {
    // Same post-meeting automation as a fresh recording: auto-enhance/auto-title
    // (when enabled) regenerate from the new transcript, then auto-sync fires
    // (DESIGN.md §10 gap #2).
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

#[tauri::command]
async fn discover_llm_models(
    state: State<'_, AppState>,
    base_url: String,
    api_key_override: Option<String>,
) -> AppResult<Vec<String>> {
    let settings = state.db.get_settings()?;
    discover_models(
        &base_url,
        api_key_override.as_deref(),
        settings.strict_local_only,
    )
    .await
}

#[tauri::command]
async fn enhance_meeting_notes(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    template_id: Option<String>,
    stream_id: String,
) -> AppResult<MeetingDetail> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    let settings = state.db.get_settings()?;
    let strict_local = settings.strict_local_only || meeting.local_only;
    let tpl_id = template_id.unwrap_or_else(|| meeting.template_id.clone());
    let template = state.db.get_template(&tpl_id)?;

    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();
    state
        .active_streams
        .lock()
        .unwrap()
        .insert(stream_id.clone(), cancel_tx);

    let messages = build_enhance_messages(&meeting, &template);
    let result = stream_chat_completion_cancelable(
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

    state.active_streams.lock().unwrap().remove(&stream_id);
    let generated = result?;

    let updated = state.db.update_meeting_fields(
        &meeting_id,
        None,
        None,
        Some(generated),
        None,
        None,
        None,
        Some(tpl_id),
        None,
    )?;

    // Best-effort extraction; runs before Obsidian/sync so both surfaces
    // include the structured checklist. Failures never fail the enhance.
    let _ = crate::llm::action_items::extract_action_items_for_meeting(&state.db, &meeting_id)
        .await;

    // Refresh the cross-meeting retrieval chunks with the new notes.
    {
        let db_c = state.db.clone();
        let mid_c = meeting_id.clone();
        let _ = tokio::task::spawn_blocking(move || {
            library_qa::rebuild_meeting_chunks_by_id(&db_c, &mid_c);
        })
        .await;
    }
    let updated = state.db.get_meeting(&meeting_id).unwrap_or(updated);

    if !settings.obsidian_vault_path.trim().is_empty() {
        let _ = sync_to_obsidian_with_previous_title(
            &updated,
            &settings.obsidian_vault_path,
            Some(&meeting.title),
        );
    }

    if updated.status != "recording" && !updated.enhanced_notes.trim().is_empty() {
        state
            .sync_manager
            .schedule_auto_sync(app, state.db.clone(), meeting_id, 0);
    }

    Ok(updated)
}

#[tauri::command]
async fn ask_meeting_ai(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    question: String,
    stream_id: String,
) -> AppResult<QaMessage> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    let settings = state.db.get_settings()?;
    let strict_local = settings.strict_local_only || meeting.local_only;

    // Build messages before persisting so failed/cancelled runs never leave orphan user messages
    let messages = build_qa_messages(&meeting, &meeting.qa_messages, &question);

    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();
    state
        .active_streams
        .lock()
        .unwrap()
        .insert(stream_id.clone(), cancel_tx);

    let result = stream_chat_completion_cancelable(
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

    state.active_streams.lock().unwrap().remove(&stream_id);
    let reply = result?;

    state.db.add_qa_message(&meeting_id, "user", &question)?;
    state.db.add_qa_message(&meeting_id, "assistant", &reply)
}

/// Cross-meeting ("Ask AI across all meetings") question answering.
/// Retrieval runs on a blocking thread (embedding HTTP), the answer streams
/// over the shared `llm-stream-chunk` events with an empty meeting id.
#[tauri::command]
async fn ask_library_ai(
    app: AppHandle,
    state: State<'_, AppState>,
    question: String,
    stream_id: String,
) -> AppResult<LibraryQaMessage> {
    let settings = state.db.get_settings()?;
    let strict_local = settings.strict_local_only;
    let db = state.db.clone();
    let retrieve_question = question.clone();
    let (provider, base_url, llm_model, configured_embedding) = (
        settings.llm_provider.clone(),
        settings.llm_base_url.clone(),
        settings.llm_model.clone(),
        settings.embedding_model.clone(),
    );
    let hits = tokio::task::spawn_blocking(move || {
        let api_key = crate::security::get_api_key("llm_api_key").ok().flatten();
        let model = library_qa::embedding_model_for(&provider, &llm_model, &configured_embedding);
        library_qa::retrieve(
            &db,
            &retrieve_question,
            &provider,
            &base_url,
            api_key.as_deref(),
            model.as_deref(),
            8,
        )
    })
    .await
    .map_err(|e| AppError::Llm(format!("Library retrieval task failed: {e}")))?;

    let (prompt, citations) = library_qa::build_library_prompt(&question, &hits, "Local");
    let messages = vec![crate::llm::client::ChatMessage {
        role: "user".into(),
        content: prompt,
    }];

    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();
    state
        .active_streams
        .lock()
        .unwrap()
        .insert(stream_id.clone(), cancel_tx);

    let result = stream_chat_completion_cancelable(
        &app,
        &stream_id,
        "",
        &settings.llm_base_url,
        &settings.llm_model,
        messages,
        strict_local,
        Some(cancel_rx),
    )
    .await;

    state.active_streams.lock().unwrap().remove(&stream_id);
    let reply = result?;

    state.db.add_library_qa_message("user", &question, &[])?;
    state.db.add_library_qa_message("assistant", &reply, &citations)
}

#[tauri::command]
fn list_library_qa(state: State<'_, AppState>) -> AppResult<Vec<LibraryQaMessage>> {
    state.db.list_library_qa_messages()
}

#[tauri::command]
fn clear_library_qa(state: State<'_, AppState>) -> AppResult<()> {
    state.db.clear_library_qa_messages()
}

/// Sidebar semantic search: fused BM25 + embedding hits across all meetings.
#[tauri::command]
fn search_meetings_semantic(
    state: State<'_, AppState>,
    query: String,
) -> AppResult<Vec<library_qa::SemanticHit>> {
    let settings = state.db.get_settings()?;
    let api_key = crate::security::get_api_key("llm_api_key").ok().flatten();
    let model = library_qa::embedding_model_for(
        &settings.llm_provider,
        &settings.llm_model,
        &settings.embedding_model,
    );
    let hits = library_qa::retrieve(
        &state.db,
        &query,
        &settings.llm_provider,
        &settings.llm_base_url,
        api_key.as_deref(),
        model.as_deref(),
        20,
    );
    Ok(hits
        .into_iter()
        .map(|hit| library_qa::SemanticHit {
            meeting_id: hit.meeting_id,
            meeting_title: hit.meeting_title,
            snippet: library_qa::snippet_for(&hit.text, &query),
            start_ms: hit.start_ms,
            kind: hit.kind,
        })
        .collect())
}

#[tauri::command]
fn cancel_llm_stream(state: State<'_, AppState>, stream_id: String) -> AppResult<bool> {
    let tx = state.active_streams.lock().unwrap().remove(&stream_id);
    if let Some(sender) = tx {
        let _ = sender.send(());
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
fn take_recovered_meetings(state: State<'_, AppState>) -> Vec<String> {
    let mut guard = state.recovered_meetings.lock().unwrap();
    std::mem::take(&mut *guard)
}

#[tauri::command]
fn clear_meeting_qa(state: State<'_, AppState>, meeting_id: String) -> AppResult<()> {
    state.db.clear_qa_messages(&meeting_id)
}

#[tauri::command]
fn export_meeting_markdown(
    state: State<'_, AppState>,
    meeting_id: String,
    target_path: Option<String>,
) -> AppResult<String> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    let md = render_meeting_markdown(&meeting);
    if let Some(path) = target_path {
        std::fs::write(&path, &md)?;
    }
    Ok(md)
}

#[tauri::command]
fn export_meeting_audio(
    state: State<'_, AppState>,
    meeting_id: String,
    target_path: String,
) -> AppResult<()> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    if meeting.status == "recording" {
        return Err(AppError::InvalidState(
            "Stop recording before exporting audio.".into(),
        ));
    }
    let Some(path_str) = meeting.audio_path else {
        return Err(AppError::NotFound(
            "No audio recording available for this meeting.".into(),
        ));
    };
    let src = PathBuf::from(&path_str);
    let Ok(meta) = std::fs::metadata(&src) else {
        return Err(AppError::NotFound(
            "No audio recording available for this meeting.".into(),
        ));
    };
    if !meta.is_file() || meta.len() <= 44 {
        return Err(AppError::NotFound(
            "No audio recording available for this meeting.".into(),
        ));
    }

    let dest = PathBuf::from(&target_path);
    if dest.exists() {
        if let (Ok(c_src), Ok(c_dest)) = (src.canonicalize(), dest.canonicalize()) {
            if c_src == c_dest {
                return Ok(());
            }
        }
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::copy(&src, &dest)?;
    Ok(())
}

#[tauri::command]
fn create_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    dest_path: String,
    passphrase: Option<String>,
) -> AppResult<backup::BackupManifest> {
    let version = app.package_info().version.to_string();
    backup::create_backup(
        &state.db,
        &state.app_data_dir,
        Path::new(&dest_path),
        passphrase.as_deref(),
        &version,
        state.is_recording.load(Ordering::SeqCst),
    )
}

#[tauri::command]
fn inspect_backup(
    path: String,
    passphrase: Option<String>,
) -> AppResult<backup::BackupManifest> {
    backup::inspect_backup(Path::new(&path), passphrase.as_deref())
}

#[tauri::command]
fn restore_backup(
    state: State<'_, AppState>,
    path: String,
    passphrase: Option<String>,
) -> AppResult<backup::RestoreReport> {
    backup::restore_backup(
        &state.db,
        &state.app_data_dir,
        Path::new(&path),
        passphrase.as_deref(),
        state.is_recording.load(Ordering::SeqCst),
    )
}

#[tauri::command]
fn list_action_items(
    state: State<'_, AppState>,
    meeting_id: Option<String>,
    status: Option<String>,
) -> AppResult<Vec<ActionItem>> {
    state
        .db
        .list_action_items(meeting_id.as_deref(), status.as_deref())
}

#[tauri::command]
fn add_action_item(
    state: State<'_, AppState>,
    input: ActionItemInput,
) -> AppResult<ActionItem> {
    state.db.add_action_item(&input)
}

#[tauri::command]
fn update_action_item(
    state: State<'_, AppState>,
    id: String,
    patch: ActionItemPatch,
) -> AppResult<ActionItem> {
    state.db.update_action_item(&id, &patch)
}

#[tauri::command]
fn delete_action_item(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    state.db.delete_action_item(&id)
}

#[tauri::command]
fn count_open_overdue_action_items(state: State<'_, AppState>) -> AppResult<i64> {
    state.db.count_open_overdue_action_items()
}

#[tauri::command]
fn import_calendar_file(state: State<'_, AppState>, path: String) -> AppResult<usize> {
    calendar::import_calendar_file(&state.db, Path::new(&path))
}

#[tauri::command]
fn set_calendar_ics_url(url: Option<String>) -> AppResult<bool> {
    let trimmed = url.unwrap_or_default();
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        crate::security::set_api_key(calendar::ICS_URL_SLOT, "")?;
        Ok(false)
    } else {
        crate::security::set_api_key(calendar::ICS_URL_SLOT, trimmed)?;
        Ok(true)
    }
}

#[tauri::command]
fn list_calendar_events(state: State<'_, AppState>) -> AppResult<Vec<CalendarEvent>> {
    calendar::list_upcoming_events(&state.db)
}

#[tauri::command]
fn delete_calendar_event(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    state.db.delete_calendar_event(&id)
}

#[tauri::command]
async fn refresh_calendar_ics_url(state: State<'_, AppState>) -> AppResult<usize> {
    calendar::refresh_ics_url(&state.db).await
}

#[tauri::command]
fn get_meeting_brief(
    state: State<'_, AppState>,
    event_id: String,
) -> AppResult<Option<calendar::MeetingBrief>> {
    calendar::find_meeting_brief(&state.db, &event_id)
}

#[tauri::command]
fn get_hardware_info() -> HardwareInfo {
    detect_hardware()
}

#[tauri::command]
fn list_models(state: State<'_, AppState>) -> Vec<ModelStatus> {
    list_model_statuses(&state.app_data_dir)
}

#[tauri::command]
async fn download_model(
    app: AppHandle,
    state: State<'_, AppState>,
    artifact_id: String,
) -> AppResult<ModelStatus> {
    let settings = state.db.get_settings()?;
    download_artifact(
        app,
        &state.app_data_dir,
        &artifact_id,
        settings.strict_local_only,
    )
    .await
}

#[tauri::command]
fn delete_model(state: State<'_, AppState>, artifact_id: String) -> AppResult<()> {
    delete_artifact(&state.app_data_dir, &artifact_id)
}

#[tauri::command]
fn get_audio_url(state: State<'_, AppState>, meeting_id: String) -> AppResult<Option<String>> {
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

#[tauri::command]
fn list_sync_targets(state: State<'_, AppState>) -> AppResult<Vec<SyncTarget>> {
    state.db.list_sync_targets()
}

#[tauri::command]
fn upsert_sync_target(
    state: State<'_, AppState>,
    input: SyncTargetInput,
) -> AppResult<SyncTarget> {
    state.db.upsert_sync_target(input)
}

#[tauri::command]
fn delete_sync_target(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.delete_sync_target(&id)
}

#[tauri::command]
async fn test_sync_target(
    state: State<'_, AppState>,
    kind: String,
    target_id: Option<String>,
    config: serde_json::Value,
    secret_override: Option<String>,
) -> AppResult<SyncTestResult> {
    test_sync_target_connection(
        &state.db,
        &kind,
        target_id.as_deref(),
        &config,
        secret_override.as_deref(),
    )
    .await
}

#[tauri::command]
async fn search_notion_targets(
    state: State<'_, AppState>,
    target_id: Option<String>,
    token_override: Option<String>,
    query: Option<String>,
) -> AppResult<Vec<NotionSearchTarget>> {
    search_notion_targets_for_ui(
        &state.db,
        target_id.as_deref(),
        token_override.as_deref(),
        query.as_deref(),
    )
    .await
}

#[tauri::command]
fn list_meeting_sync_states(
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<Vec<MeetingSyncState>> {
    state.db.list_meeting_sync_states(&meeting_id)
}

#[tauri::command]
async fn sync_meeting_now(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    target_id: Option<String>,
) -> AppResult<Vec<MeetingSyncState>> {
    state
        .sync_manager
        .sync_meeting_now(&app, &state.db, &meeting_id, target_id.as_deref())
        .await
}

#[tauri::command]
async fn sync_target_all_meetings(
    app: AppHandle,
    state: State<'_, AppState>,
    target_id: String,
    force: Option<bool>,
) -> AppResult<SyncBatchSummary> {
    state
        .sync_manager
        .sync_all_meetings_for_target(&app, &state.db, &target_id, force.unwrap_or(false))
        .await
}

#[tauri::command]
fn open_external_url(url: String) -> AppResult<()> {
    let parsed = url::Url::parse(url.trim())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(AppError::InvalidState(
            "Only http and https URLs can be opened.".into(),
        ));
    }
    let href = parsed.to_string();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &href])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&href).spawn()?;
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(&href).spawn()?;
    }

    Ok(())
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Open Folio by Za-Labs", true, None::<&str>)?;
    let toggle_rec_item = MenuItem::with_id(
        app,
        "toggle-recording",
        "Start / Stop Recording",
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit Folio by Za-Labs", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &toggle_rec_item, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Folio by Za-Labs — Local Meeting Notes")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "toggle-recording" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                let _ = app.emit("tray-toggle-recording", Uuid::new_v4().to_string());
            }
            "quit" => {
                let state = app.state::<AppState>();
                let maybe_handle = state.recording.lock().unwrap().take();
                if let Some(handle) = maybe_handle {
                    state.is_recording.store(false, Ordering::SeqCst);
                    let mid = handle.meeting_id.clone();
                    let is_resume = handle.is_resume;
                    let base_wav_path = handle.base_wav_path.clone();
                    let (wav_path, duration_secs) = handle.stop();
                    if is_resume {
                        let part_has_audio = std::fs::metadata(&wav_path)
                            .map(|m| m.is_file() && m.len() > 44)
                            .unwrap_or(false);
                        let merged_secs = if part_has_audio {
                            append_stereo_16k_wav(&base_wav_path, &wav_path).unwrap_or(duration_secs)
                        } else {
                            duration_secs
                        };
                        let _ = std::fs::remove_file(&wav_path);
                        let audio_str = if base_wav_path.is_file() {
                            Some(base_wav_path.to_string_lossy().into_owned())
                        } else {
                            None
                        };
                        let _ = state.db.set_meeting_audio_and_status(
                            &mid,
                            audio_str.as_deref(),
                            Some(merged_secs.max(duration_secs)),
                            "ready",
                        );
                    } else {
                        let _ = state.db.set_meeting_audio_and_status(
                            &mid,
                            Some(&wav_path.to_string_lossy()),
                            Some(duration_secs),
                            "ready",
                        );
                    }
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| {
                    dirs::data_dir()
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join("Folio")
                });
            std::fs::create_dir_all(&app_data_dir)?;

            let db_path = app_data_dir.join("folio.db");
            let db = Arc::new(
                Database::open(&db_path)
                    .map_err(|e| std::io::Error::other(e.to_string()))?,
            );
            let recovered_meetings = db
                .recover_interrupted_meetings_in(Some(&app_data_dir.join("recordings")))
                .unwrap_or_default();
            let _ = db.apply_audio_retention();

            let is_recording = Arc::new(AtomicBool::new(false));
            spawn_meeting_detector(app.handle().clone(), db.clone(), is_recording.clone());
            let audio_server = start_audio_server(db.clone())
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            let sync_manager = Arc::new(SyncManager::new());
            spawn_retry_worker(app.handle().clone(), db.clone(), sync_manager.clone());

            let (config_tx, _) = tokio::sync::watch::channel(ConfigRevisions::default());

            // Scheduled backups run once at startup when due (daily/weekly
            // granularity makes a startup check sufficient for a desktop app).
            {
                let auto_db = db.clone();
                let auto_dir = app_data_dir.clone();
                let auto_recording = is_recording.clone();
                let auto_version = app.handle().package_info().version.to_string();
                tauri::async_runtime::spawn(async move {
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = backup::run_auto_backup_if_due(
                            &auto_db,
                            &auto_dir,
                            &auto_version,
                            auto_recording.load(Ordering::SeqCst),
                        );
                    })
                    .await;
                });
            }

            // Calendar subscription refresh: once at startup, then every 6h.
            // No-ops when no URL is configured or Strict Local-Only is on.
            {
                let cal_db = db.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        let _ = calendar::refresh_ics_url(&cal_db).await;
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 60 * 60)).await;
                    }
                });
            }

            app.manage(AppState {
                db,
                app_data_dir,
                recording: Mutex::new(None),
                is_recording,
                audio_server,
                active_streams: Arc::new(Mutex::new(HashMap::new())),
                recovered_meetings: Mutex::new(recovered_meetings),
                config_tx,
                sync_manager,
            });

            let _ = setup_tray(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let state = window.state::<AppState>();
                    if state.is_recording.load(Ordering::SeqCst) {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            list_meetings,
            get_meeting,
            create_meeting,
            update_meeting,
            delete_meeting,
            rename_speaker,
            list_all_tags,
            add_speaker,
            merge_speakers,
            update_transcript_segment,
            list_templates,
            upsert_template,
            delete_template,
            get_audio_devices,
            get_recording_status,
            pause_recording,
            resume_recording,
            start_recording,
            stop_recording,
            import_audio_file,
            retranscribe_meeting,
            discover_llm_models,
            enhance_meeting_notes,
            ask_meeting_ai,
            ask_library_ai,
            list_library_qa,
            clear_library_qa,
            search_meetings_semantic,
            cancel_llm_stream,
            take_recovered_meetings,
            clear_meeting_qa,
            export_meeting_markdown,
            export_meeting_audio,
            create_backup,
            inspect_backup,
            restore_backup,
            list_action_items,
            add_action_item,
            update_action_item,
            delete_action_item,
            count_open_overdue_action_items,
            import_calendar_file,
            set_calendar_ics_url,
            list_calendar_events,
            delete_calendar_event,
            refresh_calendar_ics_url,
            get_meeting_brief,
            get_hardware_info,
            list_models,
            download_model,
            delete_model,
            get_audio_url,
            list_sync_targets,
            upsert_sync_target,
            delete_sync_target,
            test_sync_target,
            search_notion_targets,
            list_meeting_sync_states,
            sync_meeting_now,
            sync_target_all_meetings,
            open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Folio");
}
