use super::Database;
use crate::error::AppResult;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub stt_provider: String,
    pub stt_base_url: String,
    pub stt_model: String,
    pub stt_live_model: String,
    pub stt_prompt: String,
    pub stt_has_api_key: bool,
    pub llm_provider: String,
    pub llm_base_url: String,
    pub llm_model: String,
    pub llm_has_api_key: bool,
    pub strict_local_only: bool,
    pub theme: String,
    pub audio_retention: String,
    pub obsidian_vault_path: String,
    pub meeting_detection_enabled: bool,
    pub default_language: String,
    pub default_summary_language: String,
    pub onboarding_completed: bool,
    pub mic_device_id: String,
    pub loopback_device_id: String,
    pub diarization_enabled: bool,
    pub live_stt_use_local: bool,
    pub live_notes_enabled: bool,
    pub live_notes_interval_secs: i64,
    pub auto_enhance_after_transcription: bool,
    pub auto_title_enabled: bool,
    pub backup_folder: String,
    /// "manual" | "daily" | "weekly"
    pub backup_interval: String,
    /// Whether a secret iCal subscription URL is stored in the keychain.
    pub calendar_has_ics_url: bool,
    /// Optional explicit embedding model override; empty = provider heuristic.
    pub embedding_model: String,
    /// RFC3339 timestamp of the last successful backup; empty if never.
    pub backup_last_at: String,
    /// Consolidated daily local OS due-date reminders for open action items.
    pub action_reminders_enabled: bool,
    /// Local YYYY-MM-DD date when the last daily reminder notification fired.
    pub action_reminder_last_date: String,
    /// Cross-platform global shortcut strings (empty = disabled).
    pub global_shortcut_record: String,
    pub global_shortcut_bookmark: String,
    pub global_shortcut_pause: String,
    /// Floating Mini Call Pill behavior ("auto_unfocused" | "always_recording" | "manual").
    pub mini_pill_mode: String,
    /// Saved physical window coordinates for the floating Mini Call Pill.
    pub mini_pill_x: String,
    pub mini_pill_y: String,
    /// Embedding backend policy ("auto" | "local" | "provider" | "off").
    pub embedding_backend: String,
    /// Bring-your-own OAuth client IDs for Google & Microsoft calendars.
    pub calendar_google_client_id: String,
    pub calendar_ms_client_id: String,
    /// Whether OAuth token bundles are present in the OS keychain.
    pub calendar_google_connected: bool,
    pub calendar_ms_connected: bool,
    /// Whether an optional Google OAuth client secret is stored in the OS keychain.
    pub calendar_google_has_secret: bool,
    /// Cached account display email for connected OAuth calendars.
    pub calendar_google_account: String,
    pub calendar_ms_account: String,
}

pub(super) fn seed_default_settings(conn: &Connection) -> AppResult<()> {
    let default_live_model = if cfg!(not(test)) {
        let hw = crate::models::catalog::detect_hardware();
        if hw.vram_mb.unwrap_or(0) >= 4000 || (hw.os == "macos" && hw.arch == "aarch64") {
            "whisper-large-v3-turbo-q5_0"
        } else {
            "whisper-small"
        }
    } else {
        "whisper-small"
    };

    let defaults = [
        ("stt_provider", "local"),
        ("stt_base_url", "https://api.openai.com/v1"),
        ("stt_model", "whisper-large-v3-turbo-q5_0"),
        ("stt_live_model", default_live_model),
        ("stt_prompt", ""),
        ("llm_provider", "local_ollama"),
        ("llm_base_url", "http://localhost:11434/v1"),
        ("llm_model", "llama3.2"),
        ("strict_local_only", "false"),
        ("theme", "system"),
        ("audio_retention", "keep_forever"),
        ("obsidian_vault_path", ""),
        ("meeting_detection_enabled", "true"),
        ("default_language", "auto"),
        ("default_summary_language", "same"),
        ("onboarding_completed", "false"),
        ("mic_device_id", ""),
        ("loopback_device_id", ""),
        ("diarization_enabled", "true"),
        ("live_stt_use_local", "false"),
        ("live_notes_enabled", "true"),
        ("live_notes_interval_secs", "60"),
        ("auto_enhance_after_transcription", "true"),
        ("auto_title_enabled", "true"),
        ("backup_folder", ""),
        ("backup_interval", "manual"),
        ("backup_last_at", ""),
        ("embedding_model", ""),
        ("embedding_backend", "auto"),
        ("action_reminders_enabled", "true"),
        ("action_reminder_last_date", ""),
        ("global_shortcut_record", "CommandOrControl+Shift+R"),
        ("global_shortcut_bookmark", "CommandOrControl+Shift+B"),
        ("global_shortcut_pause", ""),
        ("mini_pill_mode", "auto_unfocused"),
        ("mini_pill_x", ""),
        ("mini_pill_y", ""),
        ("calendar_google_client_id", ""),
        ("calendar_ms_client_id", ""),
        ("calendar_google_account", ""),
        ("calendar_ms_account", ""),
    ];

    for (k, v) in defaults {
        conn.execute(
            "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
            params![k, v],
        )?;
    }
    Ok(())
}

