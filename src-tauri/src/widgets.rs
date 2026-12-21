//! Persistent floating desktop widget host for LiteLauncher Air plugins (SDK v1.1+).
//!
//! Allows plugins with the `window.float` permission to detach sticky notes or mini dashboards
//! onto the Windows desktop, with transparent rounded chrome, bottom-right docking,
//! atomic bottom-anchored expand/collapse, always-on-top / desktop-bottom layering,
//! and automatic restoration on startup.

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{
    db::{Database, PluginWidgetRecord},
    plugins::PluginManager,
};

pub const WIDGET_LABEL_PREFIX: &str = "widget-";
pub const DEFAULT_COLLAPSED_HEIGHT: i32 = 66;

pub fn widget_window_label(widget_id: &str) -> String {
    let mut slug = String::with_capacity(widget_id.len().min(48));
    for ch in widget_id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            slug.push(ch);
        } else {
            slug.push('_');
        }
        if slug.len() >= 48 {
            break;
        }
    }
    if slug.is_empty() {
        slug.push_str("default");
    }
    format!("{}{}", WIDGET_LABEL_PREFIX, slug)
}

pub fn is_widget_label(label: &str) -> bool {
    label.starts_with(WIDGET_LABEL_PREFIX)
}

#[cfg(windows)]
fn apply_win32_style(win: &WebviewWindow, desktop_layer: bool, always_on_top: bool) {
    use std::mem::size_of;
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
        UI::WindowsAndMessaging::{
            SetWindowPos, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE,
        },
    };
    let Ok(hwnd_raw) = win.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd_raw.0);
    unsafe {
        // Disable Windows 11 DWM resize/show fade transitions so CSS hover animations feel crisp.
        let disable: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &disable as *const i32 as *const _,
            size_of::<i32>() as u32,
        );

        let z_insert = if desktop_layer {
            HWND_BOTTOM
        } else if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            Some(z_insert),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

#[cfg(not(windows))]
fn apply_win32_style(_win: &WebviewWindow, _desktop_layer: bool, _always_on_top: bool) {}

