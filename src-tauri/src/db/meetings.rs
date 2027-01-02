use super::action_items::list_action_items_conn;
use super::action_items::ActionItem;
use super::bookmarks::{list_bookmarks_conn, MeetingBookmark};
use super::Database;
use crate::error::{AppError, AppResult};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub duration_secs: i64,
    pub status: String,
    pub local_only: bool,
    pub source_type: String,
    pub preview: String,
    pub speaker_count: i64,
    pub tags: Vec<String>,
    pub folder_id: Option<String>,
    pub is_pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Speaker {
    pub id: String,
    pub meeting_id: String,
    pub speaker_key: String,
    pub display_name: String,
    pub color: String,
    pub suggested_speaker_name: Option<String>,
    pub suggested_confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSegment {
    pub id: String,
    pub meeting_id: String,
    pub channel: String,
    pub speaker_key: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub is_final: bool,
    pub pass: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QaMessage {
    pub id: String,
    pub meeting_id: String,
    pub role: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetail {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub duration_secs: i64,
    pub status: String,
    pub audio_path: Option<String>,
    pub local_only: bool,
    pub language: String,
    pub summary_language: String,
    pub template_id: String,
    pub manual_notes: String,
    pub enhanced_notes: String,
    pub source_type: String,
    pub tags: Vec<String>,
    pub folder_id: Option<String>,
    pub is_pinned: bool,
    pub speakers: Vec<Speaker>,
    pub segments: Vec<TranscriptSegment>,
    pub qa_messages: Vec<QaMessage>,
    pub action_items: Vec<ActionItem>,
    pub calendar_event_id: Option<String>,
    pub bookmarks: Vec<MeetingBookmark>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub is_builtin: bool,
    pub created_at: String,
}

const SPEAKER_COLORS: &[&str] = &[
    "#1F5E4B", "#3B6E8C", "#8C5E3B", "#6D4C7D", "#4E7A51", "#915362", "#4B6478",
];

pub fn format_default_meeting_title(dt: DateTime<chrono::Local>) -> String {
    format!("Meeting {}", dt.format("%b %d, %H:%M"))
}

pub fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in tags {
        let stripped = raw.trim().trim_start_matches('#').trim();
        if stripped.is_empty() {
            continue;
        }
        let collapsed: String = stripped
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let truncated: String = collapsed.chars().take(32).collect();
        let clean = truncated.trim().to_string();
        if clean.is_empty() || !seen.insert(clean.clone()) {
            continue;
        }
        out.push(clean);
        if out.len() >= 20 {
            break;
        }
    }
    out
}

pub fn speaker_color_for_key(key: &str) -> String {
    if key == "you" {
        return SPEAKER_COLORS[0].to_string();
    }
    let hash: usize = key
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_add(b as usize));
    SPEAKER_COLORS[1 + (hash % (SPEAKER_COLORS.len() - 1))].to_string()
}

pub(super) fn seed_builtin_templates(conn: &Connection) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    let builtins = [
            (
                "tpl-general",
                "General Meeting",
                "Balanced executive summary, key topics, decisions, and action items.",
                "Structure the notes into:\n1. **Overview** (2-3 crisp sentences)\n2. **Key Discussion Points** (grouped by topic)\n3. **Decisions Made**\n4. **Action Items** (with owner and deadline if mentioned)",
            ),
            (
                "tpl-standup",
                "Daily Standup",
                "Per-person updates: completed, in-progress, and blockers.",
                "Organize by participant:\n- **Yesterday / Completed**\n- **Today / Next**\n- **Blockers & Help Needed**\nClose with a short **Team Coordination** callout if dependencies came up.",
            ),
            (
                "tpl-one-on-one",
                "1:1 Check-in",
                "Coaching, priorities, feedback, and mutual commitments.",
                "Structure into:\n1. **Pulse & Wins**\n2. **Priorities & Challenges**\n3. **Feedback & Growth**\n4. **Next Steps** (split clearly by person)",
            ),
            (
                "tpl-discovery",
                "Client / Discovery Call",
                "Customer context, pain points, requirements, objections, and follow-ups.",
                "Structure into:\n1. **Account / Context**\n2. **Pain Points & Goals**\n3. **Requirements & Constraints** (timeline, budget, stakeholders)\n4. **Objections / Open Questions**\n5. **Agreed Next Steps**",
            ),
            (
                "tpl-design-review",
                "Technical Design Review",
                "Architecture context, trade-offs evaluated, decisions, and risks.",
                "Structure into:\n1. **Problem & Goals**\n2. **Proposed Architecture & Alternatives Discussed**\n3. **Trade-offs & Open Risks**\n4. **Final Decisions & Follow-up Tasks**",
            ),
        ];

    for (id, name, desc, prompt) in builtins {
        conn.execute(
                "INSERT OR IGNORE INTO templates (id, name, description, system_prompt, is_builtin, created_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5)",
                params![id, name, desc, prompt, now],
            )?;
    }
    Ok(())
}

