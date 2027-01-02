use crate::backup;
use crate::db::{MeetingSyncState, SyncTarget, SyncTargetInput};
use crate::error::{AppError, AppResult};
use crate::export::{
    copy_validated_export_file, render_meeting_html, render_meeting_markdown,
    render_transcript_srt, render_transcript_txt, render_transcript_vtt, sanitize_filename,
    write_validated_export_file,
};
use crate::models::catalog::{detect_hardware, HardwareInfo, ModelStatus};
use crate::models::manager::{delete_artifact, download_artifact, list_model_statuses};
use crate::sync::{
    search_notion_targets_for_ui, test_sync_target_connection, NotionSearchTarget,
    SyncBatchSummary, SyncTestResult,
};
use crate::AppState;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::{DialogExt, FilePath};

fn open_export_save_dialog(
    app: &AppHandle,
    window: &tauri::Window,
    default_file_name: &str,
    filter_name: &str,
    allowed_exts: &[&str],
) -> tokio::sync::oneshot::Receiver<Option<FilePath>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_parent(window)
        .set_file_name(default_file_name)
        .add_filter(filter_name, allowed_exts)
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    rx
}

async fn await_export_save_dialog(
    rx: tokio::sync::oneshot::Receiver<Option<FilePath>>,
) -> AppResult<Option<PathBuf>> {
    let picked = rx
        .await
        .map_err(|_| AppError::InvalidState("Save dialog closed unexpectedly.".into()))?;
    match picked {
        Some(file_path) => file_path
            .into_path()
            .map(Some)
            .map_err(|e| AppError::InvalidState(format!("Unsupported export path: {e}"))),
        None => Ok(None),
    }
}

#[tauri::command]
pub fn take_recovered_meetings(state: State<'_, AppState>) -> Vec<String> {
    let mut guard = state.recovered_meetings.lock().unwrap();
    std::mem::take(&mut *guard)
}

#[tauri::command]
pub async fn export_meeting_markdown(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    save_to_file: Option<bool>,
) -> AppResult<Option<String>> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    let md = render_meeting_markdown(&meeting);
    if !save_to_file.unwrap_or(false) {
        return Ok(Some(md));
    }
    const ALLOWED_EXTS: &[&str] = &["md", "markdown"];
    let default_name = format!("{}.md", sanitize_filename(&meeting.title));
    let rx = open_export_save_dialog(&app, &window, &default_name, "Markdown", ALLOWED_EXTS);
    let Some(dest) = await_export_save_dialog(rx).await? else {
        return Ok(None);
    };
    write_validated_export_file(&dest, ALLOWED_EXTS, md.as_bytes())?;
    Ok(Some(md))
}

#[tauri::command]
pub async fn export_meeting_html(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    include_transcript: Option<bool>,
    save_to_file: Option<bool>,
) -> AppResult<Option<String>> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    let html = render_meeting_html(&meeting, include_transcript.unwrap_or(true));
    if !save_to_file.unwrap_or(false) {
        return Ok(Some(html));
    }
    const ALLOWED_EXTS: &[&str] = &["html", "htm"];
    let default_name = format!("{}.html", sanitize_filename(&meeting.title));
    let rx = open_export_save_dialog(&app, &window, &default_name, "Editorial HTML", ALLOWED_EXTS);
    let Some(dest) = await_export_save_dialog(rx).await? else {
        return Ok(None);
    };
    write_validated_export_file(&dest, ALLOWED_EXTS, html.as_bytes())?;
    Ok(Some(html))
}

#[tauri::command]
pub async fn export_meeting_transcript(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    format: String,
    save_to_file: Option<bool>,
) -> AppResult<Option<String>> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    let (rendered, ext, filter_name) = match format.trim().to_ascii_lowercase().as_str() {
        "srt" => (render_transcript_srt(&meeting), "srt", "SubRip Subtitles"),
        "vtt" => (render_transcript_vtt(&meeting), "vtt", "WebVTT Subtitles"),
        "txt" => (
            render_transcript_txt(&meeting),
            "txt",
            "Plain Text Transcript",
        ),
        other => {
            return Err(AppError::InvalidState(format!(
                "Unsupported transcript export format: {other}"
            )))
        }
    };
    if !save_to_file.unwrap_or(false) {
        return Ok(Some(rendered));
    }
    let allowed_exts = [ext];
    let default_name = format!("{}.{ext}", sanitize_filename(&meeting.title));
    let rx = open_export_save_dialog(&app, &window, &default_name, filter_name, &allowed_exts);
    let Some(dest) = await_export_save_dialog(rx).await? else {
        return Ok(None);
    };
    write_validated_export_file(&dest, &allowed_exts, rendered.as_bytes())?;
    Ok(Some(rendered))
}

