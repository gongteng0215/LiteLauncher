mod autostart;
mod catalog;
mod clipboard;
mod db;
mod dictionary;
mod everything;
mod executor;
mod file_picker;
mod i18n;
mod icons;
mod litesnap;
mod plugins;
mod providers;
mod reminders;
mod search;
mod selection;
mod settings;
mod shortcut;
mod system_tools;
mod translate;
mod tray;
mod types;
mod updater;
mod widgets;
mod window;
mod windows_list;

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use catalog::IndexedEntry;
use clipboard::{ClipboardEntry, ClipboardService, ClipboardStatus};
use db::{Database, PluginReminderRecord, PluginWidgetRecord};
use dictionary::{DictBookmarkRecord, DictionaryEngine, DictionaryEntry, DictionaryLookupResult, DictionaryStatus};
use i18n::Locale;
use icons::IconCache;
use litesnap::{
    capture::CaptureMeta,
    history::SnapHistoryEntry,
    long_capture::LongCaptureProgress,
    ocr::OcrResult,
    LiteSnapState, LiteSnapStatus,
};
use plugins::{InstalledPluginInfo, MarketplaceResponse, PluginBundle, PluginManager};
use providers::ProviderRegistry;
use search::SearchScope;
use selection::{SelectionPopupPayload, SelectionState};
use serde::Serialize;
use settings::AppSettings;
use shortcut::RegisteredShortcuts;
use translate::{TranslateConfig, TranslateResult};
use tauri::{ipc::Response as IpcResponse, AppHandle, Emitter, Manager, State, WindowEvent};
use types::{
    ActionKind, ErrorLogEntry, ExecuteResponse, HomeData, ItemType, LaunchItem, SearchResponse,
    UsageRecord,
};
use updater::UpdateCheckResult;
use window::WindowState;

struct AppState {
    db: Arc<Database>,
    dictionary: Arc<DictionaryEngine>,
    clipboard: Arc<ClipboardService>,
    providers: Arc<ProviderRegistry>,
    plugins: Arc<PluginManager>,
    catalog: Arc<RwLock<Vec<IndexedEntry>>>,
    usage: Arc<RwLock<HashMap<String, UsageRecord>>>,
    icons: Arc<IconCache>,
    indexing: Arc<AtomicBool>,
    latest_search_id: Arc<AtomicU64>,
    locale: Mutex<Locale>,
    shortcuts: Mutex<RegisteredShortcuts>,
}

impl AppState {
    fn current_locale(&self) -> Locale {
        self.locale.lock().map(|g| *g).unwrap_or(Locale::ZhCn)
    }

