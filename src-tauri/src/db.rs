use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::types::{ErrorLogEntry, ItemType, LaunchItem, PinnedRecord, UsageRecord};

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginReminderRecord {
    pub id: String,
    pub plugin_id: String,
    pub note_id: String,
    pub title: String,
    pub body: String,
    pub due_at_ms: i64,
    pub fire_at_ms: i64,
    pub fired_at_ms: Option<i64>,
    pub snooze_until_ms: Option<i64>,
    pub status: String,
    pub priority: String,
    pub play_sound: bool,
    pub meta_json: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginWidgetRecord {
    pub widget_id: String,
    pub plugin_id: String,
    pub entry: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub always_on_top: bool,
    pub desktop_layer: bool,
    pub opacity: f64,
    pub collapsed: bool,
    pub locked: bool,
    pub payload_json: String,
    pub is_open: bool,
    pub updated_at: i64,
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
            CREATE TABLE IF NOT EXISTS plugin_reminders (
                id TEXT PRIMARY KEY,
                plugin_id TEXT NOT NULL,
                note_id TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '',
                due_at_ms INTEGER NOT NULL DEFAULT 0,
                fire_at_ms INTEGER NOT NULL,
                fired_at_ms INTEGER,
                snooze_until_ms INTEGER,
                status TEXT NOT NULL DEFAULT 'pending',
                priority TEXT NOT NULL DEFAULT 'normal',
                play_sound INTEGER NOT NULL DEFAULT 1,
                meta_json TEXT NOT NULL DEFAULT '{}',
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_plugin_reminders_fire
                ON plugin_reminders(status, fire_at_ms, snooze_until_ms);
            CREATE TABLE IF NOT EXISTS plugin_widgets (
                widget_id TEXT PRIMARY KEY,
                plugin_id TEXT NOT NULL,
                entry TEXT NOT NULL DEFAULT 'index.html',
                title TEXT NOT NULL DEFAULT '',
                x INTEGER NOT NULL DEFAULT 120,
                y INTEGER NOT NULL DEFAULT 120,
                width INTEGER NOT NULL DEFAULT 320,
                height INTEGER NOT NULL DEFAULT 420,
                always_on_top INTEGER NOT NULL DEFAULT 1,
                desktop_layer INTEGER NOT NULL DEFAULT 0,
                opacity REAL NOT NULL DEFAULT 0.96,
                collapsed INTEGER NOT NULL DEFAULT 0,
                locked INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL DEFAULT '{}',
                is_open INTEGER NOT NULL DEFAULT 1,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS dict_bookmarks (
                word TEXT PRIMARY KEY,
                phonetic TEXT NOT NULL DEFAULT '',
                translation TEXT NOT NULL DEFAULT '',
                note TEXT NOT NULL DEFAULT '',
                favorite INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_dict_bookmarks_updated
                ON dict_bookmarks(favorite DESC, updated_at DESC);
            CREATE TABLE IF NOT EXISTS clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                preview TEXT NOT NULL,
                content_hash TEXT NOT NULL UNIQUE,
                image_width INTEGER NOT NULL DEFAULT 0,
                image_height INTEGER NOT NULL DEFAULT 0,
                char_count INTEGER NOT NULL DEFAULT 0,
                pinned INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_clipboard_history_sort
                ON clipboard_history(pinned DESC, updated_at DESC);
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
            let _ = conn.execute("DELETE FROM plugin_reminders WHERE plugin_id = ?1", params![plugin_id]);
            let _ = conn.execute("DELETE FROM plugin_widgets WHERE plugin_id = ?1", params![plugin_id]);
        }
    }

    // ==================== Plugin Reminders ====================

    pub fn reminder_upsert(&self, rec: &PluginReminderRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO plugin_reminders (
                id, plugin_id, note_id, title, body, due_at_ms, fire_at_ms,
                fired_at_ms, snooze_until_ms, status, priority, play_sound, meta_json, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(id) DO UPDATE SET
                note_id = excluded.note_id,
                title = excluded.title,
                body = excluded.body,
                due_at_ms = excluded.due_at_ms,
                fire_at_ms = excluded.fire_at_ms,
                fired_at_ms = excluded.fired_at_ms,
                snooze_until_ms = excluded.snooze_until_ms,
                status = excluded.status,
                priority = excluded.priority,
                play_sound = excluded.play_sound,
                meta_json = excluded.meta_json,
                updated_at = excluded.updated_at",
            params![
                rec.id,
                rec.plugin_id,
                rec.note_id,
                rec.title,
                rec.body,
                rec.due_at_ms,
                rec.fire_at_ms,
                rec.fired_at_ms,
                rec.snooze_until_ms,
                rec.status,
                rec.priority,
                if rec.play_sound { 1 } else { 0 },
                rec.meta_json,
                now_unix_secs(),
            ],
        )?;
        Ok(())
    }

    pub fn reminder_list_for_plugin(&self, plugin_id: &str) -> Vec<PluginReminderRecord> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, plugin_id, note_id, title, body, due_at_ms, fire_at_ms,
                    fired_at_ms, snooze_until_ms, status, priority, play_sound, meta_json, updated_at
             FROM plugin_reminders
             WHERE plugin_id = ?1
             ORDER BY fire_at_ms ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![plugin_id], Self::map_reminder_row)
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn reminder_list_due(&self, now_ms: i64) -> Vec<PluginReminderRecord> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, plugin_id, note_id, title, body, due_at_ms, fire_at_ms,
                    fired_at_ms, snooze_until_ms, status, priority, play_sound, meta_json, updated_at
             FROM plugin_reminders
             WHERE (status = 'pending' AND fire_at_ms <= ?1)
                OR (status = 'snoozed' AND snooze_until_ms IS NOT NULL AND snooze_until_ms <= ?1)
             ORDER BY fire_at_ms ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![now_ms], Self::map_reminder_row)
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn reminder_list_active_alerts(&self) -> Vec<PluginReminderRecord> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, plugin_id, note_id, title, body, due_at_ms, fire_at_ms,
                    fired_at_ms, snooze_until_ms, status, priority, play_sound, meta_json, updated_at
             FROM plugin_reminders
             WHERE status = 'fired'
             ORDER BY due_at_ms ASC, fire_at_ms ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], Self::map_reminder_row)
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn reminder_get(&self, id: &str) -> Option<PluginReminderRecord> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT id, plugin_id, note_id, title, body, due_at_ms, fire_at_ms,
                    fired_at_ms, snooze_until_ms, status, priority, play_sound, meta_json, updated_at
             FROM plugin_reminders WHERE id = ?1",
            params![id],
            Self::map_reminder_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn reminder_mark_fired(&self, id: &str, now_ms: i64) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "UPDATE plugin_reminders
                 SET status = 'fired', fired_at_ms = ?2, snooze_until_ms = NULL, updated_at = ?3
                 WHERE id = ?1",
                params![id, now_ms, now_unix_secs()],
            );
        }
    }

    pub fn reminder_snooze(&self, id: &str, snooze_until_ms: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE plugin_reminders
             SET status = 'snoozed', snooze_until_ms = ?2, updated_at = ?3
             WHERE id = ?1",
            params![id, snooze_until_ms, now_unix_secs()],
        )?;
        Ok(())
    }

    pub fn reminder_set_status(&self, id: &str, status: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE plugin_reminders
             SET status = ?2, snooze_until_ms = NULL, updated_at = ?3
             WHERE id = ?1",
            params![id, status, now_unix_secs()],
        )?;
        Ok(())
    }

    pub fn reminder_delete(&self, plugin_id: &str, id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "DELETE FROM plugin_reminders WHERE plugin_id = ?1 AND id = ?2",
            params![plugin_id, id],
        )?;
        Ok(())
    }

    pub fn reminder_delete_by_note(&self, plugin_id: &str, note_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "DELETE FROM plugin_reminders WHERE plugin_id = ?1 AND note_id = ?2",
            params![plugin_id, note_id],
        )?;
        Ok(())
    }

    fn map_reminder_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PluginReminderRecord> {
        Ok(PluginReminderRecord {
            id: row.get(0)?,
            plugin_id: row.get(1)?,
            note_id: row.get(2)?,
            title: row.get(3)?,
            body: row.get(4)?,
            due_at_ms: row.get(5)?,
            fire_at_ms: row.get(6)?,
            fired_at_ms: row.get(7)?,
            snooze_until_ms: row.get(8)?,
            status: row.get(9)?,
            priority: row.get(10)?,
            play_sound: row.get::<_, i64>(11)? != 0,
            meta_json: row.get(12)?,
            updated_at: row.get(13)?,
        })
    }

    // ==================== Plugin Floating Widgets ====================

    pub fn widget_upsert(&self, rec: &PluginWidgetRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO plugin_widgets (
                widget_id, plugin_id, entry, title, x, y, width, height,
                always_on_top, desktop_layer, opacity, collapsed, locked, payload_json, is_open, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(widget_id) DO UPDATE SET
                entry = excluded.entry,
                title = excluded.title,
                x = excluded.x,
                y = excluded.y,
                width = excluded.width,
                height = excluded.height,
                always_on_top = excluded.always_on_top,
                desktop_layer = excluded.desktop_layer,
                opacity = excluded.opacity,
                collapsed = excluded.collapsed,
                locked = excluded.locked,
                payload_json = excluded.payload_json,
                is_open = excluded.is_open,
                updated_at = excluded.updated_at",
            params![
                rec.widget_id,
                rec.plugin_id,
                rec.entry,
                rec.title,
                rec.x,
                rec.y,
                rec.width,
                rec.height,
                if rec.always_on_top { 1 } else { 0 },
                if rec.desktop_layer { 1 } else { 0 },
                rec.opacity,
                if rec.collapsed { 1 } else { 0 },
                if rec.locked { 1 } else { 0 },
                rec.payload_json,
                if rec.is_open { 1 } else { 0 },
                now_unix_secs(),
            ],
        )?;
        Ok(())
    }

    pub fn widget_get(&self, widget_id: &str) -> Option<PluginWidgetRecord> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT widget_id, plugin_id, entry, title, x, y, width, height,
                    always_on_top, desktop_layer, opacity, collapsed, locked, payload_json, is_open, updated_at
             FROM plugin_widgets WHERE widget_id = ?1",
            params![widget_id],
            Self::map_widget_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn widget_list_for_plugin(&self, plugin_id: &str) -> Vec<PluginWidgetRecord> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT widget_id, plugin_id, entry, title, x, y, width, height,
                    always_on_top, desktop_layer, opacity, collapsed, locked, payload_json, is_open, updated_at
             FROM plugin_widgets
             WHERE plugin_id = ?1
             ORDER BY updated_at DESC",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![plugin_id], Self::map_widget_row)
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn widget_list_all_open(&self) -> Vec<PluginWidgetRecord> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT widget_id, plugin_id, entry, title, x, y, width, height,
                    always_on_top, desktop_layer, opacity, collapsed, locked, payload_json, is_open, updated_at
             FROM plugin_widgets
             WHERE is_open = 1
             ORDER BY updated_at ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], Self::map_widget_row)
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn widget_set_open(&self, widget_id: &str, is_open: bool) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "UPDATE plugin_widgets SET is_open = ?2, updated_at = ?3 WHERE widget_id = ?1",
                params![widget_id, if is_open { 1 } else { 0 }, now_unix_secs()],
            );
        }
    }

    pub fn widget_update_bounds(&self, widget_id: &str, x: i32, y: i32, width: i32, height: i32) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "UPDATE plugin_widgets SET x = ?2, y = ?3, width = ?4, height = ?5, updated_at = ?6 WHERE widget_id = ?1",
                params![widget_id, x, y, width, height, now_unix_secs()],
            );
        }
    }

    fn map_widget_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PluginWidgetRecord> {
        Ok(PluginWidgetRecord {
            widget_id: row.get(0)?,
            plugin_id: row.get(1)?,
            entry: row.get(2)?,
            title: row.get(3)?,
            x: row.get(4)?,
            y: row.get(5)?,
            width: row.get(6)?,
            height: row.get(7)?,
            always_on_top: row.get::<_, i64>(8)? != 0,
            desktop_layer: row.get::<_, i64>(9)? != 0,
            opacity: row.get(10)?,
            collapsed: row.get::<_, i64>(11)? != 0,
            locked: row.get::<_, i64>(12)? != 0,
            payload_json: row.get(13)?,
            is_open: row.get::<_, i64>(14)? != 0,
            updated_at: row.get(15)?,
        })
    }

    // ==================== Dictionary History & Vocabulary Bookmarks ====================

    pub fn dict_list_bookmarks(&self, limit: usize) -> Vec<crate::dictionary::DictBookmarkRecord> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT word, phonetic, translation, note, favorite, updated_at
             FROM dict_bookmarks
             ORDER BY updated_at DESC
             LIMIT ?1",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![limit.clamp(1, 500) as i64], |r| {
            Ok(crate::dictionary::DictBookmarkRecord {
                word: r.get(0)?,
                phonetic: r.get(1)?,
                translation: r.get(2)?,
                note: r.get(3)?,
                favorite: r.get::<_, i64>(4)? != 0,
                updated_at: r.get(5)?,
            })
        })
        .ok()
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn dict_record_history(&self, word: &str, phonetic: &str, translation: &str) {
        let clean = word.trim();
        if clean.is_empty() {
            return;
        }
        let Ok(conn) = self.conn.lock() else {
            return;
        };
        let preview = translation
            .replace("\\n", " ")
            .replace('\n', " ")
            .chars()
            .take(120)
            .collect::<String>();
        let _ = conn.execute(
            "INSERT INTO dict_bookmarks (word, phonetic, translation, note, favorite, updated_at)
             VALUES (?1, ?2, ?3, '', 0, ?4)
             ON CONFLICT(word) DO UPDATE SET
               phonetic = CASE WHEN excluded.phonetic != '' THEN excluded.phonetic ELSE dict_bookmarks.phonetic END,
               translation = CASE WHEN excluded.translation != '' THEN excluded.translation ELSE dict_bookmarks.translation END,
               updated_at = excluded.updated_at",
            params![clean, phonetic, preview, now_unix_secs()],
        );
        // Prune non-favorite history entries beyond 60
        let _ = conn.execute(
            "DELETE FROM dict_bookmarks
             WHERE favorite = 0 AND word NOT IN (
               SELECT word FROM dict_bookmarks WHERE favorite = 0 ORDER BY updated_at DESC LIMIT 60
             )",
            [],
        );
    }

    pub fn dict_toggle_favorite(&self, word: &str, phonetic: &str, translation: &str) -> bool {
        let clean = word.trim();
        if clean.is_empty() {
            return false;
        }
        let Ok(conn) = self.conn.lock() else {
            return false;
        };
        let existing: Option<i64> = conn
            .query_row(
                "SELECT favorite FROM dict_bookmarks WHERE word = ?1",
                params![clean],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        let next = existing.map(|v| v == 0).unwrap_or(true);
        let preview = translation
            .replace("\\n", " ")
            .replace('\n', " ")
            .chars()
            .take(120)
            .collect::<String>();
        let _ = conn.execute(
            "INSERT INTO dict_bookmarks (word, phonetic, translation, note, favorite, updated_at)
             VALUES (?1, ?2, ?3, '', ?4, ?5)
             ON CONFLICT(word) DO UPDATE SET
               favorite = excluded.favorite,
               phonetic = CASE WHEN excluded.phonetic != '' THEN excluded.phonetic ELSE dict_bookmarks.phonetic END,
               translation = CASE WHEN excluded.translation != '' THEN excluded.translation ELSE dict_bookmarks.translation END,
               updated_at = excluded.updated_at",
            params![clean, phonetic, preview, if next { 1 } else { 0 }, now_unix_secs()],
        );
        next
    }

    pub fn dict_set_note(&self, word: &str, note: &str) {
        let clean = word.trim();
        if clean.is_empty() {
            return;
        }
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "UPDATE dict_bookmarks SET note = ?2, updated_at = ?3 WHERE word = ?1",
                params![clean, note, now_unix_secs()],
            );
        }
    }

    pub fn dict_remove_bookmark(&self, word: &str) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute("DELETE FROM dict_bookmarks WHERE word = ?1", params![word.trim()]);
        }
    }

    // ==================== Clipboard History ====================

    pub fn clipboard_upsert(
        &self,
        kind: &str,
        content: &str,
        preview: &str,
        content_hash: &str,
        image_width: i32,
        image_height: i32,
        char_count: i32,
    ) -> rusqlite::Result<()> {
        let now = now_unix_ms();
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO clipboard_history
                (kind, content, preview, content_hash, image_width, image_height, char_count, pinned, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?8)
             ON CONFLICT(content_hash) DO UPDATE SET
                preview = excluded.preview,
                updated_at = excluded.updated_at",
            params![kind, content, preview, content_hash, image_width, image_height, char_count, now],
        )?;
        Ok(())
    }

    pub fn clipboard_list(
        &self,
        query: &str,
        kind: &str,
        pinned_only: bool,
        limit: usize,
    ) -> Vec<crate::clipboard::ClipboardEntry> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let mut clauses: Vec<String> = Vec::new();
        let mut bind_vals: Vec<rusqlite::types::Value> = Vec::new();

        if pinned_only {
            clauses.push("pinned = 1".to_string());
        }
        if !kind.is_empty() && kind != "all" {
            bind_vals.push(rusqlite::types::Value::Text(kind.to_string()));
            clauses.push(format!("kind = ?{}", bind_vals.len()));
        }
        let q = query.trim();
        if !q.is_empty() {
            let pat = format!("%{}%", q);
            bind_vals.push(rusqlite::types::Value::Text(pat.clone()));
            let p1 = bind_vals.len();
            bind_vals.push(rusqlite::types::Value::Text(pat));
            let p2 = bind_vals.len();
            clauses.push(format!("(content LIKE ?{} OR preview LIKE ?{})", p1, p2));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        bind_vals.push(rusqlite::types::Value::Integer(limit.clamp(1, 300) as i64));
        let limit_param = bind_vals.len();
        let sql = format!(
            "SELECT id, kind, content, preview, image_width, image_height, char_count, pinned, created_at, updated_at
             FROM clipboard_history
             {}
             ORDER BY pinned DESC, updated_at DESC
             LIMIT ?{}",
            where_sql, limit_param
        );

        let Ok(mut stmt) = conn.prepare(&sql) else {
            return Vec::new();
        };
        let params_refs: Vec<&dyn rusqlite::ToSql> =
            bind_vals.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
        stmt.query_map(params_refs.as_slice(), Self::map_clipboard_row)
            .ok()
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn clipboard_get(&self, id: i64) -> Option<crate::clipboard::ClipboardEntry> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT id, kind, content, preview, image_width, image_height, char_count, pinned, created_at, updated_at
             FROM clipboard_history WHERE id = ?1",
            params![id],
            Self::map_clipboard_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn clipboard_counts(&self) -> (usize, usize) {
        let Ok(conn) = self.conn.lock() else {
            return (0, 0);
        };
        let total: usize = conn
            .query_row("SELECT COUNT(*) FROM clipboard_history", [], |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as usize)
            .unwrap_or(0);
        let pinned: usize = conn
            .query_row("SELECT COUNT(*) FROM clipboard_history WHERE pinned = 1", [], |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as usize)
            .unwrap_or(0);
        (total, pinned)
    }

    pub fn clipboard_touch(&self, id: i64) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "UPDATE clipboard_history SET updated_at = ?2 WHERE id = ?1",
                params![id, now_unix_ms()],
            );
        }
    }

    pub fn clipboard_toggle_pin(&self, id: i64) -> rusqlite::Result<bool> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let cur: i64 = conn
            .query_row(
                "SELECT pinned FROM clipboard_history WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let next = if cur == 0 { 1 } else { 0 };
        conn.execute(
            "UPDATE clipboard_history SET pinned = ?2 WHERE id = ?1",
            params![id, next],
        )?;
        Ok(next != 0)
    }

    pub fn clipboard_delete(&self, id: i64) -> rusqlite::Result<Option<String>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let img_path: Option<String> = conn
            .query_row(
                "SELECT content FROM clipboard_history WHERE id = ?1 AND kind = 'image'",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        conn.execute("DELETE FROM clipboard_history WHERE id = ?1", params![id])?;
        Ok(img_path)
    }

    pub fn clipboard_clear(&self, keep_pinned: bool) -> rusqlite::Result<Vec<String>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let select_sql = if keep_pinned {
            "SELECT content FROM clipboard_history WHERE pinned = 0 AND kind = 'image'"
        } else {
            "SELECT content FROM clipboard_history WHERE kind = 'image'"
        };
        let mut paths = Vec::new();
        if let Ok(mut stmt) = conn.prepare(select_sql) {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for p in rows.flatten() {
                    paths.push(p);
                }
            }
        }
        let delete_sql = if keep_pinned {
            "DELETE FROM clipboard_history WHERE pinned = 0"
        } else {
            "DELETE FROM clipboard_history"
        };
        conn.execute(delete_sql, [])?;
        Ok(paths)
    }

    pub fn clipboard_prune(&self, max_unpinned: usize) -> Vec<String> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let mut removed_imgs = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT content FROM clipboard_history
             WHERE pinned = 0 AND kind = 'image' AND id NOT IN (
                SELECT id FROM clipboard_history WHERE pinned = 0 ORDER BY updated_at DESC LIMIT ?1
             )",
        ) {
            if let Ok(rows) = stmt.query_map(params![max_unpinned as i64], |r| r.get::<_, String>(0)) {
                for p in rows.flatten() {
                    removed_imgs.push(p);
                }
            }
        }
        let _ = conn.execute(
            "DELETE FROM clipboard_history
             WHERE pinned = 0 AND id NOT IN (
                SELECT id FROM clipboard_history WHERE pinned = 0 ORDER BY updated_at DESC LIMIT ?1
             )",
            params![max_unpinned as i64],
        );
        removed_imgs
    }

    fn map_clipboard_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<crate::clipboard::ClipboardEntry> {
        Ok(crate::clipboard::ClipboardEntry {
            id: row.get(0)?,
            kind: row.get(1)?,
            content: row.get(2)?,
            preview: row.get(3)?,
            image_width: row.get(4)?,
            image_height: row.get(5)?,
            char_count: row.get(6)?,
            pinned: row.get::<_, i64>(7)? != 0,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
            thumbnail_data_url: None,
        })
    }
}
