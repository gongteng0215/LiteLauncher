//! LiteLauncher Air Plugin Standard v1 — external plugin loader, GitHub Marketplace
//! registry client, local folder installer, template exporter, and permission-gated RPC host.
//!
//! By design, ZERO tool plugins are installed by default. Users install plugins on demand
//! from the GitHub Marketplace or from a local plugin folder containing `plugin.json`.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::RwLock,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    db::{now_unix_ms, Database, PluginReminderRecord},
    executor, file_picker,
    i18n::Locale,
    reminders, system_tools,
    types::{ItemType, LaunchItem},
    widgets,
};

pub const GITHUB_RAW_PLUGINS_BASE: &str =
    "https://raw.githubusercontent.com/gongteng0215/LiteLauncher/rust-rewrite/plugins";
pub const JSDELIVR_PLUGINS_BASE: &str =
    "https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@rust-rewrite/plugins";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalizedText {
    #[serde(rename = "zh-CN")]
    pub zh_cn: String,
    #[serde(rename = "en-US")]
    pub en_us: String,
}

impl LocalizedText {
    pub fn pick(&self, locale: Locale) -> &str {
        match locale {
            Locale::ZhCn => {
                if self.zh_cn.is_empty() {
                    &self.en_us
                } else {
                    &self.zh_cn
                }
            }
            Locale::EnUs => {
                if self.en_us.is_empty() {
                    &self.zh_cn
                } else {
                    &self.en_us
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    #[serde(default = "default_api_version")]
    pub api_version: String,
    pub id: String,
    pub name: LocalizedText,
    pub description: LocalizedText,
    pub version: String,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default = "default_files")]
    pub files: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub homepage: Option<String>,
}

fn default_api_version() -> String {
    "1.0".to_string()
}
fn default_author() -> String {
    "Community".to_string()
}
fn default_category() -> String {
    "utility".to_string()
}
fn default_icon() -> String {
    "puzzle".to_string()
}
fn default_entry() -> String {
    "index.html".to_string()
}
fn default_files() -> Vec<String> {
    vec!["index.html".to_string()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryDocument {
    #[serde(default = "default_api_version")]
    pub api_version: String,
    #[serde(default)]
    pub updated_at: Option<String>,
    pub plugins: Vec<RegistryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryEntry {
    pub id: String,
    pub name: LocalizedText,
    pub description: LocalizedText,
    pub version: String,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Folder path relative to the registry base (defaults to `<id>`).
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default = "default_files")]
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginInfo {
    pub manifest: PluginManifest,
    pub dir: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplacePluginItem {
    pub id: String,
    pub name: LocalizedText,
    pub description: LocalizedText,
    pub version: String,
    pub author: String,
    pub category: String,
    pub keywords: Vec<String>,
    pub icon: String,
    pub permissions: Vec<String>,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceResponse {
    pub source_used: String,
    pub plugins: Vec<MarketplacePluginItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginBundle {
    pub manifest: PluginManifest,
    pub html: String,
}

pub struct PluginManager {
    plugins_dir: PathBuf,
    installed: RwLock<Vec<InstalledPluginInfo>>,
}

impl PluginManager {
    pub fn open(app_data_dir: &Path) -> Self {
        let plugins_dir = app_data_dir.join("plugins");
        let _ = std::fs::create_dir_all(&plugins_dir);
        let mgr = Self {
            plugins_dir,
            installed: RwLock::new(Vec::new()),
        };
        mgr.reload();
        mgr
    }

    pub fn plugins_dir(&self) -> &Path {
        &self.plugins_dir
    }

    pub fn reload(&self) {
        let mut found = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.plugins_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let manifest_path = path.join("plugin.json");
                if let Ok(raw) = std::fs::read_to_string(&manifest_path) {
                    if let Ok(manifest) = serde_json::from_str::<PluginManifest>(&raw) {
                        if is_valid_plugin_id(&manifest.id) {
                            let source = std::fs::read_to_string(path.join(".source"))
                                .unwrap_or_else(|_| "marketplace".to_string());
                            found.push(InstalledPluginInfo {
                                manifest,
                                dir: path.to_string_lossy().to_string(),
                                source: source.trim().to_string(),
                            });
                        }
                    }
                }
            }
        }
        // Keep password generator first if installed, then alphabetical by id.
        found.sort_by(|a, b| {
            let a_pwd = a.manifest.id == "com.litelauncher.password";
            let b_pwd = b.manifest.id == "com.litelauncher.password";
            b_pwd
                .cmp(&a_pwd)
                .then_with(|| a.manifest.id.cmp(&b.manifest.id))
        });
        if let Ok(mut guard) = self.installed.write() {
            *guard = found;
        }
    }

    pub fn list_installed(&self) -> Vec<InstalledPluginInfo> {
        self.installed
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn get_installed(&self, plugin_id: &str) -> Option<InstalledPluginInfo> {
        self.installed
            .read()
            .ok()?
            .iter()
            .find(|p| p.manifest.id == plugin_id)
            .cloned()
    }

    /// Converts ONLY installed plugins into searchable launcher items.
    pub fn launch_items(&self, locale: Locale) -> Vec<LaunchItem> {
        self.list_installed()
            .into_iter()
            .map(|info| {
                let m = &info.manifest;
                let mut kw = m.keywords.clone();
                kw.push(m.name.zh_cn.clone());
                kw.push(m.name.en_us.clone());
                kw.push(m.category.clone());
                kw.push("plugin".to_string());
                kw.push("插件".to_string());
                LaunchItem {
                    id: format!("ext:{}", m.id),
                    title: m.name.pick(locale).to_string(),
                    subtitle: m.description.pick(locale).to_string(),
                    target: format!("command:plugin:open:{}", m.id),
                    item_type: ItemType::Plugin,
                    keywords: kw.join(" "),
                    pinned: false,
                    provider_id: "plugins".to_string(),
                    score: 0,
                    copy_value: None,
                    icon_path: None,
                }
            })
            .collect()
    }

    pub fn load_bundle(&self, plugin_id: &str) -> Result<PluginBundle, String> {
        self.load_bundle_entry(plugin_id, None)
    }

    pub fn load_bundle_entry(
        &self,
        plugin_id: &str,
        entry_override: Option<&str>,
    ) -> Result<PluginBundle, String> {
        let info = self
            .get_installed(plugin_id)
            .ok_or_else(|| format!("Plugin not installed: {}", plugin_id))?;
        let entry_raw = entry_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&info.manifest.entry);
        let entry_rel = sanitize_relative_path(entry_raw)?;
        let entry_path = Path::new(&info.dir).join(&entry_rel);
        let raw_html = std::fs::read_to_string(&entry_path)
            .map_err(|e| format!("Failed to read plugin entry {}: {}", entry_rel, e))?;
        let html = inline_plugin_assets(Path::new(&info.dir), raw_html);
        Ok(PluginBundle {
            manifest: info.manifest,
            html,
        })
    }

    pub fn uninstall(&self, db: &Database, plugin_id: &str) -> Result<(), String> {
        if !is_valid_plugin_id(plugin_id) {
            return Err("Invalid plugin id".to_string());
        }
        let target_dir = self.plugins_dir.join(plugin_id);
        if target_dir.exists() {
            std::fs::remove_dir_all(&target_dir).map_err(|e| e.to_string())?;
        }
        db.plugin_kv_clear(plugin_id);
        self.reload();
        Ok(())
    }

    pub fn install_from_local_dir(&self, source_dir: &str) -> Result<InstalledPluginInfo, String> {
        let src = Path::new(source_dir);
        if !src.is_dir() {
            return Err("Selected path is not a folder".to_string());
        }
        let manifest_path = src.join("plugin.json");
        let raw = std::fs::read_to_string(&manifest_path)
            .map_err(|_| "Folder does not contain a valid plugin.json".to_string())?;
        let manifest: PluginManifest =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid plugin.json: {}", e))?;
        validate_manifest(&manifest)?;

        let entry_rel = sanitize_relative_path(&manifest.entry)?;
        if !src.join(&entry_rel).is_file() {
            return Err(format!("Entry file missing: {}", entry_rel));
        }

        let dst = self.plugins_dir.join(&manifest.id);
        if dst.exists() {
            std::fs::remove_dir_all(&dst).map_err(|e| e.to_string())?;
        }
        copy_dir_recursive(src, &dst)?;
        let _ = std::fs::write(dst.join(".source"), "local");

        self.reload();
        self.get_installed(&manifest.id)
            .ok_or_else(|| "Failed to load installed plugin".to_string())
    }

    pub fn fetch_marketplace(
        &self,
        source_mode: &str,
        custom_url: Option<&str>,
    ) -> Result<MarketplaceResponse, String> {
        let (doc, used) = fetch_registry_doc(source_mode, custom_url)?;
        let installed_map: HashMap<String, String> = self
            .list_installed()
            .into_iter()
            .map(|p| (p.manifest.id, p.manifest.version))
            .collect();

        let plugins = doc
            .plugins
            .into_iter()
            .map(|entry| {
                let installed_version = installed_map.get(&entry.id).cloned();
                let installed = installed_version.is_some();
                let update_available = installed_version
                    .as_deref()
                    .map(|v| v != entry.version)
                    .unwrap_or(false);
                MarketplacePluginItem {
                    id: entry.id,
                    name: entry.name,
                    description: entry.description,
                    version: entry.version,
                    author: entry.author,
                    category: entry.category,
                    keywords: entry.keywords,
                    icon: entry.icon,
                    permissions: entry.permissions,
                    installed,
                    installed_version,
                    update_available,
                }
            })
            .collect();

        Ok(MarketplaceResponse {
            source_used: used,
            plugins,
        })
    }

    pub fn install_from_marketplace(
        &self,
        plugin_id: &str,
        source_mode: &str,
        custom_url: Option<&str>,
    ) -> Result<InstalledPluginInfo, String> {
        if !is_valid_plugin_id(plugin_id) {
            return Err("Invalid plugin id".to_string());
        }
        let (doc, base_url) = fetch_registry_doc(source_mode, custom_url)?;
        let entry = doc
            .plugins
            .into_iter()
            .find(|p| p.id == plugin_id)
            .ok_or_else(|| format!("Plugin '{}' not found in marketplace", plugin_id))?;

        let rel_folder = entry
            .path
            .as_deref()
            .unwrap_or(&entry.id)
            .trim_matches('/');
        let plugin_base = format!("{}/{}", base_url.trim_end_matches('/'), rel_folder);

        // Download plugin.json first and validate it.
        let manifest_raw = fetch_text_url(&format!("{}/plugin.json", plugin_base))?;
        let manifest: PluginManifest = serde_json::from_str(&manifest_raw)
            .map_err(|e| format!("Invalid remote plugin.json: {}", e))?;
        validate_manifest(&manifest)?;
        if manifest.id != plugin_id {
            return Err("Remote plugin.json id mismatch".to_string());
        }

        // Download all declared files into a temporary staging directory first.
        let staging = self.plugins_dir.join(format!(".staging-{}", plugin_id));
        if staging.exists() {
            let _ = std::fs::remove_dir_all(&staging);
        }
        std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        std::fs::write(staging.join("plugin.json"), &manifest_raw).map_err(|e| e.to_string())?;

        let mut files_to_fetch = manifest.files.clone();
        if !files_to_fetch.iter().any(|f| f == &manifest.entry) {
            files_to_fetch.push(manifest.entry.clone());
        }

        for file_rel in &files_to_fetch {
            let clean = sanitize_relative_path(file_rel)?;
            let url = format!("{}/{}", plugin_base, clean.replace('\\', "/"));
            let content = match fetch_bytes_url(&url) {
                Ok(b) => b,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&staging);
                    return Err(format!("Failed to download {}: {}", clean, e));
                }
            };
            let dest = staging.join(&clean);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&dest, &content).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::write(staging.join(".source"), &base_url);

        let final_dir = self.plugins_dir.join(plugin_id);
        if final_dir.exists() {
            std::fs::remove_dir_all(&final_dir).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&staging, &final_dir).map_err(|e| e.to_string())?;

        self.reload();
        self.get_installed(plugin_id)
            .ok_or_else(|| "Failed to reload installed plugin".to_string())
    }

    pub fn export_starter_template(&self, target_dir: &str) -> Result<String, String> {
        let dest = Path::new(target_dir).join("com.example.hello-air");
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;

        let manifest = r#"{
  "apiVersion": "1.0",
  "id": "com.example.hello-air",
  "name": {
    "zh-CN": "示例插件 · Hello Air",
    "en-US": "Starter Plugin · Hello Air"
  },
  "description": {
    "zh-CN": "演示如何使用 LiteLauncher Air 标准插件 SDK（主题同步、剪贴板、本地存储）",
    "en-US": "Demonstrates the LiteLauncher Air Plugin SDK (theme sync, clipboard, storage)"
  },
  "version": "1.0.0",
  "author": "Your Name",
  "category": "utility",
  "keywords": ["hello", "demo", "template", "示例"],
  "icon": "sparkles",
  "entry": "index.html",
  "files": ["index.html"],
  "permissions": ["clipboard.write", "storage"]
}
"#;

        let html = r#"<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <style>
    * { box-sizing: border-box; }
    body {
      margin: 0; padding: 16px;
      font-family: "Segoe UI", "Microsoft YaHei UI", sans-serif;
      background: var(--bg); color: var(--fg);
    }
    .card {
      background: var(--surface); border: 1px solid var(--border);
      border-radius: 12px; padding: 16px; max-width: 560px;
    }
    h2 { margin: 0 0 8px; font-size: 16px; }
    p { margin: 0 0 12px; font-size: 13px; color: var(--fg-muted); }
    textarea {
      width: 100%; min-height: 90px; padding: 10px; border-radius: 8px;
      border: 1px solid var(--border); background: var(--bg); color: var(--fg);
      font-size: 13px; resize: vertical;
    }
    .row { display: flex; gap: 8px; margin-top: 10px; }
    button {
      padding: 7px 14px; border-radius: 8px; border: 1px solid var(--border);
      background: var(--surface-subtle); color: var(--fg); font-size: 12px; cursor: pointer;
    }
    button.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  </style>
</head>
<body>
  <div class="card">
    <h2 id="title">Hello LiteLauncher Air</h2>
    <p id="desc">这是一个标准插件模板，修改 index.html 后可在插件市场重新导入调试。</p>
    <textarea id="note" placeholder="输入一些笔记，会自动存入隔离的本地 SQLite 存储..."></textarea>
    <div class="row">
      <button class="primary" id="saveBtn">保存并复制</button>
      <button id="clearBtn">清空</button>
    </div>
  </div>
  <script>
    (async () => {
      const note = document.getElementById("note");
      const saved = await window.LiteAir.storage.get("note");
      if (saved) note.value = saved;

      document.getElementById("saveBtn").onclick = async () => {
        await window.LiteAir.storage.set("note", note.value);
        await window.LiteAir.clipboard.writeText(note.value);
        window.LiteAir.ui.toast("已保存并复制到剪贴板");
      };
      document.getElementById("clearBtn").onclick = async () => {
        note.value = "";
        await window.LiteAir.storage.remove("note");
        window.LiteAir.ui.toast("已清空");
      };
    })();
  </script>
</body>
</html>
"#;

        std::fs::write(dest.join("plugin.json"), manifest).map_err(|e| e.to_string())?;
        std::fs::write(dest.join("index.html"), html).map_err(|e| e.to_string())?;
        Ok(dest.to_string_lossy().to_string())
    }

    /// Permission-gated RPC handler invoked by the sandboxed PluginRunner iframe bridge.
    pub fn execute_rpc(
        &self,
        app: &AppHandle,
        db: &Database,
        plugin_id: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let info = self
            .get_installed(plugin_id)
            .ok_or_else(|| format!("Plugin '{}' is not installed", plugin_id))?;
        let perms = &info.manifest.permissions;
        let require = |perm: &str| -> Result<(), String> {
            if perms.iter().any(|p| p == perm) {
                Ok(())
            } else {
                Err(format!(
                    "Permission denied: plugin '{}' missing '{}'",
                    plugin_id, perm
                ))
            }
        };

        match method {
            "clipboard.writeText" => {
                require("clipboard.write")?;
                let text = params
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'text'")?;
                executor::copy_text(text)?;
                Ok(json!(true))
            }
            "clipboard.writeImageDataUrl" => {
                require("clipboard.write")?;
                let data_url = params
                    .get("dataUrl")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'dataUrl'")?;
                let raw = data_url
                    .split_once(',')
                    .map(|(_, b)| b)
                    .unwrap_or(data_url);
                use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
                let bytes = BASE64.decode(raw.trim()).map_err(|e| e.to_string())?;
                crate::litesnap::copy_png_to_clipboard(&bytes)?;
                Ok(json!(true))
            }
            "clipboard.readText" => {
                require("clipboard.read")?;
                let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
                let text = cb.get_text().unwrap_or_default();
                Ok(json!(text))
            }
            "storage.get" => {
                require("storage")?;
                let key = params
                    .get("key")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'key'")?;
                Ok(json!(db.plugin_kv_get(plugin_id, key)))
            }
            "storage.set" => {
                require("storage")?;
                let key = params
                    .get("key")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'key'")?;
                let value = params
                    .get("value")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'value'")?;
                db.plugin_kv_set(plugin_id, key, value)
                    .map_err(|e| e.to_string())?;
                let _ = app.emit(
                    "plugins:data-changed",
                    json!({ "pluginId": plugin_id, "key": key, "source": "storage" }),
                );
                Ok(json!(true))
            }
            "storage.remove" => {
                require("storage")?;
                let key = params
                    .get("key")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'key'")?;
                db.plugin_kv_remove(plugin_id, key)
                    .map_err(|e| e.to_string())?;
                let _ = app.emit(
                    "plugins:data-changed",
                    json!({ "pluginId": plugin_id, "key": key, "source": "storage" }),
                );
                Ok(json!(true))
            }
            "system.openUrl" => {
                require("openUrl")?;
                let url = params
                    .get("url")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'url'")?;
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    return Err("Only http/https URLs are allowed".to_string());
                }
                executor::open_target(url)?;
                Ok(json!(true))
            }
            "system.listPorts" => {
                require("system.ports")?;
                let list = system_tools::list_ports()?;
                serde_json::to_value(list).map_err(|e| e.to_string())
            }
            "system.killProcess" => {
                require("system.ports")?;
                let pid = params
                    .get("pid")
                    .and_then(|v| v.as_u64())
                    .ok_or("missing 'pid'")? as u32;
                system_tools::kill_process(pid)?;
                Ok(json!(true))
            }
            "system.getHardwareInfo" => {
                require("system.hardware")?;
                let info = system_tools::get_hardware_info()?;
                serde_json::to_value(info).map_err(|e| e.to_string())
            }
            "system.getHardwareDetailed" => {
                require("system.hardware")?;
                let force = params
                    .get("forceRefresh")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let primary_name = app
                    .primary_monitor()
                    .ok()
                    .flatten()
                    .and_then(|m| m.name().cloned());
                let displays: Vec<system_tools::DisplayMonitorInfo> = app
                    .available_monitors()
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                    .map(|(idx, m)| {
                        let name = m
                            .name()
                            .cloned()
                            .unwrap_or_else(|| format!("Display {}", idx + 1));
                        let is_primary = primary_name
                            .as_deref()
                            .map(|p| p == name)
                            .unwrap_or(idx == 0);
                        system_tools::DisplayMonitorInfo {
                            name,
                            width: m.size().width,
                            height: m.size().height,
                            scale_factor: m.scale_factor(),
                            refresh_hz: None,
                            is_primary,
                        }
                    })
                    .collect();
                system_tools::get_hardware_detailed(force, displays)
            }
            "system.saveTextFile" => {
                if !perms.iter().any(|p| p == "system.hardware" || p == "system.export") {
                    return Err(format!(
                        "Permission denied: plugin '{}' missing export permission",
                        plugin_id
                    ));
                }
                let title = params
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Save File");
                let filename = params
                    .get("filename")
                    .and_then(|v| v.as_str())
                    .unwrap_or("report.txt");
                let content = params
                    .get("content")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'content'")?;
                let filter_name = params
                    .get("filterName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Text Files (*.*)");
                let filter_spec = params
                    .get("filterSpec")
                    .and_then(|v| v.as_str())
                    .unwrap_or("*.*");
                let ext = params
                    .get("ext")
                    .and_then(|v| v.as_str())
                    .unwrap_or("txt");
                let default_dir = app
                    .path()
                    .desktop_dir()
                    .ok()
                    .map(|p| p.to_string_lossy().to_string());
                let picked = file_picker::pick_save_file(
                    title,
                    default_dir.as_deref(),
                    filename,
                    filter_name,
                    filter_spec,
                    ext,
                )?;
                if let Some(ref target) = picked {
                    std::fs::write(target, content).map_err(|e| e.to_string())?;
                }
                Ok(json!(picked))
            }
            "system.savePngDataUrl" => {
                if !perms.iter().any(|p| p == "system.hardware" || p == "system.export") {
                    return Err(format!(
                        "Permission denied: plugin '{}' missing export permission",
                        plugin_id
                    ));
                }
                let title = params
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Save PNG Image");
                let filename = params
                    .get("filename")
                    .and_then(|v| v.as_str())
                    .unwrap_or("report.png");
                let data_url = params
                    .get("dataUrl")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'dataUrl'")?;
                let raw = data_url.split_once(',').map(|(_, b)| b).unwrap_or(data_url);
                use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
                let bytes = BASE64.decode(raw.trim()).map_err(|e| e.to_string())?;
                let default_dir = app
                    .path()
                    .desktop_dir()
                    .ok()
                    .map(|p| p.to_string_lossy().to_string());
                let picked = file_picker::pick_save_png(title, default_dir.as_deref(), filename)?;
                if let Some(ref target) = picked {
                    std::fs::write(target, &bytes).map_err(|e| e.to_string())?;
                }
                Ok(json!(picked))
            }
            "system.pickFile" => {
                require("system.fileHash")?;
                let title = params
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Select File");
                #[cfg(windows)]
                let parent = app
                    .get_webview_window(crate::window::MAIN_WINDOW_LABEL)
                    .and_then(|w| w.hwnd().ok())
                    .map(|h| h.0 as isize);
                #[cfg(not(windows))]
                let parent = None;
                let picked = file_picker::pick_path(title, false, parent)?;
                Ok(json!(picked))
            }
            "system.hashFile" => {
                require("system.fileHash")?;
                let path = params
                    .get("path")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'path'")?;
                let result = system_tools::hash_file(path)?;
                serde_json::to_value(result).map_err(|e| e.to_string())
            }
            // ==================== SDK v1.1: Background Reminders ====================
            "reminders.list" => {
                require("reminders")?;
                let list = db.reminder_list_for_plugin(plugin_id);
                serde_json::to_value(list).map_err(|e| e.to_string())
            }
            "reminders.upsert" => {
                require("reminders")?;
                let id = params
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("missing 'id'")?
                    .to_string();
                let title = params
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("提醒")
                    .to_string();
                let fire_at_ms = params
                    .get("fireAtMs")
                    .and_then(|v| v.as_i64())
                    .ok_or("missing 'fireAtMs'")?;
                let existing = db.reminder_get(&id);
                let rec = PluginReminderRecord {
                    id,
                    plugin_id: plugin_id.to_string(),
                    note_id: params
                        .get("noteId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    title,
                    body: params
                        .get("body")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    due_at_ms: params
                        .get("dueAtMs")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(fire_at_ms),
                    fire_at_ms,
                    fired_at_ms: existing.as_ref().and_then(|e| e.fired_at_ms),
                    snooze_until_ms: existing.as_ref().and_then(|e| e.snooze_until_ms),
                    status: params
                        .get("status")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .or_else(|| {
                            existing.as_ref().and_then(|e| {
                                if e.fire_at_ms == fire_at_ms {
                                    Some(e.status.clone())
                                } else {
                                    None
                                }
                            })
                        })
                        .unwrap_or_else(|| "pending".to_string()),
                    priority: params
                        .get("priority")
                        .and_then(|v| v.as_str())
                        .unwrap_or("normal")
                        .to_string(),
                    play_sound: params
                        .get("playSound")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true),
                    meta_json: params
                        .get("meta")
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "{}".to_string()),
                    updated_at: 0,
                };
                db.reminder_upsert(&rec).map_err(|e| e.to_string())?;
                let _ = app.emit(
                    "plugins:data-changed",
                    json!({ "pluginId": plugin_id, "source": "reminders" }),
                );
                serde_json::to_value(rec).map_err(|e| e.to_string())
            }
            "reminders.remove" => {
                require("reminders")?;
                let id = params
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'id'")?;
                db.reminder_delete(plugin_id, id)
                    .map_err(|e| e.to_string())?;
                let _ = app.emit(
                    "plugins:data-changed",
                    json!({ "pluginId": plugin_id, "source": "reminders" }),
                );
                Ok(json!(true))
            }
            "reminders.removeByNote" => {
                require("reminders")?;
                let note_id = params
                    .get("noteId")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'noteId'")?;
                db.reminder_delete_by_note(plugin_id, note_id)
                    .map_err(|e| e.to_string())?;
                let _ = app.emit(
                    "plugins:data-changed",
                    json!({ "pluginId": plugin_id, "source": "reminders" }),
                );
                Ok(json!(true))
            }
            "reminders.snooze" => {
                require("reminders")?;
                let id = params
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'id'")?;
                let snooze_until_ms = params
                    .get("snoozeUntilMs")
                    .and_then(|v| v.as_i64())
                    .unwrap_or_else(|| {
                        let mins = params
                            .get("minutes")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(15)
                            .clamp(1, 60 * 24 * 30);
                        now_unix_ms() + mins * 60_000
                    });
                db.reminder_snooze(id, snooze_until_ms)
                    .map_err(|e| e.to_string())?;
                let _ = app.emit("reminders:updated", json!({ "playSound": false }));
                let _ = app.emit(
                    "plugins:data-changed",
                    json!({ "pluginId": plugin_id, "source": "reminders" }),
                );
                Ok(json!(true))
            }
            "reminders.complete" => {
                require("reminders")?;
                let id = params
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'id'")?;
                db.reminder_set_status(id, "done")
                    .map_err(|e| e.to_string())?;
                let _ = app.emit("reminders:updated", json!({ "playSound": false }));
                let _ = app.emit(
                    "plugins:data-changed",
                    json!({ "pluginId": plugin_id, "source": "reminders" }),
                );
                Ok(json!(true))
            }
            "reminders.test" => {
                require("reminders")?;
                let now_ms = now_unix_ms();
                let rec = PluginReminderRecord {
                    id: format!("test-{}", now_ms),
                    plugin_id: plugin_id.to_string(),
                    note_id: params
                        .get("noteId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    title: params
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("论文排期提醒测试")
                        .to_string(),
                    body: params
                        .get("body")
                        .and_then(|v| v.as_str())
                        .unwrap_or("这是一条即时测试提醒，确认右下角弹窗与提示音正常工作。")
                        .to_string(),
                    due_at_ms: params
                        .get("dueAtMs")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(now_ms + 3600_000),
                    fire_at_ms: now_ms,
                    fired_at_ms: Some(now_ms),
                    snooze_until_ms: None,
                    status: "fired".to_string(),
                    priority: params
                        .get("priority")
                        .and_then(|v| v.as_str())
                        .unwrap_or("urgent")
                        .to_string(),
                    play_sound: params
                        .get("playSound")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true),
                    meta_json: json!({ "isTest": true }).to_string(),
                    updated_at: 0,
                };
                let fired = reminders::trigger_immediate_alert(app, db, rec)?;
                serde_json::to_value(fired).map_err(|e| e.to_string())
            }
            // ==================== SDK v1.1: Floating Desktop Widgets ====================
            "widgets.list" => {
                require("window.float")?;
                let list = db.widget_list_for_plugin(plugin_id);
                serde_json::to_value(list).map_err(|e| e.to_string())
            }
            "widgets.open" => {
                require("window.float")?;
                let rec = widgets::open_widget(app, db, plugin_id, &params)?;
                serde_json::to_value(rec).map_err(|e| e.to_string())
            }
            "widgets.update" => {
                require("window.float")?;
                let widget_id = params
                    .get("widgetId")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'widgetId'")?;
                let patch = params.get("patch").unwrap_or(&params);
                let rec = widgets::update_widget(app, db, widget_id, patch)?;
                serde_json::to_value(rec).map_err(|e| e.to_string())
            }
            "widgets.close" => {
                require("window.float")?;
                let widget_id = params
                    .get("widgetId")
                    .and_then(|v| v.as_str())
                    .ok_or("missing 'widgetId'")?;
                widgets::close_widget(app, db, widget_id)?;
                Ok(json!(true))
            }
            "widgets.openMainPlugin" => {
                require("window.float")?;
                let note_id = params
                    .get("noteId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                crate::window::show_main_window(app);
                let _ = app.emit(
                    "launcher:open-plugin",
                    json!({ "pluginId": plugin_id, "noteId": note_id }),
                );
                Ok(json!(true))
            }
            other => Err(format!("Unknown LiteAir RPC method: {}", other)),
        }
    }
}

fn is_valid_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        && !id.starts_with('.')
        && !id.contains("..")
}

