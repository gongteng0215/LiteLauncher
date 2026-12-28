//! Persistent floating desktop widget host for LiteLauncher Air plugins (SDK v1.1+).
//!
//! Allows plugins with the `window.float` permission to detach sticky notes or mini dashboards
//! onto the Windows desktop, with transparent rounded chrome, bottom-right docking,
//! atomic bottom-anchored expand/collapse, always-on-top / desktop-bottom layering,
//! and automatic restoration on startup.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, OnceLock},
};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{
    db::{Database, PluginWidgetRecord},
    plugins::PluginManager,
};

fn hidden_by_fullscreen() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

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
/// using physical virtual-desktop coordinates `(px_x, px_y)` and physical size `(px_w, px_h)`.
#[cfg(windows)]
fn set_bounds_physical(win: &WebviewWindow, px_x: i32, px_y: i32, px_w: i32, px_h: i32) {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
    };
    if let Ok(hwnd_raw) = win.hwnd() {
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd_raw.0),
                None,
                px_x,
                px_y,
                px_w.max(1),
                px_h.max(1),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
fn set_bounds_physical(win: &WebviewWindow, px_x: i32, px_y: i32, px_w: i32, px_h: i32) {
    let _ = win.set_position(tauri::PhysicalPosition::new(px_x, px_y));
    let _ = win.set_size(tauri::PhysicalSize::new(px_w.max(1) as u32, px_h.max(1) as u32));
}

#[derive(Clone, Copy)]
struct MonitorMetrics {
    wa_x: i32,
    wa_y: i32,
    wa_w: i32,
    wa_h: i32,
    scale: f64,
}

impl MonitorMetrics {
    fn from_tauri(mon: &tauri::Monitor) -> Self {
        let wa = mon.work_area();
        Self {
            wa_x: wa.position.x,
            wa_y: wa.position.y,
            wa_w: wa.size.width as i32,
            wa_h: wa.size.height as i32,
            scale: mon.scale_factor().max(0.5),
        }
    }

    fn contains_point(&self, px_x: i32, px_y: i32) -> bool {
        px_x >= self.wa_x - 32
            && px_x < self.wa_x + self.wa_w + 32
            && px_y >= self.wa_y - 32
            && px_y < self.wa_y + self.wa_h + 120
    }
}

fn primary_monitor_metrics(app: &AppHandle) -> MonitorMetrics {
    if let Ok(Some(mon)) = app.primary_monitor() {
        return MonitorMetrics::from_tauri(&mon);
    }
    MonitorMetrics {
        wa_x: 0,
        wa_y: 0,
        wa_w: 1920,
        wa_h: 1040,
        scale: 1.0,
    }
}

fn monitor_metrics_for_window(app: &AppHandle, win: &WebviewWindow) -> MonitorMetrics {
    if let Ok(Some(mon)) = win.current_monitor() {
        return MonitorMetrics::from_tauri(&mon);
    }
    if let Ok(pos) = win.outer_position() {
        if let Some(m) = monitor_metrics_for_point(app, pos.x, pos.y) {
            return m;
        }
    }
    primary_monitor_metrics(app)
}

fn monitor_metrics_for_point(app: &AppHandle, px_x: i32, px_y: i32) -> Option<MonitorMetrics> {
    let monitors = app.available_monitors().ok()?;
    for mon in &monitors {
        let pos = mon.position();
        let sz = mon.size();
        if px_x >= pos.x
            && px_x < pos.x + sz.width as i32
            && px_y >= pos.y
            && px_y < pos.y + sz.height as i32
        {
            return Some(MonitorMetrics::from_tauri(mon));
        }
    }
    for mon in &monitors {
        let m = MonitorMetrics::from_tauri(mon);
        if m.contains_point(px_x, px_y) {
            return Some(m);
        }
    }
    None
}

