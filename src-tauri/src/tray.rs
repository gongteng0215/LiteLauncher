use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

use crate::{
    i18n::{load_strings, Locale},
    litesnap::LiteSnapState,
    window,
};

pub const TRAY_ID: &str = "main-tray";
const MENU_SHOW: &str = "tray:show";
const MENU_CANCEL_PIN_CT: &str = "tray:cancel-pin-click-through";
const MENU_TOGGLE_PINS: &str = "tray:toggle-pins";
const MENU_CLOSE_PINS: &str = "tray:close-pins";
const MENU_QUIT: &str = "tray:quit";

fn build_menu(app: &AppHandle, locale: Locale) -> tauri::Result<Menu<tauri::Wry>> {
    let strings = load_strings(locale);
    let is_zh = matches!(locale, Locale::ZhCn);
    let show = MenuItem::with_id(app, MENU_SHOW, &strings.tray_show, true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let cancel_ct = MenuItem::with_id(
        app,
        MENU_CANCEL_PIN_CT,
        if is_zh {
            "取消贴图穿透 (Ctrl+Shift+T)"
        } else {
            "Cancel Pin Click-Through (Ctrl+Shift+T)"
        },
        true,
        None::<&str>,
    )?;
    let toggle_pins = MenuItem::with_id(
        app,
        MENU_TOGGLE_PINS,
        if is_zh {
            "显示 / 隐藏全部贴图"
        } else {
            "Toggle All Pins"
        },
        true,
        None::<&str>,
    )?;
    let close_pins = MenuItem::with_id(
        app,
        MENU_CLOSE_PINS,
        if is_zh {
            "关闭全部贴图"
        } else {
            "Close All Pins"
        },
        true,
        None::<&str>,
    )?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, &strings.tray_quit, true, None::<&str>)?;
    Menu::with_items(
        app,
        &[&show, &sep1, &cancel_ct, &toggle_pins, &close_pins, &sep2, &quit],
    )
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
            MENU_CANCEL_PIN_CT => {
                app_handle
                    .state::<LiteSnapState>()
                    .pins
                    .disable_all_click_through();
            }
            MENU_TOGGLE_PINS => {
                app_handle.state::<LiteSnapState>().pins.toggle_visibility();
            }
            MENU_CLOSE_PINS => {
                app_handle.state::<LiteSnapState>().pins.close_all();
            }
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
