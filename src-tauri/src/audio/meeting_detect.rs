use crate::db::Database;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetectedPayload {
    pub app_name: String,
    pub detected_at: String,
}

#[cfg(target_os = "windows")]
fn find_active_mic_app() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let base = hkcu
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged")
        .ok()?;

    let known_apps = [
        ("zoom", "Zoom"),
        ("teams", "Microsoft Teams"),
        ("discord", "Discord"),
        ("slack", "Slack"),
        ("webex", "Webex"),
        ("meet", "Google Meet"),
        ("chrome", "Browser Call (Chrome)"),
        ("msedge", "Browser Call (Edge)"),
        ("firefox", "Browser Call (Firefox)"),
    ];

    for name in base.enum_keys().flatten() {
        if let Ok(sub) = base.open_subkey(&name) {
            let stop_time: u64 = sub.get_value("LastUsedTimeStop").unwrap_or(1);
            let start_time: u64 = sub.get_value("LastUsedTimeStart").unwrap_or(0);
            if start_time > 0 && stop_time == 0 {
                let lower = name.to_ascii_lowercase();
                for (needle, label) in known_apps {
                    if lower.contains(needle) {
                        return Some(label.to_string());
                    }
                }
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn find_active_mic_app() -> Option<String> {
    use std::process::Command;

    let audio_active = Command::new("ioreg")
        .args(["-r", "-c", "IOAudioEngine"])
        .output()
        .ok()
        .map(|o| {
            let s = String::from_utf8_lossy(&o.stdout);
            s.contains("\"IOAudioEngineState\" = 1")
        })
        .unwrap_or(false)
        || Command::new("pmset")
            .args(["-g", "assertions"])
            .output()
            .ok()
            .map(|o| {
                let s = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
                s.contains("coreaudiod")
            })
            .unwrap_or(false);

    if !audio_active {
        return None;
    }

    let ps = Command::new("ps").args(["-axo", "comm"]).output().ok()?;
    let procs = String::from_utf8_lossy(&ps.stdout).to_ascii_lowercase();
    let known_apps = [
        ("zoom.us", "Zoom"),
        ("microsoft teams", "Microsoft Teams"),
        ("msteams", "Microsoft Teams"),
        ("discord", "Discord"),
        ("slack", "Slack"),
        ("webex", "Webex"),
        ("facetime", "FaceTime"),
    ];

    for (needle, label) in known_apps {
        if procs.contains(needle) {
            return Some(label.to_string());
        }
    }
    None
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn find_active_mic_app() -> Option<String> {
    None
}

pub fn spawn_meeting_detector(
    app: AppHandle,
    db: Arc<Database>,
    is_recording: Arc<AtomicBool>,
) {
    tauri::async_runtime::spawn(async move {
        let mut cooldowns: HashMap<String, Instant> = HashMap::new();
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if is_recording.load(Ordering::Relaxed) {
                continue;
            }
            let enabled = db
                .get_settings()
                .map(|s| s.meeting_detection_enabled)
                .unwrap_or(false);
            if !enabled {
                continue;
            }
            if let Some(app_name) = find_active_mic_app() {
                let now = Instant::now();
                let should_notify = cooldowns
                    .get(&app_name)
                    .map(|last| now.duration_since(*last) > Duration::from_secs(600))
                    .unwrap_or(true);
                if should_notify {
                    cooldowns.insert(app_name.clone(), now);
                    let _ = app.emit(
                        "meeting-detected",
                        MeetingDetectedPayload {
                            app_name,
                            detected_at: chrono::Utc::now().to_rfc3339(),
                        },
                    );
                }
            }
        }
    });
}
