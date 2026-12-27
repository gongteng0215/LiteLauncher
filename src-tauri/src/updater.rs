//! Independent LiteLauncher Air update checker & installer downloader.
//! Only tracks `air-v*` releases (never collides with legacy Electron `v1.x` `latest.yml`).

use std::{
    fs,
    io::{Read, Write},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

static UPDATE_INSTALL_LOCK: AtomicBool = AtomicBool::new(false);

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_MANIFEST_URL: &str =
    "https://github.com/gongteng0215/LiteLauncher/releases/latest/download/air-latest.json";
const RELEASES_API_URL: &str =
    "https://api.github.com/repos/gongteng0215/LiteLauncher/releases?per_page=15";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub tag_name: String,
    pub release_name: String,
    pub release_notes: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub release_url: String,
    pub published_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadProgress {
    pub phase: String,
    pub percent: u8,
    pub downloaded_mb: f64,
    pub total_mb: f64,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    /// Stable releases (`is_stable = true`) sort higher than pre-releases of the same base version.
    is_stable: bool,
    pre_label: String,
    pre_num: u64,
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw
        .trim()
        .trim_start_matches("air-v")
        .trim_start_matches('v');
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let (is_stable, pre_label, pre_num) = if let Some(p) = pre {
        let (lbl, num) = match p.rsplit_once('.') {
            Some((l, n)) => (l.to_string(), n.parse::<u64>().unwrap_or(0)),
            None => (p.to_string(), 0),
        };
        (false, lbl, num)
    } else {
        (true, String::new(), 0)
    };
    Some(SemVer {
        major,
        minor,
        patch,
        is_stable,
        pre_label,
        pre_num,
    })
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn check_via_manifest() -> Result<UpdateCheckResult, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .build();
    let resp = agent
        .get(LATEST_MANIFEST_URL)
        .set("User-Agent", "LiteLauncher-Air-Updater/2.0")
        .call()
        .map_err(|e| format!("manifest fetch failed: {}", e))?;

    let raw = resp.into_string().map_err(|e| e.to_string())?;
    let cleaned = raw.trim_start_matches('\u{feff}').trim();
    let v: Value = serde_json::from_str(cleaned).map_err(|e| e.to_string())?;

    let latest_version = v
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if latest_version.is_empty() {
        return Err("manifest missing version".to_string());
    }
    let tag_name = v
        .get("tag")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("air-v{}", latest_version));
    let download_url = v
        .get("downloadUrl")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    let asset_name = v
        .get("assetName")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    let release_notes = v
        .get("releaseNotes")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let published_at = v
        .get("publishedAt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    Ok(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version: latest_version.clone(),
        has_update: is_newer_version(&latest_version, CURRENT_VERSION),
        tag_name: tag_name.clone(),
        release_name: format!("LiteLauncher Air v{}", latest_version),
        release_notes,
        download_url,
        asset_name,
        release_url: format!(
            "https://github.com/gongteng0215/LiteLauncher/releases/tag/{}",
            tag_name
        ),
        published_at,
    })
}

pub fn check_for_update() -> Result<UpdateCheckResult, String> {
    // 1. Primary: direct CDN manifest (zero GitHub API rate limit, never 403 on shared IPs).
    if let Ok(res) = check_via_manifest() {
        return Ok(res);
    }

    // 2. Fallback: GitHub Releases API.
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .build();
    let resp = agent
        .get(RELEASES_API_URL)
        .set("User-Agent", "LiteLauncher-Air-Updater/2.0")
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("检查更新失败（请检查网络）: {}", e))?;

    let releases: Vec<Value> = resp.into_json().map_err(|e| e.to_string())?;

    let mut best: Option<(SemVer, UpdateCheckResult)> = None;
    for rel in releases {
        if rel.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let tag = rel
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !tag.starts_with("air-v") {
            continue;
        }
        let Some(ver) = parse_semver(tag) else {
            continue;
        };
        let version_str = tag.trim_start_matches("air-v").to_string();

        let mut download_url = None;
        let mut asset_name = None;
        if let Some(assets) = rel.get("assets").and_then(Value::as_array) {
            for a in assets {
                let name = a.get("name").and_then(Value::as_str).unwrap_or("");
                if name.ends_with(".exe") && name.to_lowercase().contains("setup") {
                    download_url = a
                        .get("browser_download_url")
                        .and_then(Value::as_str)
                        .map(|s| s.to_string());
                    asset_name = Some(name.to_string());
                    break;
                }
            }
        }

        let item = UpdateCheckResult {
            current_version: CURRENT_VERSION.to_string(),
            latest_version: version_str.clone(),
            has_update: is_newer_version(&version_str, CURRENT_VERSION),
            tag_name: tag.to_string(),
            release_name: rel
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(tag)
                .to_string(),
            release_notes: rel
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(1500)
                .collect(),
            download_url,
            asset_name,
            release_url: rel
                .get("html_url")
                .and_then(Value::as_str)
                .unwrap_or("https://github.com/gongteng0215/LiteLauncher/releases")
                .to_string(),
            published_at: rel
                .get("published_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        };

        if best.as_ref().map(|(bv, _)| &ver > bv).unwrap_or(true) {
            best = Some((ver, item));
        }
    }

    Ok(best.map(|(_, r)| r).unwrap_or(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version: CURRENT_VERSION.to_string(),
        has_update: false,
        tag_name: format!("air-v{}", CURRENT_VERSION),
        release_name: format!("LiteLauncher Air v{}", CURRENT_VERSION),
        release_notes: String::new(),
        download_url: None,
        asset_name: None,
        release_url: "https://github.com/gongteng0215/LiteLauncher/releases".to_string(),
        published_at: String::new(),
    }))
}

