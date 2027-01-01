use super::meetings::{rebuild_fts_conn, MeetingDetail};
use super::Database;
use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

const MAX_GLOSSARY_CHARS: usize = 128;
const MAX_MERGED_PROMPT_CHARS: usize = 240;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlossaryTerm {
    pub id: String,
    pub wrong_pattern: String,
    pub replacement: String,
    pub case_sensitive: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlossaryTermInput {
    pub id: Option<String>,
    pub wrong_pattern: String,
    pub replacement: String,
    pub case_sensitive: Option<bool>,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn chars_match(haystack: char, needle: char, case_sensitive: bool) -> bool {
    if case_sensitive {
        haystack == needle
    } else {
        haystack.to_lowercase().eq(needle.to_lowercase())
    }
}

/// Applies glossary auto-replacements in a single left-to-right pass,
/// prioritizing longest patterns first and respecting word boundaries.
pub fn apply_glossary_replacements(text: &str, terms: &[GlossaryTerm]) -> String {
    if text.is_empty() || terms.is_empty() {
        return text.to_string();
    }

    let mut rules: Vec<(&GlossaryTerm, Vec<char>)> = terms
        .iter()
        .filter_map(|t| {
            let trimmed = t.wrong_pattern.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some((t, trimmed.chars().collect::<Vec<char>>()))
            }
        })
        .collect();

    if rules.is_empty() {
        return text.to_string();
    }

    rules.sort_by(|a, b| {
        b.1.len()
            .cmp(&a.1.len())
            .then_with(|| b.0.case_sensitive.cmp(&a.0.case_sensitive))
            .then_with(|| a.0.wrong_pattern.cmp(&b.0.wrong_pattern))
    });

    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;

    while i < chars.len() {
        let mut matched: Option<(usize, &str)> = None;
        for (rule, pattern_chars) in &rules {
            let pat_len = pattern_chars.len();
            if i + pat_len > chars.len() {
                continue;
            }
            if is_word_char(pattern_chars[0]) && i > 0 && is_word_char(chars[i - 1].1) {
                continue;
            }
            if is_word_char(pattern_chars[pat_len - 1])
                && i + pat_len < chars.len()
                && is_word_char(chars[i + pat_len].1)
            {
                continue;
            }
            let all_match = pattern_chars
                .iter()
                .enumerate()
                .all(|(offset, &pc)| chars_match(chars[i + offset].1, pc, rule.case_sensitive));
            if all_match {
                matched = Some((pat_len, rule.replacement.as_str()));
                break;
            }
        }

        if let Some((pat_len, replacement)) = matched {
            out.push_str(replacement);
            i += pat_len;
        } else {
            out.push(chars[i].1);
            i += 1;
        }
    }

    out
}

/// Appends unique glossary replacement terms into the Whisper vocabulary prompt,
/// bounded to 240 characters so Whisper's prompt window is not overwhelmed.
pub fn merge_glossary_into_prompt(base_prompt: &str, terms: &[GlossaryTerm]) -> String {
    let mut prompt = base_prompt.trim().to_string();
    let mut seen_lower: HashSet<String> = HashSet::new();
    let base_lower = prompt.to_lowercase();

    for term in terms {
        let replacement = term.replacement.trim();
        if replacement.is_empty() {
            continue;
        }
        let rep_lower = replacement.to_lowercase();
        if base_lower.contains(&rep_lower) || !seen_lower.insert(rep_lower) {
            continue;
        }
        let sep = if prompt.is_empty() { "" } else { ", " };
        let projected_len = prompt.chars().count() + sep.len() + replacement.chars().count();
        if projected_len > MAX_MERGED_PROMPT_CHARS {
            break;
        }
        prompt.push_str(sep);
        prompt.push_str(replacement);
    }

    prompt
}

impl Database {
    pub fn list_glossary_terms(&self) -> AppResult<Vec<GlossaryTerm>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, wrong_pattern, replacement, case_sensitive, created_at
                 FROM glossary_terms
                 ORDER BY created_at ASC, wrong_pattern COLLATE NOCASE ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(GlossaryTerm {
                    id: r.get(0)?,
                    wrong_pattern: r.get(1)?,
                    replacement: r.get(2)?,
                    case_sensitive: r.get::<_, i64>(3)? != 0,
                    created_at: r.get(4)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn upsert_glossary_term(&self, input: GlossaryTermInput) -> AppResult<GlossaryTerm> {
        let wrong = input.wrong_pattern.trim();
        let replacement = input.replacement.trim();
        if wrong.is_empty() {
            return Err(AppError::InvalidState(
                "Glossary pattern cannot be empty.".into(),
            ));
        }
        if replacement.is_empty() {
            return Err(AppError::InvalidState(
                "Glossary replacement cannot be empty.".into(),
            ));
        }
        if wrong.chars().count() > MAX_GLOSSARY_CHARS
            || replacement.chars().count() > MAX_GLOSSARY_CHARS
        {
            return Err(AppError::InvalidState(format!(
                "Glossary entries cannot exceed {MAX_GLOSSARY_CHARS} characters."
            )));
        }
        let case_sensitive = input.case_sensitive.unwrap_or(false);
        let target_id = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        self.with_write(|conn| {
            let id = if let Some(existing_id) = target_id {
                let updated = conn.execute(
                    "UPDATE glossary_terms
                     SET wrong_pattern = ?1, replacement = ?2, case_sensitive = ?3
                     WHERE id = ?4",
                    params![wrong, replacement, if case_sensitive { 1 } else { 0 }, existing_id],
                )?;
                if updated == 0 {
                    return Err(AppError::NotFound(format!(
                        "Glossary term {existing_id} not found"
                    )));
                }
                existing_id
            } else {
                let new_id = Uuid::new_v4().to_string();
                let now = Utc::now().to_rfc3339();
                conn.execute(
                    "INSERT INTO glossary_terms (id, wrong_pattern, replacement, case_sensitive, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        new_id,
                        wrong,
                        replacement,
                        if case_sensitive { 1 } else { 0 },
                        now
                    ],
                )?;
                new_id
            };

            let term = conn
                .query_row(
                    "SELECT id, wrong_pattern, replacement, case_sensitive, created_at
                     FROM glossary_terms WHERE id = ?1",
                    params![id],
                    |r| {
                        Ok(GlossaryTerm {
                            id: r.get(0)?,
                            wrong_pattern: r.get(1)?,
                            replacement: r.get(2)?,
                            case_sensitive: r.get::<_, i64>(3)? != 0,
                            created_at: r.get(4)?,
                        })
                    },
                )
                .optional()?
                .ok_or_else(|| AppError::NotFound(format!("Glossary term {id} not found")))?;
            Ok(term)
        })
    }

    pub fn delete_glossary_term(&self, id: &str) -> AppResult<bool> {
        self.with_write(|conn| {
            let deleted = conn.execute("DELETE FROM glossary_terms WHERE id = ?1", params![id])?;
            Ok(deleted > 0)
        })
    }

    pub fn apply_glossary_to_meeting(&self, meeting_id: &str) -> AppResult<(MeetingDetail, usize)> {
        let terms = self.list_glossary_terms()?;
        let updated_count = self.with_write(|conn| {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM meetings WHERE id = ?1",
                    params![meeting_id],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Meeting {meeting_id} not found"
                )));
            }
            if terms.is_empty() {
                return Ok(0usize);
            }

            let tx = conn.transaction()?;
            let mut stmt = tx.prepare(
                "SELECT id, text FROM transcript_segments WHERE meeting_id = ?1 ORDER BY start_ms ASC, id ASC",
            )?;
            let rows: Vec<(String, String)> = stmt
                .query_map(params![meeting_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);

            let mut changed = 0usize;
            for (seg_id, old_text) in rows {
                let new_text = apply_glossary_replacements(&old_text, &terms);
                if new_text != old_text {
                    tx.execute(
                        "UPDATE transcript_segments SET text = ?1 WHERE id = ?2",
                        params![new_text, seg_id],
                    )?;
                    changed += 1;
                }
            }

            if changed > 0 {
                let now = Utc::now().to_rfc3339();
                tx.execute(
                    "UPDATE meetings SET updated_at = ?1 WHERE id = ?2",
                    params![now, meeting_id],
                )?;
                rebuild_fts_conn(&tx, meeting_id)?;
            }

            tx.commit()?;
            Ok(changed)
        })?;

        Ok((self.get_meeting(meeting_id)?, updated_count))
    }
}
