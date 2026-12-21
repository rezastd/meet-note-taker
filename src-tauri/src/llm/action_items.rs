//! Post-enhance action item extraction: one non-streaming LLM call whose
//! strict-JSON response is parsed into drafts and reconciled into the
//! `action_items` table by fingerprint. Extraction failure (network,
//! malformed JSON) never touches stored items and never fails the caller.

use crate::db::Database;
use crate::error::AppResult;
use crate::llm::client::complete_chat_once;
use crate::llm::prompts::{build_action_items_messages, parse_action_item_drafts};

fn current_open_count(db: &Database, meeting_id: &str) -> usize {
    db.list_action_items(Some(meeting_id), Some("open"))
        .map(|items| items.len())
        .unwrap_or(0)
}

/// Runs one extraction pass for a meeting and reconciles the results.
/// Returns the number of open items afterwards. Callers treat any error
/// as non-fatal (extraction is best-effort enrichment of the notes).
pub async fn extract_action_items_for_meeting(
    db: &Database,
    meeting_id: &str,
) -> AppResult<usize> {
    let meeting = db.get_meeting(meeting_id)?;
    let has_content = !meeting.segments.is_empty()
        || !meeting.manual_notes.trim().is_empty()
        || !meeting.enhanced_notes.trim().is_empty();
    if !has_content {
        return Ok(current_open_count(db, meeting_id));
    }

    let settings = db.get_settings()?;
    if settings.llm_model.trim().is_empty() {
        return Ok(current_open_count(db, meeting_id));
    }
    let strict_local = settings.strict_local_only || meeting.local_only;

    let messages = build_action_items_messages(&meeting);
    let raw = complete_chat_once(
        &settings.llm_base_url,
        &settings.llm_model,
        messages,
        strict_local,
    )
    .await?;

    let Some(drafts) = parse_action_item_drafts(&raw, &meeting) else {
        eprintln!(
            "action item extraction for meeting {meeting_id}: unparseable LLM response, keeping stored items"
        );
        return Ok(current_open_count(db, meeting_id));
    };

    db.reconcile_action_items(meeting_id, &drafts)
}