/// Default position in physical virtual-desktop pixels: bottom-right corner of the given monitor.
fn compute_bottom_right_physical(
    mon: MonitorMetrics,
    logical_w: i32,
    logical_h: i32,
    existing_count: usize,
) -> (i32, i32) {
    let px_w = (logical_w as f64 * mon.scale).round() as i32;
    let px_h = (logical_h as f64 * mon.scale).round() as i32;
    let margin = (14.0 * mon.scale).round() as i32;
    let offset = ((existing_count as i32 % 5) as f64 * 22.0 * mon.scale).round() as i32;
    let x = (mon.wa_x + mon.wa_w - px_w - margin - offset).max(mon.wa_x + 8);
    let y = (mon.wa_y + mon.wa_h - px_h - margin - offset).max(mon.wa_y + 8);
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

    let primary = primary_monitor_metrics(app);
    let (default_x, default_y) =
        compute_bottom_right_physical(primary, width, eff_height, existing_count);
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

    let (mon, target_x, target_y) = match monitor_metrics_for_point(app, rec.x, rec.y) {
        Some(m) => (m, rec.x, rec.y),
        None => {
            let p = primary_monitor_metrics(app);
            let (bx, by) = compute_bottom_right_physical(p, rec.width, eff_height, 0);
            (p, bx, by)
        }
    };
    let px_w = (rec.width as f64 * mon.scale).round() as i32;
    let px_h = (eff_height as f64 * mon.scale).round() as i32;

    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.set_title(&rec.title);
        let _ = win.set_always_on_top(rec.always_on_top && !rec.desktop_layer);
        let _ = win.set_resizable(!rec.collapsed && !rec.locked);
        set_bounds_physical(&win, target_x, target_y, px_w, px_h);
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
        .resizable(!rec.collapsed && !rec.locked)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(rec.always_on_top && !rec.desktop_layer)
        .skip_taskbar(true)
        .focused(false)
        .visible(false);

    let win = builder.build().map_err(|e| e.to_string())?;
    set_bounds_physical(&win, target_x, target_y, px_w, px_h);
    // Re-apply after initial placement in case the target monitor has a different DPI scale.
    let actual_mon = monitor_metrics_for_window(app, &win);
    let actual_w = (rec.width as f64 * actual_mon.scale).round() as i32;
    let actual_h = (eff_height as f64 * actual_mon.scale).round() as i32;
    set_bounds_physical(&win, target_x, target_y, actual_w, actual_h);
    apply_win32_style(&win, rec.desktop_layer, rec.always_on_top);
    let _ = win.show();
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
    let active_win = app.get_webview_window(&label);
    let mon = active_win
        .as_ref()
        .map(|w| monitor_metrics_for_window(app, w))
        .or_else(|| monitor_metrics_for_point(app, rec.x, rec.y))
        .unwrap_or_else(|| primary_monitor_metrics(app));
    let next_px_w = (rec.width as f64 * mon.scale).round() as i32;
    let next_px_h = (next_eff_h as f64 * mon.scale).round() as i32;

    if snap_br {
        let (bx, by) = compute_bottom_right_physical(mon, rec.width, next_eff_h, 0);
        rec.x = bx;
        rec.y = by;
    } else if anchor_bottom && next_eff_h != prev_eff_h {
        let (cur_x, cur_y, cur_px_h) = if let Some(ref win) = active_win {
            let pos = win
                .outer_position()
                .map(|p| (p.x, p.y))
                .unwrap_or((rec.x, rec.y));
            let h = win
                .inner_size()
                .map(|s| s.height as i32)
                .unwrap_or_else(|_| (prev_eff_h as f64 * mon.scale).round() as i32);
            (pos.0, pos.1, h)
        } else {
            (rec.x, rec.y, (prev_eff_h as f64 * mon.scale).round() as i32)
        };
        let pad_x = (4.0 * mon.scale).round() as i32;
        let pad_y = (6.0 * mon.scale).round() as i32;
        let bottom = cur_y + cur_px_h;
        let new_y = (bottom - next_px_h)
            .clamp(mon.wa_y + pad_y, (mon.wa_y + mon.wa_h - next_px_h - pad_y).max(mon.wa_y + pad_y));
        let new_x = cur_x
            .clamp(mon.wa_x + pad_x, (mon.wa_x + mon.wa_w - next_px_w - pad_x).max(mon.wa_x + pad_x));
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

    if let Some(win) = active_win {
        let _ = win.set_title(&rec.title);
        let _ = win.set_always_on_top(rec.always_on_top && !rec.desktop_layer);
        let _ = win.set_resizable(!rec.collapsed && !rec.locked);
        if snap_br
            || next_eff_h != prev_eff_h
            || patch.get("width").is_some()
            || patch.get("x").is_some()
            || patch.get("y").is_some()
        {
            set_bounds_physical(&win, rec.x, rec.y, next_px_w, next_px_h);
        }
        apply_win32_style(&win, rec.desktop_layer, rec.always_on_top);
    }

    let _ = app.emit("widgets:updated", &rec);
    Ok(rec)
}

pub fn close_widget(app: &AppHandle, db: &Database, widget_id: &str) -> Result<(), String> {
    db.widget_set_open(widget_id, false);
    let label = widget_window_label(widget_id);
    if let Ok(mut set) = hidden_by_fullscreen().lock() {
        set.remove(&label);
    }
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
    if !win.is_visible().unwrap_or(false) {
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
        Ok(p) => (p.x, p.y),
        Err(_) => (rec.x, rec.y),
    };
    // Never overwrite logical width/height while collapsed, locked, or non-resizable!
    // Otherwise dragging across monitors with different DPI scales (e.g. 100% -> 150%) divides
    // the pre-WM_DPICHANGED physical width by the new scale and shrinks the widget to 220px.
    if rec.collapsed || rec.locked || !win.is_resizable().unwrap_or(false) {
        db.widget_update_bounds(&rec.widget_id, pos.0, pos.1, rec.width, rec.height);
        return;
    }
    let size = match win.inner_size() {
        Ok(s) => (
            (s.width as f64 / scale).round().clamp(260.0, 960.0) as i32,
            (s.height as f64 / scale).round().clamp(140.0, 1000.0) as i32,
        ),
        Err(_) => (rec.width, rec.height),
    };
    db.widget_update_bounds(&rec.widget_id, pos.0, pos.1, size.0, size.1);
}

pub fn restore_open_widgets(app: &AppHandle, db: &Database, plugins: &PluginManager) {
    for rec in db.widget_list_all_open() {
        if plugins.get_installed(&rec.plugin_id).is_some() {
            let _ = spawn_or_show_widget_window(app, &rec);
        }
    }
}

/// Background watcher that automatically hides floating widgets while any fullscreen
/// application/video/game is covering the same monitor, and seamlessly restores them
/// (without stealing focus) once fullscreen exits.
pub fn spawn_fullscreen_watcher(app: AppHandle, db: Arc<Database>) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(450));
            sync_widgets_fullscreen_visibility(&app, &db);
        }
    });
    #[cfg(not(windows))]
    {
        let _ = (app, db);
    }
}