/// Atomically moves and resizes a widget window in a single Win32 `SetWindowPos` call
/// so bottom-anchored expand/collapse has zero two-step jump flicker.
#[cfg(windows)]
fn set_bounds_atomic(win: &WebviewWindow, x: i32, y: i32, width: i32, height: i32) {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let px_x = (x as f64 * scale).round() as i32;
    let px_y = (y as f64 * scale).round() as i32;
    let px_w = (width as f64 * scale).round().max(1.0) as i32;
    let px_h = (height as f64 * scale).round().max(1.0) as i32;
    if let Ok(hwnd_raw) = win.hwnd() {
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd_raw.0),
                None,
                px_x,
                px_y,
                px_w,
                px_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
fn set_bounds_atomic(win: &WebviewWindow, x: i32, y: i32, width: i32, height: i32) {
    let _ = win.set_position(tauri::LogicalPosition::new(x as f64, y as f64));
    let _ = win.set_size(tauri::LogicalSize::new(width as f64, height as f64));
}

fn work_area_logical(app: &AppHandle) -> (i32, i32, i32, i32) {
    if let Ok(Some(mon)) = app.primary_monitor() {
        let scale = mon.scale_factor();
        let wa = mon.work_area();
        return (
            (wa.position.x as f64 / scale).round() as i32,
            (wa.position.y as f64 / scale).round() as i32,
            (wa.size.width as f64 / scale).round() as i32,
            (wa.size.height as f64 / scale).round() as i32,
        );
    }
    (0, 0, 1440, 860)
}

/// Default position: docked cleanly in the bottom-right corner above the Windows taskbar.
fn compute_bottom_right_position(
    app: &AppHandle,
    width: i32,
    eff_height: i32,
    existing_count: usize,
) -> (i32, i32) {
    let (wa_x, wa_y, wa_w, wa_h) = work_area_logical(app);
    let offset = (existing_count as i32 % 5) * 22;
    let x = (wa_x + wa_w - width - 14 - offset).max(wa_x + 12);
    let y = (wa_y + wa_h - eff_height - 14 - offset).max(wa_y + 12);
    (x, y)
}

fn collapsed_height_from_payload(payload_json: &str) -> i32 {
    serde_json::from_str::<Value>(payload_json)
        .ok()
        .and_then(|v| v.get("collapsedHeight").and_then(|h| h.as_i64()))
        .map(|h| h.clamp(36, 120) as i32)
        .unwrap_or(DEFAULT_COLLAPSED_HEIGHT)
}

pub fn open_widget(
    app: &AppHandle,
    db: &Database,
    plugin_id: &str,
    params: &Value,
) -> Result<PluginWidgetRecord, String> {
    let widget_id = params
        .get("widgetId")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or("missing 'widgetId'")?
        .to_string();

    let existing = db.widget_get(&widget_id);
    let existing_count = db.widget_list_for_plugin(plugin_id).len();

    let width = params
        .get("width")
        .and_then(|v| v.as_i64())
        .map(|v| v.clamp(220, 880) as i32)
        .or_else(|| existing.as_ref().map(|e| e.width))
        .unwrap_or(308);
    let height = params
        .get("height")
        .and_then(|v| v.as_i64())
        .map(|v| v.clamp(120, 920) as i32)
        .or_else(|| existing.as_ref().map(|e| e.height))
        .unwrap_or(434);
    let collapsed = params
        .get("collapsed")
        .and_then(|v| v.as_bool())
        .or_else(|| existing.as_ref().map(|e| e.collapsed))
        .unwrap_or(false);
    let payload_json = params
        .get("payload")
        .map(|v| v.to_string())
        .or_else(|| existing.as_ref().map(|e| e.payload_json.clone()))
        .unwrap_or_else(|| "{}".to_string());
    let eff_height = if collapsed {
        collapsed_height_from_payload(&payload_json)
    } else {
        height
    };

    let (default_x, default_y) = compute_bottom_right_position(app, width, eff_height, existing_count);
    let x = params
        .get("x")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32)
        .or_else(|| existing.as_ref().map(|e| e.x))
        .unwrap_or(default_x);
    let y = params
        .get("y")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32)
        .or_else(|| existing.as_ref().map(|e| e.y))
        .unwrap_or(default_y);

    let rec = PluginWidgetRecord {
        widget_id: widget_id.clone(),
        plugin_id: plugin_id.to_string(),
        entry: params
            .get("entry")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| existing.as_ref().map(|e| e.entry.clone()))
            .unwrap_or_else(|| "sticky.html".to_string()),
        title: params
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| existing.as_ref().map(|e| e.title.clone()))
            .unwrap_or_else(|| "便利贴".to_string()),
        x,
        y,
        width,
        height,
        always_on_top: params
            .get("alwaysOnTop")
            .and_then(|v| v.as_bool())
            .or_else(|| existing.as_ref().map(|e| e.always_on_top))
            .unwrap_or(true),
        desktop_layer: params
            .get("desktopLayer")
            .and_then(|v| v.as_bool())
            .or_else(|| existing.as_ref().map(|e| e.desktop_layer))
            .unwrap_or(false),
        opacity: params
            .get("opacity")
            .and_then(|v| v.as_f64())
            .map(|v| v.clamp(0.4, 1.0))
            .or_else(|| existing.as_ref().map(|e| e.opacity))
            .unwrap_or(0.96),
        collapsed,
        locked: params
            .get("locked")
            .and_then(|v| v.as_bool())
            .or_else(|| existing.as_ref().map(|e| e.locked))
            .unwrap_or(false),
        payload_json,
        is_open: true,
        updated_at: 0,
    };

    db.widget_upsert(&rec).map_err(|e| e.to_string())?;
    spawn_or_show_widget_window(app, &rec)?;
    let _ = app.emit("widgets:updated", &rec);
    Ok(rec)
}