impl Database {
    pub fn get_settings(&self) -> AppResult<AppSettings> {
        let map = self.with_read(|conn| {
            let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut map = HashMap::new();
            for row in rows {
                let (k, v) = row?;
                map.insert(k, v);
            }
            Ok(map)
        })?;

        let get = |k: &str, default: &str| map.get(k).cloned().unwrap_or_else(|| default.into());
        let get_bool = |k: &str, default: bool| match map.get(k).map(|s| s.as_str()) {
            Some("true") => true,
            Some("false") => false,
            _ => default,
        };

        Ok(AppSettings {
            stt_provider: get("stt_provider", "local"),
            stt_base_url: get("stt_base_url", "https://api.openai.com/v1"),
            stt_model: get("stt_model", "whisper-large-v3-turbo-q5_0"),
            stt_live_model: get("stt_live_model", "whisper-small"),
            stt_prompt: get("stt_prompt", ""),
            stt_has_api_key: crate::security::has_api_key("stt_api_key"),
            llm_provider: get("llm_provider", "local_ollama"),
            llm_base_url: get("llm_base_url", "http://localhost:11434/v1"),
            llm_model: get("llm_model", "llama3.2"),
            llm_has_api_key: crate::security::has_api_key("llm_api_key"),
            strict_local_only: get_bool("strict_local_only", false),
            theme: get("theme", "system"),
            audio_retention: get("audio_retention", "keep_forever"),
            obsidian_vault_path: get("obsidian_vault_path", ""),
            meeting_detection_enabled: get_bool("meeting_detection_enabled", true),
            default_language: get("default_language", "auto"),
            default_summary_language: get("default_summary_language", "same"),
            onboarding_completed: get_bool("onboarding_completed", false),
            mic_device_id: get("mic_device_id", ""),
            loopback_device_id: get("loopback_device_id", ""),
            diarization_enabled: get_bool("diarization_enabled", true),
            live_stt_use_local: get_bool("live_stt_use_local", false),
            live_notes_enabled: get_bool("live_notes_enabled", true),
            live_notes_interval_secs: get("live_notes_interval_secs", "60")
                .parse::<i64>()
                .unwrap_or(60)
                .clamp(15, 600),
            auto_enhance_after_transcription: get_bool("auto_enhance_after_transcription", true),
            auto_title_enabled: get_bool("auto_title_enabled", true),
            backup_folder: get("backup_folder", ""),
            backup_interval: get("backup_interval", "manual"),
            calendar_has_ics_url: crate::security::has_api_key("calendar_ics_url"),
            backup_last_at: get("backup_last_at", ""),
            embedding_model: get("embedding_model", ""),
            embedding_backend: get("embedding_backend", "auto"),
            action_reminders_enabled: get_bool("action_reminders_enabled", true),
            action_reminder_last_date: get("action_reminder_last_date", ""),
            global_shortcut_record: get("global_shortcut_record", "CommandOrControl+Shift+R"),
            global_shortcut_bookmark: get("global_shortcut_bookmark", "CommandOrControl+Shift+B"),
            global_shortcut_pause: get("global_shortcut_pause", ""),
            mini_pill_mode: get("mini_pill_mode", "auto_unfocused"),
            mini_pill_x: get("mini_pill_x", ""),
            mini_pill_y: get("mini_pill_y", ""),
            calendar_google_client_id: get("calendar_google_client_id", ""),
            calendar_ms_client_id: get("calendar_ms_client_id", ""),
            calendar_google_connected: crate::security::has_api_key("calendar_google_tokens"),
            calendar_ms_connected: crate::security::has_api_key("calendar_ms_tokens"),
            calendar_google_has_secret: crate::security::has_api_key(
                "calendar_google_client_secret",
            ),
            calendar_google_account: get("calendar_google_account", ""),
            calendar_ms_account: get("calendar_ms_account", ""),
        })
    }

    pub fn update_settings(&self, patch: HashMap<String, String>) -> AppResult<AppSettings> {
        self.with_write(|conn| {
            for (k, v) in patch {
                if k == "stt_api_key" || k == "llm_api_key" || k == "calendar_google_client_secret"
                {
                    crate::security::set_api_key(&k, &v)?;
                    continue;
                }
                let final_val = if k == "backup_folder" || k == "obsidian_vault_path" {
                    crate::security::validate_directory_setting(&v, &k)?
                } else {
                    v
                };
                conn.execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![k, final_val],
                )?;
            }
            Ok(())
        })?;
        self.get_settings()
    }
}
