use super::chunks::{embedding_from_blob, embedding_to_blob};
use super::meetings::Speaker;
use super::Database;
use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceProfile {
    pub id: String,
    pub display_name: String,
    pub sample_count: i64,
    pub updated_at: String,
}

/// Internal record containing the raw voiceprint embedding vector.
/// Never serialized across IPC to the frontend.
#[derive(Debug, Clone)]
pub struct VoiceProfileRecord {
    pub id: String,
    pub display_name: String,
    pub embedding: Vec<f32>,
    pub sample_count: i64,
    pub updated_at: String,
}

fn normalize_embedding(v: &[f32]) -> AppResult<Vec<f32>> {
    if v.is_empty() || v.iter().any(|x| !x.is_finite()) {
        return Err(AppError::InvalidState(
            "Voice embedding must be non-empty and finite.".into(),
        ));
    }
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return Err(AppError::InvalidState(
            "Voice embedding norm must be positive.".into(),
        ));
    }
    Ok(v.iter().map(|x| x / norm).collect())
}

impl Database {
    pub fn list_voice_profiles(&self) -> AppResult<Vec<VoiceProfile>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, display_name, sample_count, updated_at
                 FROM voice_profiles
                 ORDER BY updated_at DESC, display_name ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(VoiceProfile {
                    id: r.get(0)?,
                    display_name: r.get(1)?,
                    sample_count: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn list_voice_profile_records(&self) -> AppResult<Vec<VoiceProfileRecord>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, display_name, embedding, sample_count, updated_at
                 FROM voice_profiles
                 ORDER BY updated_at DESC, display_name ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                let blob: Option<Vec<u8>> = r.get(2)?;
                Ok(VoiceProfileRecord {
                    id: r.get(0)?,
                    display_name: r.get(1)?,
                    embedding: embedding_from_blob(blob).unwrap_or_default(),
                    sample_count: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                let rec = row?;
                if !rec.embedding.is_empty() {
                    out.push(rec);
                }
            }
            Ok(out)
        })
    }

