use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::AppState;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

pub const CALL_PILL_LABEL: &str = "call-pill";
pub const PILL_WIDTH: f64 = 360.0;
pub const PILL_HEIGHT_COMPACT: f64 = 58.0;
pub const PILL_HEIGHT_EXPANDED: f64 = 122.0;

/// Determines whether the floating Mini Call Pill should be shown for the given
/// mode and runtime window/recording state.
pub fn should_pill_be_visible(
    mode: &str,
    is_recording: bool,
    main_focused: bool,
    manual_open: bool,
) -> bool {
    if !is_recording {
        return false;
    }
    if manual_open {
        return true;
    }
    match mode {
        "always_recording" => true,
        "manual" => false,
        _ => !main_focused,
    }
}

/// Computes the default bottom-center physical position for the pill inside a
/// monitor work area `(work_x, work_y, work_w, work_h)`.
pub fn compute_default_pill_position(
    work_x: i32,
    work_y: i32,
    work_w: u32,
    work_h: u32,
    scale: f64,
) -> (i32, i32) {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let pill_w = (PILL_WIDTH * s).round() as i32;
    let pill_h = (PILL_HEIGHT_COMPACT * s).round() as i32;
    let bottom_margin = (28.0 * s).round() as i32;

    let x = work_x + ((work_w as i32 - pill_w) / 2).max(0);
    let y = work_y + (work_h as i32 - pill_h - bottom_margin).max(0);
    (x, y)
}

/// Checks whether a saved top-left pill position falls safely inside any
/// currently attached monitor rectangle `(x, y, width, height)`.
pub fn is_saved_position_on_any_monitor(x: i32, y: i32, monitors: &[(i32, i32, u32, u32)]) -> bool {
    monitors.iter().any(|&(mx, my, mw, mh)| {
        let max_x = mx.saturating_add(mw as i32).saturating_sub(40);
        let max_y = my.saturating_add(mh as i32).saturating_sub(24);
        x >= mx && x <= max_x && y >= my && y <= max_y
    })
}

fn ensure_call_pill_window(app: &AppHandle, db: &Arc<Database>) -> tauri::Result<WebviewWindow> {
    if let Some(existing) = app.get_webview_window(CALL_PILL_LABEL) {
        return Ok(existing);
    }

    let settings = db.get_settings().ok();
    let saved_coords = settings.as_ref().and_then(|s| {
        let x = s.mini_pill_x.trim().parse::<i32>().ok()?;
        let y = s.mini_pill_y.trim().parse::<i32>().ok()?;
        Some((x, y))
    });

    let win = WebviewWindowBuilder::new(
        app,
        CALL_PILL_LABEL,
        WebviewUrl::App("index.html?window=call-pill".into()),
    )
    .title("Folio Call Pill")
    .inner_size(PILL_WIDTH, PILL_HEIGHT_COMPACT)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .visible_on_all_workspaces(true)
    .skip_taskbar(true)
    .focusable(false)
    .visible(false)
    .build()?;

    let target_pos = resolve_initial_position(app, saved_coords);
    if let Some((x, y)) = target_pos {
        let _ = win.set_position(PhysicalPosition::new(x, y));
    }

    let app_handle = app.clone();
    let db_clone = db.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Moved(pos) => {
            if let Some(pill) = app_handle.get_webview_window(CALL_PILL_LABEL) {
                if !pill.is_visible().unwrap_or(false) {
                    return;
                }
            }
            let x = pos.x;
            let y = pos.y;
            let db_bg = db_clone.clone();
            tauri::async_runtime::spawn(async move {
                let _ = tokio::task::spawn_blocking(move || {
                    let mut patch = HashMap::new();
                    patch.insert("mini_pill_x".to_string(), x.to_string());
                    patch.insert("mini_pill_y".to_string(), y.to_string());
                    let _ = db_bg.update_settings(patch);
                })
                .await;
            });
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let state = app_handle.state::<AppState>();
            state.pill_manual_open.store(false, Ordering::SeqCst);
            if let Some(pill) = app_handle.get_webview_window(CALL_PILL_LABEL) {
                let _ = pill.set_focusable(false);
                let _ = pill.hide();
            }
        }
        _ => {}
    });

    Ok(win)
}

fn resolve_initial_position(app: &AppHandle, saved: Option<(i32, i32)>) -> Option<(i32, i32)> {
    let monitors: Vec<(i32, i32, u32, u32)> = app
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let pos = m.position();
            let size = m.size();
            (pos.x, pos.y, size.width, size.height)
        })
        .collect();

    if let Some((sx, sy)) = saved {
        if monitors.is_empty() || is_saved_position_on_any_monitor(sx, sy, &monitors) {
            return Some((sx, sy));
        }
    }

    let primary = app.primary_monitor().ok().flatten()?;
    let area = primary.work_area();
    Some(compute_default_pill_position(
        area.position.x,
        area.position.y,
        area.size.width,
        area.size.height,
        primary.scale_factor(),
    ))
}

