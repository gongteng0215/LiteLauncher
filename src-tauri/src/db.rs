use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{params, Connection, OptionalExtension};

use crate::types::{ErrorLogEntry, ItemType, LaunchItem, PinnedRecord, UsageRecord};

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS catalog_items (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                subtitle TEXT NOT NULL,
                target TEXT NOT NULL,
                item_type TEXT NOT NULL,
                keywords TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS usage (
                item_id TEXT PRIMARY KEY,
                count INTEGER NOT NULL DEFAULT 0,
                last_used_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS pinned_items (
                item_id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                subtitle TEXT NOT NULL,
                target TEXT NOT NULL,
                item_type TEXT NOT NULL,
                position INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS search_history (
                query TEXT PRIMARY KEY,
                count INTEGER NOT NULL DEFAULT 1,
                last_used_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS error_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source TEXT NOT NULL,
                message TEXT NOT NULL,
                detail TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plugin_kv (
                plugin_id TEXT NOT NULL,
                key TEXT NOT NULL,
                value TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (plugin_id, key)
            );
            ",
        )?;
        crate::litesnap::history::ensure_history_schema(&conn)?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_disabled_plugins(&self) -> HashSet<String> {
        self.get_setting("disabled_plugins")
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|list| list.into_iter().collect())
            .unwrap_or_default()
    }

    pub fn replace_catalog(&self, items: &[LaunchItem]) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM catalog_items", [])?;
        let now = now_unix_secs();
        {
            let mut stmt = tx.prepare(
                "INSERT INTO catalog_items (id, title, subtitle, target, item_type, keywords, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for item in items {
                stmt.execute(params![
                    item.id,
                    item.title,
                    item.subtitle,
                    item.target,
                    item.item_type.as_str(),
                    item.keywords,
                    now,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_catalog(&self) -> Vec<LaunchItem> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, title, subtitle, target, item_type, keywords FROM catalog_items",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], |row| {
            let item_type_raw: String = row.get(4)?;
            let target: String = row.get(3)?;
            let item_type = ItemType::from_str_lossy(&item_type_raw);
            let icon_path = if matches!(item_type, ItemType::App | ItemType::File | ItemType::Folder)
                && !target.starts_with("command:")
            {
                Some(target.clone())
            } else {
                None
            };
            Ok(LaunchItem {
                id: row.get(0)?,
                title: row.get(1)?,
                subtitle: row.get(2)?,
                target,
                item_type,
                keywords: row.get(5)?,
                pinned: false,
                provider_id: "catalog".to_string(),
                score: 0,
                copy_value: None,
                icon_path,
            })
        })
        .ok()
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn record_usage(&self, item_id: &str) {
        if let Ok(conn) = self.conn.lock() {
            let now = now_unix_secs();
            let _ = conn.execute(
                "INSERT INTO usage (item_id, count, last_used_at) VALUES (?1, 1, ?2)
                 ON CONFLICT(item_id) DO UPDATE SET
                   count = usage.count + 1,
                   last_used_at = excluded.last_used_at",
                params![item_id, now],
            );
        }
    }

    pub fn load_usage_map(&self) -> HashMap<String, UsageRecord> {
        let Ok(conn) = self.conn.lock() else {
            return HashMap::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT item_id, count, last_used_at FROM usage") else {
            return HashMap::new();
        };
        stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                UsageRecord {
                    count: row.get(1)?,
                    last_used_at: row.get(2)?,
                },
            ))
        })
        .ok()
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn record_search_history(&self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() || trimmed.len() > 200 {
            return;
        }
        if let Ok(conn) = self.conn.lock() {
            let now = now_unix_secs();
            let _ = conn.execute(
                "INSERT INTO search_history (query, count, last_used_at) VALUES (?1, 1, ?2)
                 ON CONFLICT(query) DO UPDATE SET
                   count = search_history.count + 1,
                   last_used_at = excluded.last_used_at",
                params![trimmed, now],
            );
        }
    }

    pub fn list_search_history(&self, limit: i64) -> Vec<String> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT query FROM search_history ORDER BY last_used_at DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![limit.clamp(1, 30)], |row| row.get::<_, String>(0))
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn load_pinned(&self) -> Vec<PinnedRecord> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT item_id, title, subtitle, target, item_type, position
             FROM pinned_items ORDER BY position ASC, created_at ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], |row| {
            let raw_type: String = row.get(4)?;
            Ok(PinnedRecord {
                item_id: row.get(0)?,
                title: row.get(1)?,
                subtitle: row.get(2)?,
                target: row.get(3)?,
                item_type: ItemType::from_str_lossy(&raw_type),
                position: row.get(5)?,
            })
        })
        .ok()
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn pin_item(&self, item: &LaunchItem) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let next_pos: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM pinned_items",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        conn.execute(
            "INSERT INTO pinned_items (item_id, title, subtitle, target, item_type, position, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(item_id) DO UPDATE SET
               title = excluded.title,
               subtitle = excluded.subtitle,
               target = excluded.target,
               item_type = excluded.item_type",
            params![
                item.id,
                item.title,
                item.subtitle,
                item.target,
                item.item_type.as_str(),
                next_pos,
                now_unix_secs(),
            ],
        )?;
        Ok(())
    }

    pub fn unpin_item(&self, item_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute("DELETE FROM pinned_items WHERE item_id = ?1", params![item_id])?;
        Ok(())
    }

    pub fn log_error(&self, source: &str, message: &str, detail: Option<&str>) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "INSERT INTO error_logs (source, message, detail, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![source, message, detail, now_unix_secs()],
            );
            let _ = conn.execute(
                "DELETE FROM error_logs WHERE id NOT IN (SELECT id FROM error_logs ORDER BY id DESC LIMIT 500)",
                [],
            );
        }
    }

    pub fn list_error_logs(&self, limit: i64) -> Vec<ErrorLogEntry> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, source, message, detail, created_at FROM error_logs ORDER BY id DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![limit.clamp(1, 500)], |row| {
            Ok(ErrorLogEntry {
                id: row.get(0)?,
                source: row.get(1)?,
                message: row.get(2)?,
                detail: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .ok()
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn clear_error_logs(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute("DELETE FROM error_logs", [])?;
        Ok(())
    }

    pub fn insert_snap_history(
        &self,
        file_path: &str,
        width: u32,
        height: u32,
        kind: &str,
    ) -> rusqlite::Result<i64> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        crate::litesnap::history::insert_row(&conn, file_path, width, height, kind, now_unix_secs())
    }

    pub fn list_snap_history(
        &self,
        limit: usize,
    ) -> Vec<(i64, String, u32, u32, String, i64)> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, file_path, width, height, kind, created_at
             FROM litesnap_history ORDER BY id DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![(limit.clamp(1, 100)) as i64], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .ok()
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn get_snap_history_path(&self, id: i64) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT file_path FROM litesnap_history WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn delete_snap_history(&self, id: i64) -> Option<String> {
        let path = self.get_snap_history_path(id);
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute("DELETE FROM litesnap_history WHERE id = ?1", params![id]);
        }
        path
    }

    pub fn clear_snap_history(&self) -> Vec<String> {
        let paths: Vec<String> = self
            .list_snap_history(500)
            .into_iter()
            .map(|r| r.1)
            .collect();
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute("DELETE FROM litesnap_history", []);
        }
        paths
    }

    pub fn prune_snap_history(&self, keep: usize) -> Vec<String> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let stale: Vec<(i64, String)> = conn
            .prepare(
                "SELECT id, file_path FROM litesnap_history
                 WHERE id NOT IN (SELECT id FROM litesnap_history ORDER BY id DESC LIMIT ?1)",
            )
            .ok()
            .and_then(|mut stmt| {
                stmt.query_map(params![keep as i64], |row| Ok((row.get(0)?, row.get(1)?)))
                    .ok()
                    .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        for (id, _) in &stale {
            let _ = conn.execute("DELETE FROM litesnap_history WHERE id = ?1", params![id]);
        }
        stale.into_iter().map(|(_, p)| p).collect()
    }

    pub fn plugin_kv_get(&self, plugin_id: &str, key: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT value FROM plugin_kv WHERE plugin_id = ?1 AND key = ?2",
            params![plugin_id, key],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn plugin_kv_set(&self, plugin_id: &str, key: &str, value: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO plugin_kv (plugin_id, key, value, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(plugin_id, key) DO UPDATE SET
               value = excluded.value,
               updated_at = excluded.updated_at",
            params![plugin_id, key, value, now_unix_secs()],
        )?;
        Ok(())
    }

    pub fn plugin_kv_remove(&self, plugin_id: &str, key: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "DELETE FROM plugin_kv WHERE plugin_id = ?1 AND key = ?2",
            params![plugin_id, key],
        )?;
        Ok(())
    }

    pub fn plugin_kv_clear(&self, plugin_id: &str) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute("DELETE FROM plugin_kv WHERE plugin_id = ?1", params![plugin_id]);
        }
    }
}
