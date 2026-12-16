use crate::db::TranscriptSegment;
use std::collections::BTreeMap;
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

/// Maps each remote/imported transcript piece to the diarization speaker turn
/// with the greatest temporal overlap.
pub fn align_diarization_with_segments(
    meeting_id: &str,
    channel: &str,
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
            "remote_0".to_string()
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
            format!("remote_{best_speaker}")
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

/// Merges mic ("you") segments and remote/diarized segments in chronological order,
/// returning `(speaker_definitions, merged_segments)`.
pub fn merge_channel_transcripts(
    meeting_id: &str,
    mic_pieces: &[RawTranscriptPiece],
    remote_pieces: &[RawTranscriptPiece],
    remote_turns: &[DiarizedTurn],
    remote_channel: &str,
) -> (Vec<(String, String)>, Vec<TranscriptSegment>) {
    let mut merged = Vec::new();

    for p in mic_pieces {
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
}
