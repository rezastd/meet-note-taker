//! Calendar context from iCal feeds: file import and secret-URL
//! subscription, event-window matching at record time, attendee-based
//! speaker naming hints, and pre-meeting brief lookup. Recurring events
//! are expanded into per-occurrence rows over a rolling window
//! (past 30 days through the next 180 days) at import time.

use crate::db::{
    format_attendee, split_attendee, ActionItem, CalendarEvent, CalendarEventInput, Database,
    MeetingSummary,
};
use crate::error::{AppError, AppResult};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use icalendar::{CalendarDateTime, Component, DatePerhapsTime, EventLike};
use serde::Serialize;
use std::str::FromStr;

const IMPORT_WINDOW_PAST_DAYS: i64 = 30;
const IMPORT_WINDOW_FUTURE_DAYS: i64 = 180;
const UPCOMING_WINDOW_DAYS: i64 = 14;
const MAX_FEED_BYTES: usize = 10 * 1024 * 1024;
pub const ICS_URL_SLOT: &str = "calendar_ics_url";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingBrief {
    pub meeting: MeetingSummary,
    pub open_action_items: Vec<ActionItem>,
}

fn invalid_state(message: impl Into<String>) -> AppError {
    AppError::InvalidState(message.into())
}

fn date_perhaps_to_utc(value: &DatePerhapsTime) -> Option<DateTime<Utc>> {
    match value {
        DatePerhapsTime::DateTime(cdt) => {
            if let Some(utc) = cdt.try_into_utc() {
                return Some(utc);
            }
            match cdt {
                CalendarDateTime::Floating(naive) => floating_to_utc(naive),
                CalendarDateTime::WithTimezone { date_time, tzid } => {
                    let tz: chrono_tz::Tz = tzid.parse().ok()?;
                    tz.from_local_datetime(date_time)
                        .single()
                        .map(|dt| dt.with_timezone(&Utc))
                }
                CalendarDateTime::Utc(utc) => Some(*utc),
            }
        }
        DatePerhapsTime::Date(date) => {
            let midnight: NaiveDateTime = date.and_hms_opt(0, 0, 0)?;
            floating_to_utc(&midnight)
        }
    }
}

