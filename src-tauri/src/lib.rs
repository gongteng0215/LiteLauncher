mod autostart;
mod catalog;
mod db;
mod everything;
mod executor;
mod file_picker;
mod i18n;
mod icons;
mod providers;
mod search;
mod settings;
mod shortcut;
mod tray;
mod types;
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

use catalog::IndexedEntry;
use db::Database;
use i18n::Locale;
use icons::IconCache;
use providers::ProviderRegistry;
use search::SearchScope;
use serde::Serialize;
use settings::AppSettings;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use types::{
    ActionKind, ErrorLogEntry, ExecuteResponse, HomeData, ItemType, LaunchItem, SearchResponse,
    UsageRecord,
};
use window::WindowState;

struct AppState {
    db: Arc<Database>,
    providers: Arc<ProviderRegistry>,
    catalog: Arc<RwLock<Vec<IndexedEntry>>>,
    usage: Arc<RwLock<HashMap<String, UsageRecord>>>,
    icons: Arc<IconCache>,
    indexing: Arc<AtomicBool>,
    latest_search_id: Arc<AtomicU64>,
    locale: Mutex<Locale>,
    shortcut: Mutex<Option<String>>,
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
        entries
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShellState {
    locale: String,
    shortcut: Option<String>,
    total_indexed: usize,
    indexing: bool,
    everything_running: bool,
    settings: AppSettings,
}

fn spawn_reindex(app: AppHandle) {
    let state = app.state::<AppState>();
    if state.indexing.swap(true, Ordering::SeqCst) {
        return;
    }
    let db = Arc::clone(&state.db);
    let catalog_lock = Arc::clone(&state.catalog);
    let icons = Arc::clone(&state.icons);
    let indexing = Arc::clone(&state.indexing);

    std::thread::spawn(move || {
        let items = catalog::scan_default_catalog();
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
    let shortcut = state.shortcut.lock().ok().and_then(|g| g.clone());
    let total_indexed = state.catalog.read().map(|g| g.len()).unwrap_or(0);
    let indexing = state.indexing.load(Ordering::SeqCst);
    let app_settings = AppSettings::load(&state.db, locale);
    ShellState {
        locale: locale.code().to_string(),
        shortcut,
        total_indexed,
        indexing,
        everything_running: everything::is_running(),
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
    let saved = settings.save(&state.db)?;
    let next_locale = Locale::from_str_lossy(&saved.locale);
    if next_locale != prev_locale {
        apply_locale(&app, &state, next_locale)?;
    }
    let _ = app.emit("launcher:settings-updated", &saved);
    let _ = app.emit("launcher:home-updated", ());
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
            let icon_path = if matches!(p.item_type, ItemType::App | ItemType::File | ItemType::Folder)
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
    let mut recent: Vec<(i64, i64, LaunchItem)> = Vec::new();
    for entry in state.all_entries(locale) {
        if pinned_ids.contains(&entry.item.id) {
            continue;
        }
        if let Some(u) = usage_map.get(&entry.item.id) {
            recent.push((u.last_used_at, u.count, entry.item));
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
    let providers = Arc::clone(&state.providers);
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

        // Open windows (when enabled and either win: scope or non-empty All query).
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

        // Everything IPC file search (deduplicated against catalog targets).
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

        let usage_map = usage.read().map(|g| g.clone()).unwrap_or_default();
        let pinned_ids: HashSet<String> =
            db.load_pinned().into_iter().map(|p| p.item_id).collect();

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

    // Refocus launcher window cleanly after the modal picker closes.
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

    // Strip .lnk suffix for display while preserving original shortcut path as target.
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

fn parse_window_hwnd(target: &str) -> Option<isize> {
    target.strip_prefix("window:")?.parse::<isize>().ok()
}

#[tauri::command]
fn execute_action(
    app: AppHandle,
    state: State<'_, AppState>,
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
            return match executor::open_location(&item.target) {
                Ok(()) => {
                    window::hide_main_window(&app);
                    ExecuteResponse::ok_hide()
                }
                Err(e) => ExecuteResponse::err("toast.actionFailed", e),
            };
        }
        ActionKind::RunAsAdmin => {
            return match executor::run_as_admin(&item.target) {
                Ok(()) => {
                    record_exec(&app, &state, &item, query.as_deref());
                    window::hide_main_window(&app);
                    ExecuteResponse::ok_hide()
                }
                Err(e) => {
                    state.db.log_error("execute", &item.target, Some(&e));
                    ExecuteResponse::err("toast.launchFailed", e)
                }
            };
        }
        ActionKind::Open => {}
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

    if let Some(sys_cmd) = item.target.strip_prefix("command:system:") {
        match sys_cmd {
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

    match executor::open_target(&item.target) {
        Ok(()) => {
            record_exec(&app, &state, &item, query.as_deref());
            window::hide_main_window(&app);
            ExecuteResponse::ok_hide()
        }
        Err(e) => {
            state.db.log_error("execute", &item.target, Some(&e));
            ExecuteResponse::err("toast.launchFailed", e)
        }
    }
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(WindowState::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let handle = app.handle();
            let db_path = handle
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir")
                .join("litelauncher.db");
            let db = Arc::new(Database::open(&db_path).expect("failed to open sqlite database"));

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

            app.manage(AppState {
                db,
                providers: Arc::new(ProviderRegistry::with_defaults()),
                catalog: Arc::new(RwLock::new(cached_catalog)),
                usage: Arc::new(RwLock::new(usage_map)),
                icons: Arc::new(IconCache::default()),
                indexing: Arc::new(AtomicBool::new(false)),
                latest_search_id: Arc::new(AtomicU64::new(0)),
                locale: Mutex::new(initial_locale),
                shortcut: Mutex::new(None),
            });

            tray::setup_tray(handle, initial_locale)?;

            let registered = shortcut::register_default_shortcut(handle);
            if let Ok(mut guard) = app.state::<AppState>().shortcut.lock() {
                *guard = registered;
            }
            app.state::<WindowState>().mark_shown();

            spawn_reindex(handle.clone());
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
            get_settings,
            save_settings,
            get_everything_status,
            get_error_logs,
            clear_error_logs,
            hide_window,
            set_auto_hide_suspended,
            get_item_icons,
            get_home_data,
            search_items,
            cancel_search,
            rebuild_index,
            pick_and_pin_custom,
            execute_action,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LiteLauncher");
}
