//! Post-meeting follow-up email drafts (DESIGN.md §11, Q3/Q6-Q8).
//!
//! Folio never sends mail itself: this module renders a reviewable
//! plain-text draft (subject, body, recipients, Notion link state) and
//! builds the `mailto:` URL handed to the OS default mail handler. The
//! body is the enhanced summary converted to clean plain text, open
//! structured action items, and — only when a Notion page has actually
//! been synced for the meeting — its link.

use crate::db::{is_plausible_email, split_attendee, ActionItem, Database};
use crate::error::{AppError, AppResult};
use crate::sync::notion_blocks::strip_markdown_action_items_section;
use chrono::{DateTime, Local};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailRecipient {
    pub name: String,
    pub email: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailDraft {
    pub subject: String,
    pub body: String,
    pub recipients: Vec<EmailRecipient>,
    pub notion_url: Option<String>,
    /// Enabled Notion target awaiting a first sync for this meeting
    /// (compose step offers "Sync to Notion now" with this id).
    pub notion_target_id: Option<String>,
    pub local_only: bool,
}

fn inline_plain(markdown: &str) -> String {
    // Expand [text](url) / ![alt](url) to readable plain text.
    let mut expanded = String::with_capacity(markdown.len());
    let mut rest = markdown;
    loop {
        let Some(open) = rest.find('[') else {
            expanded.push_str(rest);
            break;
        };
        let Some(close_rel) = rest[open..].find("](") else {
            expanded.push_str(rest);
            break;
        };
        let close = open + close_rel;
        let Some(end_rel) = rest[close..].find(')') else {
            expanded.push_str(rest);
            break;
        };
        let end = close + end_rel;
        expanded.push_str(&rest[..open]);
        if expanded.ends_with('!') {
            expanded.pop();
        }
        let text = rest[open + 1..close].trim();
        let url = rest[close + 2..end].trim();
        if text.is_empty() || text == url {
            expanded.push_str(url);
        } else if url.is_empty() {
            expanded.push_str(text);
        } else {
            expanded.push_str(text);
            expanded.push_str(" (");
            expanded.push_str(url);
            expanded.push(')');
        }
        rest = &rest[end + 1..];
    }

    // Strip HTML tags, keeping autolink targets (<https://…>) as text.
    let mut no_tags = String::with_capacity(expanded.len());
    let mut tail = expanded.as_str();
    loop {
        let Some(open) = tail.find('<') else {
            no_tags.push_str(tail);
            break;
        };
        let Some(end_rel) = tail[open..].find('>') else {
            no_tags.push_str(tail);
            break;
        };
        let end = open + end_rel;
        let inside = tail[open + 1..end].trim();
        let first = inside.chars().next().unwrap_or_default();
        if first.is_alphabetic() || first == '/' {
            no_tags.push_str(&tail[..open]);
            if inside.starts_with("http://")
                || inside.starts_with("https://")
                || inside.starts_with("mailto:")
            {
                no_tags.push_str(inside);
            }
        } else {
            no_tags.push_str(&tail[..=open]);
        }
        tail = &tail[end + 1..];
    }

    // Bold/code markers are dropped wholesale; single `*`/`_` italic
    // pairs are removed pair-by-pair so stray markers in prose survive.
    let mut out = no_tags.replace("**", "").replace("__", "").replace('`', "");
    while let Some(open) = out.find('*') {
        let Some(close_rel) = out[open + 1..].find('*') else {
            break;
        };
        let close = open + 1 + close_rel;
        if close == open + 1 {
            break;
        }
        out.replace_range(open..=open, "");
        let close = close - 1;
        out.replace_range(close..=close, "");
    }
    loop {
        let bytes: Vec<char> = out.chars().collect();
        let mut open_idx: Option<usize> = None;
        for (i, &c) in bytes.iter().enumerate() {
            if c != '_' {
                continue;
            }
            let prev_ok = i == 0 || bytes[i - 1].is_whitespace() || !bytes[i - 1].is_alphanumeric();
            let next_ok = bytes.get(i + 1).is_some_and(|n| !n.is_whitespace());
            if prev_ok && next_ok {
                open_idx = Some(i);
                break;
            }
        }
        let Some(open) = open_idx else { break };
        let mut close_idx: Option<usize> = None;
        for i in (open + 2)..bytes.len() {
            if bytes[i] == '_' {
                let next_ok = bytes
                    .get(i + 1)
                    .is_none_or(|n| n.is_whitespace() || !n.is_alphanumeric());
                if next_ok {
                    close_idx = Some(i);
                    break;
                }
            }
        }
        let Some(close) = close_idx else { break };
        let byte_at = |idx: usize, s: &str| s.char_indices().nth(idx).map(|(b, _)| b);
        let (Some(ob), Some(cb)) = (byte_at(open, &out), byte_at(close, &out)) else {
            break;
        };
        out.replace_range(cb..cb + 1, "");
        out.replace_range(ob..ob + 1, "");
    }
    out
}

/// Converts enhanced-notes Markdown to clean plain text suitable for a
/// mail-app draft body: headings flattened, lists normalized to `- `,
/// links rendered as `text (url)`, tables as `cell | cell` rows, blank
/// runs collapsed to a single empty line.
pub fn markdown_to_plain_text(markdown: &str) -> String {
    let normalized = markdown.replace("\r\n", "\n");
    let mut lines: Vec<String> = Vec::new();
    let mut in_fence = false;
    for raw in normalized.split('\n') {
        let trimmed = raw.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            lines.push(raw.to_string());
            continue;
        }
        if matches!(trimmed, "---" | "***" | "___" | "- - -") {
            continue;
        }
        if trimmed.starts_with('|') && trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
            continue;
        }
        let indent_len = raw.len() - raw.trim_start_matches(' ').len();
        let indent = &raw[..indent_len.min(raw.len())];
        let body = &raw[indent_len.min(raw.len())..];
        if body.starts_with('#') {
            let text = body.trim_start_matches('#').trim();
            lines.push(inline_plain(text));
            continue;
        }
        let unquoted = body
            .strip_prefix("> ")
            .or_else(|| body.strip_prefix('>'))
            .unwrap_or(body);
        let list_item = (unquoted.starts_with("- ")
            || unquoted.starts_with("* ")
            || unquoted.starts_with("+ "))
        .then(|| unquoted[2..].trim_start());
        if let Some(item) = list_item {
            lines.push(format!("{indent}- {}", inline_plain(item)));
            continue;
        }
        let digits: usize = unquoted.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            let marker = &unquoted[..digits];
            let after = &unquoted[digits..];
            if let Some(item) = after
                .strip_prefix(". ")
                .or_else(|| after.strip_prefix(") "))
            {
                lines.push(format!(
                    "{indent}{marker}. {}",
                    inline_plain(item.trim_start())
                ));
                continue;
            }
        }
        if trimmed.starts_with('|') {
            let cells: Vec<String> = trimmed
                .trim_matches('|')
                .split('|')
                .map(|c| inline_plain(c.trim()))
                .collect();
            lines.push(cells.join(" | "));
            continue;
        }
        lines.push(inline_plain(raw));
    }
    let mut collapsed: Vec<String> = Vec::new();
    for line in lines {
        if line.trim().is_empty() && collapsed.last().is_some_and(|l| l.is_empty()) {
            continue;
        }
        collapsed.push(line);
    }
    while collapsed.first().is_some_and(|l| l.is_empty()) {
        collapsed.remove(0);
    }
    while collapsed.last().is_some_and(|l| l.is_empty()) {
        collapsed.pop();
    }
    collapsed.join("\n")
}