fn floating_to_utc(naive: &NaiveDateTime) -> Option<DateTime<Utc>> {
    naive
        .and_local_timezone(Local)
        .single()
        .map(|local| local.with_timezone(&Utc))
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedEvent {
    title: String,
    start_at: DateTime<Utc>,
    end_at: DateTime<Utc>,
    attendees: Vec<String>,
    location: Option<String>,
    url: Option<String>,
    external_id: String,
}

fn attendee_display_name(attendee: &icalendar::Attendee) -> Option<String> {
    let name = attendee
        .cn
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let address = attendee
        .cal_address
        .trim()
        .strip_prefix("mailto:")
        .unwrap_or(attendee.cal_address.trim())
        .trim();
    format_attendee(name, Some(address).filter(|s| !s.is_empty()))
}

/// Parses iCal text into per-occurrence events within `[window_start,
/// window_end)`. Recurring series expand via their RRULE/RDATE/EXDATE set;
/// each occurrence gets a stable external id (`uid#occurrence-rfc3339`).
pub(crate) fn parse_ics_events(
    text: &str,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
) -> AppResult<Vec<ParsedEvent>> {
    let calendar = icalendar::Calendar::from_str(text)
        .map_err(|_| invalid_state("Could not parse this calendar file."))?;

    let mut parsed = Vec::new();
    for event in calendar.events() {
        let Some(uid) = event.get_uid().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(start_prop) = event.get_start() else {
            continue;
        };
        let Some(first_start) = date_perhaps_to_utc(&start_prop) else {
            continue;
        };
        let duration = match event.get_end().and_then(|end| date_perhaps_to_utc(&end)) {
            Some(end) if end > first_start => end - first_start,
            _ => {
                if matches!(start_prop, DatePerhapsTime::Date(_)) {
                    chrono::Duration::days(1)
                } else {
                    chrono::Duration::hours(1)
                }
            }
        };
        let title = event
            .get_summary()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("(No title)")
            .to_string();
        let attendees: Vec<String> = event
            .get_attendees()
            .iter()
            .filter_map(attendee_display_name)
            .collect();
        let location = event
            .get_location()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let url = event
            .get_url()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let single_in_window = || -> Vec<DateTime<Utc>> {
            if first_start >= window_start && first_start < window_end {
                vec![first_start]
            } else {
                Vec::new()
            }
        };
        let occurrences: Vec<DateTime<Utc>> = match event.get_recurrence() {
            Ok(set) => {
                let after = icalendar::Tz::UTC.from_utc_datetime(&window_start.naive_utc());
                let before = icalendar::Tz::UTC.from_utc_datetime(&window_end.naive_utc());
                set.after(after)
                    .before(before)
                    .all(10_000)
                    .dates
                    .into_iter()
                    .map(|occurrence| occurrence.with_timezone(&Utc))
                    .collect()
            }
            Err(_) => single_in_window(),
        };

        for occurrence_start in occurrences {
            if occurrence_start >= window_end {
                continue;
            }
            parsed.push(ParsedEvent {
                title: title.clone(),
                start_at: occurrence_start,
                end_at: occurrence_start + duration,
                attendees: attendees.clone(),
                location: location.clone(),
                url: url.clone(),
                external_id: format!("{uid}#{}", occurrence_start.to_rfc3339()),
            });
        }
    }
    Ok(parsed)
}

fn import_window() -> (DateTime<Utc>, DateTime<Utc>) {
    let now = Utc::now();
    (
        now - chrono::Duration::days(IMPORT_WINDOW_PAST_DAYS),
        now + chrono::Duration::days(IMPORT_WINDOW_FUTURE_DAYS),
    )
}

/// Parses and upserts every event in `text` under `source`
/// (`ics_file` or `ics_url`). Returns the number of events imported.
pub fn import_calendar_text(db: &Database, text: &str, source: &str) -> AppResult<usize> {
    let (window_start, window_end) = import_window();
    let events = parse_ics_events(text, window_start, window_end)?;
    let mut imported = 0usize;
    for event in events {
        db.upsert_calendar_event(&CalendarEventInput {
            title: event.title,
            start_at: event.start_at.to_rfc3339(),
            end_at: event.end_at.to_rfc3339(),
            attendees: event.attendees,
            location: event.location,
            url: event.url,
            source: source.to_string(),
            external_id: event.external_id,
        })?;
        imported += 1;
    }
    Ok(imported)
}

pub fn import_calendar_file(db: &Database, path: &std::path::Path) -> AppResult<usize> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| invalid_state(format!("Could not read calendar file: {error}")))?;
    import_calendar_text(db, &text, "ics_file")
}

/// Fetches the subscribed iCal URL (when configured) and re-imports it.
/// Blocked under Strict Local-Only Mode like every outbound request.
pub async fn refresh_ics_url(db: &Database) -> AppResult<usize> {
    let settings = db.get_settings()?;
    let Some(url) = crate::security::get_api_key(ICS_URL_SLOT)? else {
        return Ok(0);
    };
    let url = url.trim().to_string();
    if url.is_empty() {
        return Ok(0);
    }
    crate::security::enforce_network_policy(&url, settings.strict_local_only)?;
    let parsed_url = reqwest::Url::parse(&url)
        .map_err(|_| invalid_state("Invalid calendar subscription URL."))?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()?;
    let text = client
        .get(parsed_url)
        .send()
        .await
        .map_err(|error| invalid_state(format!("Calendar fetch failed: {error}")))?
        .error_for_status()
        .map_err(|error| invalid_state(format!("Calendar fetch failed: {error}")))?
        .text()
        .await
        .map_err(|error| invalid_state(format!("Calendar fetch failed: {error}")))?;
    if text.len() > MAX_FEED_BYTES {
        return Err(invalid_state("Calendar feed is too large."));
    }
    import_calendar_text(db, &text, "ics_url")
}

