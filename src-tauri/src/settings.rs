use serde::{Deserialize, Serialize};

use crate::{autostart, db::Database, i18n::Locale};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub locale: String,
    pub theme: String,
    pub accent: String,
    pub result_limit: usize,
    pub recent_limit: usize,
    pub enable_everything: bool,
    pub enable_window_switch: bool,
    #[serde(default = "default_true")]
    pub scan_portable_program_files: bool,
    #[serde(default)]
    pub custom_scan_dirs: Vec<String>,
    pub disabled_plugins: Vec<String>,
    pub autostart: bool,
}

fn default_true() -> bool {
    true
}

fn sanitize_scan_dirs(dirs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in dirs {
        let trimmed = raw.trim().trim_end_matches(['\\', '/']).to_string();
        if trimmed.is_empty() {
            continue;
        }
        // Keep drive roots like "D:" as "D:\"
        let normalized = if trimmed.len() == 2 && trimmed.ends_with(':') {
            format!("{}\\", trimmed)
        } else {
            trimmed
        };
        let key = normalized.to_lowercase();
        if seen.insert(key) {
            out.push(normalized);
        }
    }
    out
}

impl AppSettings {
    pub fn load(db: &Database, current_locale: Locale) -> Self {
        let theme = db
            .get_setting("theme")
            .filter(|v| matches!(v.as_str(), "system" | "light" | "dark"))
            .unwrap_or_else(|| "system".to_string());
        let accent = db
            .get_setting("accent")
            .filter(|v| is_valid_hex_color(v))
            .unwrap_or_else(|| "#9333ea".to_string());
        let result_limit = db
            .get_setting("result_limit")
            .and_then(|v| v.parse::<usize>().ok())
            .map(|n| n.clamp(5, 100))
            .unwrap_or(30);
        let recent_limit = db
            .get_setting("recent_limit")
            .and_then(|v| v.parse::<usize>().ok())
            .map(|n| n.clamp(5, 50))
            .unwrap_or(12);
        let enable_everything = db
            .get_setting("enable_everything")
            .map(|v| v != "false")
            .unwrap_or(true);
        let enable_window_switch = db
            .get_setting("enable_window_switch")
            .map(|v| v != "false")
            .unwrap_or(true);
        let scan_portable_program_files = db
            .get_setting("scan_portable_program_files")
            .map(|v| v != "false")
            .unwrap_or(true);
        let custom_scan_dirs = db
            .get_setting("custom_scan_dirs")
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|list| sanitize_scan_dirs(&list))
            .unwrap_or_default();
        let disabled_plugins = db.get_disabled_plugins().into_iter().collect();

        Self {
            locale: current_locale.code().to_string(),
            theme,
            accent,
            result_limit,
            recent_limit,
            enable_everything,
            enable_window_switch,
            scan_portable_program_files,
            custom_scan_dirs,
            disabled_plugins,
            autostart: autostart::is_enabled(),
        }
    }

    pub fn save(&self, db: &Database) -> Result<Self, String> {
        let locale = Locale::from_str_lossy(&self.locale);
        let theme = if matches!(self.theme.as_str(), "system" | "light" | "dark") {
            self.theme.clone()
        } else {
            "system".to_string()
        };
        let accent = if is_valid_hex_color(&self.accent) {
            self.accent.clone()
        } else {
            "#9333ea".to_string()
        };
        let result_limit = self.result_limit.clamp(5, 100);
        let recent_limit = self.recent_limit.clamp(5, 50);

        let _ = db.set_setting("locale", locale.code());
        let _ = db.set_setting("theme", &theme);
        let _ = db.set_setting("accent", &accent);
        let _ = db.set_setting("result_limit", &result_limit.to_string());
        let _ = db.set_setting("recent_limit", &recent_limit.to_string());
        let _ = db.set_setting(
            "enable_everything",
            if self.enable_everything { "true" } else { "false" },
        );
        let _ = db.set_setting(
            "enable_window_switch",
            if self.enable_window_switch { "true" } else { "false" },
        );
        let _ = db.set_setting(
            "scan_portable_program_files",
            if self.scan_portable_program_files {
                "true"
            } else {
                "false"
            },
        );
        let custom_scan_dirs = sanitize_scan_dirs(&self.custom_scan_dirs);
        if let Ok(json) = serde_json::to_string(&custom_scan_dirs) {
            let _ = db.set_setting("custom_scan_dirs", &json);
        }
        if let Ok(json) = serde_json::to_string(&self.disabled_plugins) {
            let _ = db.set_setting("disabled_plugins", &json);
        }
        autostart::set_enabled(self.autostart)?;

        Ok(Self {
            locale: locale.code().to_string(),
            theme,
            accent,
            result_limit,
            recent_limit,
            enable_everything: self.enable_everything,
            enable_window_switch: self.enable_window_switch,
            scan_portable_program_files: self.scan_portable_program_files,
            custom_scan_dirs,
            disabled_plugins: self.disabled_plugins.clone(),
            autostart: autostart::is_enabled(),
        })
    }
}

fn is_valid_hex_color(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}