pub fn render_email_subject(title: &str, created_at: &str) -> String {
    let date = DateTime::parse_from_rfc3339(created_at)
        .map(|dt| dt.with_timezone(&Local).format("%b %d, %Y").to_string())
        .unwrap_or_else(|_| created_at.chars().take(10).collect());
    let title = title.trim();
    if date.is_empty() {
        format!("Meeting summary: {title}")
    } else {
        format!("Meeting summary: {title} — {date}")
    }
}

pub fn render_email_body(
    enhanced_notes: &str,
    action_items: &[ActionItem],
    notion_url: Option<&str>,
) -> String {
    let mut sections: Vec<String> = Vec::new();
    let summary = markdown_to_plain_text(&strip_markdown_action_items_section(enhanced_notes));
    let summary = summary.trim();
    if !summary.is_empty() {
        sections.push(summary.to_string());
    }

    let open_items: Vec<String> = action_items
        .iter()
        .filter(|item| item.status == "open")
        .map(|item| {
            let mut meta: Vec<String> = Vec::new();
            if let Some(owner) = item.owner_name.as_deref().map(str::trim) {
                if !owner.is_empty() {
                    meta.push(format!("Owner: {owner}"));
                }
            }
            if let Some(due) = item.due_date.as_deref().map(str::trim) {
                if !due.is_empty() {
                    meta.push(format!("Due: {due}"));
                }
            }
            if meta.is_empty() {
                format!("- [ ] {}", item.title.trim())
            } else {
                format!("- [ ] {} ({})", item.title.trim(), meta.join("; "))
            }
        })
        .collect();
    if !open_items.is_empty() {
        sections.push(format!("Action items\n{}", open_items.join("\n")));
    }

    if let Some(url) = notion_url.map(str::trim).filter(|u| !u.is_empty()) {
        sections.push(format!("Full notes in Notion: {url}"));
    }
    sections.join("\n\n")
}

