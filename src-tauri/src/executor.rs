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
pub fn shell_execute(verb: &str, target: &str) -> Result<(), String> {
    use windows::{
        core::PCWSTR,
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };

    let verb_w = to_wide(verb);
    let target_w = to_wide(target);
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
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
