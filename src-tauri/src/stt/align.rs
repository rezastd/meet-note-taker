use crate::db::TranscriptSegment;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct RawTranscriptPiece {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct DiarizedTurn {
    pub start_ms: i64,
    pub end_ms: i64,
    pub speaker_num: usize,
}

fn tokenize_for_echo(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_lowercase())
        .collect()
}

/// Returns `true` if two strings differ by at most 1 Unicode character edit
/// (insertion, deletion, or substitution) in O(min(|a|, |b|)) time.
fn levenshtein_le_one(a: &str, b: &str) -> bool {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let la = a_chars.len();
    let lb = b_chars.len();
    if la.abs_diff(lb) > 1 {
        return false;
    }

    let mut i = 0usize;
    let mut j = 0usize;
    let mut edits = 0usize;
    while i < la && j < lb {
        if a_chars[i] == b_chars[j] {
            i += 1;
            j += 1;
        } else {
            edits += 1;
            if edits > 1 {
                return false;
            }
            if la > lb {
                i += 1;
            } else if lb > la {
                j += 1;
            } else {
                i += 1;
                j += 1;
            }
        }
    }
    if i < la || j < lb {
        edits += 1;
    }
    edits <= 1
}

fn tokens_match(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    a.chars().count() >= 5 && b.chars().count() >= 5 && levenshtein_le_one(a, b)
}

/// Detects whether a microphone transcript piece is likely acoustic echo/bleed from
/// laptop speakers rather than genuine speech by `"You"`.
pub fn is_mic_echo_bleed(mic: &RawTranscriptPiece, remote_pieces: &[RawTranscriptPiece]) -> bool {
    if remote_pieces.is_empty() {
        return false;
    }
    let mic_tokens = tokenize_for_echo(&mic.text);
    if mic_tokens.is_empty() {
        return false;
    }

    let nearby: Vec<&RawTranscriptPiece> = remote_pieces
        .iter()
        .filter(|r| r.end_ms + 1500 >= mic.start_ms && r.start_ms <= mic.end_ms + 1500)
        .collect();
    if nearby.is_empty() {
        return false;
    }

    if mic_tokens.len() == 1 {
        let target = &mic_tokens[0];
        return nearby.iter().any(|r| {
            let tight = r.end_ms + 800 >= mic.start_ms && r.start_ms <= mic.end_ms + 800;
            if !tight {
                return false;
            }
            let r_tokens = tokenize_for_echo(&r.text);
            r_tokens.len() <= 3 && r_tokens.iter().any(|rt| tokens_match(target, rt))
        });
    }

    let mut nearby_remote_tokens: Vec<String> = Vec::new();
    for r in &nearby {
        nearby_remote_tokens.extend(tokenize_for_echo(&r.text));
    }

    let matched = mic_tokens
        .iter()
        .filter(|mt| nearby_remote_tokens.iter().any(|rt| tokens_match(mt, rt)))
        .count();

    if mic_tokens.len() == 2 {
        let has_tight = nearby
            .iter()
            .any(|r| r.end_ms + 800 >= mic.start_ms && r.start_ms <= mic.end_ms + 800);
        return has_tight && matched == 2;
    }

    (matched as f64 / mic_tokens.len() as f64) >= 0.60
}

/// Drops microphone pieces that duplicate temporally overlapping remote speaker audio.
pub fn filter_mic_echo_bleed(
    mic_pieces: &[RawTranscriptPiece],
    remote_pieces: &[RawTranscriptPiece],
) -> Vec<RawTranscriptPiece> {
    if remote_pieces.is_empty() {
        return mic_pieces.to_vec();
    }
    mic_pieces
        .iter()
        .filter(|p| !is_mic_echo_bleed(p, remote_pieces))
        .cloned()
        .collect()
}

fn align_diarization_with_prefix(
    meeting_id: &str,
    channel: &str,
    key_prefix: &str,
    pieces: &[RawTranscriptPiece],
    turns: &[DiarizedTurn],
) -> Vec<TranscriptSegment> {
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let text = piece.text.trim();
        if text.is_empty() {
            continue;
        }
        let speaker_key = if turns.is_empty() {
            format!("{key_prefix}_0")
        } else {
            let mut best_speaker = 0usize;
            let mut best_overlap: i64 = -1;

            for t in turns {
                let overlap = (piece.end_ms.min(t.end_ms) - piece.start_ms.max(t.start_ms)).max(0);
                if overlap > best_overlap {
                    best_overlap = overlap;
                    best_speaker = t.speaker_num;
                }
            }

            if best_overlap <= 0 {
                // Fallback to nearest turn midpoint
                let mid = (piece.start_ms + piece.end_ms) / 2;
                let nearest = turns.iter().min_by_key(|t| {
                    let t_mid = (t.start_ms + t.end_ms) / 2;
                    (t_mid - mid).abs()
                });
                best_speaker = nearest.map(|t| t.speaker_num).unwrap_or(0);
            }
            format!("{key_prefix}_{best_speaker}")
        };

        out.push(TranscriptSegment {
            id: Uuid::new_v4().to_string(),
            meeting_id: meeting_id.to_string(),
            channel: channel.to_string(),
            speaker_key,
            start_ms: piece.start_ms,
            end_ms: piece.end_ms,
            text: text.to_string(),
            is_final: true,
            pass: "final".into(),
        });
    }
    out
}

