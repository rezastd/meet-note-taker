use super::Database;
use crate::error::AppResult;
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    pub attendees: Vec<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub source: String,
    pub external_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct CalendarEventInput {
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    pub attendees: Vec<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub source: String,
    pub external_id: String,
}

fn calendar_event_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CalendarEvent> {
    let attendees_json: String = row.get(4)?;
    Ok(CalendarEvent {
        id: row.get(0)?,
        title: row.get(1)?,
        start_at: row.get(2)?,
        end_at: row.get(3)?,
        attendees: serde_json::from_str(&attendees_json).unwrap_or_default(),
        location: row.get(5)?,
        url: row.get(6)?,
        source: row.get(7)?,
        external_id: row.get(8)?,
        created_at: row.get(9)?,
    })
}

const CALENDAR_EVENT_COLUMNS: &str =
    "id, title, start_at, end_at, attendees_json, location, url, source, external_id, created_at";

impl Database {
    /// Inserts or updates a calendar event keyed by `(source, external_id)`
    /// and returns its stable id (existing id preserved on conflict).
    pub fn upsert_calendar_event(&self, input: &CalendarEventInput) -> AppResult<String> {
        self.with_write(|conn| {
            let attendees_json = serde_json::to_string(&input.attendees).unwrap_or_else(|_| "[]".into());
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO calendar_events (id, title, start_at, end_at, attendees_json, location, url, source, external_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(source, external_id) DO UPDATE SET
                     title = excluded.title,
                     start_at = excluded.start_at,
                     end_at = excluded.end_at,
                     attendees_json = excluded.attendees_json,
                     location = excluded.location,
                     url = excluded.url",
                params![
                    Uuid::new_v4().to_string(),
                    input.title,
                    input.start_at,
                    input.end_at,
                    attendees_json,
                    input.location,
                    input.url,
                    input.source,
                    input.external_id,
                    now
                ],
            )?;
            let id: String = conn.query_row(
                "SELECT id FROM calendar_events WHERE source = ?1 AND external_id = ?2",
                params![input.source, input.external_id],
                |r| r.get(0),
            )?;
            Ok(id)
        })
    }

    pub fn list_calendar_events_between(
        &self,
        from_rfc3339: &str,
        to_rfc3339: &str,
    ) -> AppResult<Vec<CalendarEvent>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT {CALENDAR_EVENT_COLUMNS} FROM calendar_events WHERE start_at >= ?1 AND start_at < ?2 ORDER BY start_at ASC LIMIT 500"
            ))?;
            let rows = stmt.query_map(params![from_rfc3339, to_rfc3339], calendar_event_from_row)?;
            let mut events = Vec::new();
            for row in rows {
                events.push(row?);
            }
            Ok(events)
        })
    }

    pub fn get_calendar_event(&self, id: &str) -> AppResult<Option<CalendarEvent>> {
        self.with_read(|conn| {
            let event = conn
                .query_row(
                    &format!("SELECT {CALENDAR_EVENT_COLUMNS} FROM calendar_events WHERE id = ?1"),
                    params![id],
                    calendar_event_from_row,
                )
                .optional()?;
            Ok(event)
        })
    }

    pub fn delete_calendar_event(&self, id: &str) -> AppResult<bool> {
        self.with_write(|conn| {
            let changed = conn.execute("DELETE FROM calendar_events WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
    }

    /// Removes stale calendar events for `source` within `[window_start, window_end)`
    /// whose `external_id` is absent from `active_external_ids`.
    pub fn reconcile_calendar_events_for_source(
        &self,
        source: &str,
        window_start_rfc3339: &str,
        window_end_rfc3339: &str,
        active_external_ids: &[String],
    ) -> AppResult<usize> {
        let active: std::collections::HashSet<&str> =
            active_external_ids.iter().map(String::as_str).collect();
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let stale_ids: Vec<String> = {
                let mut stmt = tx.prepare(
                    "SELECT id, external_id FROM calendar_events
                     WHERE source = ?1 AND start_at >= ?2 AND start_at < ?3",
                )?;
                let rows = stmt.query_map(
                    params![source, window_start_rfc3339, window_end_rfc3339],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )?;
                let mut ids = Vec::new();
                for row in rows {
                    let (id, ext_id) = row?;
                    if !active.contains(ext_id.as_str()) {
                        ids.push(id);
                    }
                }
                ids
            };
            let mut deleted = 0usize;
            for id in stale_ids {
                deleted += tx.execute("DELETE FROM calendar_events WHERE id = ?1", params![id])?;
            }
            tx.commit()?;
            Ok(deleted)
        })
    }

    pub fn delete_calendar_events_by_source(&self, source: &str) -> AppResult<usize> {
        self.with_write(|conn| {
            let deleted = conn.execute(
                "DELETE FROM calendar_events WHERE source = ?1",
                params![source],
            )?;
            Ok(deleted)
        })
    }

    /// Finds the calendar event whose window `[start, end]` surrounds `at`
    /// (with the caller-supplied tolerance already applied to the bounds):
    /// the latest-starting event with `start_at <= at_upper` and
    /// `end_at >= at_lower`.
    pub fn find_calendar_event_for_window(
        &self,
        at_lower_rfc3339: &str,
        at_upper_rfc3339: &str,
    ) -> AppResult<Option<CalendarEvent>> {
        self.with_read(|conn| {
            let event = conn
                .query_row(
                    &format!(
                        "SELECT {CALENDAR_EVENT_COLUMNS} FROM calendar_events \
                         WHERE start_at <= ?1 AND end_at >= ?2 \
                         ORDER BY start_at DESC LIMIT 1"
                    ),
                    params![at_upper_rfc3339, at_lower_rfc3339],
                    calendar_event_from_row,
                )
                .optional()?;
            Ok(event)
        })
    }

    pub fn set_meeting_calendar_event(
        &self,
        meeting_id: &str,
        calendar_event_id: Option<&str>,
    ) -> AppResult<()> {
        self.with_write(|conn| {
            conn.execute(
                "UPDATE meetings SET calendar_event_id = ?2 WHERE id = ?1",
                params![meeting_id, calendar_event_id],
            )?;
            Ok(())
        })
    }

    pub fn find_meeting_by_calendar_event(&self, event_id: &str) -> AppResult<Option<String>> {
        self.with_read(|conn| {
            let id = conn
                .query_row(
                    "SELECT id FROM meetings WHERE calendar_event_id = ?1 ORDER BY created_at DESC LIMIT 1",
                    params![event_id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(id)
        })
    }
}
