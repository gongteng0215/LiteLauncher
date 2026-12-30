use std::process::Command;

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn resolve_working_dir(target: &str) -> Option<String> {
    let user_home = std::env::var("USERPROFILE").ok().filter(|s| !s.trim().is_empty());
    let lower = target.to_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.ends_with(".lnk")
        || lower.ends_with(".url")
        || lower.contains("\\windows\\system32\\")
        || lower.contains("\\windows\\syswow64\\")
        || lower.contains("\\windowspowershell\\")
        || lower.contains("\\windowsapps\\")
    {
        return user_home;
    }
    let path = std::path::Path::new(target);
    if path.is_file() {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                return Some(parent.to_string_lossy().to_string());
            }
        }
    }
    user_home
}

#[cfg(windows)]
pub fn shell_execute(verb: &str, target: &str) -> Result<(), String> {
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{
                CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            },
            UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        },
    };

    let verb_w = to_wide(verb);
    let target_w = to_wide(target);
    let dir_w = resolve_working_dir(target).map(|d| to_wide(&d));
    let dir_ptr = dir_w
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());

    // ShellExecuteW on a background worker thread requires STA COM for .lnk / UWP / shell verbs.
    let com_ok = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok()
    };

    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            dir_ptr,
            SW_SHOWNORMAL,
        )
    };

    if com_ok {
        unsafe { CoUninitialize() };
    }

    let code = result.0 as isize;
    if code <= 32 {
        Err(format!("ShellExecuteW({}) failed with code {}", verb, code))
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn shell_execute(_verb: &str, _target: &str) -> Result<(), String> {
    Err("Unsupported platform".to_string())
}

pub fn open_target(target: &str) -> Result<(), String> {
    shell_execute("open", target)
}

pub fn run_as_admin(target: &str) -> Result<(), String> {
    shell_execute("runas", target)
}

pub fn open_location(target: &str) -> Result<(), String> {
    Command::new("explorer.exe")
        .arg(format!("/select,{}", target))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text.to_string()).map_err(|e| e.to_string())
}