/// Maps each remote/imported transcript piece to the diarization speaker turn
/// with the greatest temporal overlap.
pub fn align_diarization_with_segments(
    meeting_id: &str,
    channel: &str,
    pieces: &[RawTranscriptPiece],
    turns: &[DiarizedTurn],
) -> Vec<TranscriptSegment> {
    align_diarization_with_prefix(meeting_id, channel, "remote", pieces, turns)
}

/// Merges mic segments (optionally diarized when remote audio is absent) and
/// remote/diarized segments in chronological order, filtering laptop speaker bleed
/// from the mic track and returning `(speaker_definitions, merged_segments)`.
pub fn merge_channel_transcripts_with_mic_diarization(
    meeting_id: &str,
    mic_pieces: &[RawTranscriptPiece],
    mic_turns: &[DiarizedTurn],
    remote_pieces: &[RawTranscriptPiece],
    remote_turns: &[DiarizedTurn],
    remote_channel: &str,
) -> (Vec<(String, String)>, Vec<TranscriptSegment>) {
    let filtered_mic = if !mic_pieces.is_empty() && !remote_pieces.is_empty() {
        filter_mic_echo_bleed(mic_pieces, remote_pieces)
    } else {
        mic_pieces.to_vec()
    };

    let distinct_mic_speakers: HashSet<usize> = mic_turns.iter().map(|t| t.speaker_num).collect();
    let mut merged = Vec::new();

    if remote_pieces.is_empty() && distinct_mic_speakers.len() >= 2 {
        merged.extend(align_diarization_with_prefix(
            meeting_id,
            "mic",
            "speaker",
            &filtered_mic,
            mic_turns,
        ));
    } else {
        for p in &filtered_mic {
            let text = p.text.trim();
            if text.is_empty() {
                continue;
            }
            merged.push(TranscriptSegment {
                id: Uuid::new_v4().to_string(),
                meeting_id: meeting_id.to_string(),
                channel: "mic".into(),
                speaker_key: "you".into(),
                start_ms: p.start_ms,
                end_ms: p.end_ms,
                text: text.to_string(),
                is_final: true,
                pass: "final".into(),
            });
        }
    }

    let remote_segs =
        align_diarization_with_segments(meeting_id, remote_channel, remote_pieces, remote_turns);
    merged.extend(remote_segs);
    merged.sort_by_key(|s| (s.start_ms, s.end_ms));

    // Collect ordered unique speakers
    let mut speaker_map: BTreeMap<String, String> = BTreeMap::new();
    for seg in &merged {
        if !speaker_map.contains_key(&seg.speaker_key) {
            let label = if seg.speaker_key == "you" {
                "You".to_string()
            } else if let Some(num_str) = seg.speaker_key.strip_prefix("speaker_") {
                let idx = num_str.parse::<usize>().unwrap_or(0) + 1;
                format!("Speaker {idx}")
            } else if let Some(num_str) = seg.speaker_key.strip_prefix("remote_") {
                let idx = num_str.parse::<usize>().unwrap_or(0) + 1;
                if remote_turns.is_empty() && remote_channel == "system" {
                    "Remote".to_string()
                } else {
                    format!("Speaker {idx}")
                }
            } else {
                seg.speaker_key.clone()
            };
            speaker_map.insert(seg.speaker_key.clone(), label);
        }
    }

    let speakers: Vec<(String, String)> = speaker_map.into_iter().collect();
    (speakers, merged)
}

