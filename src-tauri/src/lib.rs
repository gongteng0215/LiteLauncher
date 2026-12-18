mod i18n;
mod shortcut;
mod tray;
mod window;

use std::sync::Mutex;

use i18n::Locale;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use window::WindowState;

struct AppState {
    locale: Mutex<Locale>,
    shortcut: Mutex<Option<String>>,
}

#[derive(Serialize)]
struct ShellState {
    locale: String,
    shortcut: Option<String>,
}

#[tauri::command]
fn get_shell_state(state: State<'_, AppState>) -> ShellState {
    let locale = state.locale.lock().map(|g| *g).unwrap_or(Locale::ZhCn);
    let shortcut = state.shortcut.lock().ok().and_then(|g| g.clone());
    ShellState {
        locale: locale.code().to_string(),
        shortcut,
    }
}

#[tauri::command]
fn set_locale(app: AppHandle, state: State<'_, AppState>, locale: String) -> Result<(), String> {
    let parsed = Locale::from_str_lossy(&locale);
    if let Ok(mut guard) = state.locale.lock() {
        *guard = parsed;
    }
    tray::refresh_tray(&app, parsed).map_err(|e| e.to_string())?;
    let _ = app.emit("locale:changed", parsed.code());
    Ok(())
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    window::hide_main_window(&app);
}

#[tauri::command]
fn set_auto_hide_suspended(state: State<'_, WindowState>, suspended: bool) {
    state.set_auto_hide_suspended(suspended);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let initial_locale = Locale::detect_system();

    tauri::Builder::default()
        .manage(AppState {
            locale: Mutex::new(initial_locale),
            shortcut: Mutex::new(None),
        })
        .manage(WindowState::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let handle = app.handle();
            tray::setup_tray(handle, initial_locale)?;

            let registered = shortcut::register_default_shortcut(handle);
            if let Ok(mut guard) = app.state::<AppState>().shortcut.lock() {
                *guard = registered;
            }
            app.state::<WindowState>().mark_shown();
            Ok(())
        })
        .on_window_event(|win, event| {
            if win.label() != window::MAIN_WINDOW_LABEL {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    window::hide_main_window(win.app_handle());
                }
                WindowEvent::Focused(false) => {
                    let app = win.app_handle();
                    if app.state::<WindowState>().should_hide_on_blur() {
                        window::hide_main_window(app);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_shell_state,
            set_locale,
            hide_window,
            set_auto_hide_suspended,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LiteLauncher");
}