#[tauri::command]
pub async fn export_meeting_audio(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<bool> {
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

    const ALLOWED_EXTS: &[&str] = &["wav"];
    let default_name = format!("{}.wav", sanitize_filename(&meeting.title));
    let rx = open_export_save_dialog(&app, &window, &default_name, "WAV Audio", ALLOWED_EXTS);
    let Some(dest) = await_export_save_dialog(rx).await? else {
        return Ok(false);
    };
    copy_validated_export_file(&src, &dest, ALLOWED_EXTS)?;
    Ok(true)
}

#[tauri::command]
pub async fn export_meetings_bundle(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_ids: Vec<String>,
    format: String,
    include_transcript: Option<bool>,
) -> AppResult<Option<usize>> {
    let mut seen = std::collections::HashSet::new();
    let mut unique_ids = Vec::new();
    for raw in meeting_ids {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            unique_ids.push(trimmed.to_string());
        }
    }
    if unique_ids.is_empty() {
        return Err(AppError::InvalidState(
            "Select at least one meeting to export.".into(),
        ));
    }
    let normalized = format.trim().to_ascii_lowercase();
    if !matches!(normalized.as_str(), "markdown" | "md" | "html") {
        return Err(AppError::InvalidState(format!(
            "Unsupported bundle export format: {normalized}"
        )));
    }

    let mut meetings = Vec::with_capacity(unique_ids.len());
    for id in &unique_ids {
        meetings.push(state.db.get_meeting(id)?);
    }

    const ALLOWED_EXTS: &[&str] = &["zip"];
    let stamp = chrono::Local::now().format("%Y%m%d");
    let default_name = format!("folio-export-{stamp}.zip");
    let rx = open_export_save_dialog(&app, &window, &default_name, "ZIP Archive", ALLOWED_EXTS);
    let Some(dest) = await_export_save_dialog(rx).await? else {
        return Ok(None);
    };
    let count = crate::export::write_validated_meetings_zip(
        &meetings,
        &dest,
        &normalized,
        include_transcript.unwrap_or(true),
    )?;
    Ok(Some(count))
}

fn open_folder_pick_dialog(
    app: &AppHandle,
    window: &tauri::Window,
) -> tokio::sync::oneshot::Receiver<Option<FilePath>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_parent(window)
        .pick_folder(move |picked| {
            let _ = tx.send(picked);
        });
    rx
}

