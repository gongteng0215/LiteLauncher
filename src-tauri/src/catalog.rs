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

    #[cfg(windows)]
    {
        for (title, exe_path) in win_reg::scan_registered_apps() {
            let path = Path::new(&exe_path);
            let path_key = normalize_path_key(path);
            if !seen_paths.insert(path_key.clone()) {
                continue;
            }
            let title_lower = title.to_lowercase();
            let dedupe_key = format!("app:{}", title_lower);
            if !seen_titles.insert(dedupe_key) {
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

    #[test]
    fn scan_catalog_finds_apps_cleanly() {
        let items = scan_default_catalog();
        assert!(!items.is_empty());
        let mut reg_only = Vec::new();
        for item in &items {
            if item.title.to_lowercase().contains("telegram") {
                reg_only.push(format!("{} => {}", item.title, item.target));
            }
        }
        println!("TOTAL_CATALOG_ITEMS={}", items.len());
        println!("TELEGRAM_MATCHES={:?}", reg_only);
    }
}
