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
