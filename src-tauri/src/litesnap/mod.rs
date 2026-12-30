pub mod capture;
pub mod freeze_backdrop;
pub mod history;
pub mod long_capture;
pub mod ocr;
pub mod pin_window;
pub mod stitch;

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
};

use crate::{db::Database, window};

use self::{
    capture::{CaptureMeta, CapturedFrame},
    freeze_backdrop::FreezeBackdropManager,
    long_capture::LongCaptureManager,
    pin_window::PinManager,
};

pub const OVERLAY_LABEL: &str = "litesnap-overlay";

pub struct LiteSnapState {
    pub active_frame: Mutex<Option<CapturedFrame>>,
    pub session_frames: Mutex<Vec<CapturedFrame>>,
    pub active_mode: Mutex<String>,
    pub frame_seq: AtomicU64,
    pub session_id: AtomicU64,
    pub monitor_switch_locked: AtomicBool,
    pub backdrops: FreezeBackdropManager,
    pub pins: PinManager,
    pub long_capture: LongCaptureManager,
}

impl Default for LiteSnapState {
    fn default() -> Self {
        Self {
            active_frame: Mutex::new(None),
            session_frames: Mutex::new(Vec::new()),
            active_mode: Mutex::new("capture".to_string()),
            frame_seq: AtomicU64::new(0),
            session_id: AtomicU64::new(0),
            monitor_switch_locked: AtomicBool::new(false),
            backdrops: FreezeBackdropManager::default(),
            pins: PinManager::new(),
            long_capture: LongCaptureManager::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiteSnapStatus {
    pub pin_count: usize,
    pub pins_visible: bool,
    pub click_through: bool,
    pub ocr_languages: Vec<String>,
    pub save_dir: String,
    pub capture_shortcut: Option<String>,
    pub pin_shortcut: Option<String>,
}

pub fn resolve_save_dir(app: &AppHandle, db: &Database) -> PathBuf {
    if let Some(custom) = db.get_setting("litesnap_save_dir") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    app.path()
        .picture_dir()
        .unwrap_or_else(|_| {
            app.path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
        })
        .join("LiteSnap")
}

/// Disables Windows DWM show/hide fade-shrink transitions (preventing mid-fade ghosts
/// in BitBlt captures) and optionally excludes the window from screen capture.
pub fn configure_native_window_attrs(hwnd_raw: isize, exclude_from_capture: bool) {
    #[cfg(windows)]
    {
        use std::mem::size_of;
        use windows::Win32::{
            Foundation::HWND,
            Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
            UI::WindowsAndMessaging::{
                SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
            },
        };
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            let disable: u32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &disable as *const u32 as *const _,
                size_of::<u32>() as u32,
            );
            let affinity = if exclude_from_capture {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            };
            let _ = SetWindowDisplayAffinity(hwnd, affinity);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, exclude_from_capture);
    }
}

fn disable_overlay_transitions(win: &tauri::WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = win.hwnd() {
        configure_native_window_attrs(hwnd.0 as isize, false);
    }
    #[cfg(not(windows))]
    let _ = win;
}

/// Atomically moves and resizes the hidden overlay window across mixed-DPI monitors.
/// Calling SetWindowPos twice ensures any WM_DPICHANGED fired on monitor transition
/// settles completely at the target physical bounds BEFORE the overlay is shown.
fn set_overlay_bounds_atomic(win: &tauri::WebviewWindow, x: i32, y: i32, w: u32, h: u32) {
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE},
        };
        if let Ok(hwnd_raw) = win.hwnd() {
            let hwnd = HWND(hwnd_raw.0);
            let iw = (w as i32).max(1);
            let ih = (h as i32).max(1);
            unsafe {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, iw, ih, SWP_NOACTIVATE);
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, iw, ih, SWP_NOACTIVATE);
            }
            return;
        }
    }
    let _ = win.set_position(PhysicalPosition::new(x, y));
    let _ = win.set_size(PhysicalSize::new(w, h));
}

/// Explicitly raises the overlay to the very top of the HWND_TOPMOST Z-order (strictly above
/// frozen backdrop curtains, floating calendar widgets, pinned images, and the taskbar).
fn raise_overlay_topmost(win: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{
                SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
                SWP_SHOWWINDOW,
            },
        };
        if let Ok(hwnd_raw) = win.hwnd() {
            let hwnd = HWND(hwnd_raw.0);
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
    let _ = win.show();
    let _ = win.set_focus();
}

/// Pre-creates the overlay WebView hidden in the background so Ctrl+Shift+A is instant.
pub fn prewarm_overlay(app: &AppHandle) {
    if app.get_webview_window(OVERLAY_LABEL).is_some() {
        return;
    }
    if let Ok(win) = WebviewWindowBuilder::new(
        app,
        OVERLAY_LABEL,
        WebviewUrl::App("index.html#/litesnap-overlay".into()),
    )
    .title("LiteSnap")
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .visible(false)
    .build()
    {
        disable_overlay_transitions(&win);
    }
}