/// Events starting within the next [`UPCOMING_WINDOW_DAYS`] days (plus any
/// already in progress), ascending by start time.
pub fn list_upcoming_events(db: &Database) -> AppResult<Vec<CalendarEvent>> {
    let now = Utc::now();
    let from = now - chrono::Duration::hours(1);
    let to = now + chrono::Duration::days(UPCOMING_WINDOW_DAYS);
    db.list_calendar_events_between(&from.to_rfc3339(), &to.to_rfc3339())
}

/// The calendar event whose window surrounds `at`, allowing a 10-minute
/// tolerance on both ends (recording started slightly early/late).
pub fn find_event_for_time(db: &Database, at: DateTime<Utc>) -> Option<CalendarEvent> {
    let lower = at - chrono::Duration::minutes(10);
    let upper = at + chrono::Duration::minutes(10);
    db.find_calendar_event_for_window(&lower.to_rfc3339(), &upper.to_rfc3339())
        .ok()
        .flatten()
}

fn first_token(name: &str) -> String {
    name.split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

pub(crate) fn is_generic_speaker_name(name: &str) -> bool {
    let tokens: Vec<String> = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    let generic_lead = ["speaker", "remote", "participant", "guest", "mic"];
    match tokens.as_slice() {
        [lead] => generic_lead.contains(&lead.as_str()),
        [lead, rest] => {
            generic_lead.contains(&lead.as_str()) && rest.chars().all(|c| c.is_ascii_digit())
        }
        _ => false,
    }
}

/// Pure attendee-name resolution for diarized speakers. Rules, in order:
/// (A) a speaker already carrying a real name whose first token uniquely
/// matches one attendee's first token is upgraded to that attendee's full
/// name; (B) when the number of generically-named speakers exactly equals
/// the attendee count, names are assigned in order. The local ("you")
/// speaker is never renamed.
pub fn resolve_attendee_hints(
    speakers: &[(String, String)],
    attendees: &[String],
) -> Vec<(String, String)> {
    let mut hints: Vec<(String, String)> = Vec::new();
    if attendees.is_empty() {
        return hints;
    }

    // Attendees may carry a `Name <email>` suffix; hints must use the
    // display name only so speaker names never gain the address.
    let attendee_names: Vec<String> = attendees.iter().map(|a| split_attendee(a).0).collect();

    for (speaker_key, display_name) in speakers {
        if speaker_key == "you" || is_generic_speaker_name(display_name) {
            continue;
        }
        let token = first_token(display_name);
        if token.is_empty() {
            continue;
        }
        let matches: Vec<&String> = attendee_names
            .iter()
            .filter(|a| first_token(a) == token && a.as_str() != display_name.as_str())
            .collect();
        if matches.len() == 1 {
            hints.push((speaker_key.clone(), matches[0].clone()));
        }
    }

    let already_hinted: std::collections::HashSet<&str> =
        hints.iter().map(|(key, _)| key.as_str()).collect();
    let assigned_attendees: std::collections::HashSet<&str> =
        hints.iter().map(|(_, name)| name.as_str()).collect();
    let remaining_attendees: Vec<&String> = attendee_names
        .iter()
        .filter(|a| !assigned_attendees.contains(a.as_str()))
        .collect();
    let generic_speakers: Vec<&(String, String)> = speakers
        .iter()
        .filter(|(key, name)| {
            key != "you" && is_generic_speaker_name(name) && !already_hinted.contains(key.as_str())
        })
        .collect();
    if !generic_speakers.is_empty() && generic_speakers.len() == remaining_attendees.len() {
        for ((key, _), attendee) in generic_speakers.iter().zip(remaining_attendees.iter()) {
            hints.push((key.clone(), (*attendee).clone()));
        }
    }

    hints
}

/// Applies attendee naming hints to a meeting's speakers when the meeting
/// was linked to a calendar event. Best-effort; returns renames applied.
pub fn apply_attendee_name_hints(db: &Database, meeting_id: &str) -> AppResult<usize> {
    let meeting = db.get_meeting(meeting_id)?;
    let Some(event_id) = meeting.calendar_event_id.as_deref() else {
        return Ok(0);
    };
    let Some(event) = db.get_calendar_event(event_id)? else {
        return Ok(0);
    };
    if event.attendees.is_empty() {
        return Ok(0);
    }
    let speakers: Vec<(String, String)> = meeting
        .speakers
        .iter()
        .map(|s| (s.speaker_key.clone(), s.display_name.clone()))
        .collect();
    let hints = resolve_attendee_hints(&speakers, &event.attendees);
    let mut applied = 0usize;
    for (speaker_key, new_name) in hints {
        let speakers = db.rename_speaker(meeting_id, &speaker_key, &new_name)?;
        if speakers
            .iter()
            .any(|s| s.speaker_key == speaker_key && s.display_name == new_name)
        {
            applied += 1;
        }
    }
    Ok(applied)
}

fn names_compatible(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
        || (!first_token(a).is_empty() && first_token(a) == first_token(b))
}

/// Pre-meeting brief: the most recent earlier meeting sharing an attendee
/// (by speaker name) or title tokens with `event`, with its open action
/// items. Speaker matches win over title-token matches.
pub fn find_meeting_brief(db: &Database, event_id: &str) -> AppResult<Option<MeetingBrief>> {
    let event = db
        .get_calendar_event(event_id)?
        .ok_or_else(|| AppError::NotFound(format!("Calendar event {event_id} not found")))?;

    let mut best: Option<MeetingSummary> = None;
    let consider = |candidate: &MeetingSummary, best: &mut Option<MeetingSummary>| {
        if candidate.created_at >= event.start_at {
            return;
        }
        let replace = match &*best {
            None => true,
            Some(current) => candidate.created_at > current.created_at,
        };
        if replace {
            *best = Some(candidate.clone());
        }
    };

    // 1) Shared-attendee meetings (most recent first via created_at max).
    if !event.attendees.is_empty() {
        for summary in db.list_meetings(None)?.into_iter().take(100) {
            if summary.created_at >= event.start_at {
                continue;
            }
            let detail = db.get_meeting(&summary.id)?;
            let shared = detail.speakers.iter().any(|s| {
                event
                    .attendees
                    .iter()
                    .any(|a| names_compatible(&s.display_name, &split_attendee(a).0))
            });
            if shared {
                consider(&summary, &mut best);
            }
        }
    }

    // 2) Title-token search fallback.
    if best.is_none() {
        let query = event
            .title
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.len() > 2)
            .collect::<Vec<_>>()
            .join(" ");
        if !query.is_empty() {
            for summary in db.list_meetings(Some(&query))? {
                consider(&summary, &mut best);
            }
        }
    }

    let Some(meeting) = best else {
        return Ok(None);
    };
    let open_action_items = db.list_action_items(Some(&meeting.id), Some("open"))?;
    Ok(Some(MeetingBrief {
        meeting,
        open_action_items,
    }))
}

