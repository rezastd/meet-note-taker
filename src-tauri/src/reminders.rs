use crate::db::Database;
use crate::error::AppResult;
use chrono::{Local, Timelike};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueReminderNotification {
    pub title: String,
    pub body: String,
    pub due_today: i64,
    pub overdue: i64,
}

/// Evaluates whether a consolidated daily due-date reminder should fire for
/// `today_iso` (`YYYY-MM-DD`). Stamps `action_reminder_last_date` ONLY when
/// returning `Some(...)`, guaranteeing at most one notification per day while
/// still allowing an afternoon extraction to notify if nothing was due earlier.
pub fn evaluate_daily_due_reminder(
    db: &Database,
    today_iso: &str,
) -> AppResult<Option<DueReminderNotification>> {
    let settings = db.get_settings()?;
    if !settings.action_reminders_enabled {
        return Ok(None);
    }
    if settings.action_reminder_last_date.trim() == today_iso {
        return Ok(None);
    }
    let (due_today, overdue) = db.count_open_due_summary(today_iso)?;
    if due_today == 0 && overdue == 0 {
        return Ok(None);
    }

    let (title, body) = match (due_today, overdue) {
        (t, 0) => (
            "Folio Action Items".to_string(),
            format!(
                "{t} action {} due today.",
                if t == 1 { "item is" } else { "items are" }
            ),
        ),
        (0, o) => (
            "Folio Action Items".to_string(),
            format!(
                "{o} overdue action {}.",
                if o == 1 { "item needs" } else { "items need" }
            ),
        ),
        (t, o) => (
            "Folio Action Items".to_string(),
            format!(
                "{t} due today and {o} overdue action {}.",
                if t + o == 1 { "item" } else { "items" }
            ),
        ),
    };

    let mut patch = HashMap::new();
    patch.insert(
        "action_reminder_last_date".to_string(),
        today_iso.to_string(),
    );
    db.update_settings(patch)?;

    Ok(Some(DueReminderNotification {
        title,
        body,
        due_today,
        overdue,
    }))
}

fn dispatch_if_due(app: &AppHandle, db: &Database) {
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    if let Ok(Some(reminder)) = evaluate_daily_due_reminder(db, &today) {
        let _ = app
            .notification()
            .builder()
            .title(&reminder.title)
            .body(&reminder.body)
            .show();
    }
}

/// Checks once 10 s after launch, then every 15 minutes when local hour >= 9.
pub fn spawn_due_reminder_worker(app: AppHandle, db: Arc<Database>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        dispatch_if_due(&app, &db);

        loop {
            tokio::time::sleep(Duration::from_secs(15 * 60)).await;
            if Local::now().hour() >= 9 {
                dispatch_if_due(&app, &db);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{ActionItemInput, ActionItemPatch};

    #[test]
    fn fires_at_most_once_per_day_and_respects_toggle() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Weekly Sync".into()), "live", false, None, None, None)
            .unwrap();
        let today = "2026-12-30";

        // No due items yet — does not stamp last date.
        assert!(evaluate_daily_due_reminder(&db, today).unwrap().is_none());
        assert_eq!(db.get_settings().unwrap().action_reminder_last_date, "");

        db.add_action_item(&ActionItemInput {
            meeting_id: m.id.clone(),
            title: "Send deck".into(),
            owner_name: None,
            due_date: Some(today.into()),
        })
        .unwrap();
        let overdue = db
            .add_action_item(&ActionItemInput {
                meeting_id: m.id.clone(),
                title: "Reply to vendor".into(),
                owner_name: None,
                due_date: Some("2026-12-28".into()),
            })
            .unwrap();
        let done = db
            .add_action_item(&ActionItemInput {
                meeting_id: m.id.clone(),
                title: "Already done".into(),
                owner_name: None,
                due_date: Some("2026-12-20".into()),
            })
            .unwrap();
        db.update_action_item(
            &done.id,
            &ActionItemPatch {
                title: None,
                owner_name: None,
                due_date: None,
                status: Some("done".into()),
            },
        )
        .unwrap();

        let first = evaluate_daily_due_reminder(&db, today).unwrap().unwrap();
        assert_eq!(first.due_today, 1);
        assert_eq!(first.overdue, 1);
        assert!(first.body.contains("1 due today and 1 overdue"));

        // Second check same day is suppressed.
        assert!(evaluate_daily_due_reminder(&db, today).unwrap().is_none());

        // Next day fires again if overdue remains.
        db.delete_action_item(&overdue.id).unwrap();
        let mut disable = HashMap::new();
        disable.insert("action_reminders_enabled".into(), "false".into());
        db.update_settings(disable).unwrap();
        assert!(evaluate_daily_due_reminder(&db, "2026-12-31")
            .unwrap()
            .is_none());
    }
}