fn present_frame_in_overlay(app: &AppHandle, frame: CapturedFrame, mode: &str) -> Result<(), String> {
    let snap = app.state::<LiteSnapState>();
    let seq = snap.frame_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let meta = CaptureMeta {
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
        mode: mode.to_string(),
        seq,
        window_rects: frame.window_rects.clone(),
    };

    if let Ok(mut guard) = snap.active_frame.lock() {
        *guard = Some(frame);
    }
    if let Ok(mut guard) = snap.active_mode.lock() {
        *guard = mode.to_string();
    }

    // For editor mode (re-editing history or tall long captures), cover the active monitor cleanly.
    let (win_x, win_y, win_w, win_h) = if mode == "editor" {
        if let Ok(Some(mon)) = app.primary_monitor() {
            let p = mon.position();
            let s = mon.size();
            (p.x, p.y, s.width, s.height)
        } else {
            (0, 0, meta.width.min(1920), meta.height.min(1080))
        }
    } else {
        (meta.x, meta.y, meta.width, meta.height)
    };

    if let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) {
        disable_overlay_transitions(&overlay);
        set_overlay_bounds_atomic(&overlay, win_x, win_y, win_w, win_h);
        let _ = app.emit_to(OVERLAY_LABEL, "litesnap:frame-ready", &meta);
        // Safety fallback only — normal path shows via `litesnap_overlay_ready` after 2x rAF paint.
        let handle = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(900));
            let current_seq = handle
                .state::<LiteSnapState>()
                .frame_seq
                .load(Ordering::SeqCst);
            if current_seq == seq {
                if let Some(w) = handle.get_webview_window(OVERLAY_LABEL) {
                    if !w.is_visible().unwrap_or(false) {
                        raise_overlay_topmost(&w);
                    }
                }
            }
        });
        return Ok(());
    }

    let win = WebviewWindowBuilder::new(
        app,
        OVERLAY_LABEL,
        WebviewUrl::App("index.html#/litesnap-overlay".into()),
    )
    .title("LiteSnap")
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .visible(false)
    .build()
    .map_err(|e| e.to_string())?;

    disable_overlay_transitions(&win);
    set_overlay_bounds_atomic(&win, win_x, win_y, win_w, win_h);
    Ok(())
}

pub fn set_monitor_switch_locked(snap: &LiteSnapState, locked: bool) {
    snap.monitor_switch_locked.store(locked, Ordering::SeqCst);
}

fn spawn_monitor_follow_watcher(app: &AppHandle, session_id: u64, mode: String) {
    let handle = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(40));
            let snap = handle.state::<LiteSnapState>();
            if snap.session_id.load(Ordering::SeqCst) != session_id {
                break;
            }
            if snap.monitor_switch_locked.load(Ordering::SeqCst) {
                continue;
            }
            let Some((mx, my, mw, mh)) = capture::monitor_rect_under_cursor() else {
                continue;
            };

            let current_bounds = snap
                .active_frame
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|f| (f.x, f.y, f.width, f.height)));

            if current_bounds == Some((mx, my, mw, mh)) {
                continue;
            }

            let target_frame = snap.session_frames.lock().ok().and_then(|frames| {
                frames
                    .iter()
                    .find(|f| f.x == mx && f.y == my && f.width == mw && f.height == mh)
                    .cloned()
            });

            if let Some(frame) = target_frame {
                // Re-check session & lock right before switching.
                if snap.session_id.load(Ordering::SeqCst) != session_id
                    || snap.monitor_switch_locked.load(Ordering::SeqCst)
                {
                    continue;
                }
                if let Some(overlay) = handle.get_webview_window(OVERLAY_LABEL) {
                    disable_overlay_transitions(&overlay);
                    let _ = overlay.hide();
                }
                let _ = present_frame_in_overlay(&handle, frame, &mode);
            }
        }
    });
}

pub fn start_capture_session(app: &AppHandle, mode: &str) -> Result<(), String> {
    let snap = app.state::<LiteSnapState>();
    if snap.long_capture.is_active() {
        snap.long_capture.cancel(app);
    }

    let mut need_wait = snap.backdrops.close_all();
    if let Some(main_win) = app.get_webview_window(window::MAIN_WINDOW_LABEL) {
        if main_win.is_visible().unwrap_or(false) {
            window::hide_main_window(app);
            need_wait = true;
        }
    }
    if let Some(existing) = app.get_webview_window(OVERLAY_LABEL) {
        if existing.is_visible().unwrap_or(false) {
            let _ = existing.hide();
            need_wait = true;
        }
    }
    if need_wait {
        std::thread::sleep(std::time::Duration::from_millis(35));
    }

    let (frames, active_idx) = capture::capture_all_monitors()?;
    let active_frame = frames[active_idx].clone();
    let multi_monitor = frames.len() > 1;
    let sid = snap.session_id.fetch_add(1, Ordering::SeqCst) + 1;
    snap.monitor_switch_locked.store(false, Ordering::SeqCst);

    // Immediately freeze EVERY monitor with lightweight native Win32 curtains before the WebView
    // even finishes decoding, so no background windows, videos, or floating widgets keep moving!
    if mode != "editor" {
        snap.backdrops.show_all(&frames, mode == "capture");
    }
    if let Ok(mut guard) = snap.session_frames.lock() {
        *guard = frames;
    }

    present_frame_in_overlay(app, active_frame, mode)?;
    if multi_monitor && mode != "editor" {
        spawn_monitor_follow_watcher(app, sid, mode.to_string());
    }
    Ok(())
}

