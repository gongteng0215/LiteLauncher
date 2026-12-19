use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::Database;

const MAX_HISTORY_ITEMS: usize = 60;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapHistoryEntry {
    pub id: i64,
    pub file_path: String,
    pub width: u32,
    pub height: u32,
    pub kind: String,
    pub created_at: i64,
    pub thumbnail_data_url: Option<String>,
}

pub fn history_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("litesnap-history")
}

pub fn record_snapshot(
    app: &AppHandle,
    db: &Database,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    kind: &str,
) -> Result<i64, String> {
    let dir = history_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let file_path = dir.join(format!("snap_{}_{}.png", kind, ts_ms));
    std::fs::write(&file_path, png_bytes).map_err(|e| e.to_string())?;
    let path_str = file_path.to_string_lossy().to_string();

    let id = db
        .insert_snap_history(&path_str, width, height, kind)
        .map_err(|e| e.to_string())?;

    // Prune older history entries and their files on disk.
    let stale_paths = db.prune_snap_history(MAX_HISTORY_ITEMS);
    for p in stale_paths {
        let _ = std::fs::remove_file(Path::new(&p));
    }

    Ok(id)
}

pub fn load_png_bytes(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| e.to_string())
}

pub fn remove_file_quietly(path: &str) {
    let _ = std::fs::remove_file(Path::new(path));
}

pub fn ensure_history_schema(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS litesnap_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_path TEXT NOT NULL,
            width INTEGER NOT NULL,
            height INTEGER NOT NULL,
            kind TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        ",
    )
}

pub fn insert_row(
    conn: &rusqlite::Connection,
    file_path: &str,
    width: u32,
    height: u32,
    kind: &str,
    created_at: i64,
) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO litesnap_history (file_path, width, height, kind, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![file_path, width, height, kind, created_at],
    )?;
    Ok(conn.last_insert_rowid())
}
