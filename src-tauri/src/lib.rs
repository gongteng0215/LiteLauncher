mod catalog;
mod db;
mod executor;
mod i18n;
mod providers;
mod search;
mod shortcut;
mod tray;
mod types;
mod window;

use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
};

use catalog::IndexedEntry;
use db::Database;
use i18n::Locale;
use providers::ProviderRegistry;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use types::{ActionKind, ExecuteResponse, HomeData, LaunchItem, SearchResponse, UsageRecord};
use window::WindowState;

struct AppState {
    db: Arc<Database>,
    providers: ProviderRegistry,
    catalog: Arc<RwLock<Vec<IndexedEntry>>>,
    usage: RwLock<HashMap<String, UsageRecord>>,
    indexing: Arc<AtomicBool>,
    latest_search_id: AtomicU64,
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
}

fn spawn_reindex(app: AppHandle) {
    let state = app.state::<AppState>();
    if state.indexing.swap(true, Ordering::SeqCst) {
        return;
    }
    let db = Arc::clone(&state.db);
    let catalog_lock = Arc::clone(&state.catalog);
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
        indexing.store(false, Ordering::SeqCst);
        let _ = app.emit("launcher:catalog-updated", count);
    });
}

#[tauri::command]
fn get_shell_state(state: State<'_, AppState>) -> ShellState {
    let locale = state.current_locale();
    let shortcut = state.shortcut.lock().ok().and_then(|g| g.clone());
    let total_indexed = state.catalog.read().map(|g| g.len()).unwrap_or(0);
    let indexing = state.indexing.load(Ordering::SeqCst);
    ShellState {
        locale: locale.code().to_string(),
        shortcut,
        total_indexed,
        indexing,
    }
}

#[tauri::command]
fn set_locale(app: AppHandle, state: State<'_, AppState>, locale: String) -> Result<(), String> {
    let parsed = Locale::from_str_lossy(&locale);
    if let Ok(mut guard) = state.locale.lock() {
        *guard = parsed;
    }
    let _ = state.db.set_setting("locale", parsed.code());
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

#[tauri::command]
fn get_home_data(state: State<'_, AppState>) -> HomeData {
    let locale = state.current_locale();
    let pinned_records = state.db.load_pinned();
    let pinned_ids: HashSet<String> = pinned_records.iter().map(|p| p.item_id.clone()).collect();
    let pinned: Vec<LaunchItem> = pinned_records
        .into_iter()
        .map(|p| LaunchItem {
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
    let recent_items: Vec<LaunchItem> = recent.into_iter().take(12).map(|x| x.2).collect();

    HomeData {
        pinned,
        recent: recent_items,
        total_indexed: state.catalog.read().map(|g| g.len()).unwrap_or(0),
        indexing: state.indexing.load(Ordering::SeqCst),
    }
}

#[tauri::command]
fn search_items(
    state: State<'_, AppState>,
    query: String,
    request_id: u64,
    limit: Option<usize>,
) -> SearchResponse {
    state.latest_search_id.store(request_id, Ordering::Relaxed);
    let locale = state.current_locale();
    let entries = state.all_entries(locale);
    let total_indexed = state.catalog.read().map(|g| g.len()).unwrap_or(0);
    let disabled = state.db.get_disabled_plugins();
    let dynamic_items = state.providers.query_items(&query, locale, &disabled);
    let usage_map = state.usage.read().map(|g| g.clone()).unwrap_or_default();
    let pinned_ids: HashSet<String> = state
        .db
        .load_pinned()
        .into_iter()
        .map(|p| p.item_id)
        .collect();

    match search::run_search(
        &entries,
        dynamic_items,
        &query,
        &usage_map,
        &pinned_ids,
        limit.unwrap_or(30),
        request_id,
        &state.latest_search_id,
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
fn execute_action(
    app: AppHandle,
    state: State<'_, AppState>,
    item: LaunchItem,
    action: ActionKind,
    query: Option<String>,
) -> ExecuteResponse {
    match action {
        ActionKind::Pin => {
            if let Err(err) = state.db.pin_item(&item) {
                state.db.log_error("pin", "failed to pin item", Some(&err.to_string()));
                return ExecuteResponse::err("toast.actionFailed", err.to_string());
            }
            let _ = app.emit("launcher:home-updated", ());
            return ExecuteResponse::ok_keep("toast.pinned");
        }
        ActionKind::Unpin => {
            if let Err(err) = state.db.unpin_item(&item.id) {
                state.db.log_error("pin", "failed to unpin item", Some(&err.to_string()));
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

    if let Some(sys_cmd) = item.target.strip_prefix("command:system:") {
        match sys_cmd {
            "reindex" => {
                spawn_reindex(app);
                return ExecuteResponse::ok_keep("toast.reindexing");
            }
            "toggle-locale" => {
                let next = match state.current_locale() {
                    Locale::ZhCn => "en-US",
                    Locale::EnUs => "zh-CN",
                };
                if let Err(e) = set_locale(app, state, next.to_string()) {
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

fn record_exec(app: &AppHandle, state: &State<'_, AppState>, item: &LaunchItem, query: Option<&str>) {
    if !item.id.starts_with("plugin:") {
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
                providers: ProviderRegistry::with_defaults(),
                catalog: Arc::new(RwLock::new(cached_catalog)),
                usage: RwLock::new(usage_map),
                indexing: Arc::new(AtomicBool::new(false)),
                latest_search_id: AtomicU64::new(0),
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
            hide_window,
            set_auto_hide_suspended,
            get_home_data,
            search_items,
            cancel_search,
            rebuild_index,
            execute_action,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LiteLauncher");
}
