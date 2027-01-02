use crate::db::{
    AppSettings, Folder, GlossaryTerm, GlossaryTermInput, MeetingDetail, MeetingSummary,
    NoteRevision, Speaker, Template, TranscriptSegment,
};
use crate::error::{AppError, AppResult};
use crate::export::{sync_to_obsidian, sync_to_obsidian_with_previous_title};
use crate::AppState;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::{AppHandle, State};

const CHUNK_REBUILD_DEBOUNCE_MS: u64 = 2500;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyGlossaryResult {
    pub meeting: MeetingDetail,
    pub updated_count: usize,
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    state.db.get_settings()
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: HashMap<String, String>,
) -> AppResult<AppSettings> {
    let has_stt_key = patch.contains_key("stt_api_key");
    let has_llm_key = patch.contains_key("llm_api_key");
    let shortcuts_changed = patch.contains_key("global_shortcut_record")
        || patch.contains_key("global_shortcut_bookmark")
        || patch.contains_key("global_shortcut_pause");
    let pill_mode_changed = patch.contains_key("mini_pill_mode");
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
    if shortcuts_changed {
        let _ = crate::shortcuts::sync_global_shortcuts(&app, &updated);
    }
    if pill_mode_changed {
        crate::call_pill::sync_call_pill_visibility(&app);
    }
    Ok(updated)
}

#[tauri::command]
pub fn list_meetings(
    state: State<'_, AppState>,
    query: Option<String>,
) -> AppResult<Vec<MeetingSummary>> {
    state.db.list_meetings(query.as_deref())
}

#[tauri::command]
pub fn get_meeting(state: State<'_, AppState>, id: String) -> AppResult<MeetingDetail> {
    state.db.get_meeting(&id)
}

