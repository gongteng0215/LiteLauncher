//! Persistent floating desktop widget host for LiteLauncher Air plugins (SDK v1.1).
//!
//! Allows plugins with the `window.float` permission to detach sticky notes or mini dashboards
//! onto the Windows desktop, with native opacity, always-on-top / desktop-bottom layering,
//! collapse/expand, and automatic restoration on startup.

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{
    db::{Database, PluginWidgetRecord},
    plugins::PluginManager,
};

pub const WIDGET_LABEL_PREFIX: &str = "widget-";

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
fn apply_win32_style(win: &WebviewWindow, opacity: f64, desktop_layer: bool, always_on_top: bool) {
    use windows::Win32::{
        Foundation::{COLORREF, HWND},
        UI::WindowsAndMessaging::{
            GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos,
            GWL_EXSTYLE, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, WS_EX_LAYERED,
        },
    };
    let Ok(hwnd_raw) = win.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd_raw.0);
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let clamped = opacity.clamp(0.35, 1.0);
        if clamped < 0.995 {
            if (ex & WS_EX_LAYERED.0 as i32) == 0 {
                SetWindowLongW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as i32);
            }
            let alpha = (clamped * 255.0).round().clamp(90.0, 255.0) as u8;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        } else if (ex & WS_EX_LAYERED.0 as i32) != 0 {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }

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
fn apply_win32_style(_win: &WebviewWindow, _opacity: f64, _desktop_layer: bool, _always_on_top: bool) {}

fn compute_default_position(app: &AppHandle, width: i32, existing_count: usize) -> (i32, i32) {
    if let Ok(Some(mon)) = app.primary_monitor() {
        let scale = mon.scale_factor();
        let wa = mon.work_area();
        let wa_x = (wa.position.x as f64 / scale).round() as i32;
        let wa_y = (wa.position.y as f64 / scale).round() as i32;
        let wa_w = (wa.size.width as f64 / scale).round() as i32;
        let offset = (existing_count as i32 % 6) * 28;
        let x = (wa_x + wa_w - width - 24 - offset).max(wa_x + 24);
        let y = wa_y + 42 + offset;
        return (x, y);
    }
    (960, 80)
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
        .unwrap_or(278);
    let height = params
        .get("height")
        .and_then(|v| v.as_i64())
        .map(|v| v.clamp(120, 920) as i32)
        .or_else(|| existing.as_ref().map(|e| e.height))
        .unwrap_or(340);

    let (default_x, default_y) = compute_default_position(app, width, existing_count);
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
        collapsed: params
            .get("collapsed")
            .and_then(|v| v.as_bool())
            .or_else(|| existing.as_ref().map(|e| e.collapsed))
            .unwrap_or(false),
        locked: params
            .get("locked")
            .and_then(|v| v.as_bool())
            .or_else(|| existing.as_ref().map(|e| e.locked))
            .unwrap_or(false),
        payload_json: params
            .get("payload")
            .map(|v| v.to_string())
            .or_else(|| existing.as_ref().map(|e| e.payload_json.clone()))
            .unwrap_or_else(|| "{}".to_string()),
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
    let eff_height = if rec.collapsed { 34 } else { rec.height };

    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.set_title(&rec.title);
        let _ = win.set_always_on_top(rec.always_on_top && !rec.desktop_layer);
        let _ = win.set_resizable(!rec.collapsed && !rec.locked);
        let _ = win.set_size(tauri::LogicalSize::new(rec.width as f64, eff_height as f64));
        apply_win32_style(&win, rec.opacity, rec.desktop_layer, rec.always_on_top);
        let _ = win.unminimize();
        let _ = win.show();
        if !rec.desktop_layer {
            let _ = win.set_focus();
        }
        return Ok(());
    }

    let url = format!(
        "index.html#/plugin-widget?widgetId={}",
        urlencoding::encode(&rec.widget_id)
    );
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title(&rec.title)
        .inner_size(rec.width as f64, eff_height as f64)
        .min_inner_size(220.0, 34.0)
        .position(rec.x as f64, rec.y as f64)
        .resizable(!rec.collapsed && !rec.locked)
        .decorations(false)
        .always_on_top(rec.always_on_top && !rec.desktop_layer)
        .skip_taskbar(true)
        .shadow(true)
        .focused(!rec.desktop_layer)
        .visible(true);

    let win = builder.build().map_err(|e| e.to_string())?;
    apply_win32_style(&win, rec.opacity, rec.desktop_layer, rec.always_on_top);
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

    db.widget_upsert(&rec).map_err(|e| e.to_string())?;

    let label = widget_window_label(&rec.widget_id);
    if let Some(win) = app.get_webview_window(&label) {
        let eff_height = if rec.collapsed { 34 } else { rec.height };
        let _ = win.set_title(&rec.title);
        let _ = win.set_always_on_top(rec.always_on_top && !rec.desktop_layer);
        let _ = win.set_resizable(!rec.collapsed && !rec.locked);
        let _ = win.set_size(tauri::LogicalSize::new(rec.width as f64, eff_height as f64));
        apply_win32_style(&win, rec.opacity, rec.desktop_layer, rec.always_on_top);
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
        Ok(p) => ((p.x as f64 / scale).round() as i32, (p.y as f64 / scale).round() as i32),
        Err(_) => (rec.x, rec.y),
    };
    let size = match win.inner_size() {
        Ok(s) => (
            (s.width as f64 / scale).round().clamp(240.0, 960.0) as i32,
            (s.height as f64 / scale).round().clamp(44.0, 1000.0) as i32,
        ),
        Err(_) => (rec.width, rec.height),
    };
    let next_height = if rec.collapsed { rec.height } else { size.1.max(140) };
    db.widget_update_bounds(&rec.widget_id, pos.0, pos.1, size.0, next_height);
}

pub fn restore_open_widgets(app: &AppHandle, db: &Database, plugins: &PluginManager) {
    for rec in db.widget_list_all_open() {
        if plugins.get_installed(&rec.plugin_id).is_some() {
            let _ = spawn_or_show_widget_window(app, &rec);
        }
    }
}
