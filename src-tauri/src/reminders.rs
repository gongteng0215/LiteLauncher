//! Background reminder scheduler and floating desktop alert window for LiteLauncher Air plugins.

use std::{sync::Arc, time::Duration};

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::db::{now_unix_ms, Database, PluginReminderRecord};

pub const REMINDER_WINDOW_LABEL: &str = "reminder-alert";

/// Starts a lightweight background thread that polls SQLite for due reminders
/// and surfaces the bottom-right alert popup even while the main launcher is hidden.
pub fn spawn_scheduler(app: AppHandle, db: Arc<Database>) {
    std::thread::spawn(move || {
        // Let startup settle before showing any missed reminders from sleep/reboot.
        std::thread::sleep(Duration::from_millis(1800));

        // First boot check: surface any unresolved fired alerts or missed reminders.
        let mut first_pass = true;
        loop {
            let now_ms = now_unix_ms();
            let due = db.reminder_list_due(now_ms);
            let mut should_show = false;
            let mut play_sound = false;

            if !due.is_empty() {
                for r in &due {
                    db.reminder_mark_fired(&r.id, now_ms);
                    if r.play_sound {
                        play_sound = true;
                    }
                }
                should_show = true;
            } else if first_pass {
                let existing = db.reminder_list_active_alerts();
                if !existing.is_empty() {
                    should_show = true;
                    play_sound = existing.iter().any(|r| r.play_sound);
                }
            }
            first_pass = false;

            if should_show {
                let _ = show_alert_window(&app, play_sound);
                let _ = app.emit(
                    "reminders:updated",
                    json!({ "playSound": play_sound, "timestamp": now_ms }),
                );
                let _ = app.emit("plugins:data-changed", json!({ "source": "reminders" }));
            }

            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

/// Immediately fire a one-off or test reminder and show the alert popup.
pub fn trigger_immediate_alert(
    app: &AppHandle,
    db: &Database,
    rec: PluginReminderRecord,
) -> Result<PluginReminderRecord, String> {
    let now_ms = now_unix_ms();
    let mut fired = rec;
    fired.status = "fired".to_string();
    fired.fired_at_ms = Some(now_ms);
    fired.snooze_until_ms = None;
    db.reminder_upsert(&fired).map_err(|e| e.to_string())?;
    show_alert_window(app, fired.play_sound)?;
    let _ = app.emit(
        "reminders:updated",
        json!({ "playSound": fired.play_sound, "timestamp": now_ms }),
    );
    let _ = app.emit(
        "plugins:data-changed",
        json!({ "pluginId": fired.plugin_id, "source": "reminders" }),
    );
    Ok(fired)
}

pub fn show_alert_window(app: &AppHandle, play_sound: bool) -> Result<(), String> {
    let width = 388.0;
    let height = 380.0;
    let (pos_x, pos_y) = compute_bottom_right_position(app, width, height);

    if let Some(win) = app.get_webview_window(REMINDER_WINDOW_LABEL) {
        let _ = win.set_position(tauri::LogicalPosition::new(pos_x, pos_y));
        let _ = win.set_always_on_top(true);
        let _ = win.unminimize();
        let _ = win.show();
        let _ = app.emit("reminders:updated", json!({ "playSound": play_sound }));
        return Ok(());
    }

    let builder = WebviewWindowBuilder::new(
        app,
        REMINDER_WINDOW_LABEL,
        WebviewUrl::App("index.html#/reminder-alert".into()),
    )
    .title("LiteLauncher Air 提醒")
    .inner_size(width, height)
    .position(pos_x, pos_y)
    .resizable(false)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(true)
    .focused(false)
    .visible(true);

    builder.build().map_err(|e| e.to_string())?;
    let _ = app.emit("reminders:updated", json!({ "playSound": play_sound }));
    Ok(())
}

pub fn hide_alert_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(REMINDER_WINDOW_LABEL) {
        let _ = win.hide();
    }
}

fn compute_bottom_right_position(app: &AppHandle, width: f64, height: f64) -> (f64, f64) {
    if let Ok(Some(mon)) = app.primary_monitor() {
        let scale = mon.scale_factor();
        let wa = mon.work_area();
        let wa_x = wa.position.x as f64 / scale;
        let wa_y = wa.position.y as f64 / scale;
        let wa_w = wa.size.width as f64 / scale;
        let wa_h = wa.size.height as f64 / scale;
        let x = (wa_x + wa_w - width - 18.0).max(wa_x + 12.0);
        let y = (wa_y + wa_h - height - 18.0).max(wa_y + 12.0);
        return (x, y);
    }
    (960.0, 520.0)
}