pub fn spawn_or_show_widget_window(
    app: &AppHandle,
    rec: &PluginWidgetRecord,
) -> Result<(), String> {
    let label = widget_window_label(&rec.widget_id);
    let eff_height = if rec.collapsed {
        collapsed_height_from_payload(&rec.payload_json)
    } else {
        rec.height
    };

    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.set_title(&rec.title);
        let _ = win.set_always_on_top(rec.always_on_top && !rec.desktop_layer);
        let _ = win.set_resizable(!rec.collapsed && !rec.locked);
        set_bounds_atomic(&win, rec.x, rec.y, rec.width, eff_height);
        apply_win32_style(&win, rec.desktop_layer, rec.always_on_top);
        let _ = win.unminimize();
        let _ = win.show();
        return Ok(());
    }

    let url = format!(
        "index.html#/plugin-widget?widgetId={}",
        urlencoding::encode(&rec.widget_id)
    );
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title(&rec.title)
        .inner_size(rec.width as f64, eff_height as f64)
        .min_inner_size(220.0, 36.0)
        .position(rec.x as f64, rec.y as f64)
        .resizable(!rec.collapsed && !rec.locked)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(rec.always_on_top && !rec.desktop_layer)
        .skip_taskbar(true)
        .focused(false)
        .visible(true);

    let win = builder.build().map_err(|e| e.to_string())?;
    apply_win32_style(&win, rec.desktop_layer, rec.always_on_top);
    Ok(())
}

pub fn update_widget(
    app: &AppHandle,
    db: &Database,
    widget_id: &str,
    patch: &Value,
) -> Result<PluginWidgetRecord, String> {
    let mut rec = db
        .widget_get(widget_id)
        .ok_or_else(|| format!("Widget not found: {}", widget_id))?;

    let prev_collapsed = rec.collapsed;
    let prev_collapsed_h = collapsed_height_from_payload(&rec.payload_json);
    let prev_eff_h = if prev_collapsed {
        prev_collapsed_h
    } else {
        rec.height
    };

    if let Some(v) = patch.get("title").and_then(|v| v.as_str()) {
        rec.title = v.to_string();
    }
    if let Some(v) = patch.get("alwaysOnTop").and_then(|v| v.as_bool()) {
        rec.always_on_top = v;
        if v {
            rec.desktop_layer = false;
        }
    }
    if let Some(v) = patch.get("desktopLayer").and_then(|v| v.as_bool()) {
        rec.desktop_layer = v;
        if v {
            rec.always_on_top = false;
        }
    }
    if let Some(v) = patch.get("opacity").and_then(|v| v.as_f64()) {
        rec.opacity = v.clamp(0.4, 1.0);
    }
    if let Some(v) = patch.get("collapsed").and_then(|v| v.as_bool()) {
        rec.collapsed = v;
    }
    if let Some(v) = patch.get("locked").and_then(|v| v.as_bool()) {
        rec.locked = v;
    }
    if let Some(v) = patch.get("width").and_then(|v| v.as_i64()) {
        rec.width = v.clamp(220, 880) as i32;
    }
    if let Some(v) = patch.get("height").and_then(|v| v.as_i64()) {
        rec.height = v.clamp(120, 920) as i32;
    }
    if let Some(v) = patch.get("payload") {
        rec.payload_json = v.to_string();
    }

    let collapsed_h = patch
        .get("collapsedHeight")
        .and_then(|v| v.as_i64())
        .map(|h| h.clamp(36, 120) as i32)
        .unwrap_or_else(|| collapsed_height_from_payload(&rec.payload_json));

    let next_eff_h = if rec.collapsed {
        collapsed_h
    } else {
        rec.height
    };

    let snap_br = patch
        .get("snapBottomRight")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let anchor_bottom = patch
        .get("anchorBottom")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let label = widget_window_label(&rec.widget_id);
    if snap_br {
        let (bx, by) = compute_bottom_right_position(app, rec.width, next_eff_h, 0);
        rec.x = bx;
        rec.y = by;
    } else if anchor_bottom && next_eff_h != prev_eff_h {
        let (wa_x, wa_y, wa_w, wa_h) = work_area_logical(app);
        let (cur_x, cur_y, cur_h) = if let Some(win) = app.get_webview_window(&label) {
            let scale = win.scale_factor().unwrap_or(1.0);
            let pos = win
                .outer_position()
                .map(|p| {
                    (
                        (p.x as f64 / scale).round() as i32,
                        (p.y as f64 / scale).round() as i32,
                    )
                })
                .unwrap_or((rec.x, rec.y));
            let h = win
                .inner_size()
                .map(|s| (s.height as f64 / scale).round() as i32)
                .unwrap_or(prev_eff_h);
            (pos.0, pos.1, h)
        } else {
            (rec.x, rec.y, prev_eff_h)
        };
        let bottom = cur_y + cur_h;
        let new_y = (bottom - next_eff_h).clamp(wa_y + 8, (wa_y + wa_h - next_eff_h - 6).max(wa_y + 8));
        let new_x = cur_x.clamp(wa_x + 4, (wa_x + wa_w - rec.width - 4).max(wa_x + 4));
        rec.x = new_x;
        rec.y = new_y;
    } else {
        if let Some(v) = patch.get("x").and_then(|v| v.as_i64()) {
            rec.x = v as i32;
        }
        if let Some(v) = patch.get("y").and_then(|v| v.as_i64()) {
            rec.y = v as i32;
        }
    }

    db.widget_upsert(&rec).map_err(|e| e.to_string())?;

    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.set_title(&rec.title);
        let _ = win.set_always_on_top(rec.always_on_top && !rec.desktop_layer);
        let _ = win.set_resizable(!rec.collapsed && !rec.locked);
        if snap_br || next_eff_h != prev_eff_h || patch.get("width").is_some() || patch.get("x").is_some() || patch.get("y").is_some() {
            set_bounds_atomic(&win, rec.x, rec.y, rec.width, next_eff_h);
        }
        apply_win32_style(&win, rec.desktop_layer, rec.always_on_top);
    }

    let _ = app.emit("widgets:updated", &rec);
    Ok(rec)
}

