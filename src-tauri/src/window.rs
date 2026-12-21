use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

pub const MAIN_WINDOW_LABEL: &str = "main";
pub const COMPACT_SIZE: (f64, f64) = (720.0, 460.0);
pub const EXPANDED_SIZE: (f64, f64) = (920.0, 640.0);
const BLUR_GRACE_PERIOD: Duration = Duration::from_millis(160);

pub struct WindowState {
    auto_hide_suspended: AtomicBool,
    expanded: AtomicBool,
    last_shown_at: Mutex<Option<Instant>>,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            auto_hide_suspended: AtomicBool::new(false),
            expanded: AtomicBool::new(false),
            last_shown_at: Mutex::new(None),
        }
    }
}

impl WindowState {
    pub fn set_auto_hide_suspended(&self, suspended: bool) {
        self.auto_hide_suspended.store(suspended, Ordering::SeqCst);
    }

    pub fn set_expanded(&self, expanded: bool) {
        self.expanded.store(expanded, Ordering::SeqCst);
    }

    pub fn target_logical_size(&self) -> (f64, f64) {
        if self.expanded.load(Ordering::SeqCst) {
            EXPANDED_SIZE
        } else {
            COMPACT_SIZE
        }
    }

    pub fn should_hide_on_blur(&self) -> bool {
        if self.auto_hide_suspended.load(Ordering::SeqCst) {
            return false;
        }
        if let Ok(guard) = self.last_shown_at.lock() {
            if let Some(instant) = *guard {
                if instant.elapsed() < BLUR_GRACE_PERIOD {
                    return false;
                }
            }
        }
        true
    }

    pub fn mark_shown(&self) {
        if let Ok(mut guard) = self.last_shown_at.lock() {
            *guard = Some(Instant::now());
        }
    }
}

#[cfg(windows)]
fn cursor_physical_pos() -> Option<(i32, i32)> {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            return Some((pt.x, pt.y));
        }
    }
    None
}

#[cfg(not(windows))]
fn cursor_physical_pos() -> Option<(i32, i32)> {
    None
}

fn find_monitor_at_cursor(app: &AppHandle) -> Option<tauri::Monitor> {
    if let Some((cx, cy)) = cursor_physical_pos() {
        if let Ok(monitors) = app.available_monitors() {
            for mon in monitors {
                let pos = mon.position();
                let sz = mon.size();
                if cx >= pos.x
                    && cx < pos.x + sz.width as i32
                    && cy >= pos.y
                    && cy < pos.y + sz.height as i32
                {
                    return Some(mon);
                }
            }
        }
    }
    app.primary_monitor().ok().flatten()
}

fn center_window_on_monitor(win: &tauri::WebviewWindow, mon: &tauri::Monitor, logical_w: f64, logical_h: f64) {
    let wa = mon.work_area();
    let scale = mon.scale_factor().max(0.5);
    let px_w = (logical_w * scale).round() as i32;
    let px_h = (logical_h * scale).round() as i32;
    let px_x = wa.position.x + ((wa.size.width as i32 - px_w) / 2).max(0);
    let px_y = wa.position.y + ((wa.size.height as i32 - px_h) / 2).max(0);

    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
        };
        if let Ok(hwnd_raw) = win.hwnd() {
            let hwnd = HWND(hwnd_raw.0);
            unsafe {
                // First call moves onto target monitor (triggers WM_DPICHANGED if DPI differs);
                // second call locks exact physical bounds at the destination monitor's DPI.
                let _ = SetWindowPos(hwnd, None, px_x, px_y, px_w, px_h, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = SetWindowPos(hwnd, None, px_x, px_y, px_w, px_h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return;
        }
    }

    let _ = win.set_position(tauri::PhysicalPosition::new(px_x, px_y));
    let _ = win.set_size(tauri::PhysicalSize::new(px_w.max(1) as u32, px_h.max(1) as u32));
}

pub fn resize_and_center_on_current_monitor(app: &AppHandle, expanded: bool) {
    let (lw, lh) = if let Some(state) = app.try_state::<WindowState>() {
        state.set_expanded(expanded);
        state.target_logical_size()
    } else if expanded {
        EXPANDED_SIZE
    } else {
        COMPACT_SIZE
    };
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let mon = win
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| find_monitor_at_cursor(app));
        if let Some(m) = mon {
            center_window_on_monitor(&win, &m, lw, lh);
        } else {
            let _ = win.set_size(tauri::LogicalSize::new(lw, lh));
            let _ = win.center();
        }
    }
}

pub fn show_main_window(app: &AppHandle) {
    let (lw, lh) = if let Some(state) = app.try_state::<WindowState>() {
        state.mark_shown();
        state.target_logical_size()
    } else {
        COMPACT_SIZE
    };
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        if let Some(mon) = find_monitor_at_cursor(app) {
            center_window_on_monitor(&win, &mon, lw, lh);
        }
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit("launcher:shown", ());
}

pub fn hide_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        #[cfg(windows)]
        dismiss_native_tooltips(&win);
        let _ = win.hide();
    }
    let _ = app.emit("launcher:hidden", ());
}

#[cfg(windows)]
fn dismiss_native_tooltips(win: &tauri::WebviewWindow) {
    use windows::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
                ShowWindow, SW_HIDE, WM_CANCELMODE,
            },
        },
    };
    if let Ok(hwnd_raw) = win.hwnd() {
        let hwnd = HWND(hwnd_raw.0);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CANCELMODE, WPARAM(0), LPARAM(0));
            let mut my_pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut my_pid));
            unsafe extern "system" fn hide_proc_tooltips(w: HWND, lp: LPARAM) -> BOOL {
                let target_pid = lp.0 as u32;
                let mut pid = 0u32;
                GetWindowThreadProcessId(w, Some(&mut pid));
                if pid == target_pid && IsWindowVisible(w).as_bool() {
                    let mut cls = [0u16; 64];
                    let len = GetClassNameW(w, &mut cls);
                    if len > 0 {
                        let name = String::from_utf16_lossy(&cls[..len as usize]);
                        if name.eq_ignore_ascii_case("tooltips_class32") {
                            let _ = ShowWindow(w, SW_HIDE);
                        }
                    }
                }
                BOOL(1)
            }
            let _ = EnumWindows(Some(hide_proc_tooltips), LPARAM(my_pid as isize));
        }
    }
}

pub fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let visible = win.is_visible().unwrap_or(false);
        let focused = win.is_focused().unwrap_or(false);
        if visible && focused {
            hide_main_window(app);
            return;
        }
    }
    show_main_window(app);
}