async fn await_dialog_path(
    rx: tokio::sync::oneshot::Receiver<Option<FilePath>>,
) -> AppResult<Option<PathBuf>> {
    let picked = rx
        .await
        .map_err(|_| AppError::InvalidState("Folder dialog closed unexpectedly.".into()))?;
    match picked {
        Some(file_path) => file_path
            .into_path()
            .map(Some)
            .map_err(|e| AppError::InvalidState(format!("Unsupported folder path: {e}"))),
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn pick_backup_folder(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Option<String>> {
    let rx = open_folder_pick_dialog(&app, &window);
    let Some(selected) = await_dialog_path(rx).await? else {
        return Ok(None);
    };
    let canonical =
        crate::security::validate_directory_setting(&selected.to_string_lossy(), "backup_folder")?;
    let mut patch = std::collections::HashMap::new();
    patch.insert("backup_folder".to_string(), canonical.clone());
    state.db.update_settings(patch)?;
    Ok(Some(canonical))
}

#[tauri::command]
pub fn create_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    passphrase: Option<String>,
) -> AppResult<backup::BackupManifest> {
    let settings = state.db.get_settings()?;
    if settings.backup_folder.trim().is_empty() {
        return Err(AppError::InvalidState(
            "Choose a backup folder first.".into(),
        ));
    }
    let validated_dir =
        crate::security::validate_directory_setting(&settings.backup_folder, "backup_folder")?;
    let folder = PathBuf::from(&validated_dir);
    std::fs::create_dir_all(&folder)?;
    let canonical_dir = std::fs::canonicalize(&folder)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let suffix = if passphrase.is_some() {
        ".folio-backup.enc"
    } else {
        ".folio-backup"
    };
    let dest_path = canonical_dir.join(format!("folio-backup-{stamp}{suffix}"));
    let app_version = app.package_info().version.to_string();
    backup::create_backup(
        &state.db,
        &state.app_data_dir,
        &dest_path,
        passphrase.as_deref(),
        &app_version,
        state.is_recording.load(Ordering::SeqCst),
    )
}

#[tauri::command]
pub fn inspect_backup(
    path: String,
    passphrase: Option<String>,
) -> AppResult<backup::BackupManifest> {
    backup::inspect_backup(&PathBuf::from(path), passphrase.as_deref())
}

#[tauri::command]
pub fn restore_backup(
    state: State<'_, AppState>,
    path: String,
    passphrase: Option<String>,
) -> AppResult<backup::RestoreReport> {
    backup::restore_backup(
        &state.db,
        &state.app_data_dir,
        &PathBuf::from(path),
        passphrase.as_deref(),
        state.is_recording.load(Ordering::SeqCst),
    )
}

#[tauri::command]
pub fn get_hardware_info() -> HardwareInfo {
    detect_hardware()
}

#[tauri::command]
pub fn list_models(state: State<'_, AppState>) -> Vec<ModelStatus> {
    list_model_statuses(&state.app_data_dir)
}

#[tauri::command]
pub async fn download_model(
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
pub fn delete_model(state: State<'_, AppState>, artifact_id: String) -> AppResult<()> {
    delete_artifact(&state.app_data_dir, &artifact_id)
}

#[tauri::command]
pub fn list_sync_targets(state: State<'_, AppState>) -> AppResult<Vec<SyncTarget>> {
    state.db.list_sync_targets()
}

#[tauri::command]
pub fn upsert_sync_target(
    state: State<'_, AppState>,
    input: SyncTargetInput,
) -> AppResult<SyncTarget> {
    state.db.upsert_sync_target(input)
}

#[tauri::command]
pub fn delete_sync_target(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.delete_sync_target(&id)
}

#[tauri::command]
pub async fn test_sync_target(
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
pub async fn search_notion_targets(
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
pub fn list_meeting_sync_states(
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<Vec<MeetingSyncState>> {
    state.db.list_meeting_sync_states(&meeting_id)
}

#[tauri::command]
pub async fn sync_meeting_now(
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
pub async fn sync_target_all_meetings(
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

fn open_with_os_handler(href: &str) -> AppResult<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", href])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(href).spawn()?;
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(href).spawn()?;
    }
    Ok(())
}

pub fn open_external_url_impl(url: &str) -> AppResult<()> {
    let parsed = url::Url::parse(url.trim())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(AppError::InvalidState(
            "Only http and https URLs can be opened.".into(),
        ));
    }
    open_with_os_handler(parsed.as_str())
}

/// Opens a Folio-composed `mailto:` draft in the OS default mail
/// handler (DESIGN.md §11 Q3-A). The URL is built by
/// `email_draft::build_mailto` from validated parts; this opener
/// accepts nothing but the `mailto:` scheme Folio constructed, and
/// is deliberately separate from the http/https allowlist above.
pub fn open_mail_draft_impl(recipients: &[String], subject: &str, body: &str) -> AppResult<()> {
    let href = crate::email_draft::build_mailto(recipients, subject, body)?;
    let parsed = url::Url::parse(&href)?;
    if parsed.scheme() != "mailto" {
        return Err(AppError::InvalidState(
            "Only mailto drafts composed by Folio can be opened.".into(),
        ));
    }
    open_with_os_handler(&href)
}

#[tauri::command]
pub fn open_external_url(url: String) -> AppResult<()> {
    open_external_url_impl(&url)
}

#[tauri::command]
pub fn get_email_draft(
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<crate::email_draft::EmailDraft> {
    crate::email_draft::build_email_draft(&state.db, &meeting_id)
}

#[tauri::command]
pub fn open_mail_draft(recipients: Vec<String>, subject: String, body: String) -> AppResult<()> {
    open_mail_draft_impl(&recipients, &subject, &body)
}
