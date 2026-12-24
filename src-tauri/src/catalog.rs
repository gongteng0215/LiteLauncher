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
    if let Ok(public_dir) = std::env::var("PUBLIC") {
        roots.push(PathBuf::from(public_dir).join("Desktop"));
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

#[derive(Debug, Clone)]
pub struct ScanConfig {
    pub scan_portable_program_files: bool,
    pub custom_scan_dirs: Vec<String>,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            scan_portable_program_files: true,
            custom_scan_dirs: Vec::new(),
        }
    }
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Strips trailing version/arch suffixes like `2.02.2609250`, `v1.4.1`, `16.11.0正式版`, `(x64)`
/// so Start Menu shortcuts and Uninstall Registry entries for the same app deduplicate cleanly.
fn normalize_dedupe_title(title_lower: &str) -> String {
    let mut s = title_lower.trim();
    loop {
        let prev = s;
        s = s.trim_end();
        for suffix in ["(x64)", "(x86)", "(64-bit)", "(32-bit)", "x64", "x86"] {
            if let Some(stripped) = s.strip_suffix(suffix) {
                if stripped.ends_with([' ', '-', '_']) {
                    s = stripped.trim_end_matches([' ', '-', '_']);
                }
            }
        }
        if let Some((head, tail)) = s.rsplit_once([' ', '-', '_']) {
            let t = tail.trim_start_matches('v');
            let starts_digit = t.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false);
            let has_dot = t.contains('.');
            if !head.is_empty() && starts_digit && has_dot {
                s = head.trim_end();
                for marker in ["版本", "version", "ver"] {
                    if let Some(stripped) = s.strip_suffix(marker) {
                        let cleaned = stripped.trim_end_matches([' ', '-', '_']);
                        if !cleaned.is_empty() {
                            s = cleaned;
                        }
                    }
                }
            }
        }
        if s == prev {
            break;
        }
    }
    s.to_string()
}

fn is_portable_noise_exe(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return true;
    };
    let low = stem.to_lowercase();
    const BAD_TOKENS: &[&str] = &[
        "unins",
        "uninstall",
        "setup",
        "install",
        "msiexec",
        "update",
        "updater",
        "crash",
        "bugreport",
        "elevat",
        "helper",
        "service",
        "daemon",
        "vcredist",
        "repair",
        "proxy",
        "render",
        "agent",
        "plugin-container",
        "qtwebengine",
        "funcserver",
        "mihomo",
        "yundetect",
        "yunutility",
        "lightpeek",
        "kbot",
        "nmhproxy",
        "shellfolder",
        "squirrel",
        "subproc",
        "devtools",
        "notification",
        "watchdog",
        "launcher_helper",
    ];
    if BAD_TOKENS.iter().any(|b| low.contains(b)) {
        return true;
    }
    matches!(
        low.as_str(),
        "7z" | "7zg" | "git-bash" | "git-cmd" | "node" | "npm" | "npx" | "python" | "pythonw" | "java" | "javaw"
    )
}

fn is_skipped_subdir(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "node_modules"
            | ".git"
            | "cache"
            | "gpucache"
            | "code cache"
            | "temp"
            | "tmp"
            | "logs"
            | "locales"
            | "resources"
            | "runtime"
            | "licenses"
            | "user_data"
            | "windowsapps"
            | "common files"
            | "reference assemblies"
            | "windows defender"
            | "windows mail"
            | "windows media player"
            | "windows nt"
            | "windows photo viewer"
            | "windows portable devices"
            | "windows sidebar"
            | "internet explorer"
            | "msbuild"
            | "dotnet"
    )
}

fn portable_program_files_roots() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(val) = std::env::var(env_key) {
            candidates.push(PathBuf::from(val));
        }
    }
    for drive in ['C', 'D', 'E', 'F'] {
        candidates.push(PathBuf::from(format!(r"{}:\Program Files", drive)));
        candidates.push(PathBuf::from(format!(r"{}:\Program Files (x86)", drive)));
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for p in candidates {
        if p.is_dir() && seen.insert(normalize_path_key(&p)) {
            out.push(p);
        }
    }
    out
}