    fn all_entries(&self, locale: Locale) -> Vec<IndexedEntry> {
        let mut entries = self.catalog.read().map(|g| g.clone()).unwrap_or_default();
        let disabled = self.db.get_disabled_plugins();
        for item in self.providers.catalog_items(locale, &disabled) {
            entries.push(IndexedEntry::from_item(item));
        }
        for item in self.plugins.launch_items(locale) {
            entries.push(IndexedEntry::from_item(item));
        }
        entries
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShellState {
    app_version: String,
    locale: String,
    shortcut: Option<String>,
    capture_shortcut: Option<String>,
    pin_shortcut: Option<String>,
    selection_shortcut: Option<String>,
    clipboard_shortcut: Option<String>,
    total_indexed: usize,
    indexing: bool,
    everything_running: bool,
    is_debug_build: bool,
    settings: AppSettings,
}

fn spawn_reindex(app: AppHandle) {
    let state = app.state::<AppState>();
    if state.indexing.swap(true, Ordering::SeqCst) {
        return;
    }
    let locale = state.current_locale();
    let app_settings = AppSettings::load(&state.db, locale);
    let scan_cfg = catalog::ScanConfig {
        scan_portable_program_files: app_settings.scan_portable_program_files,
        custom_scan_dirs: app_settings.custom_scan_dirs,
    };
    let db = Arc::clone(&state.db);
    let catalog_lock = Arc::clone(&state.catalog);
    let icons = Arc::clone(&state.icons);
    let indexing = Arc::clone(&state.indexing);

    std::thread::spawn(move || {
        let items = catalog::scan_catalog(&scan_cfg);
        if let Err(err) = db.replace_catalog(&items) {
            db.log_error("catalog", "failed to persist catalog", Some(&err.to_string()));
        }
        let entries: Vec<IndexedEntry> = items.into_iter().map(IndexedEntry::from_item).collect();
        let count = entries.len();
        if let Ok(mut guard) = catalog_lock.write() {
            *guard = entries;
        }
        icons.clear();
        indexing.store(false, Ordering::SeqCst);
        let _ = app.emit("launcher:catalog-updated", count);
    });
}

fn apply_locale(app: &AppHandle, state: &AppState, parsed: Locale) -> Result<(), String> {
    if let Ok(mut guard) = state.locale.lock() {
        *guard = parsed;
    }
    let _ = state.db.set_setting("locale", parsed.code());
    tray::refresh_tray(app, parsed).map_err(|e| e.to_string())?;
    let _ = app.emit("locale:changed", parsed.code());
    Ok(())
}

#[tauri::command]
fn get_shell_state(state: State<'_, AppState>) -> ShellState {
    let locale = state.current_locale();
    let shortcuts = state
        .shortcuts
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let total_indexed = state.catalog.read().map(|g| g.len()).unwrap_or(0);
    let indexing = state.indexing.load(Ordering::SeqCst);
    let app_settings = AppSettings::load(&state.db, locale);
    ShellState {
        app_version: updater::CURRENT_VERSION.to_string(),
        locale: locale.code().to_string(),
        shortcut: shortcuts.launcher,
        capture_shortcut: shortcuts.capture,
        pin_shortcut: shortcuts.pin,
        selection_shortcut: shortcuts.selection,
        clipboard_shortcut: shortcuts.clipboard,
        total_indexed,
        indexing,
        everything_running: everything::is_running(),
        is_debug_build: autostart::is_debug_build(),
        settings: app_settings,
    }
}

#[tauri::command]
fn set_locale(app: AppHandle, state: State<'_, AppState>, locale: String) -> Result<(), String> {
    apply_locale(&app, &state, Locale::from_str_lossy(&locale))
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppSettings {
    AppSettings::load(&state.db, state.current_locale())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let prev_locale = state.current_locale();
    let prev_settings = AppSettings::load(&state.db, prev_locale);
    let saved = settings.save(&state.db)?;
    let next_locale = Locale::from_str_lossy(&saved.locale);
    if next_locale != prev_locale {
        apply_locale(&app, &state, next_locale)?;
    }
    let scan_changed = prev_settings.scan_portable_program_files != saved.scan_portable_program_files
        || prev_settings.custom_scan_dirs != saved.custom_scan_dirs;
    let _ = app.emit("launcher:settings-updated", &saved);
    let _ = app.emit("launcher:home-updated", ());
    if scan_changed {
        spawn_reindex(app);
    }
    Ok(saved)
}

#[tauri::command]
fn get_everything_status() -> bool {
    everything::is_running()
}

#[tauri::command]
fn get_error_logs(state: State<'_, AppState>, limit: Option<i64>) -> Vec<ErrorLogEntry> {
    state.db.list_error_logs(limit.unwrap_or(100))
}

#[tauri::command]
fn clear_error_logs(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_error_logs().map_err(|e| e.to_string())
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    window::hide_main_window(&app);
}

#[tauri::command]
fn set_window_expanded(app: AppHandle, expanded: bool) {
    window::resize_and_center_on_current_monitor(&app, expanded);
}

#[tauri::command]
fn set_auto_hide_suspended(state: State<'_, WindowState>, suspended: bool) {
    state.set_auto_hide_suspended(suspended);
}

#[tauri::command]
async fn get_item_icons(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    let icons = Arc::clone(&state.icons);
    tauri::async_runtime::spawn_blocking(move || icons.get_many(paths))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_home_data(state: State<'_, AppState>) -> HomeData {
    let locale = state.current_locale();
    let app_settings = AppSettings::load(&state.db, locale);
    let pinned_records = state.db.load_pinned();
    let pinned_ids: HashSet<String> = pinned_records.iter().map(|p| p.item_id.clone()).collect();
    let pinned: Vec<LaunchItem> = pinned_records
        .into_iter()
        .map(|p| {
            let icon_path =
                if matches!(p.item_type, ItemType::App | ItemType::File | ItemType::Folder)
                    && !p.target.starts_with("command:")
                {
                    Some(p.target.clone())
                } else {
                    None
                };
            LaunchItem {
                id: p.item_id,
                title: p.title,
                subtitle: p.subtitle,
                target: p.target,
                item_type: p.item_type,
                keywords: String::new(),
                pinned: true,
                provider_id: "pinned".to_string(),
                score: 0,
                copy_value: None,
                icon_path,
            }
        })
        .collect();

    let usage_map = state.usage.read().map(|g| g.clone()).unwrap_or_default();
    let mut seen_recent_ids: HashSet<String> = HashSet::new();
    let mut recent: Vec<(i64, i64, LaunchItem)> = Vec::new();
    for entry in state.all_entries(locale) {
        if let Some(u) = usage_map.get(&entry.item.id) {
            let mut item = entry.item;
            item.pinned = pinned_ids.contains(&item.id);
            seen_recent_ids.insert(item.id.clone());
            recent.push((u.last_used_at, u.count, item));
        }
    }
    for p in &pinned {
        if seen_recent_ids.contains(&p.id) {
            continue;
        }
        if let Some(u) = usage_map.get(&p.id) {
            let mut item = p.clone();
            item.provider_id = "recent".to_string();
            recent.push((u.last_used_at, u.count, item));
        }
    }
    recent.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let recent_items: Vec<LaunchItem> = recent
        .into_iter()
        .take(app_settings.recent_limit)
        .map(|x| x.2)
        .collect();

    HomeData {
        pinned,
        recent: recent_items,
        search_history: state.db.list_search_history(8),
        total_indexed: state.catalog.read().map(|g| g.len()).unwrap_or(0),
        indexing: state.indexing.load(Ordering::SeqCst),
    }
}

#[tauri::command]
async fn search_items(
    state: State<'_, AppState>,
    query: String,
    request_id: u64,
    limit: Option<usize>,
) -> Result<SearchResponse, String> {
    state.latest_search_id.store(request_id, Ordering::Relaxed);
    let locale = state.current_locale();
    let db = Arc::clone(&state.db);
    let dictionary = Arc::clone(&state.dictionary);
    let providers = Arc::clone(&state.providers);
    let plugins = Arc::clone(&state.plugins);
    let catalog = Arc::clone(&state.catalog);
    let usage = Arc::clone(&state.usage);
    let latest_search_id = Arc::clone(&state.latest_search_id);

    tauri::async_runtime::spawn_blocking(move || {
        let app_settings = AppSettings::load(&db, locale);
        let effective_limit = limit.unwrap_or(app_settings.result_limit).clamp(5, 100);
        let (scope, sub_query) = search::parse_scope(&query);
        let disabled: HashSet<String> = app_settings.disabled_plugins.iter().cloned().collect();

        let mut entries = catalog.read().map(|g| g.clone()).unwrap_or_default();
        let total_indexed = entries.len();
        for item in providers.catalog_items(locale, &disabled) {
            entries.push(IndexedEntry::from_item(item));
        }
        for item in plugins.launch_items(locale) {
            entries.push(IndexedEntry::from_item(item));
        }

        if app_settings.enable_window_switch
            && (scope == SearchScope::Window || (scope == SearchScope::All && !sub_query.is_empty()))
        {
            for win_item in windows_list::list_open_windows() {
                entries.push(IndexedEntry::from_item(win_item));
            }
        }

        if latest_search_id.load(Ordering::Relaxed) != request_id {
            return SearchResponse {
                request_id,
                cancelled: true,
                items: Vec::new(),
                total_indexed,
            };
        }

        let mut dynamic_items = providers.query_items(&query, locale, &disabled);

        // Instant offline ECDICT dictionary preview in launcher search (`dict <word>`, `fy <word>`, or plain English word >= 2 chars).
        if scope == SearchScope::All && !sub_query.is_empty() {
            let trimmed = sub_query.trim();
            let lower = trimmed.to_lowercase();
            let explicit_dict = lower
                .strip_prefix("dict ")
                .or_else(|| lower.strip_prefix("cd "))
                .or_else(|| lower.strip_prefix("fy "))
                .or_else(|| lower.strip_prefix("查词 "))
                .map(|rest| trimmed[trimmed.len() - rest.len()..].trim());

            if let Some(q_word) = explicit_dict {
                if !q_word.is_empty() {
                    let res = dictionary.lookup(q_word);
                    if let Some(entry) = res.entry {
                        let first_line = entry
                            .translation
                            .replace("\\n", " · ")
                            .replace('\n', " · ");
                        let title = if entry.phonetic.is_empty() {
                            format!("📖 {}", entry.word)
                        } else {
                            format!("📖 {}  /{}/", entry.word, entry.phonetic)
                        };
                        dynamic_items.push(LaunchItem {
                            id: format!("dict:{}", entry.word.to_lowercase()),
                            title,
                            subtitle: first_line.clone(),
                            target: format!("command:dictionary:open:{}", entry.word),
                            item_type: ItemType::Command,
                            keywords: String::new(),
                            pinned: false,
                            provider_id: "dictionary".to_string(),
                            score: 1200,
                            copy_value: Some(first_line),
                            icon_path: None,
                        });
                    } else {
                        dynamic_items.push(LaunchItem {
                            id: format!("dict-open:{}", q_word.to_lowercase()),
                            title: format!("📖 在词典中查询「{}」", q_word),
                            subtitle: "打开离线英汉词典面板".to_string(),
                            target: format!("command:dictionary:open:{}", q_word),
                            item_type: ItemType::Command,
                            keywords: String::new(),
                            pinned: false,
                            provider_id: "dictionary".to_string(),
                            score: 1150,
                            copy_value: None,
                            icon_path: None,
                        });
                    }
                }
            } else if trimmed.len() >= 2
                && dictionary::is_english_word_or_phrase(trimmed)
                && !trimmed.contains(' ')
            {
                if let Some(entry) = dictionary.quick_lookup(trimmed) {
                    let first_line = entry
                        .translation
                        .replace("\\n", " · ")
                        .replace('\n', " · ");
                    let title = if entry.phonetic.is_empty() {
                        format!("📖 {}", entry.word)
                    } else {
                        format!("📖 {}  /{}/", entry.word, entry.phonetic)
                    };
                    dynamic_items.push(LaunchItem {
                        id: format!("dict:{}", entry.word.to_lowercase()),
                        title,
                        subtitle: first_line.clone(),
                        target: format!("command:dictionary:open:{}", entry.word),
                        item_type: ItemType::Command,
                        keywords: String::new(),
                        pinned: false,
                        provider_id: "dictionary".to_string(),
                        score: 540,
                        copy_value: Some(first_line),
                        icon_path: None,
                    });
                }
            }
        }

        let should_query_ev = app_settings.enable_everything
            && ((scope == SearchScope::File && !sub_query.is_empty())
                || (scope == SearchScope::All && sub_query.chars().count() >= 2));
        if should_query_ev {
            let max_ev = if scope == SearchScope::File {
                effective_limit as u32
            } else {
                12
            };
            let base_score = if scope == SearchScope::File { 700 } else { 220 };
            let catalog_targets: HashSet<String> = entries
                .iter()
                .map(|e| e.item.target.to_lowercase())
                .collect();
            for ev_item in everything::query_files(sub_query, max_ev, base_score) {
                if !catalog_targets.contains(&ev_item.target.to_lowercase()) {
                    dynamic_items.push(ev_item);
                }
            }
        }

        let pinned_records = db.load_pinned();
        let pinned_ids: HashSet<String> = pinned_records.iter().map(|p| p.item_id.clone()).collect();
        let existing_ids: HashSet<String> = entries.iter().map(|e| e.item.id.clone()).collect();
        let existing_targets: HashSet<String> = entries
            .iter()
            .map(|e| e.item.target.to_lowercase())
            .collect();
        for p in pinned_records {
            if existing_ids.contains(&p.item_id) || existing_targets.contains(&p.target.to_lowercase()) {
                continue;
            }
            let icon_path =
                if matches!(p.item_type, ItemType::App | ItemType::File | ItemType::Folder)
                    && !p.target.starts_with("command:")
                {
                    Some(p.target.clone())
                } else {
                    None
                };
            let (py_full, py_init) = catalog::to_pinyin_pair(&p.title);
            entries.push(IndexedEntry::from_item(LaunchItem {
                id: p.item_id,
                title: p.title.clone(),
                subtitle: p.subtitle,
                target: p.target,
                item_type: p.item_type,
                keywords: format!("{} {} {}", p.title.to_lowercase(), py_full, py_init),
                pinned: true,
                provider_id: "pinned".to_string(),
                score: 0,
                copy_value: None,
                icon_path,
            }));
        }

        let usage_map = usage.read().map(|g| g.clone()).unwrap_or_default();

        match search::run_search(
            &entries,
            dynamic_items,
            &query,
            &usage_map,
            &pinned_ids,
            effective_limit,
            request_id,
            &latest_search_id,
        ) {
            Some(items) => SearchResponse {
                request_id,
                cancelled: false,
                items,
                total_indexed,
            },
            None => SearchResponse {
                request_id,
                cancelled: true,
                items: Vec::new(),
                total_indexed,
            },
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_search(state: State<'_, AppState>, next_id: u64) {
    state.latest_search_id.store(next_id, Ordering::Relaxed);
}

#[tauri::command]
fn rebuild_index(app: AppHandle) -> ExecuteResponse {
    spawn_reindex(app);
    ExecuteResponse::ok_keep("toast.reindexing")
}

#[tauri::command]
fn pick_scan_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    win_state: State<'_, WindowState>,
) -> Result<Option<String>, String> {
    win_state.set_auto_hide_suspended(true);
    let _guard = AutoHideGuard(&win_state);
    let locale = state.current_locale();
    let title = match locale {
        Locale::ZhCn => "选择要加入索引扫描的文件夹",
        Locale::EnUs => "Select a folder to scan for apps",
    };
    #[cfg(windows)]
    let parent_hwnd = app
        .get_webview_window(window::MAIN_WINDOW_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let parent_hwnd = None;
    file_picker::pick_path(title, true, parent_hwnd)
}

struct AutoHideGuard<'a>(&'a WindowState);
impl Drop for AutoHideGuard<'_> {
    fn drop(&mut self) {
        self.0.set_auto_hide_suspended(false);
    }
}

#[tauri::command]
async fn pick_and_pin_custom(
    app: AppHandle,
    state: State<'_, AppState>,
    win_state: State<'_, WindowState>,
    pick_folder: bool,
) -> Result<ExecuteResponse, String> {
    let locale = state.current_locale();
    let title = match (locale, pick_folder) {
        (Locale::ZhCn, false) => "选择要置顶的文件或快捷方式",
        (Locale::ZhCn, true) => "选择要置顶的文件夹",
        (Locale::EnUs, false) => "Select a file or shortcut to pin",
        (Locale::EnUs, true) => "Select a folder to pin",
    }
    .to_string();

    #[cfg(windows)]
    let parent_hwnd = app
        .get_webview_window(window::MAIN_WINDOW_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let parent_hwnd = None;

    win_state.set_auto_hide_suspended(true);
    let _guard = AutoHideGuard(&win_state);

    let picked = tauri::async_runtime::spawn_blocking(move || {
        file_picker::pick_path(&title, pick_folder, parent_hwnd)
    })
    .await
    .map_err(|e| e.to_string())?;

    window::show_main_window(&app);

    let Some(path_str) = (match picked {
        Ok(p) => p,
        Err(err) => {
            state
                .db
                .log_error("file-picker", "failed to open file picker", Some(&err));
            return Ok(ExecuteResponse::err("toast.actionFailed", err));
        }
    }) else {
        return Ok(ExecuteResponse {
            ok: true,
            hide: false,
            open_settings: false,
            open_marketplace: false,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: false,
            open_plugin_id: None,
            message_key: None,
            message_detail: None,
        });
    };

    let path = Path::new(&path_str);
    let is_dir = path.is_dir();
    let ext_lower = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let display_title = if ext_lower == "lnk" {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&path_str)
            .to_string()
    } else {
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&path_str)
            .to_string()
    };

    let item_type = if is_dir {
        ItemType::Folder
    } else if matches!(ext_lower.as_str(), "lnk" | "exe" | "appref-ms") {
        ItemType::App
    } else {
        ItemType::File
    };

    let item = LaunchItem {
        id: format!("custom:{}", path_str.to_lowercase()),
        title: display_title,
        subtitle: path_str.clone(),
        target: path_str.clone(),
        item_type,
        keywords: String::new(),
        pinned: true,
        provider_id: "pinned".to_string(),
        score: 0,
        copy_value: None,
        icon_path: Some(path_str),
    };

    if let Err(err) = state.db.pin_item(&item) {
        state
            .db
            .log_error("pin", "failed to save custom pin", Some(&err.to_string()));
        return Ok(ExecuteResponse::err("toast.actionFailed", err.to_string()));
    }

    let _ = app.emit("launcher:home-updated", ());
    Ok(ExecuteResponse::ok_keep("toast.pinned"))
}

// --- LiteSnap commands ---

fn decode_data_url_png(raw: &str) -> Result<Vec<u8>, String> {
    let b64 = raw
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(raw);
    BASE64.decode(b64).map_err(|e| e.to_string())
}

#[tauri::command]
async fn litesnap_start(app: AppHandle, mode: Option<String>) -> Result<(), String> {
    let m = mode.unwrap_or_else(|| "capture".to_string());
    tauri::async_runtime::spawn_blocking(move || litesnap::start_capture_session(&app, &m))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn litesnap_get_frame_meta(snap: State<'_, LiteSnapState>) -> Option<CaptureMeta> {
    let mode = snap
        .active_mode
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "capture".to_string());
    let seq = snap.frame_seq.load(Ordering::SeqCst);
    snap.active_frame.lock().ok().and_then(|g| {
        g.as_ref().map(|f| CaptureMeta {
            x: f.x,
            y: f.y,
            width: f.width,
            height: f.height,
            mode,
            seq,
            window_rects: f.window_rects.clone(),
        })
    })
}

#[tauri::command]
fn litesnap_get_frame_bytes(snap: State<'_, LiteSnapState>) -> IpcResponse {
    let bytes = snap
        .active_frame
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|f| f.bmp_bytes.clone()))
        .unwrap_or_default();
    IpcResponse::new(bytes)
}

#[tauri::command]
fn litesnap_overlay_ready(app: AppHandle, seq: u64) {
    litesnap::show_overlay_ready(&app, seq);
}

#[tauri::command]
fn litesnap_set_monitor_lock(snap: State<'_, LiteSnapState>, locked: bool) {
    litesnap::set_monitor_switch_locked(&snap, locked);
}

#[tauri::command]
fn litesnap_copy_image(
    app: AppHandle,
    state: State<'_, AppState>,
    png_base64: String,
) -> Result<(), String> {
    let bytes = decode_data_url_png(&png_base64)?;
    let (w, h) = match litesnap::copy_png_to_clipboard(&bytes) {
        Ok(dims) => dims,
        Err(e) => {
            state.db.log_error("litesnap", "copy image failed", Some(&e));
            return Err(e);
        }
    };
    let _ = litesnap::history::record_snapshot(&app, &state.db, &bytes, w, h, "capture");
    litesnap::close_overlay(&app);
    Ok(())
}

#[tauri::command]
async fn litesnap_save_image(
    app: AppHandle,
    state: State<'_, AppState>,
    png_base64: String,
) -> Result<Option<String>, String> {
    let bytes = decode_data_url_png(&png_base64)?;
    let title = match state.current_locale() {
        Locale::ZhCn => "保存截图",
        Locale::EnUs => "Save Screenshot",
    }
    .to_string();
    let default_dir = litesnap::resolve_save_dir(&app, &state.db)
        .to_string_lossy()
        .to_string();
    let default_name = litesnap::default_save_filename("LiteSnap");

    // Hide topmost overlay so the native Windows Save As dialog opens cleanly in front.
    litesnap::hide_overlay_only(&app);

    let picked = tauri::async_runtime::spawn_blocking(move || {
        file_picker::pick_save_png(&title, Some(&default_dir), &default_name)
    })
    .await
    .map_err(|e| e.to_string())??;

    let Some(target_path) = picked else {
        // User cancelled Save As: restore overlay with annotations intact.
        litesnap::reshow_overlay(&app);
        return Ok(None);
    };

    let saved = match litesnap::write_png_to_path(&state.db, &target_path, &bytes) {
        Ok(p) => p,
        Err(e) => {
            state.db.log_error("litesnap", "save image failed", Some(&e));
            litesnap::reshow_overlay(&app);
            return Err(e);
        }
    };
    if let Ok((w, h)) = litesnap::copy_png_to_clipboard(&bytes) {
        let _ = litesnap::history::record_snapshot(&app, &state.db, &bytes, w, h, "save");
    }
    litesnap::close_overlay(&app);
    Ok(Some(saved))
}

#[tauri::command]
fn litesnap_pin_image(
    app: AppHandle,
    state: State<'_, AppState>,
    snap: State<'_, LiteSnapState>,
    png_base64: String,
    screen_x: Option<i32>,
    screen_y: Option<i32>,
) -> Result<(), String> {
    let bytes = decode_data_url_png(&png_base64)?;
    litesnap::close_overlay(&app);
    let (w, h) = match litesnap::pin_png(&snap, &bytes, screen_x, screen_y) {
        Ok(dims) => dims,
        Err(e) => {
            state.db.log_error("litesnap", "pin image failed", Some(&e));
            return Err(e);
        }
    };
    let _ = litesnap::history::record_snapshot(&app, &state.db, &bytes, w, h, "pin");
    Ok(())
}

#[tauri::command]
fn litesnap_pin_clipboard(
    state: State<'_, AppState>,
    snap: State<'_, LiteSnapState>,
) -> Result<(), String> {
    if let Err(e) = litesnap::pin_from_clipboard(&snap) {
        state
            .db
            .log_error("litesnap", "pin clipboard failed", Some(&e));
        return Err(e);
    }
    Ok(())
}

#[tauri::command]
fn litesnap_copy_color(app: AppHandle, text: String) -> Result<(), String> {
    executor::copy_text(&text)?;
    litesnap::close_overlay(&app);
    Ok(())
}

#[tauri::command]
async fn litesnap_ocr(
    state: State<'_, AppState>,
    png_base64: String,
    language: Option<String>,
) -> Result<OcrResult, String> {
    let bytes = decode_data_url_png(&png_base64)?;
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        match litesnap::ocr::recognize_png(&bytes, language.as_deref()) {
            Ok(res) => Ok(res),
            Err(e) => {
                db.log_error("litesnap-ocr", "OCR failed", Some(&e));
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OcrTranslateResult {
    ocr: OcrResult,
    translate: TranslateResult,
    dictionary_entry: Option<DictionaryEntry>,
}

#[tauri::command]
async fn litesnap_ocr_translate(
    state: State<'_, AppState>,
    png_base64: String,
) -> Result<OcrTranslateResult, String> {
    let bytes = decode_data_url_png(&png_base64)?;
    let db = Arc::clone(&state.db);
    let dict = Arc::clone(&state.dictionary);
    let default_to_zh = state.current_locale() == Locale::ZhCn;
    tauri::async_runtime::spawn_blocking(move || {
        let ocr = litesnap::ocr::recognize_png(&bytes, None).map_err(|e| {
            db.log_error("litesnap-translate", "OCR failed", Some(&e));
            e
        })?;
        let cleaned = ocr.text.trim();
        if cleaned.is_empty() {
            return Err("未识别到可翻译的文字".to_string());
        }
        // Smart route: single English word / short phrase / short Chinese term hits offline ECDICT first (zero API required!).
        if let Some(entry) = dict.quick_lookup(cleaned) {
            db.dict_record_history(&entry.word, &entry.phonetic, &entry.translation);
            let translated_text = entry.translation.replace("\\n", "\n");
            let tr = TranslateResult {
                source_text: cleaned.to_string(),
                translated_text,
                provider: "ecdict".to_string(),
                target_lang: if dictionary::is_chinese_lookup(cleaned) {
                    "en".to_string()
                } else {
                    "zh".to_string()
                },
            };
            return Ok(OcrTranslateResult {
                ocr,
                translate: tr,
                dictionary_entry: Some(entry),
            });
        }
        let cfg = TranslateConfig::load(&db);
        let tr = translate::translate_text(cleaned, &cfg, default_to_zh).map_err(|e| {
            db.log_error("litesnap-translate", "translate failed", Some(&e));
            e
        })?;
        Ok(OcrTranslateResult {
            ocr,
            translate: tr,
            dictionary_entry: None,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_translate_config(state: State<'_, AppState>) -> TranslateConfig {
    TranslateConfig::load(&state.db)
}

#[tauri::command]
fn save_translate_config(
    state: State<'_, AppState>,
    config: TranslateConfig,
) -> Result<TranslateConfig, String> {
    config.save(&state.db)
}

#[tauri::command]
async fn litesnap_start_long(
    app: AppHandle,
    snap: State<'_, LiteSnapState>,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<(), String> {
    litesnap::close_overlay(&app);
    snap.long_capture.start(&app, x, y, width, height)
}

#[tauri::command]
fn litesnap_long_status(snap: State<'_, LiteSnapState>) -> LongCaptureProgress {
    snap.long_capture.current_progress()
}

#[tauri::command]
fn litesnap_long_set_auto_scroll(
    app: AppHandle,
    snap: State<'_, LiteSnapState>,
    enabled: bool,
) -> LongCaptureProgress {
    snap.long_capture.set_auto_scroll(&app, enabled)
}

#[tauri::command]
async fn litesnap_long_finish(
    app: AppHandle,
    state: State<'_, AppState>,
    snap: State<'_, LiteSnapState>,
    action: Option<String>,
) -> Result<Option<String>, String> {
    let Some(result) = snap.long_capture.finish(&app) else {
        snap.long_capture.hide_controls(&app);
        return Ok(None);
    };

    let act = action.unwrap_or_else(|| "edit".to_string());
    let width = result.width;
    let height = result.height;

    match act.as_str() {
        "copy" => {
            if let Err(e) = litesnap::copy_rgba_to_clipboard(&result.rgba, width, height) {
                state
                    .db
                    .log_error("litesnap-long", "copy long image failed", Some(&e));
                snap.long_capture.hide_controls(&app);
                return Err(e);
            }
            snap.long_capture.hide_controls(&app);
            // Encode PNG and record history in background so clipboard copy is instantaneous.
            let handle = app.clone();
            let db = Arc::clone(&state.db);
            let rgba = result.rgba;
            std::thread::spawn(move || {
                if let Ok(png_bytes) = litesnap::capture::encode_rgba_to_png(&rgba, width, height) {
                    let _ = litesnap::history::record_snapshot(
                        &handle, &db, &png_bytes, width, height, "long",
                    );
                }
            });
            Ok(None)
        }
        "save" => {
            let _ = litesnap::copy_rgba_to_clipboard(&result.rgba, width, height);
            snap.long_capture.hide_controls(&app);

            let title = match state.current_locale() {
                Locale::ZhCn => "保存长截图",
                Locale::EnUs => "Save Long Screenshot",
            }
            .to_string();
            let default_dir = litesnap::resolve_save_dir(&app, &state.db)
                .to_string_lossy()
                .to_string();
            let default_name = litesnap::default_save_filename("LiteSnap_Long");

            // Encode PNG in parallel while the user chooses the save path in Windows Save As!
            let rgba_for_encode = result.rgba;
            let encode_handle = std::thread::spawn(move || {
                litesnap::capture::encode_rgba_to_png(&rgba_for_encode, width, height)
            });

            let picked = tauri::async_runtime::spawn_blocking(move || {
                file_picker::pick_save_png(&title, Some(&default_dir), &default_name)
            })
            .await
            .map_err(|e| e.to_string())??;

            let png_bytes = encode_handle
                .join()
                .map_err(|_| "png encoder thread panicked".to_string())??;
            let _ = litesnap::history::record_snapshot(
                &app, &state.db, &png_bytes, width, height, "long",
            );

            let Some(target_path) = picked else {
                return Ok(None);
            };
            match litesnap::write_png_to_path(&state.db, &target_path, &png_bytes) {
                Ok(path) => Ok(Some(path)),
                Err(e) => {
                    state
                        .db
                        .log_error("litesnap-long", "save long image failed", Some(&e));
                    Err(e)
                }
            }
        }
        _ => {
            snap.long_capture.hide_controls(&app);
            litesnap::open_rgba_in_editor(&app, &result.rgba, width, height)?;
            let handle = app.clone();
            let db = Arc::clone(&state.db);
            let rgba = result.rgba;
            std::thread::spawn(move || {
                if let Ok(png_bytes) = litesnap::capture::encode_rgba_to_png(&rgba, width, height) {
                    let _ = litesnap::history::record_snapshot(
                        &handle, &db, &png_bytes, width, height, "long",
                    );
                }
            });
            Ok(None)
        }
    }
}

#[tauri::command]
fn litesnap_long_cancel(app: AppHandle, snap: State<'_, LiteSnapState>) {
    snap.long_capture.cancel(&app);
}

#[tauri::command]
async fn litesnap_list_history(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<SnapHistoryEntry>, String> {
    let db = Arc::clone(&state.db);
    let max = limit.unwrap_or(24);
    tauri::async_runtime::spawn_blocking(move || {
        let rows = db.list_snap_history(max);
        rows.into_iter()
            .filter_map(|(id, file_path, width, height, kind, created_at)| {
                let bytes = litesnap::history::load_png_bytes(&file_path).ok()?;
                let thumb = Some(format!("data:image/png;base64,{}", BASE64.encode(bytes)));
                Some(SnapHistoryEntry {
                    id,
                    file_path,
                    width,
                    height,
                    kind,
                    created_at,
                    thumbnail_data_url: thumb,
                })
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn litesnap_open_history(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<(), String> {
    let path = state
        .db
        .get_snap_history_path(id)
        .ok_or_else(|| "history item not found".to_string())?;
    let bytes = litesnap::history::load_png_bytes(&path)?;
    let (rgba, width, height) = litesnap::capture::decode_png_to_rgba(&bytes)?;
    litesnap::open_rgba_in_editor(&app, &rgba, width, height)
}

#[tauri::command]
fn litesnap_copy_history(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let path = state
        .db
        .get_snap_history_path(id)
        .ok_or_else(|| "history item not found".to_string())?;
    let bytes = litesnap::history::load_png_bytes(&path)?;
    litesnap::copy_png_to_clipboard(&bytes)?;
    Ok(())
}

#[tauri::command]
fn litesnap_pin_history(
    state: State<'_, AppState>,
    snap: State<'_, LiteSnapState>,
    id: i64,
) -> Result<(), String> {
    let path = state
        .db
        .get_snap_history_path(id)
        .ok_or_else(|| "history item not found".to_string())?;
    let bytes = litesnap::history::load_png_bytes(&path)?;
    litesnap::pin_png(&snap, &bytes, None, None)?;
    Ok(())
}

#[tauri::command]
fn litesnap_delete_history(state: State<'_, AppState>, id: i64) {
    if let Some(path) = state.db.delete_snap_history(id) {
        litesnap::history::remove_file_quietly(&path);
    }
}

#[tauri::command]
fn litesnap_clear_history(state: State<'_, AppState>) {
    for path in state.db.clear_snap_history() {
        litesnap::history::remove_file_quietly(&path);
    }
}

#[tauri::command]
fn litesnap_close_overlay(app: AppHandle) {
    litesnap::close_overlay(&app);
}

#[tauri::command]
fn litesnap_toggle_pins_visibility(snap: State<'_, LiteSnapState>) -> bool {
    snap.pins.toggle_visibility()
}

#[tauri::command]
fn litesnap_toggle_pins_click_through(snap: State<'_, LiteSnapState>) -> bool {
    snap.pins.toggle_click_through()
}

#[tauri::command]
fn litesnap_close_all_pins(snap: State<'_, LiteSnapState>) -> usize {
    snap.pins.close_all()
}

#[tauri::command]
fn litesnap_get_tool_widths(state: State<'_, AppState>) -> HashMap<String, u32> {
    state
        .db
        .get_setting("litesnap_tool_widths")
        .and_then(|raw| serde_json::from_str::<HashMap<String, u32>>(&raw).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn litesnap_set_tool_widths(
    state: State<'_, AppState>,
    widths: HashMap<String, u32>,
) -> Result<(), String> {
    let clamped: HashMap<String, u32> = widths
        .into_iter()
        .map(|(k, v)| (k, v.clamp(1, 60)))
        .collect();
    let json = serde_json::to_string(&clamped).map_err(|e| e.to_string())?;
    state
        .db
        .set_setting("litesnap_tool_widths", &json)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn litesnap_get_status(
    app: AppHandle,
    state: State<'_, AppState>,
    snap: State<'_, LiteSnapState>,
) -> LiteSnapStatus {
    let shortcuts = state
        .shortcuts
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    LiteSnapStatus {
        pin_count: snap.pins.count(),
        pins_visible: snap.pins.is_visible(),
        click_through: snap.pins.is_click_through(),
        ocr_languages: litesnap::ocr::available_languages(),
        save_dir: litesnap::resolve_save_dir(&app, &state.db)
            .to_string_lossy()
            .to_string(),
        capture_shortcut: shortcuts.capture,
        pin_shortcut: shortcuts.pin,
    }
}

#[tauri::command]
async fn litesnap_pick_save_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    win_state: State<'_, WindowState>,
) -> Result<Option<String>, String> {
    let title = match state.current_locale() {
        Locale::ZhCn => "选择截图保存目录",
        Locale::EnUs => "Select screenshot save folder",
    }
    .to_string();

    #[cfg(windows)]
    let parent_hwnd = app
        .get_webview_window(window::MAIN_WINDOW_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let parent_hwnd = None;

    win_state.set_auto_hide_suspended(true);
    let _guard = AutoHideGuard(&win_state);

    let picked = tauri::async_runtime::spawn_blocking(move || {
        file_picker::pick_path(&title, true, parent_hwnd)
    })
    .await
    .map_err(|e| e.to_string())??;

    window::show_main_window(&app);

    if let Some(ref dir) = picked {
        let _ = state.db.set_setting("litesnap_save_dir", dir);
    }
    Ok(picked)
}

fn parse_window_hwnd(target: &str) -> Option<isize> {
    target.strip_prefix("window:")?.parse::<isize>().ok()
}

#[tauri::command]
fn execute_action(
    app: AppHandle,
    state: State<'_, AppState>,
    snap: State<'_, LiteSnapState>,
    item: LaunchItem,
    action: ActionKind,
    query: Option<String>,
) -> ExecuteResponse {
    match action {
        ActionKind::CloseWindow => {
            let Some(hwnd) = parse_window_hwnd(&item.target) else {
                return ExecuteResponse::err("toast.actionFailed", "invalid window handle");
            };
            return match windows_list::close_window(hwnd) {
                Ok(()) => ExecuteResponse::ok_keep("toast.windowClosed"),
                Err(e) => ExecuteResponse::err("toast.actionFailed", e),
            };
        }
        ActionKind::Pin => {
            if let Err(err) = state.db.pin_item(&item) {
                state
                    .db
                    .log_error("pin", "failed to pin item", Some(&err.to_string()));
                return ExecuteResponse::err("toast.actionFailed", err.to_string());
            }
            let _ = app.emit("launcher:home-updated", ());
            return ExecuteResponse::ok_keep("toast.pinned");
        }
        ActionKind::Unpin => {
            if let Err(err) = state.db.unpin_item(&item.id) {
                state
                    .db
                    .log_error("pin", "failed to unpin item", Some(&err.to_string()));
                return ExecuteResponse::err("toast.actionFailed", err.to_string());
            }
            let _ = app.emit("launcher:home-updated", ());
            return ExecuteResponse::ok_keep("toast.unpinned");
        }
        ActionKind::CopyPath => {
            return match executor::copy_text(&item.target) {
                Ok(()) => ExecuteResponse::ok_keep("toast.copied"),
                Err(e) => ExecuteResponse::err("toast.actionFailed", e),
            };
        }
        ActionKind::CopyValue => {
            let val = item.copy_value.as_deref().unwrap_or(&item.title);
            return match executor::copy_text(val) {
                Ok(()) => {
                    window::hide_main_window(&app);
                    ExecuteResponse::ok_hide()
                }
                Err(e) => ExecuteResponse::err("toast.actionFailed", e),
            };
        }
        ActionKind::OpenLocation => {
            window::hide_main_window(&app);
            let target = item.target.clone();
            let db = Arc::clone(&state.db);
            std::thread::spawn(move || {
                if let Err(e) = executor::open_location(&target) {
                    db.log_error("execute", &target, Some(&e));
                }
            });
            return ExecuteResponse::ok_hide();
        }
        ActionKind::RunAsAdmin => {
            record_exec(&app, &state, &item, query.as_deref());
            window::hide_main_window(&app);
            let target = item.target.clone();
            let db = Arc::clone(&state.db);
            std::thread::spawn(move || {
                if let Err(e) = executor::run_as_admin(&target) {
                    db.log_error("execute", &target, Some(&e));
                }
            });
            return ExecuteResponse::ok_hide();
        }
        ActionKind::Open => {}
    }

    if let Some(snap_cmd) = item.target.strip_prefix("command:litesnap:") {
        match snap_cmd {
            "capture" | "picker" => {
                let mode = snap_cmd.to_string();
                let handle = app.clone();
                std::thread::spawn(move || {
                    let _ = litesnap::start_capture_session(&handle, &mode);
                });
                return ExecuteResponse::ok_hide();
            }
            "pin-clipboard" => {
                return match litesnap::pin_from_clipboard(&snap) {
                    Ok(()) => {
                        window::hide_main_window(&app);
                        ExecuteResponse::ok_hide()
                    }
                    Err(e) => ExecuteResponse::err("toast.pinClipboardEmpty", e),
                };
            }
            "toggle-pins" => {
                let visible = snap.pins.toggle_visibility();
                return ExecuteResponse::ok_keep(if visible {
                    "toast.pinsShown"
                } else {
                    "toast.pinsHidden"
                });
            }
            "toggle-click-through" => {
                let on = snap.pins.toggle_click_through();
                return ExecuteResponse::ok_keep(if on {
                    "toast.pinsClickThroughOn"
                } else {
                    "toast.pinsClickThroughOff"
                });
            }
            "close-pins" => {
                let _ = snap.pins.close_all();
                return ExecuteResponse::ok_keep("toast.pinsClosed");
            }
            _ => return ExecuteResponse::err("toast.unknownCommand", snap_cmd),
        }
    }

    if let Some(hwnd) = parse_window_hwnd(&item.target) {
        return match windows_list::focus_window(hwnd) {
            Ok(()) => {
                window::hide_main_window(&app);
                ExecuteResponse::ok_hide()
            }
            Err(e) => ExecuteResponse::err("toast.actionFailed", e),
        };
    }

    if let Some(word) = item.target.strip_prefix("command:dictionary:open:") {
        return ExecuteResponse::ok_open_dictionary(Some(word.to_string()));
    }

    if let Some(plugin_id) = item.target.strip_prefix("command:plugin:open:") {
        record_exec(&app, &state, &item, query.as_deref());
        return ExecuteResponse::ok_open_plugin(plugin_id);
    }

    if let Some(sys_cmd) = item.target.strip_prefix("command:system:") {
        match sys_cmd {
            "clipboard" => return ExecuteResponse::ok_open_clipboard(),
            "dictionary" => return ExecuteResponse::ok_open_dictionary(None),
            "marketplace" => return ExecuteResponse::ok_open_marketplace(),
            "settings" => return ExecuteResponse::ok_open_settings(),
            "reindex" => {
                spawn_reindex(app);
                return ExecuteResponse::ok_keep("toast.reindexing");
            }
            "toggle-locale" => {
                let next = match state.current_locale() {
                    Locale::ZhCn => Locale::EnUs,
                    Locale::EnUs => Locale::ZhCn,
                };
                if let Err(e) = apply_locale(&app, &state, next) {
                    return ExecuteResponse::err("toast.actionFailed", e);
                }
                return ExecuteResponse::ok_keep("toast.localeChanged");
            }
            "quit" => {
                snap.long_capture.cancel(&app);
                snap.pins.close_all();
                app.exit(0);
                return ExecuteResponse::ok_hide();
            }
            _ => return ExecuteResponse::err("toast.unknownCommand", sys_cmd),
        }
    }

    if let Some(copy_val) = item.target.strip_prefix("command:copy:") {
        return match executor::copy_text(copy_val) {
            Ok(()) => {
                if let Some(q) = query.as_deref() {
                    state.db.record_search_history(q);
                }
                window::hide_main_window(&app);
                ExecuteResponse::ok_hide()
            }
            Err(e) => ExecuteResponse::err("toast.actionFailed", e),
        };
    }

    // Hide immediately and launch on a background STA thread so slow apps, UAC prompts,
    // or DDE/shell handshakes never freeze the launcher window on screen.
    record_exec(&app, &state, &item, query.as_deref());
    window::hide_main_window(&app);
    let target = item.target.clone();
    let db = Arc::clone(&state.db);
    std::thread::spawn(move || {
        if let Err(e) = executor::open_target(&target) {
            db.log_error("execute", &target, Some(&e));
        }
    });
    ExecuteResponse::ok_hide()
}

fn record_exec(
    app: &AppHandle,
    state: &State<'_, AppState>,
    item: &LaunchItem,
    query: Option<&str>,
) {
    if !item.id.starts_with("plugin:") && !item.id.starts_with("win:") && !item.id.starts_with("ev:")
    {
        state.db.record_usage(&item.id);
        let now = db::now_unix_secs();
        if let Ok(mut map) = state.usage.write() {
            let entry = map.entry(item.id.clone()).or_insert(UsageRecord {
                count: 0,
                last_used_at: now,
            });
            entry.count += 1;
            entry.last_used_at = now;
        }
        let _ = app.emit("launcher:home-updated", ());
    }
    if let Some(q) = query {
        state.db.record_search_history(q);
    }
}

#[tauri::command]
fn plugins_list_installed(state: State<'_, AppState>) -> Vec<InstalledPluginInfo> {
    state.plugins.list_installed()
}

#[tauri::command]
async fn plugins_fetch_marketplace(
    state: State<'_, AppState>,
    source_mode: Option<String>,
    custom_url: Option<String>,
) -> Result<MarketplaceResponse, String> {
    let plugins = Arc::clone(&state.plugins);
    let mode = source_mode
        .or_else(|| state.db.get_setting("plugin_registry_mode"))
        .unwrap_or_else(|| "auto".to_string());
    let custom = custom_url.or_else(|| state.db.get_setting("plugin_registry_custom_url"));
    tauri::async_runtime::spawn_blocking(move || plugins.fetch_marketplace(&mode, custom.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn plugins_install_marketplace(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_id: String,
    source_mode: Option<String>,
    custom_url: Option<String>,
) -> Result<InstalledPluginInfo, String> {
    let plugins = Arc::clone(&state.plugins);
    let db = Arc::clone(&state.db);
    let mode = source_mode
        .or_else(|| state.db.get_setting("plugin_registry_mode"))
        .unwrap_or_else(|| "auto".to_string());
    let custom = custom_url.or_else(|| state.db.get_setting("plugin_registry_custom_url"));
    let installed = tauri::async_runtime::spawn_blocking(move || {
        plugins.install_from_marketplace(&plugin_id, &mode, custom.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?;
    match installed {
        Ok(info) => {
            let _ = app.emit("launcher:plugins-updated", ());
            Ok(info)
        }
        Err(e) => {
            db.log_error("plugins", "marketplace install failed", Some(&e));
            Err(e)
        }
    }
}

#[tauri::command]
async fn plugins_install_local(
    app: AppHandle,
    state: State<'_, AppState>,
    win_state: State<'_, WindowState>,
) -> Result<Option<InstalledPluginInfo>, String> {
    let title = match state.current_locale() {
        Locale::ZhCn => "选择包含 plugin.json 的插件文件夹",
        Locale::EnUs => "Select plugin folder containing plugin.json",
    }
    .to_string();
    #[cfg(windows)]
    let parent_hwnd = app
        .get_webview_window(window::MAIN_WINDOW_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let parent_hwnd = None;

    win_state.set_auto_hide_suspended(true);
    let _guard = AutoHideGuard(&win_state);

    let picked = tauri::async_runtime::spawn_blocking(move || {
        file_picker::pick_path(&title, true, parent_hwnd)
    })
    .await
    .map_err(|e| e.to_string())??;

    window::show_main_window(&app);
    let Some(dir) = picked else {
        return Ok(None);
    };
    let info = state.plugins.install_from_local_dir(&dir)?;
    let _ = app.emit("launcher:plugins-updated", ());
    Ok(Some(info))
}

#[tauri::command]
fn plugins_uninstall(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_id: String,
) -> Result<(), String> {
    widgets::close_plugin_widgets(&app, &state.db, &plugin_id);
    state.plugins.uninstall(&state.db, &plugin_id)?;
    let _ = state.db.unpin_item(&format!("ext:{}", plugin_id));
    let _ = app.emit("launcher:plugins-updated", ());
    let _ = app.emit("launcher:home-updated", ());
    Ok(())
}

#[tauri::command]
async fn plugins_export_template(
    app: AppHandle,
    state: State<'_, AppState>,
    win_state: State<'_, WindowState>,
) -> Result<Option<String>, String> {
    let title = match state.current_locale() {
        Locale::ZhCn => "选择导出插件开发模板的目标文件夹",
        Locale::EnUs => "Select folder to export starter plugin template",
    }
    .to_string();
    #[cfg(windows)]
    let parent_hwnd = app
        .get_webview_window(window::MAIN_WINDOW_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    #[cfg(not(windows))]
    let parent_hwnd = None;

    win_state.set_auto_hide_suspended(true);
    let _guard = AutoHideGuard(&win_state);

    let picked = tauri::async_runtime::spawn_blocking(move || {
        file_picker::pick_path(&title, true, parent_hwnd)
    })
    .await
    .map_err(|e| e.to_string())??;

    window::show_main_window(&app);
    let Some(dir) = picked else {
        return Ok(None);
    };
    let created = state.plugins.export_starter_template(&dir)?;
    Ok(Some(created))
}

#[tauri::command]
fn plugins_load_bundle(state: State<'_, AppState>, plugin_id: String) -> Result<PluginBundle, String> {
    state.plugins.load_bundle(&plugin_id)
}

#[tauri::command]
async fn plugins_rpc(
    app: AppHandle,
    state: State<'_, AppState>,
    win_state: State<'_, WindowState>,
    plugin_id: String,
    method: String,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let plugins = Arc::clone(&state.plugins);
    let db = Arc::clone(&state.db);
    let is_picker = matches!(
        method.as_str(),
        "system.pickFile" | "system.saveTextFile" | "system.savePngDataUrl"
    );
    if is_picker {
        win_state.set_auto_hide_suspended(true);
    }
    let handle = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        plugins.execute_rpc(&handle, &db, &plugin_id, &method, params)
    })
    .await
    .map_err(|e| e.to_string())?;
    if is_picker {
        win_state.set_auto_hide_suspended(false);
        window::show_main_window(&app);
    }
    res
}

#[tauri::command]
fn plugins_get_registry_config(state: State<'_, AppState>) -> (String, String) {
    let mode = state
        .db
        .get_setting("plugin_registry_mode")
        .unwrap_or_else(|| "auto".to_string());
    let custom = state
        .db
        .get_setting("plugin_registry_custom_url")
        .unwrap_or_default();
    (mode, custom)
}

#[tauri::command]
fn plugins_set_registry_config(
    state: State<'_, AppState>,
    source_mode: String,
    custom_url: String,
) -> Result<(), String> {
    state
        .db
        .set_setting("plugin_registry_mode", &source_mode)
        .map_err(|e| e.to_string())?;
    state
        .db
        .set_setting("plugin_registry_custom_url", custom_url.trim())
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn plugins_open_dir(state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.plugins.plugins_dir().to_string_lossy().to_string();
    executor::open_target(&dir)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WidgetContextResponse {
    widget: PluginWidgetRecord,
    bundle: PluginBundle,
    locale: String,
    settings: AppSettings,
}

#[tauri::command]
fn widgets_get_context(
    state: State<'_, AppState>,
    widget_id: String,
) -> Result<WidgetContextResponse, String> {
    let widget = state
        .db
        .widget_get(&widget_id)
        .ok_or_else(|| format!("Widget not found: {}", widget_id))?;
    let bundle = state
        .plugins
        .load_bundle_entry(&widget.plugin_id, Some(&widget.entry))?;
    let locale = state.current_locale();
    let settings = AppSettings::load(&state.db, locale);
    Ok(WidgetContextResponse {
        widget,
        bundle,
        locale: locale.code().to_string(),
        settings,
    })
}

#[tauri::command]
fn widgets_update(
    app: AppHandle,
    state: State<'_, AppState>,
    widget_id: String,
    patch: serde_json::Value,
) -> Result<PluginWidgetRecord, String> {
    widgets::update_widget(&app, &state.db, &widget_id, &patch)
}

#[tauri::command]
fn widgets_close(
    app: AppHandle,
    state: State<'_, AppState>,
    widget_id: String,
) -> Result<(), String> {
    widgets::close_widget(&app, &state.db, &widget_id)
}

#[tauri::command]
fn widgets_open_main_plugin(
    app: AppHandle,
    plugin_id: String,
    note_id: Option<String>,
) -> Result<(), String> {
    window::show_main_window(&app);
    let _ = app.emit(
        "launcher:open-plugin",
        serde_json::json!({ "pluginId": plugin_id, "noteId": note_id.unwrap_or_default() }),
    );
    Ok(())
}

#[tauri::command]
fn reminders_get_active(state: State<'_, AppState>) -> Vec<PluginReminderRecord> {
    state.db.reminder_list_active_alerts()
}

#[tauri::command]
fn reminders_snooze(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    minutes: i64,
) -> Result<(), String> {
    let until = db::now_unix_ms() + minutes.clamp(1, 60 * 24 * 30) * 60_000;
    state
        .db
        .reminder_snooze(&id, until)
        .map_err(|e| e.to_string())?;
    let remaining = state.db.reminder_list_active_alerts();
    if remaining.is_empty() {
        reminders::hide_alert_window(&app);
    }
    let _ = app.emit("reminders:updated", serde_json::json!({ "playSound": false }));
    let _ = app.emit("plugins:data-changed", serde_json::json!({ "source": "reminders" }));
    Ok(())
}

#[tauri::command]
fn reminders_complete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    state
        .db
        .reminder_set_status(&id, "done")
        .map_err(|e| e.to_string())?;
    let remaining = state.db.reminder_list_active_alerts();
    if remaining.is_empty() {
        reminders::hide_alert_window(&app);
    }
    let _ = app.emit("reminders:updated", serde_json::json!({ "playSound": false }));
    let _ = app.emit("plugins:data-changed", serde_json::json!({ "source": "reminders" }));
    Ok(())
}

#[tauri::command]
fn reminders_dismiss(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    state
        .db
        .reminder_set_status(&id, "dismissed")
        .map_err(|e| e.to_string())?;
    let remaining = state.db.reminder_list_active_alerts();
    if remaining.is_empty() {
        reminders::hide_alert_window(&app);
    }
    let _ = app.emit("reminders:updated", serde_json::json!({ "playSound": false }));
    let _ = app.emit("plugins:data-changed", serde_json::json!({ "source": "reminders" }));
    Ok(())
}

#[tauri::command]
fn reminders_close_alert(app: AppHandle) {
    reminders::hide_alert_window(&app);
}

// ==================== Dictionary & F4 Selection Popup ====================

pub fn trigger_selection_from_shortcut(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let state = handle.state::<AppState>();
        let db = Arc::clone(&state.db);
        let dict = Arc::clone(&state.dictionary);
        let default_to_zh = state.current_locale() == Locale::ZhCn;
        selection::trigger_selection_lookup(&handle, &db, &dict, default_to_zh);
    });
}

#[tauri::command]
fn dictionary_status(state: State<'_, AppState>) -> DictionaryStatus {
    state.dictionary.status()
}

#[tauri::command]
fn dictionary_lookup(state: State<'_, AppState>, query: String) -> DictionaryLookupResult {
    state.dictionary.lookup(&query)
}

#[tauri::command]
fn dictionary_suggest(
    state: State<'_, AppState>,
    prefix: String,
    limit: Option<usize>,
) -> Vec<DictionaryEntry> {
    state.dictionary.suggest(&prefix, limit.unwrap_or(10))
}

#[tauri::command]
async fn dictionary_get_audio(
    state: State<'_, AppState>,
    word: String,
    accent: String,
) -> Result<String, String> {
    let dict = Arc::clone(&state.dictionary);
    tauri::async_runtime::spawn_blocking(move || dict.get_audio_data_url(&word, &accent))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn dictionary_download_full_pack(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictionaryStatus, String> {
    let dict = Arc::clone(&state.dictionary);
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        dict.start_download_full_pack(&handle)?;
        Ok(dict.status())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn dictionary_list_bookmarks(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Vec<DictBookmarkRecord> {
    state.db.dict_list_bookmarks(limit.unwrap_or(200))
}

#[tauri::command]
fn dictionary_record_history(
    state: State<'_, AppState>,
    word: String,
    phonetic: String,
    translation: String,
) {
    state.db.dict_record_history(&word, &phonetic, &translation);
}

#[tauri::command]
fn dictionary_toggle_favorite(
    state: State<'_, AppState>,
    word: String,
    phonetic: String,
    translation: String,
) -> bool {
    state.db.dict_toggle_favorite(&word, &phonetic, &translation)
}

#[tauri::command]
fn dictionary_set_note(state: State<'_, AppState>, word: String, note: String) {
    state.db.dict_set_note(&word, &note);
}

#[tauri::command]
fn dictionary_remove_bookmark(state: State<'_, AppState>, word: String) {
    state.db.dict_remove_bookmark(&word);
}

#[tauri::command]
fn selection_get_payload(state: State<'_, SelectionState>) -> Option<SelectionPopupPayload> {
    state.get_payload()
}

#[tauri::command]
fn selection_close_popup(app: AppHandle) {
    selection::hide_popup(&app);
}

#[tauri::command]
fn selection_open_in_dictionary(app: AppHandle, query: String) {
    selection::hide_popup(&app);
    window::show_main_window(&app);
    let _ = app.emit(
        "launcher:open-dictionary",
        serde_json::json!({ "query": query }),
    );
}

// ==================== Direct Long-Text Translation ====================

#[tauri::command]
async fn translate_text_direct(
    state: State<'_, AppState>,
    text: String,
    provider_override: Option<String>,
    target_lang_override: Option<String>,
    config_override: Option<TranslateConfig>,
) -> Result<TranslateResult, String> {
    let mut cfg = config_override.unwrap_or_else(|| TranslateConfig::load(&state.db));
    if let Some(p) = provider_override {
        if !p.trim().is_empty() {
            cfg.provider = p;
        }
    }
    if let Some(tl) = target_lang_override {
        if !tl.trim().is_empty() {
            cfg.target_lang = tl;
        }
    }
    let default_to_zh = state.current_locale() == Locale::ZhCn;
    tauri::async_runtime::spawn_blocking(move || {
        translate::translate_text(&text, &cfg, default_to_zh)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ==================== Clipboard History Workbench ====================

#[tauri::command]
fn clipboard_list(
    state: State<'_, AppState>,
    query: Option<String>,
    kind: Option<String>,
    pinned_only: Option<bool>,
    limit: Option<usize>,
) -> Vec<ClipboardEntry> {
    state.clipboard.list(
        query.as_deref(),
        kind.as_deref(),
        pinned_only.unwrap_or(false),
        limit.unwrap_or(150),
    )
}

#[tauri::command]
fn clipboard_get_status(state: State<'_, AppState>) -> ClipboardStatus {
    let (total_count, pinned_count) = state.clipboard.counts();
    let shortcut = state
        .shortcuts
        .lock()
        .ok()
        .and_then(|g| g.clipboard.clone());
    ClipboardStatus {
        paused: state.clipboard.is_paused(),
        total_count,
        pinned_count,
        shortcut,
    }
}

#[tauri::command]
fn clipboard_set_paused(state: State<'_, AppState>, paused: bool) {
    state.clipboard.set_paused(paused);
}

#[tauri::command]
async fn clipboard_copy(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    paste_after: Option<bool>,
) -> Result<(), String> {
    let svc = Arc::clone(&state.clipboard);
    let do_paste = paste_after.unwrap_or(false);
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        svc.copy_entry(id)?;
        if do_paste {
            window::hide_main_window(&handle);
            std::thread::sleep(std::time::Duration::from_millis(110));
            clipboard::send_paste_shortcut();
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn clipboard_toggle_pin(state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    state.clipboard.toggle_pin(id)
}

#[tauri::command]
fn clipboard_delete(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.clipboard.delete(id)
}

#[tauri::command]
fn clipboard_clear(state: State<'_, AppState>, keep_pinned: Option<bool>) -> Result<usize, String> {
    state.clipboard.clear(keep_pinned.unwrap_or(true))
}

// ==================== Independent Air Auto-Updater ====================

#[tauri::command]
fn updater_get_version() -> String {
    updater::CURRENT_VERSION.to_string()
}

#[tauri::command]
async fn updater_check() -> Result<UpdateCheckResult, String> {
    tauri::async_runtime::spawn_blocking(updater::check_for_update)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn updater_download_and_install(
    app: AppHandle,
    download_url: String,
    asset_name: String,
) -> Result<String, String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        updater::download_and_launch_installer(&handle, &download_url, &asset_name)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(WindowState::default())
        .manage(LiteSnapState::default())
        .manage(SelectionState::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let handle = app.handle();
            let app_data_dir = handle
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            let db_path = app_data_dir.join("litelauncher-air.db");
            let db = Arc::new(Database::open(&db_path).expect("failed to open sqlite database"));
            let dictionary = Arc::new(DictionaryEngine::open(
                &app_data_dir,
                handle.path().resource_dir().ok(),
            ));
            let clipboard = Arc::new(ClipboardService::new(Arc::clone(&db), &app_data_dir));
            let plugins = Arc::new(PluginManager::open(&app_data_dir));

            let initial_locale = db
                .get_setting("locale")
                .map(|s| Locale::from_str_lossy(&s))
                .unwrap_or_else(Locale::detect_system);

            let cached_catalog: Vec<IndexedEntry> = db
                .load_catalog()
                .into_iter()
                .map(IndexedEntry::from_item)
                .collect();
            let usage_map = db.load_usage_map();

            let db_for_reminders = Arc::clone(&db);
            let db_for_widgets = Arc::clone(&db);
            let db_for_fs_watcher = Arc::clone(&db);
            let plugins_for_widgets = Arc::clone(&plugins);
            let clipboard_for_watcher = Arc::clone(&clipboard);

            app.manage(AppState {
                db,
                dictionary,
                clipboard,
                providers: Arc::new(ProviderRegistry::with_defaults()),
                plugins,
                catalog: Arc::new(RwLock::new(cached_catalog)),
                usage: Arc::new(RwLock::new(usage_map)),
                icons: Arc::new(IconCache::default()),
                indexing: Arc::new(AtomicBool::new(false)),
                latest_search_id: Arc::new(AtomicU64::new(0)),
                locale: Mutex::new(initial_locale),
                shortcuts: Mutex::new(RegisteredShortcuts::default()),
            });

            tray::setup_tray(handle, initial_locale)?;

            let registered = shortcut::register_all_shortcuts(handle);
            if let Ok(mut guard) = app.state::<AppState>().shortcuts.lock() {
                *guard = registered;
            }
            app.state::<WindowState>().mark_shown();

            spawn_reindex(handle.clone());
            // Start background reminder scheduler for plugin DDL/schedule alerts.
            reminders::spawn_scheduler(handle.clone(), db_for_reminders);
            // Start low-CPU background clipboard history watcher.
            clipboard_for_watcher.spawn_watcher(handle.clone());
            // Auto-hide floating desktop widgets whenever a fullscreen app/video/game covers their monitor.
            widgets::spawn_fullscreen_watcher(handle.clone(), db_for_fs_watcher);

            // Pre-warm LiteSnap overlay & restore pinned desktop plugin widgets after startup.
            let prewarm_handle = handle.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(500));
                litesnap::prewarm_overlay(&prewarm_handle);
                std::thread::sleep(std::time::Duration::from_millis(250));
                widgets::restore_open_widgets(&prewarm_handle, &db_for_widgets, &plugins_for_widgets);
            });
            Ok(())
        })
        .on_window_event(|win, event| {
            if win.label() == selection::SELECTION_POPUP_LABEL {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        selection::hide_popup(win.app_handle());
                    }
                    WindowEvent::Focused(false) => {
                        let app = win.app_handle();
                        if app.state::<SelectionState>().should_hide_on_blur() {
                            selection::hide_popup(app);
                        }
                    }
                    _ => {}
                }
                return;
            }
            if win.label() == litesnap::OVERLAY_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    litesnap::close_overlay(win.app_handle());
                }
                return;
            }
            if win.label() == litesnap::long_capture::LONG_CONTROLS_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let app = win.app_handle();
                    app.state::<LiteSnapState>().long_capture.cancel(app);
                }
                return;
            }
            if win.label() == reminders::REMINDER_WINDOW_LABEL {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    reminders::hide_alert_window(win.app_handle());
                }
                return;
            }
            if widgets::is_widget_label(win.label()) {
                match event {
                    WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                        let app = win.app_handle();
                        if let Some(wv) = app.get_webview_window(win.label()) {
                            let state = app.state::<AppState>();
                            widgets::persist_window_bounds(&state.db, &wv);
                        }
                    }
                    _ => {}
                }
                return;
            }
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
            get_settings,
            save_settings,
            get_everything_status,
            get_error_logs,
            clear_error_logs,
            hide_window,
            set_window_expanded,
            set_auto_hide_suspended,
            get_item_icons,
            get_home_data,
            search_items,
            cancel_search,
            rebuild_index,
            pick_scan_folder,
            pick_and_pin_custom,
            execute_action,
            litesnap_start,
            litesnap_get_frame_meta,
            litesnap_get_frame_bytes,
            litesnap_overlay_ready,
            litesnap_set_monitor_lock,
            litesnap_copy_image,
            litesnap_save_image,
            litesnap_pin_image,
            litesnap_pin_clipboard,
            litesnap_copy_color,
            litesnap_ocr,
            litesnap_ocr_translate,
            get_translate_config,
            save_translate_config,
            litesnap_start_long,
            litesnap_long_status,
            litesnap_long_set_auto_scroll,
            litesnap_long_finish,
            litesnap_long_cancel,
            litesnap_list_history,
            litesnap_open_history,
            litesnap_copy_history,
            litesnap_pin_history,
            litesnap_delete_history,
            litesnap_clear_history,
            litesnap_close_overlay,
            litesnap_toggle_pins_visibility,
            litesnap_toggle_pins_click_through,
            litesnap_close_all_pins,
            litesnap_get_tool_widths,
            litesnap_set_tool_widths,
            litesnap_get_status,
            litesnap_pick_save_dir,
            plugins_list_installed,
            plugins_fetch_marketplace,
            plugins_install_marketplace,
            plugins_install_local,
            plugins_uninstall,
            plugins_export_template,
            plugins_load_bundle,
            plugins_rpc,
            plugins_get_registry_config,
            plugins_set_registry_config,
            plugins_open_dir,
            widgets_get_context,
            widgets_update,
            widgets_close,
            widgets_open_main_plugin,
            reminders_get_active,
            reminders_snooze,
            reminders_complete,
            reminders_dismiss,
            reminders_close_alert,
            dictionary_status,
            dictionary_lookup,
            dictionary_suggest,
            dictionary_get_audio,
            dictionary_download_full_pack,
            dictionary_list_bookmarks,
            dictionary_record_history,
            dictionary_toggle_favorite,
            dictionary_set_note,
            dictionary_remove_bookmark,
            selection_get_payload,
            selection_close_popup,
            selection_open_in_dictionary,
            translate_text_direct,
            clipboard_list,
            clipboard_get_status,
            clipboard_set_paused,
            clipboard_copy,
            clipboard_toggle_pin,
            clipboard_delete,
            clipboard_clear,
            updater_get_version,
            updater_check,
            updater_download_and_install,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LiteLauncher Air");
}
