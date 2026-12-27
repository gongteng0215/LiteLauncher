use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{litesnap, window};

// Match original LiteLauncher defaults (Alt+Space, F1, F3, Ctrl+Shift+T) with safe fallbacks.
const LAUNCHER_FALLBACKS: &[&str] = &[
    "Alt+Space",
    "Ctrl+Space",
    "Alt+Shift+Space",
    "Ctrl+Alt+Space",
];

const CAPTURE_FALLBACKS: &[&str] = &["F1", "Ctrl+Shift+A", "Alt+A"];
const PIN_FALLBACKS: &[&str] = &["F3", "Ctrl+Shift+P", "Shift+F3"];
const SELECTION_FALLBACKS: &[&str] = &["F4", "Ctrl+Alt+D"];
const CLIPBOARD_FALLBACKS: &[&str] = &["Ctrl+Shift+V", "Alt+Shift+V"];
const CLICK_THROUGH_FALLBACKS: &[&str] = &["Ctrl+Shift+T"];

#[derive(Debug, Clone, Default)]
pub struct RegisteredShortcuts {
    pub launcher: Option<String>,
    pub capture: Option<String>,
    pub pin: Option<String>,
    pub selection: Option<String>,
    pub clipboard: Option<String>,
}

fn register_first<F>(app: &AppHandle, candidates: &[String], handler: F) -> Option<String>
where
    F: Fn(&AppHandle) + Send + Sync + 'static + Clone,
{
    for candidate in candidates {
        let cb = handler.clone();
        let result = app
            .global_shortcut()
            .on_shortcut(candidate.as_str(), move |app_handle, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    cb(app_handle);
                }
            });
        if result.is_ok() {
            return Some(candidate.clone());
        }
    }
    None
}

pub fn register_all_shortcuts(app: &AppHandle) -> RegisteredShortcuts {
    let mut launcher_candidates: Vec<String> = Vec::new();
    if let Ok(custom) = std::env::var("LITELAUNCHER_SHORTCUT") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            launcher_candidates.push(trimmed.to_string());
        }
    }
    for &s in LAUNCHER_FALLBACKS {
        if !launcher_candidates.iter().any(|c| c.eq_ignore_ascii_case(s)) {
            launcher_candidates.push(s.to_string());
        }
    }

    let launcher = register_first(app, &launcher_candidates, |app_handle| {
        window::toggle_main_window(app_handle);
    });

    let capture_candidates: Vec<String> = CAPTURE_FALLBACKS.iter().map(|s| s.to_string()).collect();
    let capture = register_first(app, &capture_candidates, |app_handle| {
        let handle = app_handle.clone();
        std::thread::spawn(move || {
            let _ = litesnap::start_capture_session(&handle, "capture");
        });
    });

    let pin_candidates: Vec<String> = PIN_FALLBACKS.iter().map(|s| s.to_string()).collect();
    let pin = register_first(app, &pin_candidates, |app_handle| {
        let snap = app_handle.state::<litesnap::LiteSnapState>();
        let _ = litesnap::pin_from_clipboard(&snap);
    });

    let click_through_candidates: Vec<String> =
        CLICK_THROUGH_FALLBACKS.iter().map(|s| s.to_string()).collect();
    let _ = register_first(app, &click_through_candidates, |app_handle| {
        let snap = app_handle.state::<litesnap::LiteSnapState>();
        snap.pins.toggle_click_through();
    });

    let selection_candidates: Vec<String> =
        SELECTION_FALLBACKS.iter().map(|s| s.to_string()).collect();
    let selection = register_first(app, &selection_candidates, |app_handle| {
        let handle = app_handle.clone();
        std::thread::spawn(move || {
            crate::trigger_selection_from_shortcut(&handle);
        });
    });

    let clipboard_candidates: Vec<String> =
        CLIPBOARD_FALLBACKS.iter().map(|s| s.to_string()).collect();
    let clipboard = register_first(app, &clipboard_candidates, |app_handle| {
        crate::trigger_clipboard_from_shortcut(app_handle);
    });

    RegisteredShortcuts {
        launcher,
        capture,
        pin,
        selection,
        clipboard,
    }
}
