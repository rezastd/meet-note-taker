use crate::db::{ActionItem, MeetingDetail};
use crate::error::AppResult;
use chrono::DateTime;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn format_timestamp_ms(ms: i64) -> String {
    let total_secs = (ms.max(0)) / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

pub fn format_duration(secs: i64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    if mins >= 60 {
        format!("{}h {}m", mins / 60, mins % 60)
    } else if mins > 0 {
        format!("{mins}m {rem}s")
    } else {
        format!("{rem}s")
    }
}

pub fn render_meeting_markdown(meeting: &MeetingDetail) -> String {
    let speaker_names: HashMap<&str, &str> = meeting
        .speakers
        .iter()
        .map(|s| (s.speaker_key.as_str(), s.display_name.as_str()))
        .collect();

    let speakers_yaml: Vec<String> = meeting
        .speakers
        .iter()
        .map(|s| format!("\"{}\"", s.display_name.replace('"', "\\\"")))
        .collect();

    let tags_yaml: Vec<String> = meeting
        .tags
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "\\\"")))
        .collect();

    let mut md = String::new();
    md.push_str("---\n");
    md.push_str(&format!(
        "title: \"{}\"\n",
        meeting.title.replace('"', "\\\"")
    ));
    md.push_str(&format!("date: {}\n", meeting.created_at));
    md.push_str(&format!(
        "duration: \"{}\"\n",
        format_duration(meeting.duration_secs)
    ));
    md.push_str(&format!("local_only: {}\n", meeting.local_only));
    md.push_str(&format!("speakers: [{}]\n", speakers_yaml.join(", ")));
    md.push_str(&format!("tags: [{}]\n", tags_yaml.join(", ")));
    md.push_str("---\n\n");

    md.push_str(&format!("# {}\n\n", meeting.title));

    if !meeting.enhanced_notes.trim().is_empty() {
        md.push_str(meeting.enhanced_notes.trim());
        md.push_str("\n\n");
    }

    let checklist = render_action_items_checklist(&meeting.action_items);
    if !checklist.is_empty() {
        md.push_str(&checklist);
    }

    if !meeting.manual_notes.trim().is_empty() {
        md.push_str("## My Rough Notes\n\n");
        md.push_str(meeting.manual_notes.trim());
        md.push_str("\n\n");
    }

    if !meeting.segments.is_empty() {
        md.push_str("## Transcript\n\n");
        for seg in &meeting.segments {
            let speaker = speaker_names
                .get(seg.speaker_key.as_str())
                .copied()
                .unwrap_or(seg.speaker_key.as_str());
            md.push_str(&format!(
                "- **[{}]** **{}:** {}\n",
                format_timestamp_ms(seg.start_ms),
                speaker,
                seg.text.trim()
            ));
        }
        md.push('\n');
    }

    md
}

/// Renders the structured action items as a Markdown checklist section.
/// Returns an empty string when there are no items.
pub fn render_action_items_checklist(items: &[ActionItem]) -> String {
    let active: Vec<&ActionItem> = items.iter().filter(|i| i.status != "dropped").collect();
    if active.is_empty() {
        return String::new();
    }
    let mut md = String::from("## Action Items\n\n");
    for item in active {
        let checkbox = if item.status == "done" { "x" } else { " " };
        md.push_str(&format!("- [{checkbox}] "));
        if let Some(owner) = item.owner_name.as_deref().map(str::trim) {
            if !owner.is_empty() {
                md.push_str(&format!("**{owner}:** "));
            }
        }
        md.push_str(item.title.trim());
        if let Some(due) = item.due_date.as_deref().map(str::trim) {
            if !due.is_empty() {
                md.push_str(&format!(" (due {due})"));
            }
        }
        if let Some(ms) = item.evidence_start_ms {
            md.push_str(&format!(" [{}]", format_timestamp_ms(ms)));
        }
        md.push('\n');
    }
    md.push('\n');
    md
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            _ if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Untitled Meeting".into()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub fn obsidian_note_path(created_at: &str, title: &str, vault_dir: &str) -> PathBuf {
    let dir = Path::new(vault_dir.trim());
    let date_prefix = DateTime::parse_from_rfc3339(created_at)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| chrono::Local::now().format("%Y-%m-%d").to_string());

    let filename = format!("{date_prefix} {}.md", sanitize_filename(title));
    dir.join(filename)
}