    /// Creates or updates a speaker voiceprint profile using a weighted running
    /// L2-normalized centroid when matching an existing profile (case-insensitive)
    /// of the same embedding dimension.
    pub fn upsert_voice_profile(
        &self,
        display_name: &str,
        new_embedding: &[f32],
    ) -> AppResult<VoiceProfile> {
        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidState(
                "Voice profile name cannot be empty.".into(),
            ));
        }
        let normalized_new = normalize_embedding(new_embedding)?;
        let now = Utc::now().to_rfc3339();

        self.with_write(|conn| {
            let existing: Option<(String, Vec<u8>, i64)> = conn
                .query_row(
                    "SELECT id, embedding, sample_count FROM voice_profiles WHERE display_name = ?1 COLLATE NOCASE",
                    params![trimmed],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;

            if let Some((id, blob, sample_count)) = existing {
                let existing_vec = embedding_from_blob(Some(blob)).unwrap_or_default();
                let (merged, next_count) = if existing_vec.len() == normalized_new.len()
                    && sample_count > 0
                {
                    let w = sample_count as f32;
                    let denom = (sample_count + 1) as f32;
                    let avg: Vec<f32> = existing_vec
                        .iter()
                        .zip(&normalized_new)
                        .map(|(old, new)| (old * w + new) / denom)
                        .collect();
                    match normalize_embedding(&avg) {
                        Ok(unit) => (unit, sample_count + 1),
                        Err(_) => (normalized_new.clone(), 1),
                    }
                } else {
                    (normalized_new.clone(), 1)
                };
                let merged_blob = embedding_to_blob(&merged);
                conn.execute(
                    "UPDATE voice_profiles
                     SET display_name = ?1, embedding = ?2, sample_count = ?3, updated_at = ?4
                     WHERE id = ?5",
                    params![trimmed, merged_blob, next_count, now, id],
                )?;
                Ok(VoiceProfile {
                    id,
                    display_name: trimmed.to_string(),
                    sample_count: next_count,
                    updated_at: now,
                })
            } else {
                let id = Uuid::new_v4().to_string();
                let blob = embedding_to_blob(&normalized_new);
                conn.execute(
                    "INSERT INTO voice_profiles (id, display_name, embedding, sample_count, updated_at)
                     VALUES (?1, ?2, ?3, 1, ?4)",
                    params![id, trimmed, blob, now],
                )?;
                Ok(VoiceProfile {
                    id,
                    display_name: trimmed.to_string(),
                    sample_count: 1,
                    updated_at: now,
                })
            }
        })
    }

    pub fn delete_voice_profile(&self, id: &str) -> AppResult<bool> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let name: Option<String> = tx
                .query_row(
                    "SELECT display_name FROM voice_profiles WHERE id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(display_name) = name else {
                return Ok(false);
            };
            let deleted = tx.execute("DELETE FROM voice_profiles WHERE id = ?1", params![id])?;
            tx.execute(
                "UPDATE speakers
                 SET suggested_speaker_name = NULL, suggested_confidence = NULL
                 WHERE suggested_speaker_name = ?1 COLLATE NOCASE",
                params![display_name],
            )?;
            tx.commit()?;
            Ok(deleted > 0)
        })
    }

    pub fn delete_all_voice_profiles(&self) -> AppResult<usize> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let deleted = tx.execute("DELETE FROM voice_profiles", [])?;
            tx.execute(
                "UPDATE speakers SET suggested_speaker_name = NULL, suggested_confidence = NULL",
                [],
            )?;
            tx.commit()?;
            Ok(deleted)
        })
    }

    pub fn set_speaker_voice_metadata(
        &self,
        meeting_id: &str,
        speaker_key: &str,
        voice_embedding: Option<&[f32]>,
        suggested_name: Option<&str>,
        suggested_confidence: Option<f32>,
    ) -> AppResult<()> {
        self.with_write(|conn| {
            if let Some(emb) = voice_embedding {
                let blob = embedding_to_blob(emb);
                conn.execute(
                    "UPDATE speakers
                     SET voice_embedding = ?1, suggested_speaker_name = ?2, suggested_confidence = ?3
                     WHERE meeting_id = ?4 AND speaker_key = ?5",
                    params![blob, suggested_name, suggested_confidence, meeting_id, speaker_key],
                )?;
            } else {
                conn.execute(
                    "UPDATE speakers
                     SET suggested_speaker_name = ?1, suggested_confidence = ?2
                     WHERE meeting_id = ?3 AND speaker_key = ?4",
                    params![suggested_name, suggested_confidence, meeting_id, speaker_key],
                )?;
            }
            Ok(())
        })
    }

    pub fn get_speaker_voice_embedding(
        &self,
        meeting_id: &str,
        speaker_key: &str,
    ) -> AppResult<Option<Vec<f32>>> {
        self.with_read(|conn| {
            let blob: Option<Vec<u8>> = conn
                .query_row(
                    "SELECT voice_embedding FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                    params![meeting_id, speaker_key],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            Ok(embedding_from_blob(blob).filter(|v| !v.is_empty()))
        })
    }

    pub fn dismiss_speaker_suggestion(
        &self,
        meeting_id: &str,
        speaker_key: &str,
    ) -> AppResult<Vec<Speaker>> {
        self.with_write(|conn| {
            conn.execute(
                "UPDATE speakers
                 SET suggested_speaker_name = NULL, suggested_confidence = NULL
                 WHERE meeting_id = ?1 AND speaker_key = ?2",
                params![meeting_id, speaker_key],
            )?;
            let mut stmt = conn.prepare(
                "SELECT id, meeting_id, speaker_key, display_name, color, suggested_speaker_name, suggested_confidence
                 FROM speakers WHERE meeting_id = ?1 ORDER BY speaker_key ASC",
            )?;
            let rows = stmt.query_map(params![meeting_id], |r| {
                Ok(Speaker {
                    id: r.get(0)?,
                    meeting_id: r.get(1)?,
                    speaker_key: r.get(2)?,
                    display_name: r.get(3)?,
                    color: r.get(4)?,
                    suggested_speaker_name: r.get(5)?,
                    suggested_confidence: r.get(6)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }
}