fn validate_manifest(m: &PluginManifest) -> Result<(), String> {
    if !is_valid_plugin_id(&m.id) {
        return Err(format!("Invalid plugin id: {}", m.id));
    }
    if m.version.trim().is_empty() {
        return Err("Missing plugin version".to_string());
    }
    sanitize_relative_path(&m.entry)?;
    for f in &m.files {
        sanitize_relative_path(f)?;
    }
    Ok(())
}

fn inline_plugin_assets(plugin_dir: &Path, html: String) -> String {
    if !html.contains("{{ASSET:") {
        return html;
    }
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
    let mut out = String::with_capacity(html.len() + 1024);
    let mut rest = html.as_str();
    while let Some(start) = rest.find("{{ASSET:") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 8..];
        let Some(end) = after.find("}}") else {
            out.push_str("{{ASSET:");
            rest = after;
            break;
        };
        let rel = after[..end].trim();
        rest = &after[end + 2..];
        if let Ok(safe_rel) = sanitize_relative_path(rel) {
            let full = plugin_dir.join(&safe_rel);
            if let Ok(bytes) = std::fs::read(&full) {
                let mime = match full
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .as_deref()
                {
                    Some("png") => "image/png",
                    Some("jpg") | Some("jpeg") => "image/jpeg",
                    Some("webp") => "image/webp",
                    Some("gif") => "image/gif",
                    Some("svg") => "image/svg+xml",
                    _ => "application/octet-stream",
                };
                out.push_str("data:");
                out.push_str(mime);
                out.push_str(";base64,");
                out.push_str(&BASE64.encode(&bytes));
                continue;
            }
        }
        out.push_str("{{ASSET:");
        out.push_str(rel);
        out.push_str("}}");
    }
    out.push_str(rest);
    out
}

