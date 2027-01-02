use crate::db::{ActionItemDraft, MeetingDetail, QaMessage, Template};
use crate::export::format_timestamp_ms;
use crate::llm::client::ChatMessage;
use serde::Deserialize;
use std::collections::HashMap;

pub fn format_transcript_for_llm(meeting: &MeetingDetail) -> String {
    let speaker_map: HashMap<&str, &str> = meeting
        .speakers
        .iter()
        .map(|s| (s.speaker_key.as_str(), s.display_name.as_str()))
        .collect();

    if meeting.segments.is_empty() {
        return "(No transcript segments available yet.)".to_string();
    }

    meeting
        .segments
        .iter()
        .map(|seg| {
            let sp = speaker_map
                .get(seg.speaker_key.as_str())
                .copied()
                .unwrap_or(seg.speaker_key.as_str());
            format!(
                "[{}] {}: {}",
                format_timestamp_ms(seg.start_ms),
                sp,
                seg.text.trim()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_bookmarks_for_llm(meeting: &MeetingDetail) -> Option<String> {
    if meeting.bookmarks.is_empty() {
        return None;
    }
    let lines: Vec<String> = meeting
        .bookmarks
        .iter()
        .map(|b| {
            let at = format_timestamp_ms(b.timestamp_ms);
            let win_start = format_timestamp_ms((b.timestamp_ms - 30_000).max(0));
            let win_end = format_timestamp_ms(b.timestamp_ms + 30_000);
            let desc = if b.label.trim().is_empty() {
                "User highlighted this moment".to_string()
            } else {
                b.label.trim().to_string()
            };
            format!("- ★ [{at}] (focus window {win_start}–{win_end}): {desc}")
        })
        .collect();
    Some(lines.join("\n"))
}

pub fn build_enhance_messages(meeting: &MeetingDetail, template: &Template) -> Vec<ChatMessage> {
    let lang_directive = if meeting.summary_language == "same"
        || meeting.summary_language.trim().is_empty()
    {
        "Write the notes in the same primary language used in the meeting transcript (or the user's rough notes if no transcript exists).".to_string()
    } else {
        format!(
            "Write the entire output in {} regardless of the transcript language.",
            meeting.summary_language
        )
    };

    let system_prompt = format!(
        "You are Folio, an attentive executive meeting note-taker.\n\
         Your job is to produce crisp, accurate, well-structured Markdown meeting notes by synthesizing the user's rough handwritten notes (if provided) with the diarized meeting transcript.\n\
         \n\
         Rules:\n\
         - Treat the user's rough notes as high-signal anchors: preserve every point they jotted down, expand them with accurate context from the transcript, and organize everything cleanly.\n\
         - Treat any user-bookmarked key moments (★) as highest priority: capture their surrounding context, decisions, and outcomes explicitly with their [MM:SS] timestamp.\n\
         - Ground every claim, decision, and action item strictly in the transcript or rough notes. Never invent facts, numbers, or commitments.\n\
         - Attribute speakers by their exact display names when relevant.\n\
         - When citing key decisions, quotes, or action items from the transcript, include inline timestamps in [MM:SS] format (matching the transcript, e.g. [04:12]) where helpful.\n\
         - {lang_directive}\n\
         - Output clean Markdown only (no outer code fences).\n\
         \n\
         Template Instructions ({}):\n\
         {}",
        template.name, template.system_prompt
    );

    let rough = if meeting.manual_notes.trim().is_empty() {
        "(User took no manual notes during the meeting.)"
    } else {
        meeting.manual_notes.trim()
    };

    let bookmarks_section = match format_bookmarks_for_llm(meeting) {
        Some(b) => format!("\n\n=== USER-BOOKMARKED KEY MOMENTS (HIGH PRIORITY) ===\n{b}"),
        None => String::new(),
    };

    let transcript = format_transcript_for_llm(meeting);

    let user_prompt = format!(
        "Meeting Title: {}\n\n\
         === USER'S ROUGH NOTES ===\n{}{}\n\n\
         === DIARIZED TRANSCRIPT ===\n{}",
        meeting.title, rough, bookmarks_section, transcript
    );

    vec![
        ChatMessage {
            role: "system".into(),
            content: system_prompt,
        },
        ChatMessage {
            role: "user".into(),
            content: user_prompt,
        },
    ]
}

/// Returns true if the meeting still carries an auto-generated placeholder title
/// (empty, "Untitled Meeting", "New Meeting", or `Meeting <Mon> <DD>, <HH:MM>`).
pub fn is_default_meeting_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("untitled meeting")
        || trimmed.eq_ignore_ascii_case("new meeting")
    {
        return true;
    }

    if let Some(rest) = trimmed.strip_prefix("Meeting ") {
        // Matches chrono `%b %d, %H:%M` e.g. "Dec 17, 09:16"
        if let Some((date_part, time_part)) = rest.split_once(',') {
            let date_tokens: Vec<&str> = date_part.split_whitespace().collect();
            let time_trimmed = time_part.trim();
            if date_tokens.len() == 2
                && date_tokens[0].len() == 3
                && date_tokens[0].chars().all(|c| c.is_ascii_alphabetic())
                && !date_tokens[1].is_empty()
                && date_tokens[1].chars().all(|c| c.is_ascii_digit())
                && time_trimmed.len() == 5
                && time_trimmed.as_bytes()[2] == b':'
            {
                return true;
            }
        }
    }
    false
}

pub fn sanitize_generated_title(raw: &str) -> Option<String> {
    let first_line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .trim_start_matches('#')
        .trim_start_matches('*')
        .trim();

    let without_prefix = if first_line.len() >= 6 && first_line[..6].eq_ignore_ascii_case("title:")
    {
        first_line[6..].trim()
    } else {
        first_line
    };

    let unquoted = without_prefix
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .trim_end_matches('.')
        .trim();

    let collapsed: String = unquoted.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated: String = collapsed.chars().take(80).collect();
    let final_title = truncated.trim().to_string();
    if final_title.chars().count() < 2 {
        None
    } else {
        Some(final_title)
    }
}

pub fn build_title_messages(meeting: &MeetingDetail) -> Vec<ChatMessage> {
    let lang_hint =
        if meeting.summary_language == "same" || meeting.summary_language.trim().is_empty() {
            "Use the same primary language as the meeting content.".to_string()
        } else {
            format!("Write the title in {}.", meeting.summary_language)
        };

    let system_prompt = format!(
        "You generate short, descriptive meeting titles.\n\
         Rules:\n\
         - Output ONLY a concise 3 to 7 word title in plain text.\n\
         - No quotes, no markdown headings, no prefixes like 'Title:', and no trailing period.\n\
         - Capture the main topic or purpose of the meeting.\n\
         - {lang_hint}"
    );

    let notes_excerpt: String = if !meeting.enhanced_notes.trim().is_empty() {
        meeting.enhanced_notes.trim().chars().take(3000).collect()
    } else {
        meeting.manual_notes.trim().chars().take(1500).collect()
    };

    let transcript_excerpt: String = format_transcript_for_llm(meeting)
        .chars()
        .take(4000)
        .collect();

    let user_prompt = format!(
        "=== NOTES EXCERPT ===\n{}\n\n=== TRANSCRIPT EXCERPT ===\n{}",
        if notes_excerpt.is_empty() {
            "(none)"
        } else {
            &notes_excerpt
        },
        transcript_excerpt
    );

    vec![
        ChatMessage {
            role: "system".into(),
            content: system_prompt,
        },
        ChatMessage {
            role: "user".into(),
            content: user_prompt,
        },
    ]
}

pub fn build_qa_messages(
    meeting: &MeetingDetail,
    history: &[QaMessage],
    question: &str,
) -> Vec<ChatMessage> {
    let transcript = format_transcript_for_llm(meeting);
    let notes_context = if !meeting.enhanced_notes.trim().is_empty() {
        meeting.enhanced_notes.trim()
    } else {
        meeting.manual_notes.trim()
    };

    let system_prompt = format!(
        "You are Folio's meeting assistant answering questions strictly about a single meeting: \"{}\".\n\
         Cite timestamps (e.g. [04:12]) and speaker names when referencing what was said.\n\
         If the answer is not in the transcript or notes, say so clearly instead of guessing.\n\n\
         === MEETING NOTES ===\n{}\n\n\
         === TRANSCRIPT ===\n{}",
        meeting.title,
        if notes_context.is_empty() {
            "(none)"
        } else {
            notes_context
        },
        transcript
    );

    let mut msgs = vec![ChatMessage {
        role: "system".into(),
        content: system_prompt,
    }];

    for h in history {
        msgs.push(ChatMessage {
            role: h.role.clone(),
            content: h.content.clone(),
        });
    }

    msgs.push(ChatMessage {
        role: "user".into(),
        content: question.to_string(),
    });

    msgs
}

/// Builds a rolling near-realtime update prompt for an in-progress meeting,
/// integrating any previous live summary, rough notes, and latest transcript lines.
pub fn build_live_update_messages(
    meeting: &MeetingDetail,
    template: &Template,
) -> Vec<ChatMessage> {
    let lang_directive = if meeting.summary_language == "same"
        || meeting.summary_language.trim().is_empty()
    {
        "Write in the same primary language used in the transcript (or rough notes).".to_string()
    } else {
        format!("Write the output in {}.", meeting.summary_language)
    };

    let system_prompt = format!(
        "You are Folio, updating live meeting notes in real time while a call is still happening.\n\
         Produce concise, well-organized Markdown notes incorporating new topics, decisions, and action items from the live transcript while preserving all key points from the user's rough notes and the previous note snapshot.\n\
         Rules:\n\
         - Keep formatting clean and scannable (Overview so far, Key Points, Decisions / Action Items).\n\
         - Ground every point strictly in the provided transcript and rough notes. Do not invent facts.\n\
         - Cite notable decisions or quotes with [MM:SS] timestamps when helpful.\n\
         - Prioritize any user-bookmarked key moments (★) and reflect their context.\n\
         - {lang_directive}\n\
         - Output clean Markdown only (no outer code fences).\n\
         \n\
         Template Guidance ({}):\n\
         {}",
        template.name, template.system_prompt
    );

    let prev = if meeting.enhanced_notes.trim().is_empty() {
        "(None yet — first live summary pass.)"
    } else {
        meeting.enhanced_notes.trim()
    };

    let rough = if meeting.manual_notes.trim().is_empty() {
        "(None)"
    } else {
        meeting.manual_notes.trim()
    };

    let bookmarks_section = match format_bookmarks_for_llm(meeting) {
        Some(b) => format!("\n\n=== USER-BOOKMARKED KEY MOMENTS (HIGH PRIORITY) ===\n{b}"),
        None => String::new(),
    };

    let transcript = format_transcript_for_llm(meeting);

    let user_prompt = format!(
        "Meeting Title (in progress): {}\n\n\
         === PREVIOUS LIVE NOTES ===\n{}\n\n\
         === USER'S ROUGH NOTES ===\n{}{}\n\n\
         === LIVE TRANSCRIPT SO FAR ===\n{}",
        meeting.title, prev, rough, bookmarks_section, transcript
    );

    vec![
        ChatMessage {
            role: "system".into(),
            content: system_prompt,
        },
        ChatMessage {
            role: "user".into(),
            content: user_prompt,
        },
    ]
}

/// Parses an `MM:SS` or `HH:MM:SS` evidence timestamp into milliseconds.
/// Mirrors the frontend parser: elapsed minutes may exceed 59 in the
/// two-part form; seconds (and minutes in the three-part form) must be < 60.
pub fn parse_timestamp_to_ms(raw: &str) -> Option<i64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    let parse_part = |s: &str, exact_len: Option<usize>| -> Option<i64> {
        if s.is_empty()
            || !s.chars().all(|c| c.is_ascii_digit())
            || exact_len.is_some_and(|len| s.len() != len)
        {
            return None;
        }
        s.parse::<i64>().ok()
    };
    let seconds = match parts.as_slice() {
        [mins, secs] => {
            let mins = parse_part(mins, None)?;
            let secs = parse_part(secs, Some(2))?;
            if secs >= 60 {
                return None;
            }
            mins * 60 + secs
        }
        [hours, mins, secs] => {
            let hours = parse_part(hours, None)?;
            let mins = parse_part(mins, Some(2))?;
            let secs = parse_part(secs, Some(2))?;
            if mins >= 60 || secs >= 60 {
                return None;
            }
            hours * 3600 + mins * 60 + secs
        }
        _ => return None,
    };
    Some(seconds * 1000)
}

pub fn build_action_items_messages(meeting: &MeetingDetail) -> Vec<ChatMessage> {
    let speaker_names: Vec<String> = meeting
        .speakers
        .iter()
        .map(|s| s.display_name.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let meeting_date = meeting.created_at.chars().take(10).collect::<String>();
    let system_prompt = format!(
        "You extract action items from a meeting. Output ONLY a JSON object, no prose, no code fences:\n\
         {{\"items\": [{{\"title\": \"...\", \"owner\": \"...\", \"due\": \"YYYY-MM-DD\", \"evidence\": \"MM:SS\"}}]}}\n\
         Rules:\n\
         - Include ONLY commitments explicitly agreed in the notes or transcript. Never invent tasks, owners, or dates.\n\
         - title: one short imperative phrase (max 120 characters) describing the commitment.\n\
         - owner: the exact display name of the responsible speaker from this list: [{}]. Use null when nobody was assigned.\n\
         - due: a specific calendar date ONLY when one was stated; resolve relative dates against the meeting date {}. Fuzzy dates like \"next week\" or \"soon\" must be null.\n\
         - evidence: the [MM:SS] timestamp where the commitment was made, or null.\n\
         - When there are no commitments, output {{\"items\": []}}.",
        speaker_names.join(", "),
        meeting_date,
    );

    let notes_context = if !meeting.enhanced_notes.trim().is_empty() {
        meeting.enhanced_notes.trim()
    } else {
        meeting.manual_notes.trim()
    };
    let transcript = format_transcript_for_llm(meeting);
    let user_prompt = format!(
        "Meeting Title: {}\nMeeting Date: {}\n\n=== NOTES ===\n{}\n\n=== TRANSCRIPT ===\n{}",
        meeting.title,
        meeting_date,
        if notes_context.is_empty() {
            "(none)"
        } else {
            notes_context
        },
        transcript,
    );

    vec![
        ChatMessage {
            role: "system".into(),
            content: system_prompt,
        },
        ChatMessage {
            role: "user".into(),
            content: user_prompt,
        },
    ]
}

#[derive(Debug, Deserialize)]
struct RawActionItem {
    title: Option<String>,
    owner: Option<String>,
    due: Option<String>,
    evidence: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawActionItemsResponse {
    items: Option<Vec<RawActionItem>>,
}

/// Parses the strict-JSON extraction response into drafts. Returns `None`
/// when the response is not parseable JSON with an `items` array (callers
/// must leave stored items untouched in that case); individual malformed
/// rows are dropped, valid rows survive. Owners are resolved against the
/// meeting's speakers (exact, then case-insensitive); unmatched free text
/// is kept as `owner_name` with no speaker key.
pub fn parse_action_item_drafts(
    raw: &str,
    meeting: &MeetingDetail,
) -> Option<Vec<ActionItemDraft>> {
    let trimmed = raw.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);
    let start = unfenced.find('{')?;
    let end = unfenced.rfind('}')?;
    if end < start {
        return None;
    }
    let parsed: RawActionItemsResponse = serde_json::from_str(&unfenced[start..=end]).ok()?;
    let items = parsed.items?;

    let mut drafts = Vec::new();
    for item in items {
        let Some(title_raw) = item.title else {
            continue;
        };
        let title = title_raw.trim().to_string();
        if title.is_empty() {
            continue;
        }
        let title: String = title.chars().take(300).collect();

        let owner_raw = item.owner.as_deref().map(str::trim).unwrap_or("");
        let (owner_speaker_key, owner_name) = if owner_raw.is_empty() {
            (None, None)
        } else {
            let matched = meeting
                .speakers
                .iter()
                .find(|s| s.display_name == owner_raw)
                .or_else(|| {
                    meeting
                        .speakers
                        .iter()
                        .find(|s| s.display_name.eq_ignore_ascii_case(owner_raw))
                });
            match matched {
                Some(speaker) => (
                    Some(speaker.speaker_key.clone()),
                    Some(speaker.display_name.clone()),
                ),
                None => (None, Some(owner_raw.to_string())),
            }
        };

        let due_date = item.due.as_deref().and_then(|raw_due| {
            chrono::NaiveDate::parse_from_str(raw_due.trim(), "%Y-%m-%d")
                .ok()
                .map(|d| d.format("%Y-%m-%d").to_string())
        });
        let evidence_start_ms = item.evidence.as_deref().and_then(parse_timestamp_to_ms);

        drafts.push(ActionItemDraft {
            title,
            owner_speaker_key,
            owner_name,
            due_date,
            evidence_start_ms,
        });
    }
    Some(drafts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Speaker, TranscriptSegment};

    #[test]
    fn builds_live_update_prompt_preserving_notes() {
        let msgs = build_live_update_prompt_preserving_notes_helper();
        assert_eq!(msgs.len(), 2);
        assert!(msgs[1].content.contains("Reviewed sprint goals."));
        assert!(msgs[1].content.contains("- Check release blocker"));
        assert!(msgs[1]
            .content
            .contains("[01:00] You: Let's deploy the hotfix today."));
    }

    fn build_live_update_prompt_preserving_notes_helper() -> Vec<ChatMessage> {
        let meeting = MeetingDetail {
            id: "m1".into(),
            title: "Sprint Sync".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:05:00Z".into(),
            duration_secs: 0,
            status: "recording".into(),
            audio_path: None,
            local_only: false,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "- Check release blocker".into(),
            enhanced_notes: "## Overview\nReviewed sprint goals.".into(),
            source_type: "live".into(),
            tags: vec![],
            folder_id: None,
            is_pinned: false,
            speakers: vec![Speaker {
                id: "s1".into(),
                meeting_id: "m1".into(),
                speaker_key: "you".into(),
                display_name: "You".into(),
                color: "#1F5E4B".into(),
                suggested_speaker_name: None,
                suggested_confidence: None,
            }],
            segments: vec![TranscriptSegment {
                id: "seg1".into(),
                meeting_id: "m1".into(),
                channel: "mic".into(),
                speaker_key: "you".into(),
                start_ms: 60_000,
                end_ms: 65_000,
                text: "Let's deploy the hotfix today.".into(),
                is_final: false,
                pass: "live".into(),
            }],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };
        let tpl = Template {
            id: "tpl-general".into(),
            name: "General Meeting".into(),
            description: "".into(),
            system_prompt: "Overview and actions".into(),
            is_builtin: true,
            created_at: "".into(),
        };
        build_live_update_messages(&meeting, &tpl)
    }

    #[test]
    fn detects_default_titles_and_sanitizes_generated_titles() {
        assert!(is_default_meeting_title("Meeting Dec 17, 09:16"));
        assert!(is_default_meeting_title("Untitled Meeting"));
        assert!(is_default_meeting_title("  "));
        assert!(!is_default_meeting_title("Q4 Architecture Sync"));
        assert!(!is_default_meeting_title("Meeting with Design Team"));

        assert_eq!(
            sanitize_generated_title("# Title: \"Q4 GPU Architecture Review.\"\nExtra line"),
            Some("Q4 GPU Architecture Review".to_string())
        );
        assert_eq!(sanitize_generated_title("   "), None);
        assert_eq!(sanitize_generated_title("A"), None);
    }

    fn meeting_with_speakers() -> MeetingDetail {
        let mut meeting = build_live_update_prompt_preserving_notes_helper_meeting();
        meeting.speakers.push(Speaker {
            id: "s2".into(),
            meeting_id: "m1".into(),
            speaker_key: "remote_0".into(),
            display_name: "Elena Park".into(),
            color: "#3B6E8C".into(),
            suggested_speaker_name: None,
            suggested_confidence: None,
        });
        meeting
    }

    fn build_live_update_prompt_preserving_notes_helper_meeting() -> MeetingDetail {
        MeetingDetail {
            id: "m1".into(),
            title: "Sprint Sync".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:05:00Z".into(),
            duration_secs: 0,
            status: "ready".into(),
            audio_path: None,
            local_only: false,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "".into(),
            enhanced_notes: "## Next steps\n- Elena sends pricing".into(),
            source_type: "live".into(),
            tags: vec![],
            folder_id: None,
            is_pinned: false,
            speakers: vec![Speaker {
                id: "s1".into(),
                meeting_id: "m1".into(),
                speaker_key: "you".into(),
                display_name: "You".into(),
                color: "#1F5E4B".into(),
                suggested_speaker_name: None,
                suggested_confidence: None,
            }],
            segments: vec![],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        }
    }

    #[test]
    fn parses_timestamp_evidence() {
        assert_eq!(parse_timestamp_to_ms("04:12"), Some(252_000));
        assert_eq!(parse_timestamp_to_ms("04:05"), Some(245_000));
        assert_eq!(parse_timestamp_to_ms("1:02:03"), Some(3_723_000));
        assert_eq!(parse_timestamp_to_ms("75:30"), Some(4_530_000));
        assert_eq!(parse_timestamp_to_ms("99:99"), None);
        assert_eq!(parse_timestamp_to_ms("1:60:00"), None);
        assert_eq!(parse_timestamp_to_ms("12:5"), None);
        assert_eq!(parse_timestamp_to_ms("soon"), None);
    }

    #[test]
    fn parses_action_item_drafts_from_fenced_json() {
        let meeting = meeting_with_speakers();
        let raw = "```json\n{\"items\": [\n  {\"title\": \"Send pricing page\", \"owner\": \"elena park\", \"due\": \"2026-12-24\", \"evidence\": \"04:12\"},\n  {\"title\": \"Book venue\", \"owner\": \"the team\", \"due\": \"next week\", \"evidence\": \"bogus\"},\n  {\"title\": \"  \", \"owner\": null, \"due\": null, \"evidence\": null}\n]}\n```";
        let drafts = parse_action_item_drafts(raw, &meeting).unwrap();
        assert_eq!(drafts.len(), 2);

        assert_eq!(drafts[0].title, "Send pricing page");
        assert_eq!(drafts[0].owner_speaker_key.as_deref(), Some("remote_0"));
        assert_eq!(drafts[0].owner_name.as_deref(), Some("Elena Park"));
        assert_eq!(drafts[0].due_date.as_deref(), Some("2026-12-24"));
        assert_eq!(drafts[0].evidence_start_ms, Some(252_000));

        assert_eq!(drafts[1].owner_speaker_key, None);
        assert_eq!(drafts[1].owner_name.as_deref(), Some("the team"));
        assert_eq!(drafts[1].due_date, None);
        assert_eq!(drafts[1].evidence_start_ms, None);
    }

    #[test]
    fn malformed_extraction_responses_return_none() {
        let meeting = meeting_with_speakers();
        assert!(parse_action_item_drafts("not json at all", &meeting).is_none());
        assert!(parse_action_item_drafts("{\"done\": true}", &meeting).is_none());
        assert!(parse_action_item_drafts("{\"items\": \"nope\"}", &meeting).is_none());
        let empty = parse_action_item_drafts("{\"items\": []}", &meeting).unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn extraction_prompt_lists_speakers_and_strict_json_rules() {
        let meeting = meeting_with_speakers();
        let msgs = build_action_items_messages(&meeting);
        assert!(msgs[0].content.contains("Elena Park"));
        assert!(msgs[0].content.contains("ONLY a JSON object"));
        assert!(msgs[1].content.contains("Meeting Date: 2026-12-16"));
    }

    #[test]
    fn bookmarks_weighted_in_enhance_and_live_prompts() {
        let mut meeting = meeting_with_speakers();
        meeting.bookmarks.push(crate::db::MeetingBookmark {
            id: "bm1".into(),
            meeting_id: "m1".into(),
            timestamp_ms: 95_000,
            label: "Pricing approved".into(),
            created_at: "2026-12-16T10:01:35Z".into(),
        });
        let tpl = Template {
            id: "tpl-general".into(),
            name: "General Meeting".into(),
            description: "".into(),
            system_prompt: "Overview".into(),
            is_builtin: true,
            created_at: "".into(),
        };
        let enh = build_enhance_messages(&meeting, &tpl);
        assert!(enh[1].content.contains("USER-BOOKMARKED KEY MOMENTS"));
        assert!(enh[1].content.contains("★ [01:35]"));
        assert!(enh[1].content.contains("Pricing approved"));

        let live = build_live_update_messages(&meeting, &tpl);
        assert!(live[1].content.contains("USER-BOOKMARKED KEY MOMENTS"));
        assert!(live[1].content.contains("★ [01:35]"));
    }
}
