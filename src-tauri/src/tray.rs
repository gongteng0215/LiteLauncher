use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle,
};

use crate::{
    i18n::{load_strings, Locale},
    window,
};

pub const TRAY_ID: &str = "main-tray";
const MENU_SHOW: &str = "tray:show";
const MENU_QUIT: &str = "tray:quit";

fn build_menu(app: &AppHandle, locale: Locale) -> tauri::Result<Menu<tauri::Wry>> {
    let strings = load_strings(locale);
    let show = MenuItem::with_id(app, MENU_SHOW, &strings.tray_show, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, &strings.tray_quit, true, None::<&str>)?;
    Menu::with_items(app, &[&show, &quit])
}

pub fn setup_tray(app: &AppHandle, locale: Locale) -> tauri::Result<()> {
    let strings = load_strings(locale);
    let menu = build_menu(app, locale)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(&strings.tooltip)
        .show_menu_on_left_click(false)
        .on_menu_event(|app_handle, event| match event.id.as_ref() {
            MENU_SHOW => window::show_main_window(app_handle),
            MENU_QUIT => app_handle.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::toggle_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

pub fn refresh_tray(app: &AppHandle, locale: Locale) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let strings = load_strings(locale);
        let menu = build_menu(app, locale)?;
        tray.set_menu(Some(menu))?;
        tray.set_tooltip(Some(&strings.tooltip))?;
    }
    Ok(())
}