/// Synchronizes Mini Call Pill visibility against current recording state,
/// main window focus state, manual open state, and user preference.
pub fn sync_call_pill_visibility(app: &AppHandle) {
    let state = app.state::<AppState>();
    let is_recording = state.is_recording.load(Ordering::SeqCst);
    if !is_recording {
        state.pill_manual_open.store(false, Ordering::SeqCst);
    }
    let main_focused = state.main_window_focused.load(Ordering::SeqCst);
    let manual_open = state.pill_manual_open.load(Ordering::SeqCst);
    let mode = state
        .db
        .get_settings()
        .map(|s| s.mini_pill_mode)
        .unwrap_or_else(|_| "auto_unfocused".into());

    let should_show = should_pill_be_visible(&mode, is_recording, main_focused, manual_open);

    if should_show {
        if let Ok(win) = ensure_call_pill_window(app, &state.db) {
            let _ = win.set_always_on_top(true);
            let _ = win.set_visible_on_all_workspaces(true);
            let _ = win.set_focusable(false);
            let _ = win.show();
        }
    } else if let Some(win) = app.get_webview_window(CALL_PILL_LABEL) {
        let _ = win.set_size(LogicalSize::new(PILL_WIDTH, PILL_HEIGHT_COMPACT));
        let _ = win.set_focusable(false);
        let _ = win.hide();
    }
}

/// Hides the Mini Call Pill immediately (used during quit or shutdown).
pub fn hide_call_pill(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(CALL_PILL_LABEL) {
        let _ = win.set_size(LogicalSize::new(PILL_WIDTH, PILL_HEIGHT_COMPACT));
        let _ = win.set_focusable(false);
        let _ = win.hide();
    }
}

/// Resizes the Mini Call Pill between compact controls and expanded Quick Jot
/// mode, shifting vertical position upward when expanding so the bottom edge
/// stays anchored on screen.
pub fn set_pill_expanded(app: &AppHandle, expanded: bool) -> AppResult<()> {
    let win = app
        .get_webview_window(CALL_PILL_LABEL)
        .ok_or_else(|| AppError::NotFound("Mini call pill window is not active.".into()))?;

    let scale = win.scale_factor().unwrap_or(1.0);
    let delta_phys = ((PILL_HEIGHT_EXPANDED - PILL_HEIGHT_COMPACT) * scale).round() as i32;
    let cur_pos = win.outer_position().ok();
    let cur_height_phys = win.inner_size().map(|s| s.height as i32).unwrap_or(0);
    let expanded_phys = (PILL_HEIGHT_EXPANDED * scale).round() as i32;
    let compact_phys = (PILL_HEIGHT_COMPACT * scale).round() as i32;

    let is_currently_expanded = cur_height_phys > (compact_phys + expanded_phys) / 2;

    let target_h = if expanded {
        PILL_HEIGHT_EXPANDED
    } else {
        PILL_HEIGHT_COMPACT
    };

    if expanded && !is_currently_expanded {
        if let Some(pos) = cur_pos {
            let _ = win.set_position(PhysicalPosition::new(pos.x, (pos.y - delta_phys).max(0)));
        }
    } else if !expanded && is_currently_expanded {
        if let Some(pos) = cur_pos {
            let _ = win.set_position(PhysicalPosition::new(pos.x, pos.y + delta_phys));
        }
    }

    win.set_size(LogicalSize::new(PILL_WIDTH, target_h))
        .map_err(|e| AppError::InvalidState(e.to_string()))?;
    let _ = win.set_focusable(expanded);
    if expanded {
        let _ = win.set_focus();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_matrix_respects_mode_focus_and_recording_state() {
        assert!(!should_pill_be_visible(
            "auto_unfocused",
            false,
            false,
            false
        ));
        assert!(!should_pill_be_visible(
            "always_recording",
            false,
            false,
            true
        ));
        assert!(!should_pill_be_visible("auto_unfocused", true, true, false));
        assert!(should_pill_be_visible("auto_unfocused", true, false, false));
        assert!(should_pill_be_visible("auto_unfocused", true, true, true));
        assert!(should_pill_be_visible(
            "always_recording",
            true,
            true,
            false
        ));
        assert!(!should_pill_be_visible("manual", true, false, false));
        assert!(should_pill_be_visible("manual", true, false, true));
    }

    #[test]
    fn default_position_centers_horizontally_above_bottom_edge() {
        let (x, y) = compute_default_pill_position(0, 0, 1920, 1080, 1.0);
        assert_eq!(x, 780);
        assert_eq!(y, 994);

        let (hx, hy) = compute_default_pill_position(1920, 0, 2560, 1440, 2.0);
        assert_eq!(hx, 1920 + (2560 - 720) / 2);
        assert_eq!(hy, 1440 - 116 - 56);
    }

    #[test]
    fn checks_saved_position_against_attached_monitors() {
        let monitors = vec![(0, 0, 1920, 1080), (1920, 0, 1440, 900)];
        assert!(is_saved_position_on_any_monitor(500, 900, &monitors));
        assert!(is_saved_position_on_any_monitor(2100, 500, &monitors));
        assert!(!is_saved_position_on_any_monitor(5000, 500, &monitors));
        assert!(!is_saved_position_on_any_monitor(-200, 100, &monitors));
    }
}
