//! Global F4 selection capture + smart dictionary/translation routing + cursor-anchored popup.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::{
    db::Database,
    dictionary::{is_dictionary_lookup_text, DictionaryEngine, DictionaryEntry},
    translate::{self, TranslateConfig},
};

pub const SELECTION_POPUP_LABEL: &str = "selection-popup";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionPopupPayload {
    /// "dictionary" | "translate" | "empty" | "error"
    pub mode: String,
    pub source_text: String,
    pub entry: Option<DictionaryEntry>,
    pub candidates: Vec<DictionaryEntry>,
    pub translated_text: Option<String>,
    pub provider: Option<String>,
    pub message: Option<String>,
    pub is_favorite: bool,
    pub pack_type: String,
    pub word_count: usize,
}

pub struct SelectionState {
    latest: Mutex<Option<SelectionPopupPayload>>,
    last_shown_at: Mutex<Option<Instant>>,
}

impl Default for SelectionState {
    fn default() -> Self {
        Self {
            latest: Mutex::new(None),
            last_shown_at: Mutex::new(None),
        }
    }
}

impl SelectionState {
    pub fn get_payload(&self) -> Option<SelectionPopupPayload> {
        self.latest.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_payload(&self, payload: SelectionPopupPayload) {
        if let Ok(mut g) = self.latest.lock() {
            *g = Some(payload);
        }
    }

    pub fn mark_shown(&self) {
        if let Ok(mut g) = self.last_shown_at.lock() {
            *g = Some(Instant::now());
        }
    }

    pub fn should_hide_on_blur(&self) -> bool {
        if let Ok(g) = self.last_shown_at.lock() {
            if let Some(t) = *g {
                if t.elapsed() < Duration::from_millis(240) {
                    return false;
                }
            }
        }
        true
    }
}

/// Captures currently selected text in the active Windows app by sending Ctrl+C
/// and checking `GetClipboardSequenceNumber` so we never read stale clipboard data
/// or pollute Windows Clipboard History (`Win+V`), then restores the original text.
#[cfg(windows)]
fn capture_selected_text_windows() -> (String, (i32, i32)) {
    use windows::Win32::{
        Foundation::POINT,
        System::DataExchange::GetClipboardSequenceNumber,
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_C, VK_CONTROL, VK_F4, VK_LWIN, VK_MENU, VK_RWIN,
                VK_SHIFT,
            },
            WindowsAndMessaging::GetCursorPos,
        },
    };

    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }

    // Suppress background clipboard history watcher while F4 sends Ctrl+C and restores clipboard.
    let _clip_guard = crate::clipboard::suppress_capture();

    let prev_text = arboard::Clipboard::new()
        .ok()
        .and_then(|mut cb| cb.get_text().ok());

    let make_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };

    let send_ctrl_c = || unsafe {
        let mut inputs = Vec::with_capacity(8);
        for vk in [VK_F4, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN] {
            if (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 {
                inputs.push(make_key(vk, true));
            }
        }
        inputs.push(make_key(VK_CONTROL, false));
        inputs.push(make_key(VK_C, false));
        inputs.push(make_key(VK_C, true));
        inputs.push(make_key(VK_CONTROL, true));
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    };

    // Wait briefly for user to release hotkey modifiers (F4 / Alt / Shift) so Ctrl+C lands cleanly.
    unsafe {
        for _ in 0..9 {
            let f4_down = (GetAsyncKeyState(VK_F4.0 as i32) as u16 & 0x8000) != 0;
            let alt_down = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
            if !f4_down && !alt_down {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    let seq_before = unsafe { GetClipboardSequenceNumber() };
    send_ctrl_c();

    let mut captured = String::new();
    let mut changed = false;

    for attempt in 0..2 {
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(20));
            let seq_now = unsafe { GetClipboardSequenceNumber() };
            if seq_now != seq_before {
                changed = true;
                // Wait a tiny beat for target app to finish closing the clipboard.
                for _ in 0..4 {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        if let Ok(txt) = cb.get_text() {
                            if !txt.trim().is_empty() {
                                captured = txt;
                                break;
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                break;
            }
        }
        if changed || attempt == 1 {
            break;
        }
        // Retry Ctrl+C once if the target browser/editor ignored the first chord.
        send_ctrl_c();
    }

    // Restore original clipboard text if we overwrote it so F4 never clobbers what the user copied.
    if changed {
        if let Some(orig) = prev_text {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_text(orig);
            }
        }
        // Let clipboard watcher observe the restored sequence before lifting the suppression guard.
        std::thread::sleep(Duration::from_millis(80));
    }

    (captured, (pt.x, pt.y))
}

#[cfg(not(windows))]
fn capture_selected_text_windows() -> (String, (i32, i32)) {
    (String::new(), (320, 240))
}

pub fn trigger_selection_lookup(
    app: &AppHandle,
    db: &Database,
    dict: &DictionaryEngine,
    default_to_zh: bool,
) {
    let (raw_text, cursor_px) = capture_selected_text_windows();
    let trimmed = raw_text.trim().to_string();
    let status = dict.status();

    let payload = if trimmed.is_empty() {
        SelectionPopupPayload {
            mode: "empty".to_string(),
            source_text: String::new(),
            entry: None,
            candidates: Vec::new(),
            translated_text: None,
            provider: None,
            message: Some("未检测到选中文本，请先划选单词或句子再按 F4".to_string()),
            is_favorite: false,
            pack_type: status.pack_type,
            word_count: status.word_count,
        }
    } else {
        route_lookup_payload(db, dict, &trimmed, default_to_zh)
    };

    show_popup_at(app, payload, cursor_px);
}

pub fn route_lookup_payload(
    db: &Database,
    dict: &DictionaryEngine,
    text: &str,
    default_to_zh: bool,
) -> SelectionPopupPayload {
    let status = dict.status();
    let trimmed = text.trim();
    if is_dictionary_lookup_text(trimmed) {
        let res = dict.lookup(trimmed);
        if let Some(entry) = res.entry {
            db.dict_record_history(&entry.word, &entry.phonetic, &entry.translation);
            let is_favorite = db
                .dict_list_bookmarks(500)
                .into_iter()
                .any(|b| b.favorite && b.word.eq_ignore_ascii_case(&entry.word));
            return SelectionPopupPayload {
                mode: "dictionary".to_string(),
                source_text: trimmed.to_string(),
                entry: Some(entry),
                candidates: res.candidates.into_iter().take(6).collect(),
                translated_text: None,
                provider: Some("ecdict".to_string()),
                message: None,
                is_favorite,
                pack_type: res.pack_type,
                word_count: res.word_count,
            };
        }
    }

    // Fallback to online translator (Baidu / LLM) for sentences or words missing from core pack.
    let cfg = TranslateConfig::load(db);
    match translate::translate_text(trimmed, &cfg, default_to_zh) {
        Ok(res) => SelectionPopupPayload {
            mode: "translate".to_string(),
            source_text: res.source_text,
            entry: None,
            candidates: Vec::new(),
            translated_text: Some(res.translated_text),
            provider: Some(res.provider),
            message: None,
            is_favorite: false,
            pack_type: status.pack_type,
            word_count: status.word_count,
        },
        Err(err) => {
            let hint = if is_dictionary_lookup_text(trimmed) && status.pack_type != "full" {
                format!("核心词库暂未收录「{}」（可在词典中一键下载 77 万完整离线词库）。{}", trimmed, err)
            } else {
                err
            };
            SelectionPopupPayload {
                mode: "error".to_string(),
                source_text: trimmed.to_string(),
                entry: None,
                candidates: Vec::new(),
                translated_text: None,
                provider: None,
                message: Some(hint),
                is_favorite: false,
                pack_type: status.pack_type,
                word_count: status.word_count,
            }
        }
    }
}

fn show_popup_at(app: &AppHandle, payload: SelectionPopupPayload, cursor_px: (i32, i32)) {
    let state = app.state::<SelectionState>();
    state.set_payload(payload.clone());
    state.mark_shown();

    let logical_w = 400.0f64;
    let logical_h = match payload.mode.as_str() {
        "dictionary" => 404.0,
        "translate" => {
            let src_len = payload.source_text.chars().count();
            let tr_len = payload
                .translated_text
                .as_deref()
                .map(|s| s.chars().count())
                .unwrap_or(0);
            let has_upgrade_tip =
                payload.pack_type != "full" && is_dictionary_lookup_text(&payload.source_text);
            let extra = if has_upgrade_tip { 36.0 } else { 0.0 };
            if src_len <= 42 && tr_len <= 42 {
                198.0 + extra
            } else if src_len <= 140 && tr_len <= 140 {
                264.0 + extra
            } else {
                340.0 + extra
            }
        }
        _ => 176.0,
    };

    let (px_x, px_y, px_w, px_h) = compute_cursor_anchored_rect(app, cursor_px, logical_w, logical_h);

    if let Some(win) = app.get_webview_window(SELECTION_POPUP_LABEL) {
        place_window_physical(&win, px_x, px_y, px_w, px_h);
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit_to(SELECTION_POPUP_LABEL, "selection:payload", &payload);
        return;
    }

    if let Ok(win) = WebviewWindowBuilder::new(
        app,
        SELECTION_POPUP_LABEL,
        WebviewUrl::App("index.html#/selection-popup".into()),
    )
    .title("LiteLauncher Dictionary")
    .inner_size(logical_w, logical_h)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(true)
    .visible(false)
    .build()
    {
        place_window_physical(&win, px_x, px_y, px_w, px_h);
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit_to(SELECTION_POPUP_LABEL, "selection:payload", &payload);
    }
}

pub fn hide_popup(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(SELECTION_POPUP_LABEL) {
        let _ = win.hide();
    }
}

fn compute_cursor_anchored_rect(
    app: &AppHandle,
    (cx, cy): (i32, i32),
    logical_w: f64,
    logical_h: f64,
) -> (i32, i32, i32, i32) {
    let mon = app
        .available_monitors()
        .ok()
        .and_then(|list| {
            list.into_iter().find(|m| {
                let p = m.position();
                let s = m.size();
                cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32
            })
        })
        .or_else(|| app.primary_monitor().ok().flatten());

    let (wa_x, wa_y, wa_w, wa_h, scale) = if let Some(m) = mon {
        let wa = m.work_area();
        (
            wa.position.x,
            wa.position.y,
            wa.size.width as i32,
            wa.size.height as i32,
            m.scale_factor().max(0.5),
        )
    } else {
        (0, 0, 1920, 1040, 1.0)
    };

    let px_w = (logical_w * scale).round() as i32;
    let px_h = (logical_h * scale).round() as i32;
    let offset = (16.0 * scale).round() as i32;
    let pad = (10.0 * scale).round() as i32;

    let mut x = cx + offset;
    if x + px_w > wa_x + wa_w - pad {
        x = (cx - px_w - offset).max(wa_x + pad);
    }
    let mut y = cy + offset;
    if y + px_h > wa_y + wa_h - pad {
        y = (cy - px_h - offset).max(wa_y + pad);
    }
    x = x.clamp(wa_x + pad, (wa_x + wa_w - px_w - pad).max(wa_x + pad));
    y = y.clamp(wa_y + pad, (wa_y + wa_h - px_h - pad).max(wa_y + pad));
    (x, y, px_w, px_h)
}

fn place_window_physical(win: &tauri::WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER},
        };
        if let Ok(hwnd_raw) = win.hwnd() {
            let hwnd = HWND(hwnd_raw.0);
            unsafe {
                let _ = SetWindowPos(hwnd, None, x, y, w.max(1), h.max(1), SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = SetWindowPos(hwnd, None, x, y, w.max(1), h.max(1), SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return;
        }
    }
    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = win.set_size(tauri::PhysicalSize::new(w.max(1) as u32, h.max(1) as u32));
}
