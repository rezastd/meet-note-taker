use crate::commands::recording::create_bookmark_for_meeting;
use crate::db::AppSettings;
use crate::AppState;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn register_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri_plugin_global_shortcut::{Shortcut, ShortcutState};

    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            let state = app.state::<AppState>();
            let Ok(settings) = state.db.get_settings() else {
                return;
            };
            let matches = |configured: &str| -> bool {
                let trimmed = configured.trim();
                if trimmed.is_empty() {
                    return false;
                }
                trimmed
                    .parse::<Shortcut>()
                    .is_ok_and(|parsed| parsed == *shortcut)
            };

            if matches(&settings.global_shortcut_record) {
                let _ = app.emit("tray-toggle-recording", Uuid::new_v4().to_string());
            } else if matches(&settings.global_shortcut_bookmark) {
                if state.is_recording.load(Ordering::SeqCst) {
                    let active = {
                        let guard = state.recording.lock().unwrap();
                        guard
                            .as_ref()
                            .map(|h| (h.meeting_id.clone(), h.current_elapsed_ms()))
                    };
                    if let Some((meeting_id, ms)) = active {
                        let _ = create_bookmark_for_meeting(app, &state.db, &meeting_id, ms, None);
                    }
                }
            } else if matches(&settings.global_shortcut_pause) {
                let paused_state = {
                    let guard = state.recording.lock().unwrap();
                    guard.as_ref().map(|h| {
                        let next = !h.is_paused();
                        h.set_paused(next);
                        if let Some(tray) = app.tray_by_id("main-tray") {
                            let tooltip = if next {
                                "Folio by Za-Labs — Recording paused"
                            } else {
                                "Folio by Za-Labs — Recording in progress"
                            };
                            let _ = tray.set_tooltip(Some(tooltip));
                        }
                        next
                    })
                };
                if let Some(is_paused) = paused_state {
                    let _ = app.emit("recording-paused-changed", is_paused);
                }
            }
        })
        .build()
}

/// Synchronizes OS-level global shortcuts with `settings`, returning any
/// non-fatal parse/conflict warnings instead of failing startup.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn sync_global_shortcuts(app: &AppHandle, settings: &AppSettings) -> Vec<String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

    let mut warnings = Vec::new();
    let manager = app.global_shortcut();
    let _ = manager.unregister_all();

    let entries = [
        ("Record toggle", settings.global_shortcut_record.as_str()),
        (
            "Bookmark moment",
            settings.global_shortcut_bookmark.as_str(),
        ),
        ("Pause / resume", settings.global_shortcut_pause.as_str()),
    ];

    for (label, raw) in entries {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed.parse::<Shortcut>() {
            Ok(sc) => {
                if let Err(err) = manager.register(sc) {
                    warnings.push(format!("{label} shortcut '{trimmed}' unavailable: {err}"));
                }
            }
            Err(err) => {
                warnings.push(format!("Invalid {label} shortcut '{trimmed}': {err}"));
            }
        }
    }

    warnings
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn sync_global_shortcuts(_app: &AppHandle, _settings: &AppSettings) -> Vec<String> {
    Vec::new()
}