fn percent_encode(value: &str, extra_allowed: &[u8]) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~')
            || extra_allowed.contains(&byte)
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Builds a `mailto:` URL from Folio-validated parts. Recipients must
/// already be plausible addresses; anything else is rejected rather
/// than encoded into a broken draft. No truncation happens here —
/// over-length bodies are the compose step's warning to surface.
pub fn build_mailto(recipients: &[String], subject: &str, body: &str) -> AppResult<String> {
    let mut encoded_recipients: Vec<String> = Vec::new();
    for recipient in recipients {
        let recipient = recipient.trim();
        if recipient.is_empty() {
            continue;
        }
        if !is_plausible_email(recipient) {
            return Err(AppError::InvalidState(format!(
                "Invalid email recipient address: {recipient}"
            )));
        }
        encoded_recipients.push(percent_encode(recipient, b"@"));
    }
    let mut url = format!("mailto:{}", encoded_recipients.join(","));
    let mut params: Vec<String> = Vec::new();
    let subject = subject.trim();
    if !subject.is_empty() {
        params.push(format!("subject={}", percent_encode(subject, b"")));
    }
    let body = body.replace("\r\n", "\n").replace('\r', "\n");
    if !body.trim().is_empty() {
        params.push(format!("body={}", percent_encode(&body, b"")));
    }
    if !params.is_empty() {
        url.push('?');
        url.push_str(&params.join("&"));
    }
    Ok(url)
}