#[cfg(windows)]
fn sync_widgets_fullscreen_visibility(app: &AppHandle, db: &Database) {
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST},
        UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE},
    };

    let widget_windows: Vec<(String, WebviewWindow)> = app
        .webview_windows()
        .into_iter()
        .filter(|(label, _)| is_widget_label(label))
        .collect();
    if widget_windows.is_empty() {
        return;
    }

    let open_records = db.widget_list_all_open();
    for (label, win) in widget_windows {
        let Ok(hwnd_raw) = win.hwnd() else {
            continue;
        };
        let hwnd = HWND(hwnd_raw.0);
        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let fs = is_monitor_fullscreen(mon);

        let was_hidden = hidden_by_fullscreen()
            .lock()
            .map(|s| s.contains(&label))
            .unwrap_or(false);

        if fs && !was_hidden {
            if let Ok(mut s) = hidden_by_fullscreen().lock() {
                s.insert(label.clone());
            }
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        } else if !fs && was_hidden {
            if let Ok(mut s) = hidden_by_fullscreen().lock() {
                s.remove(&label);
            }
            if let Some(rec) = open_records
                .iter()
                .find(|r| widget_window_label(&r.widget_id) == label)
            {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                apply_win32_style(&win, rec.desktop_layer, rec.always_on_top);
            }
        }
    }
}