pub fn download_and_launch_installer(
    app: &AppHandle,
    download_url: &str,
    asset_name: &str,
) -> Result<String, String> {
    if UPDATE_INSTALL_LOCK.swap(true, Ordering::SeqCst) {
        return Err("更新已在下载或安装中，请稍候...".to_string());
    }

    let result = download_and_launch_installer_inner(app, download_url, asset_name);
    if result.is_err() {
        UPDATE_INSTALL_LOCK.store(false, Ordering::SeqCst);
    }
    result
}

fn download_and_launch_installer_inner(
    app: &AppHandle,
    download_url: &str,
    asset_name: &str,
) -> Result<String, String> {
    let url = download_url.trim();
    if !url.starts_with("https://github.com/")
        && !url.starts_with("https://objects.githubusercontent.com/")
    {
        return Err("无效的更新下载地址".to_string());
    }

    let safe_name: String = asset_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dir = std::env::temp_dir().join("LiteLauncherAir-Update");
    let _ = fs::create_dir_all(&dir);
    let dest = dir.join(if safe_name.ends_with(".exe") {
        safe_name
    } else {
        "LiteLauncher-Air-Setup.exe".to_string()
    });

    let _ = app.emit(
        "updater:progress",
        UpdateDownloadProgress {
            phase: "connecting".to_string(),
            percent: 0,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            message: "正在连接下载服务器...".to_string(),
        },
    );

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(45))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", "LiteLauncher-Air-Updater/2.0")
        .call()
        .map_err(|e| format!("下载安装包失败: {}", e))?;

    let total = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(6 * 1024 * 1024);

    let mut reader = resp.into_reader();
    let mut file = fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 255;

    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        let pct = ((downloaded as f64 / total.max(1) as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;
        if pct != last_pct {
            last_pct = pct;
            let _ = app.emit(
                "updater:progress",
                UpdateDownloadProgress {
                    phase: "downloading".to_string(),
                    percent: pct,
                    downloaded_mb: downloaded as f64 / (1024.0 * 1024.0),
                    total_mb: total as f64 / (1024.0 * 1024.0),
                    message: format!("正在下载安装包 ({}%)...", pct),
                },
            );
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    let _ = app.emit(
        "updater:progress",
        UpdateDownloadProgress {
            phase: "launching".to_string(),
            percent: 100,
            downloaded_mb: downloaded as f64 / (1024.0 * 1024.0),
            total_mb: total as f64 / (1024.0 * 1024.0),
            message: "下载完成，正在静默升级并自动重启...".to_string(),
        },
    );

    #[cfg(windows)]
    {
        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let install_dir = current_exe
            .parent()
            .ok_or_else(|| "Unable to resolve install directory".to_string())?
            .to_path_buf();
        let script_path = dir.join("apply-update.ps1");
        let ps_script = r#"param(
  [int]$ParentPid,
  [string]$Installer,
  [string]$InstallDir,
  [string]$ExePath
)
try {
  Wait-Process -Id $ParentPid -Timeout 12 -ErrorAction SilentlyContinue
} catch {}
Start-Sleep -Milliseconds 350
$proc = Start-Process -FilePath $Installer -ArgumentList '/S', "/D=$InstallDir" -Wait -PassThru
Start-Sleep -Milliseconds 450
if (Test-Path -LiteralPath $ExePath) {
  Start-Process -FilePath $ExePath
}
"#;
        fs::write(&script_path, ps_script).map_err(|e| e.to_string())?;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script_path.to_string_lossy(),
                "-ParentPid",
                &std::process::id().to_string(),
                "-Installer",
                &dest.to_string_lossy(),
                "-InstallDir",
                &install_dir.to_string_lossy(),
                "-ExePath",
                &current_exe.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("Failed to launch update helper: {}", e))?;
    }

    #[cfg(not(windows))]
    {
        Command::new(&dest)
            .spawn()
            .map_err(|e| format!("Failed to launch installer: {}", e))?;
    }

    // Exit cleanly so the background update helper can overwrite the exe and relaunch automatically.
    let exit_app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        exit_app.exit(0);
    });

    Ok(dest.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_air_semver_correctly() {
        assert!(is_newer_version("2.0.0", "2.0.0-alpha.16"));
        assert!(is_newer_version("2.0.1", "2.0.0"));
        assert!(is_newer_version("2.1.0", "2.0.9"));
        assert!(!is_newer_version("2.0.0", "2.0.0"));
        assert!(!is_newer_version("2.0.0-alpha.16", "2.0.0"));
    }
}
