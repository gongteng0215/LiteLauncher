use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::window;

// TODO(release): swap back to Alt+Space as primary once Rust edition replaces Electron.
const FALLBACK_SHORTCUTS: &[&str] = &[
    "Ctrl+Space",
    "Alt+Space",
    "Alt+Shift+Space",
    "Ctrl+Alt+Space",
];

pub fn register_default_shortcut(app: &AppHandle) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(custom) = std::env::var("LITELAUNCHER_SHORTCUT") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            candidates.push(trimmed.to_string());
        }
    }
    for &shortcut in FALLBACK_SHORTCUTS {
        if !candidates.iter().any(|c| c.eq_ignore_ascii_case(shortcut)) {
            candidates.push(shortcut.to_string());
        }
    }

    for candidate in candidates {
        let result = app
            .global_shortcut()
            .on_shortcut(candidate.as_str(), |app_handle, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    window::toggle_main_window(app_handle);
                }
            });
        if result.is_ok() {
            return Some(candidate);
        }
    }

    None
}