pub fn open_rgba_in_editor(
    app: &AppHandle,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<(), String> {
    let snap = app.state::<LiteSnapState>();
    snap.session_id.fetch_add(1, Ordering::SeqCst);
    snap.monitor_switch_locked.store(true, Ordering::SeqCst);
    snap.backdrops.close_all();
    if let Ok(mut guard) = snap.session_frames.lock() {
        guard.clear();
    }
    window::hide_main_window(app);
    let bmp_bytes = capture::rgba_to_bmp_bytes(rgba, width, height);
    let frame = CapturedFrame {
        x: 0,
        y: 0,
        width,
        height,
        bmp_bytes,
        window_rects: Vec::new(),
    };
    present_frame_in_overlay(app, frame, "editor")
}

pub fn show_overlay_ready(app: &AppHandle, seq: u64) {
    let current_seq = app
        .state::<LiteSnapState>()
        .frame_seq
        .load(Ordering::SeqCst);
    if current_seq != seq {
        return;
    }
    if let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) {
        raise_overlay_topmost(&overlay);
    }
}

pub fn close_overlay(app: &AppHandle) {
    let snap = app.state::<LiteSnapState>();
    snap.session_id.fetch_add(1, Ordering::SeqCst);
    snap.frame_seq.fetch_add(1, Ordering::SeqCst);
    snap.monitor_switch_locked.store(false, Ordering::SeqCst);
    snap.backdrops.close_all();
    if let Ok(mut guard) = snap.active_frame.lock() {
        *guard = None;
    }
    if let Ok(mut guard) = snap.session_frames.lock() {
        guard.clear();
    }
    if let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) {
        disable_overlay_transitions(&overlay);
        let _ = overlay.hide();
    }
}

pub fn copy_rgba_to_clipboard(rgba: &[u8], width: u32, height: u32) -> Result<(u32, u32), String> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if width == 0 || height == 0 || rgba.len() < expected {
        return Err("invalid image buffer for clipboard".to_string());
    }
    let mut last_err = String::new();
    for attempt in 0..5 {
        match arboard::Clipboard::new().and_then(|mut cb| {
            cb.set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: std::borrow::Cow::Borrowed(&rgba[..expected]),
            })
        }) {
            Ok(()) => return Ok((width, height)),
            Err(e) => {
                last_err = e.to_string();
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(35));
                }
            }
        }
    }
    Err(last_err)
}

pub fn copy_png_to_clipboard(png_bytes: &[u8]) -> Result<(u32, u32), String> {
    let (rgba, width, height) = capture::decode_png_to_rgba(png_bytes)?;
    copy_rgba_to_clipboard(&rgba, width, height)
}

pub fn default_save_filename(prefix: &str) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{}_{}.png", prefix, ts)
}

pub fn hide_overlay_only(app: &AppHandle) {
    let snap = app.state::<LiteSnapState>();
    snap.session_id.fetch_add(1, Ordering::SeqCst);
    snap.backdrops.close_all();
    if let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) {
        disable_overlay_transitions(&overlay);
        let _ = overlay.hide();
    }
}

pub fn reshow_overlay(app: &AppHandle) {
    if let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) {
        disable_overlay_transitions(&overlay);
        raise_overlay_topmost(&overlay);
    }
}

pub fn write_png_to_path(db: &Database, path: &str, png_bytes: &[u8]) -> Result<String, String> {
    let target = PathBuf::from(path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            let _ = db.set_setting("litesnap_save_dir", &parent.to_string_lossy());
        }
    }
    std::fs::write(&target, png_bytes).map_err(|e| e.to_string())?;
    Ok(target.to_string_lossy().to_string())
}

pub fn pin_png(
    snap: &LiteSnapState,
    png_bytes: &[u8],
    screen_x: Option<i32>,
    screen_y: Option<i32>,
) -> Result<(u32, u32), String> {
    let (rgba, width, height) = capture::decode_png_to_rgba(png_bytes)?;
    snap.pins.spawn_pin(rgba, width, height, screen_x, screen_y)?;
    Ok((width, height))
}

pub fn pin_from_clipboard(snap: &LiteSnapState) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let img = clipboard
        .get_image()
        .map_err(|_| "clipboard has no image".to_string())?;
    snap.pins.spawn_pin(
        img.bytes.into_owned(),
        img.width as u32,
        img.height as u32,
        None,
        None,
    )
}