pub fn sync_to_obsidian_with_previous_title(
    meeting: &MeetingDetail,
    vault_dir: &str,
    previous_title: Option<&str>,
) -> AppResult<Option<PathBuf>> {
    let trimmed = vault_dir.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let dir = Path::new(trimmed);
    std::fs::create_dir_all(dir)?;

    let target = obsidian_note_path(&meeting.created_at, &meeting.title, trimmed);
    if let Some(old_title) = previous_title {
        let old_path = obsidian_note_path(&meeting.created_at, old_title, trimmed);
        if old_path != target && old_path.is_file() {
            let _ = std::fs::remove_file(&old_path);
        }
    }

    let content = render_meeting_markdown(meeting);
    std::fs::write(&target, content)?;
    Ok(Some(target))
}

pub fn sync_to_obsidian(meeting: &MeetingDetail, vault_dir: &str) -> AppResult<Option<PathBuf>> {
    sync_to_obsidian_with_previous_title(meeting, vault_dir, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Speaker, TranscriptSegment};

    #[test]
    fn renders_markdown_with_frontmatter_and_speakers() {
        let detail = MeetingDetail {
            id: "m1".into(),
            title: "Architecture Sync".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 185,
            status: "ready".into(),
            audio_path: None,
            local_only: true,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "- Check latency".into(),
            enhanced_notes: "## Overview\nWe reviewed latency.".into(),
            source_type: "live".into(),
            tags: vec!["eng".into()],
            speakers: vec![Speaker {
                id: "s1".into(),
                meeting_id: "m1".into(),
                speaker_key: "you".into(),
                display_name: "Alex".into(),
                color: "#1F5E4B".into(),
            }],
            segments: vec![TranscriptSegment {
                id: "seg1".into(),
                meeting_id: "m1".into(),
                channel: "mic".into(),
                speaker_key: "you".into(),
                start_ms: 65_000,
                end_ms: 68_000,
                text: "Latency looks good.".into(),
                is_final: true,
                pass: "final".into(),
            }],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };

        let md = render_meeting_markdown(&detail);
        assert!(md.contains("local_only: true"));
        assert!(md.contains("# Architecture Sync"));
        assert!(md.contains("**[01:05]** **Alex:** Latency looks good."));
    }

    #[test]
    fn obsidian_sync_removes_previous_file_on_title_rename() {
        let tmp = std::env::temp_dir().join("folio_test_obsidian_rename");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut detail = MeetingDetail {
            id: "m1".into(),
            title: "Meeting Dec 16, 10:00".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 60,
            status: "ready".into(),
            audio_path: None,
            local_only: true,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "".into(),
            enhanced_notes: "## Overview\nQuick sync.".into(),
            source_type: "live".into(),
            tags: vec![],
            speakers: vec![],
            segments: vec![],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };

        let vault = tmp.to_string_lossy().to_string();
        let old_path = sync_to_obsidian(&detail, &vault).unwrap().unwrap();
        assert!(old_path.is_file());

        let prev_title = detail.title.clone();
        detail.title = "Release Readiness Sync".into();
        let new_path = sync_to_obsidian_with_previous_title(&detail, &vault, Some(&prev_title))
            .unwrap()
            .unwrap();

        assert!(!old_path.exists());
        assert!(new_path.is_file());
        let contents = std::fs::read_to_string(&new_path).unwrap();
        assert!(contents.contains("# Release Readiness Sync"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn renders_action_items_checklist() {
        assert_eq!(render_action_items_checklist(&[]), "");

        let items = vec![
            ActionItem {
                id: "a1".into(),
                meeting_id: "m1".into(),
                title: "Send pricing page".into(),
                owner_speaker_key: Some("remote_0".into()),
                owner_name: Some("Elena".into()),
                due_date: Some("2026-12-24".into()),
                status: "open".into(),
                evidence_start_ms: Some(252_000),
                source: "llm".into(),
                created_at: "".into(),
                updated_at: "".into(),
            },
            ActionItem {
                id: "a2".into(),
                meeting_id: "m1".into(),
                title: "Book venue".into(),
                owner_speaker_key: None,
                owner_name: None,
                due_date: None,
                status: "done".into(),
                evidence_start_ms: None,
                source: "user".into(),
                created_at: "".into(),
                updated_at: "".into(),
            },
            ActionItem {
                id: "a3".into(),
                meeting_id: "m1".into(),
                title: "Dropped task".into(),
                owner_speaker_key: None,
                owner_name: None,
                due_date: None,
                status: "dropped".into(),
                evidence_start_ms: None,
                source: "user".into(),
                created_at: "".into(),
                updated_at: "".into(),
            },
        ];
        assert_eq!(
            render_action_items_checklist(&items),
            "## Action Items\n\n- [ ] **Elena:** Send pricing page (due 2026-12-24) [04:12]\n- [x] Book venue\n\n"
        );
    }
}