pub fn format_prep_notes(event: &CalendarEvent, brief: Option<&MeetingBrief>) -> String {
    let mut lines = Vec::new();
    let when = DateTime::parse_from_rfc3339(&event.start_at)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%a, %b %d, %Y %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| event.start_at.clone());
    lines.push(format!("**Scheduled:** {when}"));
    if !event.attendees.is_empty() {
        let names: Vec<String> = event
            .attendees
            .iter()
            .map(|a| split_attendee(a).0)
            .collect();
        lines.push(format!("**Attendees:** {}", names.join(", ")));
    }
    if let Some(loc) = event
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("**Location:** {loc}"));
    }

    if let Some(b) = brief {
        let prev_date = DateTime::parse_from_rfc3339(&b.meeting.created_at)
            .map(|dt| dt.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|_| b.meeting.created_at.clone());
        lines.push(String::new());
        lines.push(format!(
            "### From last time: {} ({prev_date})",
            b.meeting.title
        ));
        let preview = b.meeting.preview.trim();
        if !preview.is_empty() {
            lines.push(preview.to_string());
        }
        if !b.open_action_items.is_empty() {
            lines.push(String::new());
            lines.push("### Open Action Items".into());
            for item in &b.open_action_items {
                let owner_prefix = item
                    .owner_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|o| format!("**{o}:** "))
                    .unwrap_or_default();
                let due_suffix = item
                    .due_date
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|d| format!(" (due {d})"))
                    .unwrap_or_default();
                lines.push(format!("- [ ] {owner_prefix}{}{due_suffix}", item.title));
            }
        }
    }

    lines.push(String::new());
    lines.push("### Agenda & Notes".into());
    lines.push("- ".into());
    lines.join("\n")
}

