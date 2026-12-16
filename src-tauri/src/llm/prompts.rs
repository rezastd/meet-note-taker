use crate::db::{MeetingDetail, QaMessage, Template};
use crate::export::format_timestamp_ms;
use crate::llm::client::ChatMessage;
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

pub fn build_enhance_messages(meeting: &MeetingDetail, template: &Template) -> Vec<ChatMessage> {
    let lang_directive = if meeting.summary_language == "same" || meeting.summary_language.trim().is_empty() {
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
         - Ground every claim, decision, and action item strictly in the transcript or rough notes. Never invent facts, numbers, or commitments.\n\
         - Attribute speakers by their exact display names when relevant.\n\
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

    let transcript = format_transcript_for_llm(meeting);

    let user_prompt = format!(
        "Meeting Title: {}\n\n\
         === USER'S ROUGH NOTES ===\n{}\n\n\
         === DIARIZED TRANSCRIPT ===\n{}",
        meeting.title, rough, transcript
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
pub fn build_live_update_messages(meeting: &MeetingDetail, template: &Template) -> Vec<ChatMessage> {
    let lang_directive = if meeting.summary_language == "same" || meeting.summary_language.trim().is_empty() {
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

    let transcript = format_transcript_for_llm(meeting);

    let user_prompt = format!(
        "Meeting Title (in progress): {}\n\n\
         === PREVIOUS LIVE NOTES ===\n{}\n\n\
         === USER'S ROUGH NOTES ===\n{}\n\n\
         === LIVE TRANSCRIPT SO FAR ===\n{}",
        meeting.title, prev, rough, transcript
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Speaker, TranscriptSegment};

    #[test]
    fn builds_live_update_prompt_preserving_notes() {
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
            speakers: vec![Speaker {
                id: "s1".into(),
                meeting_id: "m1".into(),
                speaker_key: "you".into(),
                display_name: "You".into(),
                color: "#1F5E4B".into(),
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
        };
        let tpl = Template {
            id: "tpl-general".into(),
            name: "General Meeting".into(),
            description: "".into(),
            system_prompt: "Overview and actions".into(),
            is_builtin: true,
            created_at: "".into(),
        };

        let msgs = build_live_update_messages(&meeting, &tpl);
        assert_eq!(msgs.len(), 2);
        assert!(msgs[1].content.contains("Reviewed sprint goals."));
        assert!(msgs[1].content.contains("- Check release blocker"));
        assert!(msgs[1].content.contains("[01:00] You: Let's deploy the hotfix today."));
    }
}