fn sanitize_relative_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_start_matches('/');
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.starts_with('\\')
        || trimmed.contains(':')
    {
        return Err(format!("Unsafe relative path in plugin: {}", raw));
    }
    Ok(trimmed.to_string())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn candidate_bases(source_mode: &str, custom_url: Option<&str>) -> Vec<String> {
    match source_mode {
        "jsdelivr" => vec![JSDELIVR_PLUGINS_BASE.to_string()],
        "github" => vec![GITHUB_RAW_PLUGINS_BASE.to_string()],
        "custom" => custom_url
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty())
            .map(|u| vec![u])
            .unwrap_or_else(|| vec![JSDELIVR_PLUGINS_BASE.to_string()]),
        _ => vec![
            GITHUB_RAW_PLUGINS_BASE.to_string(),
            JSDELIVR_PLUGINS_BASE.to_string(),
        ],
    }
}

fn fetch_text_url(url: &str) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", "LiteLauncher-Air/2.0")
        .call()
        .map_err(|e| format!("HTTP error for {}: {}", url, e))?;
    resp.into_string().map_err(|e| e.to_string())
}

fn fetch_bytes_url(url: &str) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout(Duration::from_secs(12))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", "LiteLauncher-Air/2.0")
        .call()
        .map_err(|e| format!("HTTP error for {}: {}", url, e))?;
    let mut reader = resp.into_reader();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn fetch_registry_doc(
    source_mode: &str,
    custom_url: Option<&str>,
) -> Result<(RegistryDocument, String), String> {
    let bases = candidate_bases(source_mode, custom_url);
    if bases.is_empty() {
        return Err("No marketplace source configured".to_string());
    }
    if bases.len() == 1 {
        let base = bases[0].clone();
        let url = format!("{}/registry.json", base.trim_end_matches('/'));
        let raw = fetch_text_url(&url)?;
        let doc = serde_json::from_str::<RegistryDocument>(&raw)
            .map_err(|e| format!("Invalid registry.json from {}: {}", base, e))?;
        return Ok((doc, base));
    }

    // Race mirrors in parallel (GitHub Raw + jsDelivr CDN) and return whichever responds first!
    let (tx, rx) = std::sync::mpsc::channel::<Result<(RegistryDocument, String), String>>();
    let total = bases.len();
    for base in bases {
        let tx_c = tx.clone();
        std::thread::spawn(move || {
            let url = format!("{}/registry.json", base.trim_end_matches('/'));
            let res = fetch_text_url(&url).and_then(|raw| {
                serde_json::from_str::<RegistryDocument>(&raw)
                    .map(|doc| (doc, base.clone()))
                    .map_err(|e| format!("Invalid registry.json from {}: {}", base, e))
            });
            let _ = tx_c.send(res);
        });
    }
    drop(tx);

    let mut last_err = "Failed to fetch plugin registry".to_string();
    for _ in 0..total {
        match rx.recv() {
            Ok(Ok(found)) => return Ok(found),
            Ok(Err(e)) => last_err = e,
            Err(_) => break,
        }
    }
    Err(last_err)
}
