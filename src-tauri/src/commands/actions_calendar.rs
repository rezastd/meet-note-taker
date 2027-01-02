use crate::calendar;
use crate::db::{
    ActionItem, ActionItemInput, ActionItemPatch, ActionItemWithMeeting, CalendarEvent,
};
use crate::error::AppResult;
use crate::export::sync_to_obsidian;
use crate::AppState;
use std::path::Path;
use tauri::{AppHandle, State};

fn sync_after_action_item_mutation(app: AppHandle, state: &State<'_, AppState>, meeting_id: &str) {
    if let Ok(detail) = state.db.get_meeting(meeting_id) {
        if let Ok(settings) = state.db.get_settings() {
            if !settings.obsidian_vault_path.trim().is_empty() {
                let _ = sync_to_obsidian(&detail, &settings.obsidian_vault_path);
            }
        }
        if detail.status != "recording" && !detail.enhanced_notes.trim().is_empty() {
            state.sync_manager.schedule_auto_sync(
                app,
                state.db.clone(),
                meeting_id.to_string(),
                2000,
            );
        }
    }
}

#[tauri::command]
pub fn list_action_items(
    state: State<'_, AppState>,
    meeting_id: Option<String>,
    status: Option<String>,
) -> AppResult<Vec<ActionItem>> {
    state
        .db
        .list_action_items(meeting_id.as_deref(), status.as_deref())
}

#[tauri::command]
pub fn list_action_items_inbox(
    state: State<'_, AppState>,
    status: Option<String>,
) -> AppResult<Vec<ActionItemWithMeeting>> {
    state.db.list_action_items_with_meetings(status.as_deref())
}

#[tauri::command]
pub fn add_action_item(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ActionItemInput,
) -> AppResult<ActionItem> {
    let item = state.db.add_action_item(&input)?;
    sync_after_action_item_mutation(app, &state, &item.meeting_id);
    Ok(item)
}

#[tauri::command]
pub fn update_action_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    patch: ActionItemPatch,
) -> AppResult<ActionItem> {
    let item = state.db.update_action_item(&id, &patch)?;
    sync_after_action_item_mutation(app, &state, &item.meeting_id);
    Ok(item)
}

#[tauri::command]
pub fn delete_action_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<bool> {
    let meeting_id = state.db.get_action_item(&id).ok().map(|i| i.meeting_id);
    let deleted = state.db.delete_action_item(&id)?;
    if deleted {
        if let Some(mid) = meeting_id {
            sync_after_action_item_mutation(app, &state, &mid);
        }
    }
    Ok(deleted)
}

#[tauri::command]
pub fn count_open_overdue_action_items(state: State<'_, AppState>) -> AppResult<i64> {
    state.db.count_open_overdue_action_items()
}

#[tauri::command]
pub fn import_calendar_file(state: State<'_, AppState>, path: String) -> AppResult<usize> {
    let validated = crate::security::validate_readable_import_path(
        Path::new(&path),
        &["ics"],
        Some(20 * 1024 * 1024),
    )?;
    calendar::import_calendar_file(&state.db, &validated)
}

#[tauri::command]
pub fn set_calendar_ics_url(url: Option<String>) -> AppResult<bool> {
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
pub fn list_calendar_events(state: State<'_, AppState>) -> AppResult<Vec<CalendarEvent>> {
    calendar::list_upcoming_events(&state.db)
}

#[tauri::command]
pub fn delete_calendar_event(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    state.db.delete_calendar_event(&id)
}

#[tauri::command]
pub async fn refresh_calendar_ics_url(state: State<'_, AppState>) -> AppResult<usize> {
    calendar::refresh_ics_url(&state.db).await
}

#[tauri::command]
pub fn get_meeting_brief(
    state: State<'_, AppState>,
    event_id: String,
) -> AppResult<Option<calendar::MeetingBrief>> {
    calendar::find_meeting_brief(&state.db, &event_id)
}

#[tauri::command]
pub fn create_meeting_from_calendar_event(
    state: State<'_, AppState>,
    event_id: String,
    folder_id: Option<String>,
) -> AppResult<crate::db::MeetingDetail> {
    calendar::create_or_open_meeting_from_calendar_event(&state.db, &event_id, folder_id.as_deref())
}

#[tauri::command]
pub async fn connect_calendar_oauth(
    state: State<'_, AppState>,
    provider: String,
    client_id: Option<String>,
    client_secret: Option<String>,
) -> AppResult<crate::calendar_oauth::OAuthConnectResult> {
    let parsed = crate::calendar_oauth::OAuthProvider::parse(&provider)?;
    crate::calendar_oauth::connect_oauth_calendar(&state.db, parsed, client_id, client_secret).await
}

#[tauri::command]
pub async fn sync_calendar_oauth(state: State<'_, AppState>, provider: String) -> AppResult<usize> {
    let parsed = crate::calendar_oauth::OAuthProvider::parse(&provider)?;
    crate::calendar_oauth::sync_oauth_calendar(&state.db, parsed).await
}

#[tauri::command]
pub async fn disconnect_calendar_oauth(
    state: State<'_, AppState>,
    provider: String,
    clear_events: Option<bool>,
) -> AppResult<usize> {
    let parsed = crate::calendar_oauth::OAuthProvider::parse(&provider)?;
    crate::calendar_oauth::disconnect_oauth_calendar(
        &state.db,
        parsed,
        clear_events.unwrap_or(false),
    )
    .await
}