/// Merges mic ("you") segments and remote/diarized segments in chronological order,
/// returning `(speaker_definitions, merged_segments)`.
pub fn merge_channel_transcripts(
    meeting_id: &str,
    mic_pieces: &[RawTranscriptPiece],
    remote_pieces: &[RawTranscriptPiece],
    remote_turns: &[DiarizedTurn],
    remote_channel: &str,
) -> (Vec<(String, String)>, Vec<TranscriptSegment>) {
    merge_channel_transcripts_with_mic_diarization(
        meeting_id,
        mic_pieces,
        &[],
        remote_pieces,
        remote_turns,
        remote_channel,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_diarization_and_merges_chronologically() {
        let mic = vec![RawTranscriptPiece {
            start_ms: 4000,
            end_ms: 6500,
            text: "Sounds good to me.".into(),
        }];
        let remote = vec![
            RawTranscriptPiece {
                start_ms: 500,
                end_ms: 3500,
                text: "Let's review the release checklist.".into(),
            },
            RawTranscriptPiece {
                start_ms: 7000,
                end_ms: 10000,
                text: "I will take the QA signoff.".into(),
            },
        ];
        let turns = vec![
            DiarizedTurn {
                start_ms: 0,
                end_ms: 3800,
                speaker_num: 0,
            },
            DiarizedTurn {
                start_ms: 6800,
                end_ms: 10200,
                speaker_num: 1,
            },
        ];

        let (speakers, merged) =
            merge_channel_transcripts("m1", &mic, &remote, &turns, "system");
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].speaker_key, "remote_0");
        assert_eq!(merged[1].speaker_key, "you");
        assert_eq!(merged[2].speaker_key, "remote_1");
        assert_eq!(speakers.len(), 3);
        assert!(speakers.iter().any(|(k, v)| k == "you" && v == "You"));
        assert!(speakers
            .iter()
            .any(|(k, v)| k == "remote_0" && v == "Speaker 1"));
        assert!(speakers
            .iter()
            .any(|(k, v)| k == "remote_1" && v == "Speaker 2"));
    }

    #[test]
    fn drops_laptop_speaker_echo_bleed_from_mic() {
        let mic = vec![
            RawTranscriptPiece {
                start_ms: 1100,
                end_ms: 3900,
                text: "Let's review the release check list".into(),
            },
            RawTranscriptPiece {
                start_ms: 4500,
                end_ms: 6200,
                text: "Yes, I agree with that plan.".into(),
            },
        ];
        let remote = vec![RawTranscriptPiece {
            start_ms: 1000,
            end_ms: 3800,
            text: "Let's review the release checklist today.".into(),
        }];
        let turns = vec![DiarizedTurn {
            start_ms: 900,
            end_ms: 3900,
            speaker_num: 0,
        }];

        let (speakers, merged) =
            merge_channel_transcripts("m1", &mic, &remote, &turns, "system");
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].speaker_key, "remote_0");
        assert_eq!(merged[1].speaker_key, "you");
        assert_eq!(merged[1].text, "Yes, I agree with that plan.");
        assert_eq!(speakers.len(), 2);
    }

    #[test]
    fn keeps_genuine_user_crosstalk_even_when_overlapping() {
        let mic = vec![RawTranscriptPiece {
            start_ms: 1200,
            end_ms: 3100,
            text: "Wait, can we check the staging logs first?".into(),
        }];
        let remote = vec![RawTranscriptPiece {
            start_ms: 1000,
            end_ms: 4000,
            text: "We should deploy the billing migration right after lunch.".into(),
        }];

        let filtered = filter_mic_echo_bleed(&mic, &remote);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].text, mic[0].text);
    }

    #[test]
    fn keeps_one_word_backchannel_but_drops_one_word_echo() {
        let remote = vec![
            RawTranscriptPiece {
                start_ms: 1000,
                end_ms: 5000,
                text: "Okay, let us walk through the whole roadmap now.".into(),
            },
            RawTranscriptPiece {
                start_ms: 7000,
                end_ms: 7800,
                text: "Hello!".into(),
            },
        ];
        let mic = vec![
            RawTranscriptPiece {
                start_ms: 2500,
                end_ms: 3000,
                text: "Okay".into(),
            },
            RawTranscriptPiece {
                start_ms: 7100,
                end_ms: 7900,
                text: "Hello".into(),
            },
        ];

        let filtered = filter_mic_echo_bleed(&mic, &remote);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].text, "Okay");
    }

    #[test]
    fn diarizes_mic_only_recording_when_multiple_speakers_detected() {
        let mic = vec![
            RawTranscriptPiece {
                start_ms: 500,
                end_ms: 2500,
                text: "Good morning everyone.".into(),
            },
            RawTranscriptPiece {
                start_ms: 3000,
                end_ms: 5500,
                text: "Morning, ready for the demo?".into(),
            },
        ];
        let mic_turns = vec![
            DiarizedTurn {
                start_ms: 0,
                end_ms: 2700,
                speaker_num: 0,
            },
            DiarizedTurn {
                start_ms: 2800,
                end_ms: 5700,
                speaker_num: 1,
            },
        ];

        let (speakers, merged) = merge_channel_transcripts_with_mic_diarization(
            "m1",
            &mic,
            &mic_turns,
            &[],
            &[],
            "system",
        );
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].speaker_key, "speaker_0");
        assert_eq!(merged[1].speaker_key, "speaker_1");
        assert!(speakers
            .iter()
            .any(|(k, v)| k == "speaker_0" && v == "Speaker 1"));
        assert!(speakers
            .iter()
            .any(|(k, v)| k == "speaker_1" && v == "Speaker 2"));

        // Solo mic (<= 1 distinct speaker) remains "You"
        let solo_turns = vec![DiarizedTurn {
            start_ms: 0,
            end_ms: 5700,
            speaker_num: 0,
        }];
        let (solo_speakers, solo_merged) = merge_channel_transcripts_with_mic_diarization(
            "m1",
            &mic,
            &solo_turns,
            &[],
            &[],
            "system",
        );
        assert!(solo_merged.iter().all(|s| s.speaker_key == "you"));
        assert_eq!(solo_speakers, vec![("you".into(), "You".into())]);
    }
}
