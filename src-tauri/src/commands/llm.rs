use crate::db::{LibraryQaMessage, MeetingDetail, QaMessage};
use crate::error::{AppError, AppResult};
use crate::export::sync_to_obsidian_with_previous_title;
use crate::llm::client::{discover_models, stream_chat_completion_cancelable};
use crate::llm::library_qa;
use crate::llm::prompts::{build_enhance_messages, build_qa_messages};
use crate::AppState;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn discover_llm_models(
    state: State<'_, AppState>,
    base_url: Option<String>,
    api_key_override: Option<String>,
) -> AppResult<Vec<String>> {
    let settings = state.db.get_settings()?;
    let url = base_url.unwrap_or(settings.llm_base_url);
    discover_models(
        &url,
        api_key_override.as_deref(),
        settings.strict_local_only,
    )
    .await
}

#[tauri::command]
pub async fn enhance_meeting_notes(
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

    let _ =
        crate::llm::action_items::extract_action_items_for_meeting(&state.db, &meeting_id).await;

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
pub async fn ask_meeting_ai(
    app: AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
    question: String,
    stream_id: String,
) -> AppResult<QaMessage> {
    let meeting = state.db.get_meeting(&meeting_id)?;
    let settings = state.db.get_settings()?;
    let strict_local = settings.strict_local_only || meeting.local_only;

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

#[tauri::command]
pub async fn ask_library_ai(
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
            strict_local,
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
    state
        .db
        .add_library_qa_message("assistant", &reply, &citations)
}

#[tauri::command]
pub fn list_library_qa(state: State<'_, AppState>) -> AppResult<Vec<LibraryQaMessage>> {
    state.db.list_library_qa_messages()
}

#[tauri::command]
pub fn clear_library_qa(state: State<'_, AppState>) -> AppResult<()> {
    state.db.clear_library_qa_messages()
}

#[tauri::command]
pub fn search_meetings_semantic(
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
        settings.strict_local_only,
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
pub fn cancel_llm_stream(state: State<'_, AppState>, stream_id: String) -> AppResult<bool> {
    let tx = state.active_streams.lock().unwrap().remove(&stream_id);
    if let Some(sender) = tx {
        let _ = sender.send(());
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
pub fn clear_meeting_qa(state: State<'_, AppState>, meeting_id: String) -> AppResult<()> {
    state.db.clear_qa_messages(&meeting_id)
}