#[allow(dead_code)]
pub fn scan_default_catalog() -> Vec<LaunchItem> {
    scan_catalog(&ScanConfig::default())
}

pub fn scan_catalog(config: &ScanConfig) -> Vec<LaunchItem> {
    let mut items = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut seen_titles = HashSet::new();
    let mut seen_norm_titles = HashSet::new();
    let mut seen_exe_dirs = HashSet::new();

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
            if item_type == ItemType::App {
                seen_norm_titles.insert(normalize_dedupe_title(&title_lower));
                if ext_lower == "exe" {
                    if let Some(parent) = path.parent() {
                        seen_exe_dirs.insert(normalize_path_key(parent));
                    }
                }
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

    #[cfg(windows)]
    {
        for (title, exe_path) in win_reg::scan_registered_apps() {
            let path = Path::new(&exe_path);
            let path_key = normalize_path_key(path);
            if let Some(parent) = path.parent() {
                seen_exe_dirs.insert(normalize_path_key(parent));
            }
            if !seen_paths.insert(path_key.clone()) {
                continue;
            }
            let title_lower = title.to_lowercase();
            let norm_title = normalize_dedupe_title(&title_lower);
            let dedupe_key = format!("app:{}", title_lower);
            if !seen_titles.insert(dedupe_key) || !seen_norm_titles.insert(norm_title) {
                continue;
            }
            let stem_kw = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            let (py_full, py_init) = to_pinyin_pair(&title);
            let keywords = format!("{} {} {} {}", title_lower, stem_kw, py_full, py_init);
            items.push(LaunchItem {
                id: format!("app:{}", path_key),
                title,
                subtitle: exe_path.clone(),
                target: exe_path.clone(),
                item_type: ItemType::App,
                keywords,
                pinned: false,
                provider_id: "catalog".to_string(),
                score: 0,
                copy_value: None,
                icon_path: Some(exe_path),
            });
        }
    }

    // Optional fast discovery of portable / green apps unpacked directly under Program Files\<AppDir>\*.exe
    if config.scan_portable_program_files {
        for pf_root in portable_program_files_roots() {
            let Ok(subdirs) = std::fs::read_dir(&pf_root) else {
                continue;
            };
            for sub in subdirs.flatten() {
                let dir_path = sub.path();
                if !dir_path.is_dir() {
                    continue;
                }
                let dir_name = sub.file_name().to_string_lossy().to_string();
                let dir_lower = dir_name.to_lowercase();
                if is_skipped_subdir(&dir_lower) {
                    continue;
                }
                // Skip folders already covered by a registered installed app.
                if seen_exe_dirs.contains(&normalize_path_key(&dir_path)) {
                    continue;
                }
                let Ok(files) = std::fs::read_dir(&dir_path) else {
                    continue;
                };
                let mut exes: Vec<PathBuf> = files
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("exe"))
                                .unwrap_or(false)
                            && !is_portable_noise_exe(p)
                    })
                    .collect();
                if exes.is_empty() {
                    continue;
                }
                // Prefer exe whose stem best matches the folder name.
                let dir_tokens: Vec<String> = dir_lower
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|t| t.len() >= 3)
                    .map(|s| s.to_string())
                    .collect();
                exes.sort_by_key(|p| {
                    let stem = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    let matches_dir = dir_tokens.iter().any(|t| stem.contains(t));
                    (!matches_dir, stem.len())
                });
                // Index the primary exe (or up to 2 if there is no clear single match).
                let take_count = if exes.len() > 1 {
                    let first_stem = exes[0]
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if dir_tokens.iter().any(|t| first_stem.contains(t)) {
                        1
                    } else {
                        2
                    }
                } else {
                    1
                };
                for exe in exes.into_iter().take(take_count) {
                    let path_key = normalize_path_key(&exe);
                    if !seen_paths.insert(path_key.clone()) {
                        continue;
                    }
                    let Some(stem) = exe.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    let title = stem.trim().to_string();
                    if title.is_empty() {
                        continue;
                    }
                    let title_lower = title.to_lowercase();
                    let norm_title = normalize_dedupe_title(&title_lower);
                    if !seen_titles.insert(format!("app:{}", title_lower))
                        || !seen_norm_titles.insert(norm_title)
                    {
                        continue;
                    }
                    let (py_full, py_init) = to_pinyin_pair(&title);
                    let (dir_py_full, dir_py_init) = to_pinyin_pair(&dir_name);
                    let keywords = format!(
                        "{} {} {} {} {} {}",
                        title_lower, dir_lower, py_full, py_init, dir_py_full, dir_py_init
                    );
                    let exe_str = exe.to_string_lossy().to_string();
                    items.push(LaunchItem {
                        id: format!("app:{}", path_key),
                        title,
                        subtitle: exe_str.clone(),
                        target: exe_str.clone(),
                        item_type: ItemType::App,
                        keywords,
                        pinned: false,
                        provider_id: "catalog".to_string(),
                        score: 0,
                        copy_value: None,
                        icon_path: Some(exe_str),
                    });
                }
            }
        }
    }

    // User-configured custom scan directories (walks up to depth 3 for .lnk / .exe / .appref-ms / .url).
    for raw_dir in &config.custom_scan_dirs {
        let root = PathBuf::from(raw_dir.trim());
        if !root.is_dir() {
            continue;
        }
        let walker = WalkDir::new(&root)
            .max_depth(3)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if e.file_type().is_dir() {
                    let name = e.file_name().to_string_lossy().to_lowercase();
                    return !is_skipped_subdir(&name);
                }
                true
            });

        for entry in walker.filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let ext_lower = ext.to_ascii_lowercase();
            let item_type = match ext_lower.as_str() {
                "lnk" | "appref-ms" => ItemType::App,
                "exe" => {
                    if is_portable_noise_exe(path) {
                        continue;
                    }
                    ItemType::App
                }
                "url" => ItemType::Web,
                _ => continue,
            };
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
            if is_noise_shortcut(&title_lower) {
                continue;
            }
            let parent_name = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            let (py_full, py_init) = to_pinyin_pair(&title);
            let (p_py_full, p_py_init) = to_pinyin_pair(&parent_name);
            let keywords = format!(
                "{} {} {} {} {} {}",
                title_lower, parent_name, py_full, py_init, p_py_full, p_py_init
            );
            let path_str = path.to_string_lossy().to_string();
            items.push(LaunchItem {
                id: format!("app:{}", path_key),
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

#[cfg(windows)]
mod win_reg {
    use std::{ffi::OsStr, mem::size_of, os::windows::ffi::OsStrExt, path::Path};

    use windows::{
        core::{PCWSTR, PWSTR},
        Win32::System::Registry::{
            RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
            HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE,
        },
    };

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_str(hkey: HKEY, name: Option<&str>) -> Option<String> {
        unsafe {
            let name_w = name.map(to_wide);
            let ptr = name_w
                .as_ref()
                .map(|w| PCWSTR(w.as_ptr()))
                .unwrap_or(PCWSTR::null());
            let mut ty = REG_VALUE_TYPE::default();
            let mut len = 0u32;
            if RegQueryValueExW(hkey, ptr, None, Some(&mut ty), None, Some(&mut len)).is_err()
                || len < 2
            {
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            if RegQueryValueExW(
                hkey,
                ptr,
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            )
            .is_err()
            {
                return None;
            }
            let units: Vec<u16> = buf[..len as usize]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            let s = String::from_utf16_lossy(&units).trim().to_string();
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
    }

    fn read_u32(hkey: HKEY, name: &str) -> Option<u32> {
        unsafe {
            let name_w = to_wide(name);
            let mut ty = REG_VALUE_TYPE::default();
            let mut val = 0u32;
            let mut len = size_of::<u32>() as u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut ty),
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut len),
            )
            .is_ok()
            {
                Some(val)
            } else {
                None
            }
        }
    }

    fn enum_subkeys(root: HKEY, subkey: &str) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let sub_w = to_wide(subkey);
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), Some(0), KEY_READ, &mut hkey).is_err() {
                return out;
            }
            let mut idx = 0u32;
            let mut buf = [0u16; 260];
            loop {
                let mut len = buf.len() as u32;
                let res = RegEnumKeyExW(
                    hkey,
                    idx,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                );
                if res.is_err() {
                    break;
                }
                let name = String::from_utf16_lossy(&buf[..len as usize]);
                if !name.is_empty() {
                    out.push(name);
                }
                idx += 1;
            }
            let _ = RegCloseKey(hkey);
        }
        out
    }

    fn is_bad_exe_name(path: &Path) -> bool {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return true;
        };
        let low = stem.to_lowercase();
        const BAD: &[&str] = &[
            "unins",
            "uninstall",
            "setup",
            "install",
            "msiexec",
            "update",
            "updater",
            "crash",
            "elevat",
            "helper",
            "service",
            "daemon",
            "vcredist",
        ];
        BAD.iter().any(|b| low.contains(b))
    }

    fn is_noise_display_name(name_lower: &str) -> bool {
        const NOISE: &[&str] = &[
            "redistributable",
            "runtime",
            "windows sdk",
            "sdk ",
            "driver",
            "update for ",
            "hotfix",
            "security update",
            "webview2",
            "microsoft visual c++",
            "microsoft .net",
            "windows app runtime",
            "click-to-run",
            "language pack",
            "proofing tools",
            "uninstall",
            "卸载",
        ];
        NOISE.iter().any(|n| name_lower.contains(n))
    }

    fn expand_env_vars(input: &str) -> String {
        if !input.contains('%') {
            return input.to_string();
        }
        let mut out = String::with_capacity(input.len());
        let mut chars = input.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '%' {
                let mut var = String::new();
                let mut closed = false;
                while let Some(&next) = chars.peek() {
                    chars.next();
                    if next == '%' {
                        closed = true;
                        break;
                    }
                    var.push(next);
                }
                if closed && !var.is_empty() {
                    if let Ok(val) = std::env::var(&var) {
                        out.push_str(&val);
                    } else {
                        out.push('%');
                        out.push_str(&var);
                        out.push('%');
                    }
                } else {
                    out.push('%');
                    out.push_str(&var);
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    fn clean_icon_exe(raw: &str) -> Option<String> {
        let expanded = expand_env_vars(raw);
        let mut s = expanded.trim();
        if let Some(stripped) = s.strip_prefix('"') {
            if let Some(end) = stripped.find('"') {
                s = &stripped[..end];
            }
        } else if let Some((before, _)) = s.rsplit_once(',') {
            s = before.trim();
        }
        let s = s.trim_matches('"').trim();
        if !s.to_lowercase().ends_with(".exe") {
            return None;
        }
        let p = Path::new(s);
        if p.is_file() && !is_bad_exe_name(p) {
            Some(s.to_string())
        } else {
            None
        }
    }

    fn find_exe_in_install_dir(dir: &str, display_name: &str) -> Option<String> {
        let expanded = expand_env_vars(dir);
        let p = Path::new(expanded.trim_matches('"').trim());
        if !p.is_dir() {
            return None;
        }
        let name_tokens: Vec<String> = display_name
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.len() >= 3)
            .map(|s| s.to_string())
            .collect();
        let mut fallback: Option<String> = None;
        if let Ok(entries) = std::fs::read_dir(p) {
            for entry in entries.flatten() {
                let ep = entry.path();
                if !ep.is_file() {
                    continue;
                }
                let is_exe = ep
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("exe"))
                    .unwrap_or(false);
                if !is_exe || is_bad_exe_name(&ep) {
                    continue;
                }
                let stem = ep
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if name_tokens.iter().any(|t| stem == *t || stem.contains(t)) {
                    return Some(ep.to_string_lossy().to_string());
                }
                if fallback.is_none() {
                    fallback = Some(ep.to_string_lossy().to_string());
                }
            }
        }
        fallback
    }

    pub fn scan_registered_apps() -> Vec<(String, String)> {
        let mut results = Vec::new();

        // 1. Windows Uninstall registry (discovers installed apps on C:/D: even without Start Menu links, e.g. Telegram Desktop)
        let uninstall_roots = [
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
            (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        ];
        for (root, base) in uninstall_roots {
            for sub in enum_subkeys(root, base) {
                let full = format!(r"{}\{}", base, sub);
                unsafe {
                    let full_w = to_wide(&full);
                    let mut hkey = HKEY::default();
                    if RegOpenKeyExW(root, PCWSTR(full_w.as_ptr()), Some(0), KEY_READ, &mut hkey)
                        .is_err()
                    {
                        continue;
                    }
                    let sys_comp = read_u32(hkey, "SystemComponent").unwrap_or(0);
                    let release_ty = read_str(hkey, Some("ReleaseType"));
                    let display_name = read_str(hkey, Some("DisplayName"));
                    let display_icon = read_str(hkey, Some("DisplayIcon"));
                    let install_loc = read_str(hkey, Some("InstallLocation"));
                    let _ = RegCloseKey(hkey);

                    if sys_comp == 1 || release_ty.is_some() {
                        continue;
                    }
                    let Some(name) = display_name else {
                        continue;
                    };
                    if is_noise_display_name(&name.to_lowercase()) {
                        continue;
                    }
                    let exe = display_icon
                        .as_deref()
                        .and_then(clean_icon_exe)
                        .or_else(|| {
                            install_loc
                                .as_deref()
                                .and_then(|dir| find_exe_in_install_dir(dir, &name))
                        });
                    if let Some(exe_path) = exe {
                        results.push((name, exe_path));
                    }
                }
            }
        }

        // 2. Windows App Paths registry (registered command-name executables)
        let app_path_roots = [
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
            (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
        ];
        for (root, base) in app_path_roots {
            for sub in enum_subkeys(root, base) {
                if !sub.to_lowercase().ends_with(".exe") {
                    continue;
                }
                let full = format!(r"{}\{}", base, sub);
                unsafe {
                    let full_w = to_wide(&full);
                    let mut hkey = HKEY::default();
                    if RegOpenKeyExW(root, PCWSTR(full_w.as_ptr()), Some(0), KEY_READ, &mut hkey)
                        .is_err()
                    {
                        continue;
                    }
                    let exe_raw = read_str(hkey, None);
                    let _ = RegCloseKey(hkey);

                    if let Some(raw) = exe_raw {
                        if let Some(exe_path) = clean_icon_exe(&raw) {
                            let title = Path::new(&sub)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&sub)
                                .to_string();
                            results.push((title, exe_path));
                        }
                    }
                }
            }
        }

        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::score_entry;

    #[test]
    fn scan_catalog_finds_apps_cleanly() {
        let items = scan_default_catalog();
        assert!(!items.is_empty());
        let mut xiugou = Vec::new();
        let mut wx_dev = Vec::new();
        for item in &items {
            let low = item.title.to_lowercase();
            if low.contains("xiugou") {
                xiugou.push(format!("{} => {}", item.title, item.target));
            }
            if item.title.contains("微信开发者工具") {
                wx_dev.push(format!("{} => {}", item.title, item.target));
            }
        }
        println!("TOTAL_CATALOG_ITEMS={}", items.len());
        println!("XIUGOU_MATCHES={:?}", xiugou);
        println!("WX_DEV_MATCHES={:?}", wx_dev);
        assert!(
            wx_dev.len() <= 1,
            "duplicate 微信开发者工具 entries should be deduplicated: {:?}",
            wx_dev
        );

        let entries: Vec<IndexedEntry> = items.into_iter().map(IndexedEntry::from_item).collect();
        for q in ["xiugou", "xingou"] {
            let mut hits: Vec<(i64, String)> = entries
                .iter()
                .filter_map(|e| score_entry(e, q, None, false).map(|s| (s, e.item.title.clone())))
                .collect();
            hits.sort_by(|a, b| b.0.cmp(&a.0));
            println!("SEARCH '{}' => {:?}", q, &hits[..hits.len().min(5)]);
            assert!(
                !hits.iter().any(|(_, t)| t.contains("微信开发者工具")),
                "query '{}' should not falsely match 微信开发者工具: {:?}",
                q,
                hits
            );
        }
    }
}