pub(super) fn rebuild_fts_conn(conn: &Connection, meeting_id: &str) -> AppResult<()> {
    conn.execute(
        "DELETE FROM meetings_fts WHERE meeting_id = ?1",
        params![meeting_id],
    )?;
    let row: Option<(String, String, String, String)> = conn
        .query_row(
            "SELECT title, manual_notes, enhanced_notes, tags FROM meetings WHERE id = ?1",
            params![meeting_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((title, manual, enhanced, tags_json)) = row {
        let mut stmt = conn.prepare(
            "SELECT text FROM transcript_segments WHERE meeting_id = ?1 ORDER BY start_ms ASC",
        )?;
        let texts: Vec<String> = stmt
            .query_map(params![meeting_id], |r| r.get(0))?
            .filter_map(|x| x.ok())
            .collect();
        let transcript_text = texts.join(" ");
        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
        let title_with_tags = if tags.is_empty() {
            title
        } else {
            format!("{title} {}", tags.join(" "))
        };
        conn.execute(
                "INSERT INTO meetings_fts (meeting_id, title, manual_notes, enhanced_notes, transcript_text)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![meeting_id, title_with_tags, manual, enhanced, transcript_text],
            )?;
    }
    Ok(())
}

fn map_meeting_summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<MeetingSummary> {
    let manual: String = r.get(8)?;
    let enhanced: String = r.get(9)?;
    let raw_preview = if !enhanced.trim().is_empty() {
        enhanced
    } else {
        manual
    };
    let clean = raw_preview
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let preview: String = clean.chars().take(120).collect();
    let tags_json: String = r.get(11)?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();

    Ok(MeetingSummary {
        id: r.get(0)?,
        title: r.get(1)?,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
        duration_secs: r.get(4)?,
        status: r.get(5)?,
        local_only: r.get::<_, i64>(6)? != 0,
        source_type: r.get(7)?,
        preview,
        speaker_count: r.get(10)?,
        tags,
        folder_id: r.get(12)?,
        is_pinned: r.get::<_, i64>(13)? != 0,
    })
}

impl Database {
    pub fn create_meeting(
        &self,
        title: Option<String>,
        source_type: &str,
        local_only: bool,
        language: Option<String>,
        summary_language: Option<String>,
        template_id: Option<String>,
    ) -> AppResult<MeetingDetail> {
        let settings = self.get_settings()?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let final_title =
            title.unwrap_or_else(|| format_default_meeting_title(chrono::Local::now()));
        let lang = language.unwrap_or(settings.default_language);
        let sum_lang = summary_language.unwrap_or(settings.default_summary_language);
        let tpl = template_id.unwrap_or_else(|| "tpl-general".to_string());
        let is_local = local_only || settings.strict_local_only;

        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO meetings (id, title, created_at, updated_at, duration_secs, status, local_only, language, summary_language, template_id, source_type)
                 VALUES (?1, ?2, ?3, ?3, 0, 'draft', ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    final_title,
                    now,
                    if is_local { 1 } else { 0 },
                    lang,
                    sum_lang,
                    tpl,
                    source_type
                ],
            )?;
            rebuild_fts_conn(conn, &id)?;
            Ok(())
        })?;

        self.get_meeting(&id)
    }

    pub fn list_meetings(&self, search_query: Option<&str>) -> AppResult<Vec<MeetingSummary>> {
        self.with_read(|conn| {
            let q = search_query.unwrap_or("").trim();

            let sql_all = r#"
                SELECT m.id, m.title, m.created_at, m.updated_at, m.duration_secs, m.status, m.local_only,
                       m.source_type, m.enhanced_notes, m.manual_notes,
                       (SELECT COUNT(*) FROM speakers s WHERE s.meeting_id = m.id) as speaker_count,
                       m.tags, m.folder_id, m.is_pinned
                FROM meetings m
                ORDER BY m.is_pinned DESC, m.created_at DESC
            "#;

            let mut results = Vec::new();
            if q.is_empty() {
                let mut stmt = conn.prepare(sql_all)?;
                let rows = stmt.query_map([], map_meeting_summary)?;
                for r in rows {
                    results.push(r?);
                }
            } else {
                // Build safe FTS prefix query tokens
                let tokens: Vec<String> = q
                    .split_whitespace()
                    .map(|t| {
                        let clean: String = t.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
                        if clean.is_empty() {
                            String::new()
                        } else {
                            format!("\"{clean}\"*")
                        }
                    })
                    .filter(|t| !t.is_empty())
                    .collect();

                if tokens.is_empty() {
                    let mut stmt = conn.prepare(sql_all)?;
                    let rows = stmt.query_map([], map_meeting_summary)?;
                    for r in rows {
                        results.push(r?);
                    }
                } else {
                    let fts_expr = tokens.join(" AND ");
                    let sql_fts = r#"
                        SELECT m.id, m.title, m.created_at, m.updated_at, m.duration_secs, m.status, m.local_only,
                               m.source_type, m.enhanced_notes, m.manual_notes,
                               (SELECT COUNT(*) FROM speakers s WHERE s.meeting_id = m.id) as speaker_count,
                               m.tags, m.folder_id, m.is_pinned
                        FROM meetings m
                        JOIN meetings_fts f ON f.meeting_id = m.id
                        WHERE meetings_fts MATCH ?1
                        ORDER BY rank, m.created_at DESC
                    "#;
                    let mut stmt = conn.prepare(sql_fts)?;
                    let rows = stmt.query_map(params![fts_expr], map_meeting_summary)?;
                    for r in rows {
                        results.push(r?);
                    }
                }
            }

            Ok(results)
        })
    }

    pub fn get_meeting(&self, id: &str) -> AppResult<MeetingDetail> {
        self.with_read(|conn| {
            let row = conn
                .query_row(
                    "SELECT id, title, created_at, updated_at, duration_secs, status, audio_path, local_only,
                            language, summary_language, template_id, manual_notes, enhanced_notes, source_type, tags,
                            calendar_event_id, folder_id, is_pinned
                     FROM meetings WHERE id = ?1",
                    params![id],
                    |r| {
                        let tags_json: String = r.get(14)?;
                        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
                        Ok(MeetingDetail {
                            id: r.get(0)?,
                            title: r.get(1)?,
                            created_at: r.get(2)?,
                            updated_at: r.get(3)?,
                            duration_secs: r.get(4)?,
                            status: r.get(5)?,
                            audio_path: r.get(6)?,
                            local_only: r.get::<_, i64>(7)? != 0,
                            language: r.get(8)?,
                            summary_language: r.get(9)?,
                            template_id: r.get(10)?,
                            manual_notes: r.get(11)?,
                            enhanced_notes: r.get(12)?,
                            source_type: r.get(13)?,
                            tags,
                            folder_id: r.get(16)?,
                            is_pinned: r.get::<_, i64>(17)? != 0,
                            speakers: Vec::new(),
                            segments: Vec::new(),
                            qa_messages: Vec::new(),
                            action_items: Vec::new(),
                            calendar_event_id: r.get(15)?,
                            bookmarks: Vec::new(),
                        })
                    },
                )
                .optional()?
                .ok_or_else(|| AppError::NotFound(format!("Meeting {id} not found")))?;

            let mut detail = row;

            let mut sp_stmt = conn.prepare(
                "SELECT id, meeting_id, speaker_key, display_name, color, suggested_speaker_name, suggested_confidence
                 FROM speakers WHERE meeting_id = ?1 ORDER BY speaker_key ASC",
            )?;
            let sp_rows = sp_stmt.query_map(params![id], |r| {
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
            for s in sp_rows {
                detail.speakers.push(s?);
            }

            let mut seg_stmt = conn.prepare(
                "SELECT id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass
                 FROM transcript_segments WHERE meeting_id = ?1 ORDER BY start_ms ASC, id ASC",
            )?;
            let seg_rows = seg_stmt.query_map(params![id], |r| {
                Ok(TranscriptSegment {
                    id: r.get(0)?,
                    meeting_id: r.get(1)?,
                    channel: r.get(2)?,
                    speaker_key: r.get(3)?,
                    start_ms: r.get(4)?,
                    end_ms: r.get(5)?,
                    text: r.get(6)?,
                    is_final: r.get::<_, i64>(7)? != 0,
                    pass: r.get(8)?,
                })
            })?;
            for seg in seg_rows {
                detail.segments.push(seg?);
            }

            let mut qa_stmt = conn.prepare(
                "SELECT id, meeting_id, role, content, created_at FROM qa_messages WHERE meeting_id = ?1 ORDER BY created_at ASC",
            )?;
            let qa_rows = qa_stmt.query_map(params![id], |r| {
                Ok(QaMessage {
                    id: r.get(0)?,
                    meeting_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    created_at: r.get(4)?,
                })
            })?;
            for m in qa_rows {
                detail.qa_messages.push(m?);
            }

            detail.action_items = list_action_items_conn(conn, id)?;
            detail.bookmarks = list_bookmarks_conn(conn, id)?;

            Ok(detail)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_meeting_fields(
        &self,
        id: &str,
        title: Option<String>,
        manual_notes: Option<String>,
        enhanced_notes: Option<String>,
        local_only: Option<bool>,
        language: Option<String>,
        summary_language: Option<String>,
        template_id: Option<String>,
        tags: Option<Vec<String>>,
    ) -> AppResult<MeetingDetail> {
        let now_local = chrono::Local::now();
        let now = now_local.with_timezone(&Utc).to_rfc3339();
        let explicit_title = title.is_some();
        let notes_updated = manual_notes.is_some() || enhanced_notes.is_some();
        self.with_write(|conn| {
            if let Some(v) = title {
                conn.execute(
                    "UPDATE meetings SET title = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = manual_notes {
                conn.execute(
                    "UPDATE meetings SET manual_notes = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = enhanced_notes {
                conn.execute(
                    "UPDATE meetings SET enhanced_notes = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = local_only {
                conn.execute(
                    "UPDATE meetings SET local_only = ?1, updated_at = ?2 WHERE id = ?3",
                    params![if v { 1 } else { 0 }, now, id],
                )?;
            }
            if let Some(v) = language {
                conn.execute(
                    "UPDATE meetings SET language = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = summary_language {
                conn.execute(
                    "UPDATE meetings SET summary_language = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = template_id {
                conn.execute(
                    "UPDATE meetings SET template_id = ?1, updated_at = ?2 WHERE id = ?3",
                    params![v, now, id],
                )?;
            }
            if let Some(v) = tags {
                let normalized = normalize_tags(v);
                let json = serde_json::to_string(&normalized)?;
                conn.execute(
                    "UPDATE meetings SET tags = ?1, updated_at = ?2 WHERE id = ?3",
                    params![json, now, id],
                )?;
            }
            if notes_updated && !explicit_title {
                let current_title: Option<String> = conn
                    .query_row(
                        "SELECT title FROM meetings WHERE id = ?1",
                        params![id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(cur) = current_title {
                    if crate::llm::prompts::is_default_meeting_title(&cur) {
                        let refreshed = format_default_meeting_title(now_local);
                        if refreshed != cur {
                            conn.execute(
                                "UPDATE meetings SET title = ?1, updated_at = ?2 WHERE id = ?3",
                                params![refreshed, now, id],
                            )?;
                        }
                    }
                }
            }
            rebuild_fts_conn(conn, id)?;
            Ok(())
        })?;
        self.get_meeting(id)
    }

    pub fn set_meeting_folder(
        &self,
        id: &str,
        folder_id: Option<&str>,
    ) -> AppResult<MeetingDetail> {
        let now = Utc::now().to_rfc3339();
        let clean_folder = folder_id.map(str::trim).filter(|s| !s.is_empty());
        self.with_write(|conn| {
            if let Some(fid) = clean_folder {
                let exists: Option<String> = conn
                    .query_row("SELECT id FROM folders WHERE id = ?1", params![fid], |r| {
                        r.get(0)
                    })
                    .optional()?;
                if exists.is_none() {
                    return Err(AppError::NotFound(format!("Folder {fid} not found")));
                }
            }
            let updated = conn.execute(
                "UPDATE meetings SET folder_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![clean_folder, now, id],
            )?;
            if updated == 0 {
                return Err(AppError::NotFound(format!("Meeting {id} not found")));
            }
            Ok(())
        })?;
        self.get_meeting(id)
    }

    pub fn set_meeting_audio_and_status(
        &self,
        id: &str,
        audio_path: Option<&str>,
        duration_secs: Option<i64>,
        status: &str,
    ) -> AppResult<()> {
        self.with_write(|conn| {
            let now = Utc::now().to_rfc3339();
            if let Some(path) = audio_path {
                conn.execute(
                    "UPDATE meetings SET audio_path = ?1, updated_at = ?2 WHERE id = ?3",
                    params![path, now, id],
                )?;
            }
            if let Some(dur) = duration_secs {
                conn.execute(
                    "UPDATE meetings SET duration_secs = ?1, updated_at = ?2 WHERE id = ?3",
                    params![dur, now, id],
                )?;
            }
            conn.execute(
                "UPDATE meetings SET status = ?1, updated_at = ?2 WHERE id = ?3",
                params![status, now, id],
            )?;
            Ok(())
        })
    }

    pub fn clear_meeting_audio(&self, id: &str) -> AppResult<()> {
        self.with_write(|conn| {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "UPDATE meetings SET audio_path = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            Ok(())
        })
    }

    pub fn delete_meeting(&self, id: &str) -> AppResult<Option<String>> {
        self.with_write(|conn| {
            let audio_path: Option<String> = conn
                .query_row(
                    "SELECT audio_path FROM meetings WHERE id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();

            conn.execute(
                "DELETE FROM meetings_fts WHERE meeting_id = ?1",
                params![id],
            )?;
            conn.execute("DELETE FROM chunks_fts WHERE meeting_id = ?1", params![id])?;
            conn.execute("DELETE FROM meetings WHERE id = ?1", params![id])?;
            Ok(audio_path)
        })
    }

    pub fn set_meeting_pinned(&self, id: &str, pinned: bool) -> AppResult<MeetingDetail> {
        self.with_write(|conn| {
            let updated = conn.execute(
                "UPDATE meetings SET is_pinned = ?1 WHERE id = ?2",
                params![if pinned { 1 } else { 0 }, id],
            )?;
            if updated == 0 {
                return Err(AppError::NotFound(format!("Meeting {id} not found")));
            }
            Ok(())
        })?;
        self.get_meeting(id)
    }

    pub fn bulk_set_meetings_folder(
        &self,
        ids: &[String],
        folder_id: Option<&str>,
    ) -> AppResult<usize> {
        let unique_ids: BTreeSet<String> = ids
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if unique_ids.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().to_rfc3339();
        let clean_folder = folder_id.map(str::trim).filter(|s| !s.is_empty());
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            if let Some(fid) = clean_folder {
                let exists: Option<String> = tx
                    .query_row("SELECT id FROM folders WHERE id = ?1", params![fid], |r| {
                        r.get(0)
                    })
                    .optional()?;
                if exists.is_none() {
                    return Err(AppError::NotFound(format!("Folder {fid} not found")));
                }
            }
            let mut updated = 0usize;
            for id in &unique_ids {
                updated += tx.execute(
                    "UPDATE meetings SET folder_id = ?1, updated_at = ?2 WHERE id = ?3",
                    params![clean_folder, now, id],
                )?;
            }
            tx.commit()?;
            Ok(updated)
        })
    }

    pub fn bulk_add_tag_to_meetings(&self, ids: &[String], tag: &str) -> AppResult<usize> {
        let normalized = normalize_tags(vec![tag.to_string()]);
        let Some(clean_tag) = normalized.into_iter().next() else {
            return Err(AppError::InvalidState("Tag cannot be empty.".into()));
        };
        let unique_ids: BTreeSet<String> = ids
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if unique_ids.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().to_rfc3339();
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let mut updated = 0usize;
            for id in &unique_ids {
                let existing_json: Option<String> = tx
                    .query_row(
                        "SELECT tags FROM meetings WHERE id = ?1",
                        params![id],
                        |r| r.get(0),
                    )
                    .optional()?;
                let Some(tags_json) = existing_json else {
                    continue;
                };
                let mut tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
                if tags.iter().any(|t| t == &clean_tag) || tags.len() >= 20 {
                    continue;
                }
                tags.push(clean_tag.clone());
                let next_json = serde_json::to_string(&normalize_tags(tags))?;
                tx.execute(
                    "UPDATE meetings SET tags = ?1, updated_at = ?2 WHERE id = ?3",
                    params![next_json, now, id],
                )?;
                rebuild_fts_conn(&tx, id)?;
                updated += 1;
            }
            tx.commit()?;
            Ok(updated)
        })
    }

    pub fn bulk_delete_meetings(&self, ids: &[String]) -> AppResult<(usize, Vec<String>)> {
        let unique_ids: BTreeSet<String> = ids
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if unique_ids.is_empty() {
            return Ok((0, Vec::new()));
        }
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let mut audio_paths = Vec::new();
            let mut deleted = 0usize;
            for id in &unique_ids {
                let audio_path: Option<String> = tx
                    .query_row(
                        "SELECT audio_path FROM meetings WHERE id = ?1",
                        params![id],
                        |r| r.get(0),
                    )
                    .optional()?
                    .flatten();
                tx.execute(
                    "DELETE FROM meetings_fts WHERE meeting_id = ?1",
                    params![id],
                )?;
                tx.execute("DELETE FROM chunks_fts WHERE meeting_id = ?1", params![id])?;
                let count = tx.execute("DELETE FROM meetings WHERE id = ?1", params![id])?;
                if count > 0 {
                    deleted += count;
                    if let Some(p) = audio_path {
                        audio_paths.push(p);
                    }
                }
            }
            tx.commit()?;
            Ok((deleted, audio_paths))
        })
    }

    pub fn ensure_speaker(
        &self,
        meeting_id: &str,
        speaker_key: &str,
        default_display_name: &str,
    ) -> AppResult<Speaker> {
        self.with_write(|conn| {
            if let Some(existing) = conn
                .query_row(
                    "SELECT id, meeting_id, speaker_key, display_name, color, suggested_speaker_name, suggested_confidence
                     FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                    params![meeting_id, speaker_key],
                    |r| {
                        Ok(Speaker {
                            id: r.get(0)?,
                            meeting_id: r.get(1)?,
                            speaker_key: r.get(2)?,
                            display_name: r.get(3)?,
                            color: r.get(4)?,
                            suggested_speaker_name: r.get(5)?,
                            suggested_confidence: r.get(6)?,
                        })
                    },
                )
                .optional()?
            {
                return Ok(existing);
            }

            let sp = Speaker {
                id: Uuid::new_v4().to_string(),
                meeting_id: meeting_id.to_string(),
                speaker_key: speaker_key.to_string(),
                display_name: default_display_name.to_string(),
                color: speaker_color_for_key(speaker_key),
                suggested_speaker_name: None,
                suggested_confidence: None,
            };
            conn.execute(
                "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![sp.id, sp.meeting_id, sp.speaker_key, sp.display_name, sp.color],
            )?;
            Ok(sp)
        })
    }

    pub fn rename_speaker(
        &self,
        meeting_id: &str,
        speaker_key: &str,
        new_name: &str,
    ) -> AppResult<Vec<Speaker>> {
        self.with_write(|conn| {
            let trimmed = new_name.trim();
            if trimmed.is_empty() {
                return Err(AppError::InvalidState("Speaker name cannot be empty".into()));
            }
            conn.execute(
                "UPDATE speakers
                 SET display_name = ?1, suggested_speaker_name = NULL, suggested_confidence = NULL
                 WHERE meeting_id = ?2 AND speaker_key = ?3",
                params![trimmed, meeting_id, speaker_key],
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
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
    }

    pub fn list_all_tags(&self) -> AppResult<Vec<String>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare("SELECT tags FROM meetings")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut set = BTreeSet::new();
            for row in rows {
                let json = row?;
                let tags: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
                for tag in tags {
                    let trimmed = tag.trim();
                    if !trimmed.is_empty() {
                        set.insert(trimmed.to_string());
                    }
                }
            }
            Ok(set.into_iter().collect())
        })
    }

    pub fn add_speaker(&self, meeting_id: &str, display_name: &str) -> AppResult<Speaker> {
        self.with_write(|conn| {
            let trimmed = display_name.trim();
            if trimmed.is_empty() {
                return Err(AppError::InvalidState(
                    "Speaker name cannot be empty".into(),
                ));
            }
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

            let short_id = Uuid::new_v4().to_string();
            let speaker_key = format!("custom_{}", &short_id[..8]);
            let sp = Speaker {
                id: Uuid::new_v4().to_string(),
                meeting_id: meeting_id.to_string(),
                speaker_key: speaker_key.clone(),
                display_name: trimmed.to_string(),
                color: speaker_color_for_key(&speaker_key),
                suggested_speaker_name: None,
                suggested_confidence: None,
            };
            conn.execute(
                "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![sp.id, sp.meeting_id, sp.speaker_key, sp.display_name, sp.color],
            )?;
            Ok(sp)
        })
    }

    pub fn merge_speakers(
        &self,
        meeting_id: &str,
        from_speaker_key: &str,
        into_speaker_key: &str,
    ) -> AppResult<MeetingDetail> {
        if from_speaker_key == into_speaker_key {
            return Err(AppError::InvalidState(
                "Cannot merge a speaker into itself.".into(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        self.with_write(|conn| {
            let tx = conn.transaction()?;

            let from_exists: Option<String> = tx
                .query_row(
                    "SELECT id FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                    params![meeting_id, from_speaker_key],
                    |r| r.get(0),
                )
                .optional()?;
            if from_exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Speaker {from_speaker_key} not found"
                )));
            }

            let into_exists: Option<String> = tx
                .query_row(
                    "SELECT id FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                    params![meeting_id, into_speaker_key],
                    |r| r.get(0),
                )
                .optional()?;
            if into_exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Speaker {into_speaker_key} not found"
                )));
            }

            tx.execute(
                "UPDATE transcript_segments SET speaker_key = ?1 WHERE meeting_id = ?2 AND speaker_key = ?3",
                params![into_speaker_key, meeting_id, from_speaker_key],
            )?;
            tx.execute(
                "DELETE FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                params![meeting_id, from_speaker_key],
            )?;
            tx.execute(
                "UPDATE meetings SET updated_at = ?1 WHERE id = ?2",
                params![now, meeting_id],
            )?;
            tx.commit()?;
            Ok(())
        })?;
        self.get_meeting(meeting_id)
    }

    pub fn update_transcript_segment(
        &self,
        meeting_id: &str,
        segment_id: &str,
        text: Option<String>,
        speaker_key: Option<String>,
    ) -> AppResult<TranscriptSegment> {
        self.with_write(|conn| {
            let now = Utc::now().to_rfc3339();
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM transcript_segments WHERE id = ?1 AND meeting_id = ?2",
                    params![segment_id, meeting_id],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Transcript segment {segment_id} not found"
                )));
            }

            if let Some(ref t) = text {
                let trimmed = t.trim();
                if trimmed.is_empty() {
                    return Err(AppError::InvalidState(
                        "Transcript text cannot be empty.".into(),
                    ));
                }
                conn.execute(
                    "UPDATE transcript_segments SET text = ?1 WHERE id = ?2 AND meeting_id = ?3",
                    params![trimmed, segment_id, meeting_id],
                )?;
            }

            if let Some(ref sk) = speaker_key {
                let sp_exists: Option<String> = conn
                    .query_row(
                        "SELECT id FROM speakers WHERE meeting_id = ?1 AND speaker_key = ?2",
                        params![meeting_id, sk],
                        |r| r.get(0),
                    )
                    .optional()?;
                if sp_exists.is_none() {
                    return Err(AppError::NotFound(format!(
                        "Speaker {sk} not found for meeting {meeting_id}"
                    )));
                }
                conn.execute(
                    "UPDATE transcript_segments SET speaker_key = ?1 WHERE id = ?2 AND meeting_id = ?3",
                    params![sk, segment_id, meeting_id],
                )?;
            }

            conn.execute(
                "UPDATE meetings SET updated_at = ?1 WHERE id = ?2",
                params![now, meeting_id],
            )?;
            rebuild_fts_conn(conn, meeting_id)?;

            let seg = conn.query_row(
                "SELECT id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass
                 FROM transcript_segments WHERE id = ?1 AND meeting_id = ?2",
                params![segment_id, meeting_id],
                |r| {
                    Ok(TranscriptSegment {
                        id: r.get(0)?,
                        meeting_id: r.get(1)?,
                        channel: r.get(2)?,
                        speaker_key: r.get(3)?,
                        start_ms: r.get(4)?,
                        end_ms: r.get(5)?,
                        text: r.get(6)?,
                        is_final: r.get::<_, i64>(7)? != 0,
                        pass: r.get(8)?,
                    })
                },
            )?;
            Ok(seg)
        })
    }

    pub fn append_segment(&self, seg: &TranscriptSegment) -> AppResult<()> {
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO transcript_segments (id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    seg.id,
                    seg.meeting_id,
                    seg.channel,
                    seg.speaker_key,
                    seg.start_ms,
                    seg.end_ms,
                    seg.text,
                    if seg.is_final { 1 } else { 0 },
                    seg.pass
                ],
            )?;
            rebuild_fts_conn(conn, &seg.meeting_id)?;
            Ok(())
        })
    }

    pub fn replace_final_segments(
        &self,
        meeting_id: &str,
        speakers: &[(String, String)],
        segments: &[TranscriptSegment],
    ) -> AppResult<()> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;

            // Preserve user-renamed speaker display names if speaker_key already exists
            let mut existing_names: HashMap<String, String> = HashMap::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT speaker_key, display_name FROM speakers WHERE meeting_id = ?1",
                )?;
                let rows = stmt.query_map(params![meeting_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                for r in rows {
                    let (k, name) = r?;
                    existing_names.insert(k, name);
                }
            }

            tx.execute(
                "DELETE FROM transcript_segments WHERE meeting_id = ?1",
                params![meeting_id],
            )?;
            tx.execute(
                "DELETE FROM speakers WHERE meeting_id = ?1",
                params![meeting_id],
            )?;

            for (key, default_name) in speakers {
                let name = existing_names
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| default_name.clone());
                tx.execute(
                    "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        Uuid::new_v4().to_string(),
                        meeting_id,
                        key,
                        name,
                        speaker_color_for_key(key)
                    ],
                )?;
            }

            for seg in segments {
                tx.execute(
                    "INSERT INTO transcript_segments (id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        seg.id,
                        meeting_id,
                        seg.channel,
                        seg.speaker_key,
                        seg.start_ms,
                        seg.end_ms,
                        seg.text,
                        if seg.is_final { 1 } else { 0 },
                        seg.pass
                    ],
                )?;
            }

            tx.commit()?;

            // Rebuild FTS after commit
            rebuild_fts_conn(conn, meeting_id)?;
            Ok(())
        })
    }

    /// Replaces only temporary `pass = 'live'` segments from a resumed session while preserving
    /// prior finalized segments and speaker names, then appends the newly finalized segments.
    pub fn append_final_segments(
        &self,
        meeting_id: &str,
        speakers: &[(String, String)],
        segments: &[TranscriptSegment],
    ) -> AppResult<()> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;

            tx.execute(
                "DELETE FROM transcript_segments WHERE meeting_id = ?1 AND pass = 'live'",
                params![meeting_id],
            )?;

            for (key, default_name) in speakers {
                tx.execute(
                    "INSERT OR IGNORE INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        Uuid::new_v4().to_string(),
                        meeting_id,
                        key,
                        default_name,
                        speaker_color_for_key(key)
                    ],
                )?;
            }

            for seg in segments {
                tx.execute(
                    "INSERT INTO transcript_segments (id, meeting_id, channel, speaker_key, start_ms, end_ms, text, is_final, pass)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        seg.id,
                        meeting_id,
                        seg.channel,
                        seg.speaker_key,
                        seg.start_ms,
                        seg.end_ms,
                        seg.text,
                        if seg.is_final { 1 } else { 0 },
                        seg.pass
                    ],
                )?;
            }

            tx.commit()?;
            rebuild_fts_conn(conn, meeting_id)?;
            Ok(())
        })
    }

    pub fn add_qa_message(
        &self,
        meeting_id: &str,
        role: &str,
        content: &str,
    ) -> AppResult<QaMessage> {
        self.with_write(|conn| {
            let msg = QaMessage {
                id: Uuid::new_v4().to_string(),
                meeting_id: meeting_id.to_string(),
                role: role.to_string(),
                content: content.to_string(),
                created_at: Utc::now().to_rfc3339(),
            };
            conn.execute(
                "INSERT INTO qa_messages (id, meeting_id, role, content, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![msg.id, msg.meeting_id, msg.role, msg.content, msg.created_at],
            )?;
            Ok(msg)
        })
    }

    pub fn clear_qa_messages(&self, meeting_id: &str) -> AppResult<()> {
        self.with_write(|conn| {
            conn.execute(
                "DELETE FROM qa_messages WHERE meeting_id = ?1",
                params![meeting_id],
            )?;
            Ok(())
        })
    }

    pub fn list_templates(&self) -> AppResult<Vec<Template>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, description, system_prompt, is_builtin, created_at FROM templates ORDER BY is_builtin DESC, name ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(Template {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    system_prompt: r.get(3)?,
                    is_builtin: r.get::<_, i64>(4)? != 0,
                    created_at: r.get(5)?,
                })
            })?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
    }

    pub fn get_template(&self, id: &str) -> AppResult<Template> {
        self.with_read(|conn| {
            conn.query_row(
                "SELECT id, name, description, system_prompt, is_builtin, created_at FROM templates WHERE id = ?1",
                params![id],
                |r| {
                    Ok(Template {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        description: r.get(2)?,
                        system_prompt: r.get(3)?,
                        is_builtin: r.get::<_, i64>(4)? != 0,
                        created_at: r.get(5)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("Template {id} not found")))
        })
    }

    pub fn upsert_template(
        &self,
        id: Option<String>,
        name: String,
        description: String,
        system_prompt: String,
    ) -> AppResult<Template> {
        let tid = self.with_write(|conn| {
            let tid = id.unwrap_or_else(|| format!("tpl-{}", Uuid::new_v4()));
            let is_builtin: Option<i64> = conn
                .query_row(
                    "SELECT is_builtin FROM templates WHERE id = ?1",
                    params![tid],
                    |r| r.get(0),
                )
                .optional()?;
            if is_builtin == Some(1) {
                return Err(AppError::InvalidState(
                    "Built-in templates cannot be modified; duplicate it instead.".into(),
                ));
            }
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO templates (id, name, description, system_prompt, is_builtin, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, system_prompt = excluded.system_prompt",
                params![tid, name, description, system_prompt, now],
            )?;
            Ok(tid)
        })?;
        self.get_template(&tid)
    }

    pub fn delete_template(&self, id: &str) -> AppResult<()> {
        self.with_write(|conn| {
            let is_builtin: Option<i64> = conn
                .query_row(
                    "SELECT is_builtin FROM templates WHERE id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .optional()?;
            if is_builtin == Some(1) {
                return Err(AppError::InvalidState(
                    "Built-in templates cannot be deleted".into(),
                ));
            }
            conn.execute("DELETE FROM templates WHERE id = ?1", params![id])?;
            Ok(())
        })
    }

    pub fn apply_audio_retention(&self) -> AppResult<usize> {
        let settings = self.get_settings()?;
        let max_age_days = match settings.audio_retention.as_str() {
            "7_days" => Some(7),
            "30_days" => Some(30),
            _ => None,
        };
        let Some(days) = max_age_days else {
            return Ok(0);
        };

        let cutoff = Utc::now() - Duration::days(days);
        let candidates: Vec<(String, String, String)> = self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, audio_path, created_at FROM meetings WHERE audio_path IS NOT NULL AND status = 'ready'",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            Ok(rows.filter_map(|r| r.ok()).collect())
        })?;

        let mut deleted = 0usize;
        for (id, path_str, created_at) in candidates {
            if let Ok(dt) = DateTime::parse_from_rfc3339(&created_at) {
                if dt.with_timezone(&Utc) < cutoff {
                    let p = Path::new(&path_str);
                    if p.exists() {
                        let _ = std::fs::remove_file(p);
                    }
                    self.clear_meeting_audio(&id)?;
                    deleted += 1;
                }
            }
        }
        Ok(deleted)
    }

    /// Recovers meetings left in `recording` or `transcribing` states after an unclean shutdown,
    /// repairing any unfinalized WAV headers (and merging any interrupted resume part files) on disk
    /// and returning recovered meeting titles.
    pub fn recover_interrupted_meetings(&self) -> AppResult<Vec<String>> {
        self.recover_interrupted_meetings_in(None)
    }

    pub fn recover_interrupted_meetings_in(
        &self,
        recordings_dir: Option<&Path>,
    ) -> AppResult<Vec<String>> {
        let stuck: Vec<(String, String, String, Option<String>)> = self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, title, status, audio_path FROM meetings WHERE status IN ('recording', 'transcribing')",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            Ok(rows.filter_map(|r| r.ok()).collect())
        })?;

        let mut recovered = Vec::new();
        for (id, title, status, audio_path) in stuck {
            if status == "recording" {
                let search_dir = recordings_dir.map(|p| p.to_path_buf()).or_else(|| {
                    audio_path
                        .as_deref()
                        .and_then(|p| Path::new(p).parent().map(|d| d.to_path_buf()))
                });

                let mut resume_parts = Vec::new();
                if let Some(ref dir) = search_dir {
                    let prefix = format!("{id}.resume-");
                    if let Ok(entries) = std::fs::read_dir(dir) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                                if name.starts_with(&prefix) && name.ends_with(".wav") {
                                    resume_parts.push(path);
                                }
                            }
                        }
                    }
                    resume_parts.sort();
                }

                let has_segments = self
                    .with_read(|conn| {
                        let exists: i64 = conn.query_row(
                            "SELECT EXISTS(SELECT 1 FROM transcript_segments WHERE meeting_id = ?1)",
                            params![id],
                            |r| r.get(0),
                        )?;
                        Ok(exists != 0)
                    })
                    .unwrap_or(false);

                if !resume_parts.is_empty() {
                    let base_path = audio_path
                        .as_deref()
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| search_dir.as_ref().unwrap().join(format!("{id}.wav")));
                    let mut total_secs: Option<i64> = None;

                    for part_path in resume_parts {
                        let valid_part = std::fs::metadata(&part_path)
                            .map(|m| m.is_file() && m.len() > 44)
                            .unwrap_or(false);
                        if valid_part {
                            let _ = crate::audio::wav_repair::repair_unfinalized_wav(&part_path);
                            if let Ok(secs) = crate::audio::wav_repair::append_stereo_16k_wav(
                                &base_path, &part_path,
                            ) {
                                total_secs = Some(secs);
                            }
                        }
                        let _ = std::fs::remove_file(&part_path);
                    }

                    let base_valid = std::fs::metadata(&base_path)
                        .map(|m| m.is_file() && m.len() > 44)
                        .unwrap_or(false);
                    if base_valid {
                        if total_secs.is_none() {
                            total_secs =
                                crate::audio::wav_repair::inspect_wav_frames_16k(&base_path)
                                    .ok()
                                    .map(|f| (f / 16_000) as i64);
                        }
                        self.set_meeting_audio_and_status(
                            &id,
                            Some(&base_path.to_string_lossy()),
                            total_secs,
                            "ready",
                        )?;
                    } else if has_segments {
                        self.set_meeting_audio_and_status(&id, None, None, "ready")?;
                    } else {
                        self.clear_meeting_audio(&id)?;
                        self.set_meeting_audio_and_status(&id, None, None, "draft")?;
                    }
                } else {
                    let valid_audio = audio_path.as_deref().and_then(|p| {
                        let path = Path::new(p);
                        let meta = std::fs::metadata(path).ok()?;
                        if meta.is_file() && meta.len() > 44 {
                            Some(p.to_string())
                        } else {
                            None
                        }
                    });

                    if let Some(wav) = valid_audio {
                        let repaired_secs =
                            crate::audio::wav_repair::repair_unfinalized_wav(Path::new(&wav)).ok();
                        self.set_meeting_audio_and_status(&id, None, repaired_secs, "ready")?;
                    } else if has_segments {
                        self.clear_meeting_audio(&id)?;
                        self.set_meeting_audio_and_status(&id, None, None, "ready")?;
                    } else {
                        self.clear_meeting_audio(&id)?;
                        self.set_meeting_audio_and_status(&id, None, None, "draft")?;
                    }
                }
            } else {
                // status == "transcribing"
                self.set_meeting_audio_and_status(&id, None, None, "ready")?;
            }
            recovered.push(title);
        }

        Ok(recovered)
    }

    /// Appends a line (e.g. a live bookmark marker) to `manual_notes` if not already present.
    pub fn append_manual_note_line(&self, meeting_id: &str, line: &str) -> AppResult<bool> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let now = Utc::now().to_rfc3339();
        self.with_write(|conn| {
            let current: String = conn.query_row(
                "SELECT manual_notes FROM meetings WHERE id = ?1",
                params![meeting_id],
                |r| r.get(0),
            )?;
            if current.lines().any(|l| l.trim() == trimmed) {
                return Ok(false);
            }
            let next = if current.trim().is_empty() {
                trimmed.to_string()
            } else {
                format!(
                    "{}
{trimmed}",
                    current.trim_end()
                )
            };
            conn.execute(
                "UPDATE meetings SET manual_notes = ?1, updated_at = ?2 WHERE id = ?3",
                params![next, now, meeting_id],
            )?;
            rebuild_fts_conn(conn, meeting_id)?;
            Ok(true)
        })
    }
}