pub fn close_widget(app: &AppHandle, db: &Database, widget_id: &str) -> Result<(), String> {
    db.widget_set_open(widget_id, false);
    let label = widget_window_label(widget_id);
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.close();
    }
    let _ = app.emit("widgets:closed", json!({ "widgetId": widget_id }));
    Ok(())
}

pub fn close_plugin_widgets(app: &AppHandle, db: &Database, plugin_id: &str) {
    for w in db.widget_list_for_plugin(plugin_id) {
        let label = widget_window_label(&w.widget_id);
        if let Some(win) = app.get_webview_window(&label) {
            let _ = win.close();
        }
    }
}

pub fn persist_window_bounds(db: &Database, win: &WebviewWindow) {
    let label = win.label();
    if !is_widget_label(label) {
        return;
    }
    let open_widgets = db.widget_list_all_open();
    let Some(rec) = open_widgets
        .into_iter()
        .find(|w| widget_window_label(&w.widget_id) == label)
    else {
        return;
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let pos = match win.outer_position() {
        Ok(p) => (
            (p.x as f64 / scale).round() as i32,
            (p.y as f64 / scale).round() as i32,
        ),
        Err(_) => (rec.x, rec.y),
    };
    let size = match win.inner_size() {
        Ok(s) => (
            (s.width as f64 / scale).round().clamp(220.0, 960.0) as i32,
            (s.height as f64 / scale).round().clamp(36.0, 1000.0) as i32,
        ),
        Err(_) => (rec.width, rec.height),
    };
    // Preserve expanded height in DB when the window is currently collapsed into its compact dock pill.
    let next_height = if rec.collapsed {
        rec.height
    } else {
        size.1.max(140)
    };
    db.widget_update_bounds(&rec.widget_id, pos.0, pos.1, size.0, next_height);
}

pub fn restore_open_widgets(app: &AppHandle, db: &Database, plugins: &PluginManager) {
    for rec in db.widget_list_all_open() {
        if plugins.get_installed(&rec.plugin_id).is_some() {
            let _ = spawn_or_show_widget_window(app, &rec);
        }
    }
}
