pub mod audio;
pub mod backup;
pub mod calendar;
pub mod calendar_oauth;
pub mod call_pill;
pub mod commands;
pub mod db;
pub mod email_draft;
pub mod error;
pub mod export;
pub mod llm;
pub mod models;
pub mod reminders;
pub mod security;
pub mod shortcuts;
pub mod stt;
pub mod sync;

use crate::audio::capture::RecordingHandle;
use crate::audio::meeting_detect::spawn_meeting_detector;
use crate::audio::server::{start_audio_server, AudioServerInfo};
use crate::audio::wav_repair::append_stereo_16k_wav;
use crate::db::Database;
use crate::llm::client::StreamRegistry;
use crate::llm::library_qa::ChunkRebuildManager;
use crate::sync::{spawn_retry_worker, SyncManager};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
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
    pub main_window_focused: AtomicBool,
    pub pill_manual_open: AtomicBool,
    pub audio_server: AudioServerInfo,
    pub active_streams: StreamRegistry,
    pub recovered_meetings: Mutex<Vec<String>>,
    pub config_tx: tokio::sync::watch::Sender<ConfigRevisions>,
    pub sync_manager: Arc<SyncManager>,
    pub chunk_manager: Arc<ChunkRebuildManager>,
    pub import_cancellations: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatus {
    pub is_recording: bool,
    pub is_paused: bool,
    pub meeting_id: Option<String>,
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
                call_pill::hide_call_pill(app);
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
                            append_stereo_16k_wav(&base_wav_path, &wav_path)
                                .unwrap_or(duration_secs)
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
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(shortcuts::register_plugin());

    builder
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir().unwrap_or_else(|_| {
                dirs::data_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("Folio")
            });
            std::fs::create_dir_all(&app_data_dir)?;

            let db_path = app_data_dir.join("folio.db");
            let db = Arc::new(
                Database::open(&db_path).map_err(|e| std::io::Error::other(e.to_string()))?,
            );
            let recovered_meetings = db
                .recover_interrupted_meetings_in(Some(&app_data_dir.join("recordings")))
                .unwrap_or_default();
            let _ = db.apply_audio_retention();

            let is_recording = Arc::new(AtomicBool::new(false));
            spawn_meeting_detector(app.handle().clone(), db.clone(), is_recording.clone());
            let audio_server =
                start_audio_server(db.clone()).map_err(|e| std::io::Error::other(e.to_string()))?;
            let sync_manager = Arc::new(SyncManager::new());
            spawn_retry_worker(app.handle().clone(), db.clone(), sync_manager.clone());
            reminders::spawn_due_reminder_worker(app.handle().clone(), db.clone());

            let chunk_manager = Arc::new(ChunkRebuildManager::new());
            let (config_tx, _) = tokio::sync::watch::channel(ConfigRevisions::default());

            if let Ok(settings) = db.get_settings() {
                let _ = shortcuts::sync_global_shortcuts(app.handle(), &settings);
            }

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

            {
                let cal_db = db.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        let _ = calendar::refresh_ics_url(&cal_db).await;
                        let _ = calendar_oauth::sync_all_connected_calendars(&cal_db).await;
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 60 * 60)).await;
                    }
                });
            }

            app.manage(AppState {
                db,
                app_data_dir,
                recording: Mutex::new(None),
                is_recording,
                main_window_focused: AtomicBool::new(true),
                pill_manual_open: AtomicBool::new(false),
                audio_server,
                active_streams: Arc::new(Mutex::new(HashMap::new())),
                recovered_meetings: Mutex::new(recovered_meetings),
                config_tx,
                sync_manager,
                chunk_manager,
                import_cancellations: Mutex::new(HashMap::new()),
            });

            let _ = setup_tray(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                tauri::WindowEvent::Focused(focused) => {
                    let state = window.state::<AppState>();
                    state.main_window_focused.store(*focused, Ordering::SeqCst);
                    call_pill::sync_call_pill_visibility(window.app_handle());
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    let state = window.state::<AppState>();
                    if state.is_recording.load(Ordering::SeqCst) {
                        api.prevent_close();
                        state.main_window_focused.store(false, Ordering::SeqCst);
                        let _ = window.hide();
                        call_pill::sync_call_pill_visibility(window.app_handle());
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::meetings::get_settings,
            commands::meetings::update_settings,
            commands::meetings::list_meetings,
            commands::meetings::get_meeting,
            commands::meetings::create_meeting,
            commands::meetings::update_meeting,
            commands::meetings::delete_meeting,
            commands::meetings::set_meeting_pinned,
            commands::meetings::bulk_move_meetings_to_folder,
            commands::meetings::bulk_add_tag_to_meetings,
            commands::meetings::bulk_delete_meetings,
            commands::meetings::rename_speaker,
            commands::meetings::list_voice_profiles,
            commands::meetings::delete_voice_profile,
            commands::meetings::delete_all_voice_profiles,
            commands::meetings::get_voiceprint_status,
            commands::meetings::dismiss_speaker_suggestion,
            commands::meetings::list_all_tags,
            commands::meetings::add_speaker,
            commands::meetings::merge_speakers,
            commands::meetings::update_transcript_segment,
            commands::meetings::list_templates,
            commands::meetings::upsert_template,
            commands::meetings::delete_template,
            commands::meetings::list_folders,
            commands::meetings::upsert_folder,
            commands::meetings::delete_folder,
            commands::meetings::list_note_revisions,
            commands::meetings::restore_note_revision,
            commands::meetings::list_glossary_terms,
            commands::meetings::upsert_glossary_term,
            commands::meetings::delete_glossary_term,
            commands::meetings::apply_glossary_to_meeting,
            commands::recording::get_audio_devices,
            commands::recording::get_recording_status,
            commands::recording::pause_recording,
            commands::recording::resume_recording,
            commands::recording::start_recording,
            commands::recording::stop_recording,
            commands::recording::import_audio_file,
            commands::recording::cancel_audio_import,
            commands::recording::retranscribe_meeting,
            commands::recording::add_meeting_bookmark,
            commands::recording::update_meeting_bookmark,
            commands::recording::delete_meeting_bookmark,
            commands::recording::get_audio_url,
            commands::recording::show_main_window,
            commands::recording::toggle_call_pill,
            commands::recording::set_call_pill_expanded,
            commands::recording::append_recording_quick_note,
            commands::llm::discover_llm_models,
            commands::llm::enhance_meeting_notes,
            commands::llm::ask_meeting_ai,
            commands::llm::ask_library_ai,
            commands::llm::list_library_qa,
            commands::llm::clear_library_qa,
            commands::llm::search_meetings_semantic,
            commands::llm::reindex_all_meetings,
            commands::llm::cancel_llm_stream,
            commands::llm::clear_meeting_qa,
            commands::actions_calendar::list_action_items,
            commands::actions_calendar::list_action_items_inbox,
            commands::actions_calendar::add_action_item,
            commands::actions_calendar::update_action_item,
            commands::actions_calendar::delete_action_item,
            commands::actions_calendar::count_open_overdue_action_items,
            commands::actions_calendar::import_calendar_file,
            commands::actions_calendar::set_calendar_ics_url,
            commands::actions_calendar::list_calendar_events,
            commands::actions_calendar::delete_calendar_event,
            commands::actions_calendar::refresh_calendar_ics_url,
            commands::actions_calendar::get_meeting_brief,
            commands::actions_calendar::create_meeting_from_calendar_event,
            commands::actions_calendar::connect_calendar_oauth,
            commands::actions_calendar::sync_calendar_oauth,
            commands::actions_calendar::disconnect_calendar_oauth,
            commands::system::take_recovered_meetings,
            commands::system::export_meeting_markdown,
            commands::system::export_meeting_html,
            commands::system::export_meeting_transcript,
            commands::system::export_meeting_audio,
            commands::system::export_meetings_bundle,
            commands::system::pick_backup_folder,
            commands::system::create_backup,
            commands::system::inspect_backup,
            commands::system::restore_backup,
            commands::system::get_hardware_info,
            commands::system::list_models,
            commands::system::download_model,
            commands::system::delete_model,
            commands::system::list_sync_targets,
            commands::system::upsert_sync_target,
            commands::system::delete_sync_target,
            commands::system::test_sync_target,
            commands::system::search_notion_targets,
            commands::system::list_meeting_sync_states,
            commands::system::sync_meeting_now,
            commands::system::sync_target_all_meetings,
            commands::system::open_external_url,
            commands::system::get_email_draft,
            commands::system::open_mail_draft,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Folio");
}