#[tauri::command]
pub fn create_meeting(
    state: State<'_, AppState>,
    title: Option<String>,
    local_only: Option<bool>,
    language: Option<String>,
    summary_language: Option<String>,
    template_id: Option<String>,
    folder_id: Option<String>,
) -> AppResult<MeetingDetail> {
    let clean_folder = folder_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let effective_template_id = template_id.filter(|t| !t.trim().is_empty()).or_else(|| {
        clean_folder.and_then(|fid| {
            state
                .db
                .get_folder(fid)
                .ok()
                .flatten()
                .and_then(|f| f.default_template_id)
        })
    });
    let detail = state.db.create_meeting(
        title,
        "live",
        local_only.unwrap_or(false),
        language,
        summary_language,
        effective_template_id,
    )?;
    if let Some(fid) = clean_folder {
        return state.db.set_meeting_folder(&detail.id, Some(fid));
    }
    Ok(detail)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn update_meeting(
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
    folder_id: Option<String>,
) -> AppResult<MeetingDetail> {
    let live_cfg_changed = local_only.is_some()
        || language.is_some()
        || summary_language.is_some()
        || template_id.is_some();
    let should_sync_fields =
        title.is_some() || enhanced_notes.is_some() || tags.is_some() || local_only == Some(false);
    let should_rebuild_chunks = title.is_some()
        || manual_notes.is_some()
        || enhanced_notes.is_some()
        || local_only.is_some();
    let prev_title = state.db.get_meeting(&id).ok().map(|m| m.title);
    let mut detail = state.db.update_meeting_fields(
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
    if let Some(raw_fid) = folder_id {
        let trimmed = raw_fid.trim();
        detail = state
            .db
            .set_meeting_folder(&id, (!trimmed.is_empty()).then_some(trimmed))?;
    }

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

    if should_rebuild_chunks && detail.status != "recording" {
        state.chunk_manager.schedule_rebuild(
            state.db.clone(),
            state.app_data_dir.clone(),
            id.clone(),
            CHUNK_REBUILD_DEBOUNCE_MS,
        );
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
pub fn delete_meeting(state: State<'_, AppState>, id: String) -> AppResult<()> {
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
pub fn set_meeting_pinned(
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> AppResult<MeetingDetail> {
    state.db.set_meeting_pinned(&id, pinned)
}

#[tauri::command]
pub fn bulk_move_meetings_to_folder(
    state: State<'_, AppState>,
    ids: Vec<String>,
    folder_id: Option<String>,
) -> AppResult<usize> {
    state
        .db
        .bulk_set_meetings_folder(&ids, folder_id.as_deref())
}

#[tauri::command]
pub fn bulk_add_tag_to_meetings(
    state: State<'_, AppState>,
    ids: Vec<String>,
    tag: String,
) -> AppResult<usize> {
    let updated = state.db.bulk_add_tag_to_meetings(&ids, &tag)?;
    if updated > 0 {
        if let Ok(settings) = state.db.get_settings() {
            if !settings.obsidian_vault_path.trim().is_empty() {
                for id in ids {
                    if let Ok(detail) = state.db.get_meeting(&id) {
                        let _ = sync_to_obsidian(&detail, &settings.obsidian_vault_path);
                    }
                }
            }
        }
    }
    Ok(updated)
}

#[tauri::command]
pub fn bulk_delete_meetings(state: State<'_, AppState>, ids: Vec<String>) -> AppResult<usize> {
    {
        let guard = state.recording.lock().unwrap();
        if let Some(active) = guard.as_ref() {
            if ids.iter().any(|id| id.trim() == active.meeting_id) {
                return Err(AppError::InvalidState(
                    "Stop the active recording before deleting this meeting.".into(),
                ));
            }
        }
    }
    let (deleted, audio_paths) = state.db.bulk_delete_meetings(&ids)?;
    for audio_path in audio_paths {
        let p = PathBuf::from(audio_path);
        if matches!(std::fs::symlink_metadata(&p), Ok(meta) if meta.file_type().is_file()) {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(deleted)
}

#[tauri::command]
pub fn rename_speaker(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    speaker_key: String,
    new_name: String,
    remember_voice: Option<bool>,
) -> AppResult<Vec<Speaker>> {
    let speakers = state
        .db
        .rename_speaker(&meeting_id, &speaker_key, &new_name)?;
    if remember_voice.unwrap_or(false) {
        let _ = crate::stt::voiceprints::enroll_speaker_voice(
            &state.db,
            &state.app_data_dir,
            &meeting_id,
            &speaker_key,
            &new_name,
        );
    }
    if let Ok(detail) = state.db.get_meeting(&meeting_id) {
        if let Ok(settings) = state.db.get_settings() {
            if !settings.obsidian_vault_path.trim().is_empty() {
                let _ = sync_to_obsidian(&detail, &settings.obsidian_vault_path);
            }
        }
        if detail.status != "recording" {
            state.chunk_manager.schedule_rebuild(
                state.db.clone(),
                state.app_data_dir.clone(),
                meeting_id.clone(),
                CHUNK_REBUILD_DEBOUNCE_MS,
            );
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
pub fn list_voice_profiles(state: State<'_, AppState>) -> AppResult<Vec<crate::db::VoiceProfile>> {
    state.db.list_voice_profiles()
}

#[tauri::command]
pub fn delete_voice_profile(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    state.db.delete_voice_profile(&id)
}

#[tauri::command]
pub fn delete_all_voice_profiles(state: State<'_, AppState>) -> AppResult<usize> {
    state.db.delete_all_voice_profiles()
}

#[tauri::command]
pub fn get_voiceprint_status(state: State<'_, AppState>) -> AppResult<bool> {
    Ok(crate::models::manager::is_voiceprint_extraction_ready(
        &state.app_data_dir,
    ))
}

#[tauri::command]
pub fn dismiss_speaker_suggestion(
    state: State<'_, AppState>,
    meeting_id: String,
    speaker_key: String,
) -> AppResult<Vec<Speaker>> {
    state
        .db
        .dismiss_speaker_suggestion(&meeting_id, &speaker_key)
}

#[tauri::command]
pub fn list_all_tags(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    state.db.list_all_tags()
}

#[tauri::command]
pub fn add_speaker(
    state: State<'_, AppState>,
    meeting_id: String,
    display_name: String,
) -> AppResult<Speaker> {
    state.db.add_speaker(&meeting_id, &display_name)
}

#[tauri::command]
pub fn merge_speakers(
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
    if detail.status != "recording" {
        state.chunk_manager.schedule_rebuild(
            state.db.clone(),
            state.app_data_dir.clone(),
            meeting_id.clone(),
            CHUNK_REBUILD_DEBOUNCE_MS,
        );
    }
    if detail.status != "recording" && !detail.enhanced_notes.trim().is_empty() {
        state
            .sync_manager
            .schedule_auto_sync(app, state.db.clone(), meeting_id, 3000);
    }
    Ok(detail)
}

#[tauri::command]
pub fn update_transcript_segment(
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
        if detail.status != "recording" {
            state.chunk_manager.schedule_rebuild(
                state.db.clone(),
                state.app_data_dir.clone(),
                meeting_id.clone(),
                CHUNK_REBUILD_DEBOUNCE_MS,
            );
        }
        if detail.status != "recording" && !detail.enhanced_notes.trim().is_empty() {
            state
                .sync_manager
                .schedule_auto_sync(app, state.db.clone(), meeting_id, 3000);
        }
    }
    Ok(seg)
}

#[tauri::command]
pub fn list_templates(state: State<'_, AppState>) -> AppResult<Vec<Template>> {
    state.db.list_templates()
}

#[tauri::command]
pub fn upsert_template(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    description: String,
    system_prompt: String,
) -> AppResult<Template> {
    state
        .db
        .upsert_template(id, name, description, system_prompt)
}

#[tauri::command]
pub fn delete_template(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.delete_template(&id)
}

#[tauri::command]
pub fn list_folders(state: State<'_, AppState>) -> AppResult<Vec<Folder>> {
    state.db.list_folders()
}

#[tauri::command]
pub fn upsert_folder(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    color: Option<String>,
    default_template_id: Option<String>,
) -> AppResult<Folder> {
    state.db.upsert_folder(id, name, color, default_template_id)
}

#[tauri::command]
pub fn delete_folder(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    state.db.delete_folder(&id)
}

#[tauri::command]
pub fn list_note_revisions(
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<Vec<NoteRevision>> {
    state.db.list_note_revisions(&meeting_id)
}

#[tauri::command]
pub fn restore_note_revision(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    revision_id: String,
) -> AppResult<MeetingDetail> {
    let detail = state.db.restore_note_revision(&meeting_id, &revision_id)?;
    if let Ok(settings) = state.db.get_settings() {
        if !settings.obsidian_vault_path.trim().is_empty() {
            let _ = sync_to_obsidian(&detail, &settings.obsidian_vault_path);
        }
    }
    if detail.status != "recording" {
        state.chunk_manager.schedule_rebuild(
            state.db.clone(),
            state.app_data_dir.clone(),
            meeting_id.clone(),
            CHUNK_REBUILD_DEBOUNCE_MS,
        );
    }
    if detail.status != "recording" && !detail.enhanced_notes.trim().is_empty() {
        state
            .sync_manager
            .schedule_auto_sync(app, state.db.clone(), meeting_id, 3000);
    }
    Ok(detail)
}

#[tauri::command]
pub fn list_glossary_terms(state: State<'_, AppState>) -> AppResult<Vec<GlossaryTerm>> {
    state.db.list_glossary_terms()
}

#[tauri::command]
pub fn upsert_glossary_term(
    state: State<'_, AppState>,
    input: GlossaryTermInput,
) -> AppResult<GlossaryTerm> {
    state.db.upsert_glossary_term(input)
}

#[tauri::command]
pub fn delete_glossary_term(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    state.db.delete_glossary_term(&id)
}

#[tauri::command]
pub fn apply_glossary_to_meeting(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
) -> AppResult<ApplyGlossaryResult> {
    let (meeting, updated_count) = state.db.apply_glossary_to_meeting(&meeting_id)?;
    if updated_count > 0 {
        if let Ok(settings) = state.db.get_settings() {
            if !settings.obsidian_vault_path.trim().is_empty() {
                let _ = sync_to_obsidian(&meeting, &settings.obsidian_vault_path);
            }
        }
        if meeting.status != "recording" {
            state.chunk_manager.schedule_rebuild(
                state.db.clone(),
                state.app_data_dir.clone(),
                meeting_id.clone(),
                CHUNK_REBUILD_DEBOUNCE_MS,
            );
        }
        if meeting.status != "recording" && !meeting.enhanced_notes.trim().is_empty() {
            state
                .sync_manager
                .schedule_auto_sync(app, state.db.clone(), meeting_id, 3000);
        }
    }
    Ok(ApplyGlossaryResult {
        meeting,
        updated_count,
    })
}