/// Assembles the initial draft for the compose step: recipients from
/// the linked calendar event (name-only entries keep `email: None` so
/// the UI can flag them), rendered subject/body, Notion link state.
pub fn build_email_draft(db: &Database, meeting_id: &str) -> AppResult<EmailDraft> {
    let meeting = db.get_meeting(meeting_id)?;
    if meeting.enhanced_notes.trim().is_empty() {
        return Err(AppError::InvalidState(
            "This meeting has no enhanced notes to email yet. Enhance the notes first.".into(),
        ));
    }

    let mut recipients: Vec<EmailRecipient> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if let Some(event_id) = meeting.calendar_event_id.as_deref() {
        if let Ok(Some(event)) = db.get_calendar_event(event_id) {
            for attendee in &event.attendees {
                let (name, email) = split_attendee(attendee);
                let key = email
                    .as_deref()
                    .unwrap_or(&name)
                    .trim()
                    .to_ascii_lowercase();
                if key.is_empty() || !seen.insert(key) {
                    continue;
                }
                recipients.push(EmailRecipient { name, email });
            }
        }
    }

    let states = db.list_meeting_sync_states(meeting_id)?;
    let notion_with_url: Vec<&crate::db::MeetingSyncState> = states
        .iter()
        .filter(|s| s.target_kind == "notion")
        .filter(|s| {
            s.remote_url
                .as_deref()
                .map(str::trim)
                .is_some_and(|u| !u.is_empty())
        })
        .collect();
    let notion_url = notion_with_url
        .iter()
        .find(|s| s.status == "synced")
        .or_else(|| notion_with_url.first())
        .and_then(|s| s.remote_url.as_deref())
        .map(|u| u.trim().to_string());

    let notion_target_id = if notion_url.is_none() && !meeting.local_only {
        db.list_sync_targets().ok().and_then(|targets| {
            targets
                .into_iter()
                .find(|t| {
                    t.kind == "notion"
                        && t.enabled
                        && crate::sync::target_matches_meeting_tags(&t.filter_tags, &meeting.tags)
                })
                .map(|t| t.id)
        })
    } else {
        None
    };

    Ok(EmailDraft {
        subject: render_email_subject(&meeting.title, &meeting.created_at),
        body: render_email_body(
            &meeting.enhanced_notes,
            &meeting.action_items,
            notion_url.as_deref(),
        ),
        recipients,
        notion_url,
        notion_target_id,
        local_only: meeting.local_only,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{CalendarEventInput, SyncTargetInput};

    fn action_item(title: &str, status: &str) -> ActionItem {
        ActionItem {
            id: format!("item-{title}"),
            meeting_id: "m1".into(),
            title: title.into(),
            owner_speaker_key: None,
            owner_name: Some("Elena Park".into()),
            due_date: Some("2027-01-10".into()),
            status: status.into(),
            evidence_start_ms: None,
            source: "llm".into(),
            created_at: "2027-01-02T00:00:00Z".into(),
            updated_at: "2027-01-02T00:00:00Z".into(),
        }
    }

    #[test]
    fn markdown_converts_to_readable_plain_text() {
        let md = "## Summary\nWe **shipped** the [launch](https://example.com/launch) and reviewed `code`.\n\n- First\n* Second\n  - Nested\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n---\n\n> Quoted line";
        let plain = markdown_to_plain_text(md);
        assert!(plain.contains("Summary\n"), "got: {plain}");
        assert!(
            plain.contains("We shipped the launch (https://example.com/launch) and reviewed code."),
            "got: {plain}"
        );
        assert!(
            plain.contains("- First\n- Second\n  - Nested"),
            "got: {plain}"
        );
        assert!(plain.contains("A | B\n1 | 2"), "got: {plain}");
        assert!(plain.contains("Quoted line"), "got: {plain}");
        assert!(
            !plain.contains("**") && !plain.contains("##"),
            "got: {plain}"
        );
    }

    #[test]
    fn body_includes_open_items_only_and_dedupes_prose_section() {
        let notes =
            "## Summary\nAll good.\n\n## Action Items\n- Old prose bullet\n\n## Risks\nNone.";
        let items = vec![
            action_item("Ship it", "open"),
            action_item("Already done", "done"),
            action_item("Dropped idea", "dropped"),
        ];
        let body = render_email_body(notes, &items, Some("https://notion.so/page-1"));
        assert!(body.contains("All good."), "got: {body}");
        assert!(
            body.contains("- [ ] Ship it (Owner: Elena Park; Due: 2027-01-10)"),
            "got: {body}"
        );
        assert!(!body.contains("Old prose bullet"), "got: {body}");
        assert!(!body.contains("Already done"), "got: {body}");
        assert!(!body.contains("Dropped idea"), "got: {body}");
        assert!(
            body.contains("Full notes in Notion: https://notion.so/page-1"),
            "got: {body}"
        );

        let without_notion = render_email_body(notes, &items, None);
        assert!(!without_notion.contains("Notion"), "got: {without_notion}");
    }

    #[test]
    fn mailto_encoding_and_recipient_validation() {
        let url = build_mailto(
            &["elena@example.com".into()],
            "Meeting summary: A & B",
            "Line one\nLine two",
        )
        .unwrap();
        assert_eq!(
            url,
            "mailto:elena@example.com?subject=Meeting%20summary%3A%20A%20%26%20B&body=Line%20one%0ALine%20two"
        );
        assert!(build_mailto(&[], "Hi", "")
            .unwrap()
            .starts_with("mailto:?subject=Hi"));
        assert!(build_mailto(&["not-an-email".into()], "Hi", "Body").is_err());
        assert!(build_mailto(&["a@b.com,evil@x.com".into()], "Hi", "Body").is_err());
    }

    fn meeting_with_notes(db: &Database, local_only: bool) -> String {
        let meeting = db
            .create_meeting(
                Some("Design Review".into()),
                "live",
                local_only,
                None,
                None,
                None,
            )
            .unwrap();
        db.update_meeting_fields(
            &meeting.id,
            None,
            None,
            Some("## Summary\nAll good.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        meeting.id
    }

    fn notion_target(db: &Database) -> String {
        db.upsert_sync_target(SyncTargetInput {
            id: None,
            kind: "notion".into(),
            name: "Notion".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: serde_json::json!({ "targetId": "12345678-90ab-cdef-1234-567890abcdef" }),
            secret: None,
            clear_secret: None,
        })
        .unwrap()
        .id
    }

    #[test]
    fn draft_resolves_recipients_and_synced_notion_link() {
        let db = Database::open_in_memory().unwrap();
        let meeting_id = meeting_with_notes(&db, false);
        let target_id = notion_target(&db);

        let event_id = db
            .upsert_calendar_event(&CalendarEventInput {
                title: "Design Review".into(),
                start_at: "2027-01-02T10:00:00Z".into(),
                end_at: "2027-01-02T11:00:00Z".into(),
                attendees: vec![
                    "Elena Park <elena@example.com>".into(),
                    "Sam Ortiz".into(),
                    "elena@example.com".into(),
                ],
                location: None,
                url: None,
                source: "google".into(),
                external_id: "evt-1".into(),
            })
            .unwrap();
        db.set_meeting_calendar_event(&meeting_id, Some(&event_id))
            .unwrap();
        db.upsert_meeting_sync_state(
            &meeting_id,
            &target_id,
            "synced",
            Some("page-1"),
            Some("https://notion.so/page-1"),
            None,
            None,
            None,
            0,
            None,
        )
        .unwrap();

        let draft = build_email_draft(&db, &meeting_id).unwrap();
        assert_eq!(
            draft.recipients.len(),
            2,
            "duplicate email attendee deduped"
        );
        assert_eq!(draft.recipients[0].name, "Elena Park");
        assert_eq!(
            draft.recipients[0].email.as_deref(),
            Some("elena@example.com")
        );
        assert_eq!(draft.recipients[1].name, "Sam Ortiz");
        assert_eq!(draft.recipients[1].email, None);
        assert_eq!(
            draft.notion_url.as_deref(),
            Some("https://notion.so/page-1")
        );
        assert_eq!(draft.notion_target_id, None);
        assert!(draft.subject.contains("Design Review"), "{}", draft.subject);
        assert!(
            draft
                .body
                .contains("Full notes in Notion: https://notion.so/page-1"),
            "{}",
            draft.body
        );
        assert!(!draft.local_only);
    }

    #[test]
    fn draft_offers_notion_sync_only_when_applicable() {
        let db = Database::open_in_memory().unwrap();
        let target_id = notion_target(&db);

        let pending_id = meeting_with_notes(&db, false);
        let draft = build_email_draft(&db, &pending_id).unwrap();
        assert_eq!(draft.notion_url, None);
        assert_eq!(draft.notion_target_id.as_deref(), Some(target_id.as_str()));
        assert!(
            draft.recipients.is_empty(),
            "unlinked meeting has no attendees"
        );

        let local_id = meeting_with_notes(&db, true);
        let local_draft = build_email_draft(&db, &local_id).unwrap();
        assert_eq!(local_draft.notion_target_id, None);
        assert!(local_draft.local_only);
    }

    #[test]
    fn draft_rejects_meeting_without_enhanced_notes() {
        let db = Database::open_in_memory().unwrap();
        let meeting = db
            .create_meeting(Some("Empty".into()), "live", false, None, None, None)
            .unwrap();
        assert!(build_email_draft(&db, &meeting.id).is_err());
    }
}
