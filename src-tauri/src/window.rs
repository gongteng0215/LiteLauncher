use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

pub const MAIN_WINDOW_LABEL: &str = "main";
const BLUR_GRACE_PERIOD: Duration = Duration::from_millis(160);

pub struct WindowState {
    auto_hide_suspended: AtomicBool,
    last_shown_at: Mutex<Option<Instant>>,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            auto_hide_suspended: AtomicBool::new(false),
            last_shown_at: Mutex::new(None),
        }
    }
}

impl WindowState {
    pub fn set_auto_hide_suspended(&self, suspended: bool) {
        self.auto_hide_suspended.store(suspended, Ordering::SeqCst);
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

pub fn show_main_window(app: &AppHandle) {
    if let Some(state) = app.try_state::<WindowState>() {
        state.mark_shown();
    }
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit("launcher:shown", ());
}

pub fn hide_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = win.hide();
    }
    let _ = app.emit("launcher:hidden", ());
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
