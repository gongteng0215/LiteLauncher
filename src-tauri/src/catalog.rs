use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use pinyin::ToPinyin;
use walkdir::WalkDir;

use crate::types::{ItemType, LaunchItem};

#[derive(Debug, Clone)]
pub struct IndexedEntry {
    pub item: LaunchItem,
    pub title_lower: String,
    pub pinyin_full: String,
    pub pinyin_initials: String,
    pub keywords_lower: String,
    pub subtitle_lower: String,
}

impl IndexedEntry {
    pub fn from_item(item: LaunchItem) -> Self {
        let title_lower = item.title.to_lowercase();
        let (pinyin_full, pinyin_initials) = to_pinyin_pair(&item.title);
        let keywords_lower = item.keywords.to_lowercase();
        let subtitle_lower = item.subtitle.to_lowercase();
        Self {
            item,
            title_lower,
            pinyin_full,
            pinyin_initials,
            keywords_lower,
            subtitle_lower,
        }
    }
}

pub fn to_pinyin_pair(text: &str) -> (String, String) {
    let mut full = String::with_capacity(text.len() * 2);
    let mut initials = String::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(py) = ch.to_pinyin() {
            let plain = py.plain();
            full.push_str(plain);
            if let Some(first) = plain.chars().next() {
                initials.push(first);
            }
        } else if ch.is_ascii_alphanumeric() {
            let lower = ch.to_ascii_lowercase();
            full.push(lower);
            initials.push(lower);
        }
    }
    (full, initials)
}

fn default_scan_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(program_data).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(user_profile).join("Desktop"));
    }
    roots.into_iter().filter(|p| p.is_dir()).collect()
}

fn is_noise_shortcut(title_lower: &str) -> bool {
    const NOISE: &[&str] = &[
        "uninstall",
        "unins000",
        "卸载",
        "readme",
        "read me",
        "release notes",
        "license",
        "documentation",
        "website",
        "visit ",
        "help",
        "manual",
    ];
    NOISE.iter().any(|token| title_lower.contains(token))
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

pub fn scan_default_catalog() -> Vec<LaunchItem> {
    let mut items = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut seen_titles = HashSet::new();

    for root in default_scan_roots() {
        let is_start_menu = root
            .to_string_lossy()
            .to_lowercase()
            .contains("start menu");

        for entry in WalkDir::new(&root)
            .max_depth(if is_start_menu { 5 } else { 1 })
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let ext_lower = ext.to_ascii_lowercase();
            let item_type = match ext_lower.as_str() {
                "lnk" | "exe" | "appref-ms" => ItemType::App,
                "url" => ItemType::Web,
                _ => continue,
            };

            let path_str = path.to_string_lossy().to_string();
            let path_key = normalize_path_key(path);
            if !seen_paths.insert(path_key.clone()) {
                continue;
            }

            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let title = stem.trim().to_string();
            if title.is_empty() {
                continue;
            }
            let title_lower = title.to_lowercase();
            if is_start_menu && is_noise_shortcut(&title_lower) {
                continue;
            }
            // Deduplicate identical app names across Start Menu / Desktop (keep Start Menu first).
            let dedupe_key = format!("{}:{}", item_type.as_str(), title_lower);
            if !seen_titles.insert(dedupe_key) {
                continue;
            }

            let (py_full, py_init) = to_pinyin_pair(&title);
            let keywords = format!("{} {} {}", title_lower, py_full, py_init);
            let id = format!("app:{}", path_key);

            items.push(LaunchItem {
                id,
                title,
                subtitle: path_str.clone(),
                target: path_str.clone(),
                item_type,
                keywords,
                pinned: false,
                provider_id: "catalog".to_string(),
                score: 0,
                copy_value: None,
                icon_path: Some(path_str),
            });
        }
    }

    items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    items
}