/// Idempotently creates or reopens a meeting pre-populated from a calendar
/// event, its prior-meeting brief, and inherited folder/template defaults.
pub fn create_or_open_meeting_from_calendar_event(
    db: &Database,
    event_id: &str,
    folder_id: Option<&str>,
) -> AppResult<crate::db::MeetingDetail> {
    let event = db
        .get_calendar_event(event_id)?
        .ok_or_else(|| AppError::NotFound(format!("Calendar event {event_id} not found")))?;

    if let Some(existing_id) = db.find_meeting_by_calendar_event(&event.id)? {
        return db.get_meeting(&existing_id);
    }

    let brief = find_meeting_brief(db, &event.id).ok().flatten();
    let target_folder = folder_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            brief
                .as_ref()
                .and_then(|b| b.meeting.folder_id.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let effective_template_id = target_folder.and_then(|fid| {
        db.get_folder(fid)
            .ok()
            .flatten()
            .and_then(|f| f.default_template_id)
    });

    let meeting = db.create_meeting(
        Some(event.title.clone()),
        "live",
        false,
        None,
        None,
        effective_template_id,
    )?;
    db.set_meeting_calendar_event(&meeting.id, Some(&event.id))?;
    if let Some(fid) = target_folder {
        let _ = db.set_meeting_folder(&meeting.id, Some(fid))?;
    }
    let notes = format_prep_notes(&event, brief.as_ref());
    db.update_meeting_fields(
        &meeting.id,
        None,
        Some(notes),
        None,
        None,
        None,
        None,
        None,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    #[test]
    fn parses_utc_tzid_and_all_day_events() {
        let ics = "\
BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:evt-utc@test\r\nSUMMARY:Design Review\r\nDTSTART:20261222T090000Z\r\nDTEND:20261222T100000Z\r\nATTENDEE;CN=Elena Park:mailto:elena@example.com\r\nATTENDEE:mailto:sam@example.com\r\nLOCATION:Room A\r\nURL:https://example.com/meet\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:evt-tz@test\r\nSUMMARY:NY Sync\r\nDTSTART;TZID=America/New_York:20261222T090000\r\nDTEND;TZID=America/New_York:20261222T093000\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:evt-allday@test\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20261225\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";
        let events = parse_ics_events(ics, utc(2026, 12, 1, 0, 0), utc(2027, 1, 1, 0, 0)).unwrap();
        assert_eq!(events.len(), 3);

        let design = events.iter().find(|e| e.title == "Design Review").unwrap();
        assert_eq!(design.start_at, utc(2026, 12, 22, 9, 0));
        assert_eq!(design.end_at, utc(2026, 12, 22, 10, 0));
        assert_eq!(
            design.attendees,
            vec!["Elena Park <elena@example.com>", "sam@example.com"]
        );
        assert_eq!(design.location.as_deref(), Some("Room A"));
        assert_eq!(design.url.as_deref(), Some("https://example.com/meet"));

        let ny = events.iter().find(|e| e.title == "NY Sync").unwrap();
        assert_eq!(ny.start_at, utc(2026, 12, 22, 14, 0)); // EST = UTC-5

        let holiday = events.iter().find(|e| e.title == "Holiday").unwrap();
        assert_eq!(holiday.end_at - holiday.start_at, chrono::Duration::days(1));
    }

    #[test]
    fn expands_weekly_recurrence_within_window() {
        let ics = "\
BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:evt-weekly@test\r\nSUMMARY:Weekly Sync\r\nDTSTART:20261207T100000Z\r\nDTEND:20261207T103000Z\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";
        let events = parse_ics_events(ics, utc(2026, 12, 1, 0, 0), utc(2027, 1, 1, 0, 0)).unwrap();
        assert_eq!(events.len(), 3);
        assert!(events[0].external_id.starts_with("evt-weekly@test#"));
        assert_eq!(events[0].start_at, utc(2026, 12, 7, 10, 0));
        assert_eq!(events[2].start_at, utc(2026, 12, 21, 10, 0));
    }

    #[test]
    fn import_upserts_idempotently() {
        let db = Database::open_in_memory().unwrap();
        let start = Utc::now() + chrono::Duration::days(3);
        let end = start + chrono::Duration::minutes(15);
        let ics = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:evt-1@test\r\nSUMMARY:Standup\r\nDTSTART:{}\r\nDTEND:{}\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n",
            start.format("%Y%m%dT%H%M%SZ"),
            end.format("%Y%m%dT%H%M%SZ"),
        );
        let first = import_calendar_text(&db, &ics, "ics_file").unwrap();
        let second = import_calendar_text(&db, &ics, "ics_file").unwrap();
        assert_eq!(first, 1);
        assert_eq!(second, 1);
        let all = db
            .list_calendar_events_between("2000-01-01", "2100-01-01")
            .unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].title, "Standup");
    }

    #[test]
    fn event_window_matching_tolerance() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_calendar_event(&CalendarEventInput {
            title: "Planning".into(),
            start_at: utc(2026, 12, 22, 10, 0).to_rfc3339(),
            end_at: utc(2026, 12, 22, 11, 0).to_rfc3339(),
            attendees: vec!["Elena Park".into()],
            location: None,
            url: None,
            source: "ics_file".into(),
            external_id: "evt-window@test".into(),
        })
        .unwrap();

        // 9 minutes before start: inside tolerance.
        assert!(find_event_for_time(&db, utc(2026, 12, 22, 9, 51)).is_some());
        // 11 minutes before start: outside.
        assert!(find_event_for_time(&db, utc(2026, 12, 22, 9, 49)).is_none());
        // 9 minutes after end: inside; 11 after: outside.
        assert!(find_event_for_time(&db, utc(2026, 12, 22, 11, 9)).is_some());
        assert!(find_event_for_time(&db, utc(2026, 12, 22, 11, 11)).is_none());
    }

    #[test]
    fn attendee_hints_token_and_order_rules() {
        let speakers = vec![
            ("you".to_string(), "You".to_string()),
            ("remote_0".to_string(), "Elena".to_string()),
            ("remote_1".to_string(), "Speaker 2".to_string()),
        ];
        let attendees = vec!["Elena Park".to_string(), "Sam Ortiz".to_string()];
        let hints = resolve_attendee_hints(&speakers, &attendees);
        assert_eq!(
            hints,
            vec![
                ("remote_0".to_string(), "Elena Park".to_string()),
                ("remote_1".to_string(), "Sam Ortiz".to_string()),
            ]
        );

        // Ambiguous first token: no rename.
        let ambiguous = resolve_attendee_hints(
            &[("remote_0".to_string(), "Alex".to_string())],
            &["Alex Kim".to_string(), "Alex Lee".to_string()],
        );
        assert!(ambiguous.is_empty());

        // Generic names with attendee-count mismatch: no speculative rename.
        let mismatch = resolve_attendee_hints(
            &[("remote_0".to_string(), "Speaker 1".to_string())],
            &["A One".to_string(), "B Two".to_string()],
        );
        assert!(mismatch.is_empty());
    }

    #[test]
    fn brief_finds_shared_attendee_meeting_with_open_items() {
        let dir = std::env::temp_dir().join("folio_test_calendar_brief");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(&dir.join("folio.db")).unwrap();
        let event_id = db
            .upsert_calendar_event(&CalendarEventInput {
                title: "Quarterly Planning".into(),
                start_at: utc(2026, 12, 23, 10, 0).to_rfc3339(),
                end_at: utc(2026, 12, 23, 11, 0).to_rfc3339(),
                attendees: vec!["Elena Park".into()],
                location: None,
                url: None,
                source: "ics_file".into(),
                external_id: "evt-brief@test".into(),
            })
            .unwrap();

        let past = db
            .create_meeting(
                Some("Budget Review".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        {
            let conn = rusqlite::Connection::open(dir.join("folio.db")).unwrap();
            conn.execute(
                "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES ('sp-1', ?1, 'remote_0', 'Elena', '')",
                rusqlite::params![past.id],
            )
            .unwrap();
            // Pin the meeting before the Dec 23 event regardless of run date.
            conn.execute(
                "UPDATE meetings SET created_at = '2026-12-16T10:00:00+00:00' WHERE id = ?1",
                rusqlite::params![past.id],
            )
            .unwrap();
        }
        db.add_action_item(&crate::db::ActionItemInput {
            meeting_id: past.id.clone(),
            title: "Send the budget draft".into(),
            owner_name: Some("Elena".into()),
            due_date: None,
        })
        .unwrap();

        let brief = find_meeting_brief(&db, &event_id).unwrap().unwrap();
        assert_eq!(brief.meeting.id, past.id);
        assert_eq!(brief.open_action_items.len(), 1);
        assert_eq!(brief.open_action_items[0].title, "Send the budget draft");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn creates_prep_meeting_idempotently_with_prior_brief_and_folder_template() {
        let dir =
            std::env::temp_dir().join(format!("folio_test_calendar_prep_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(&dir.join("folio.db")).unwrap();

        let custom_tpl = db
            .upsert_template(
                None,
                "Weekly 1:1 Prep".into(),
                "Prep template".into(),
                "Summarize goals".into(),
            )
            .unwrap();
        let folder = db
            .upsert_folder(
                None,
                "People".into(),
                Some("#1F5E4B".into()),
                Some(custom_tpl.id.clone()),
            )
            .unwrap();

        let event_id = db
            .upsert_calendar_event(&CalendarEventInput {
                title: "Elena 1:1".into(),
                start_at: utc(2026, 12, 23, 15, 0).to_rfc3339(),
                end_at: utc(2026, 12, 23, 15, 30).to_rfc3339(),
                attendees: vec!["Elena Park".into()],
                location: Some("Room B".into()),
                url: None,
                source: "ics_file".into(),
                external_id: "evt-prep@test".into(),
            })
            .unwrap();

        let past = db
            .create_meeting(
                Some("Elena Check-in".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        db.set_meeting_folder(&past.id, Some(&folder.id)).unwrap();
        db.update_meeting_fields(
            &past.id,
            None,
            None,
            Some("Agreed to finalize the launch checklist.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        {
            let conn = rusqlite::Connection::open(dir.join("folio.db")).unwrap();
            conn.execute(
                "INSERT INTO speakers (id, meeting_id, speaker_key, display_name, color) VALUES ('sp-prep-1', ?1, 'remote_0', 'Elena', '')",
                rusqlite::params![past.id],
            )
            .unwrap();
            conn.execute(
                "UPDATE meetings SET created_at = '2026-12-16T10:00:00+00:00' WHERE id = ?1",
                rusqlite::params![past.id],
            )
            .unwrap();
        }
        db.add_action_item(&crate::db::ActionItemInput {
            meeting_id: past.id.clone(),
            title: "Share launch timeline".into(),
            owner_name: Some("Elena".into()),
            due_date: Some("2026-12-28".into()),
        })
        .unwrap();

        let created = create_or_open_meeting_from_calendar_event(&db, &event_id, None).unwrap();
        assert_eq!(created.title, "Elena 1:1");
        assert_eq!(
            created.calendar_event_id.as_deref(),
            Some(event_id.as_str())
        );
        assert_eq!(created.folder_id.as_deref(), Some(folder.id.as_str()));
        assert_eq!(created.template_id, custom_tpl.id);
        assert!(created.manual_notes.contains("**Scheduled:**"));
        assert!(created.manual_notes.contains("**Attendees:** Elena Park"));
        assert!(created.manual_notes.contains("**Location:** Room B"));
        assert!(created
            .manual_notes
            .contains("### From last time: Elena Check-in (2026-12-16)"));
        assert!(created
            .manual_notes
            .contains("Agreed to finalize the launch checklist."));
        assert!(created
            .manual_notes
            .contains("- [ ] **Elena:** Share launch timeline (due 2026-12-28)"));
        assert!(created.manual_notes.contains("### Agenda & Notes"));

        // Second call is idempotent and returns the same meeting ID.
        let reopened = create_or_open_meeting_from_calendar_event(&db, &event_id, None).unwrap();
        assert_eq!(reopened.id, created.id);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