#[cfg(windows)]
fn is_monitor_fullscreen(target_mon: windows::Win32::Graphics::Gdi::HMONITOR) -> bool {
    use std::mem::size_of;
    use windows::core::BOOL;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
            Gdi::{GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        },
        UI::{
            Shell::{
                SHQueryUserNotificationState, QUNS_PRESENTATION_MODE,
                QUNS_RUNNING_D3D_FULL_SCREEN,
            },
            WindowsAndMessaging::{
                EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
                GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, GWL_STYLE,
                WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            },
        },
    };

    unsafe {
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(target_mon, &mut mi).as_bool() {
            return false;
        }
        let mon = mi.rcMonitor;
        let work = mi.rcWork;
        let has_taskbar = work.left != mon.left
            || work.top != mon.top
            || work.right != mon.right
            || work.bottom != mon.bottom;

        // 1. Fast check for exclusive Direct3D games or Windows presentation mode on this monitor.
        if let Ok(qstate) = SHQueryUserNotificationState() {
            if qstate == QUNS_RUNNING_D3D_FULL_SCREEN || qstate == QUNS_PRESENTATION_MODE {
                let fg = GetForegroundWindow();
                if fg.0.is_null() || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == target_mon {
                    return true;
                }
            }
        }

        // 2. Z-order scan on this specific monitor: inspect the topmost real application window.
        //    Handles fullscreen browsers (F11 / YouTube / Bilibili), media players, borderless games,
        //    and multi-monitor setups where the user clicks another screen while video stays fullscreen.
        struct ScanCtx {
            target_mon: HMONITOR,
            mon: RECT,
            has_taskbar: bool,
            self_pid: u32,
            found_fullscreen: bool,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut ScanCtx);
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == ctx.self_pid {
                return BOOL(1);
            }

            // Skip DWM-cloaked windows (suspended UWP apps & other virtual desktops).
            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut _,
                size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return BOOL(1);
            }

            // Skip tool windows, click-through overlays (e.g. NVIDIA GeForce Overlay), and no-activate OSDs.
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0)) != 0 {
                return BOOL(1);
            }

            // Skip Windows desktop & taskbar shell classes.
            let mut cls_buf = [0u16; 64];
            let cls_len = GetClassNameW(hwnd, &mut cls_buf);
            if cls_len > 0 {
                let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
                if matches!(
                    cls.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "NotifyIconOverflowWindow"
                        | "TopLevelWindowForOverflowXamlIsland"
                        | "Windows.UI.Core.CoreWindow"
                ) {
                    return BOOL(1);
                }
            }

            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return BOOL(1);
            }
            if (rect.right - rect.left) < 300 || (rect.bottom - rect.top) < 200 {
                return BOOL(1);
            }

            if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) != ctx.target_mon {
                return BOOL(1);
            }

            let covers_monitor = rect.left <= ctx.mon.left + 2
                && rect.top <= ctx.mon.top + 2
                && rect.right >= ctx.mon.right - 2
                && rect.bottom >= ctx.mon.bottom - 2;

            if covers_monitor {
                let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
                if ctx.has_taskbar || !has_caption {
                    ctx.found_fullscreen = true;
                }
                // Either fullscreen or maximized covering the monitor — no need to check windows below.
                return BOOL(0);
            }

            // Skip smaller always-on-top floating windows (e.g. PiP players) so we still catch fullscreen beneath.
            if (ex_style & WS_EX_TOPMOST.0) != 0 {
                return BOOL(1);
            }

            // Topmost regular non-fullscreen app window on this monitor: not in fullscreen.
            BOOL(0)
        }

        let mut ctx = ScanCtx {
            target_mon,
            mon,
            has_taskbar,
            self_pid: std::process::id(),
            found_fullscreen: false,
        };
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut ScanCtx as isize));
        ctx.found_fullscreen
    }
}
