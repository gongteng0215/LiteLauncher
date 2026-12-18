use crate::types::LaunchItem;

pub fn list_open_windows() -> Vec<LaunchItem> {
    #[cfg(windows)]
    {
        win::enumerate()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn focus_window(hwnd_raw: isize) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::focus(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        Err("Unsupported platform".to_string())
    }
}

pub fn close_window(hwnd_raw: isize) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::close(hwnd_raw)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_raw;
        Err("Unsupported platform".to_string())
    }
}

#[cfg(windows)]
mod win {
    use std::path::Path;

    use windows::{
        core::{BOOL, PWSTR},
        Win32::{
            Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
            System::Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
            UI::WindowsAndMessaging::{
                EnumWindows, GetShellWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
                GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
                SetForegroundWindow, ShowWindow, GWL_EXSTYLE, SW_RESTORE, SW_SHOW, WM_CLOSE,
                WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
            },
        },
    };

    use crate::{
        catalog::to_pinyin_pair,
        types::{ItemType, LaunchItem},
    };

    struct CollectCtx {
        self_pid: u32,
        shell_hwnd: HWND,
        items: Vec<LaunchItem>,
    }

    fn process_exe_path(pid: u32) -> Option<String> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = vec![0u16; 512];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if ok && size > 0 {
                Some(String::from_utf16_lossy(&buf[..size as usize]))
            } else {
                None
            }
        }
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut CollectCtx);
        if hwnd == ctx.shell_hwnd || !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.self_pid {
            return BOOL(1);
        }

        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return BOOL(1);
        }

        let exe_path = process_exe_path(pid);
        let proc_name = exe_path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem().and_then(|s| s.to_str()))
            .unwrap_or("window")
            .to_string();
        let (py_full, py_init) = to_pinyin_pair(&title);
        let hwnd_val = hwnd.0 as isize;

        ctx.items.push(LaunchItem {
            id: format!("win:{}", hwnd_val),
            title,
            subtitle: format!("{} · PID {}", proc_name, pid),
            target: format!("window:{}", hwnd_val),
            item_type: ItemType::Window,
            keywords: format!("{} {} {} window 窗口", proc_name, py_full, py_init),
            pinned: false,
            provider_id: "windows".to_string(),
            score: 0,
            copy_value: None,
            icon_path: exe_path,
        });
        BOOL(1)
    }

    pub fn enumerate() -> Vec<LaunchItem> {
        let mut ctx = CollectCtx {
            self_pid: std::process::id(),
            shell_hwnd: unsafe { GetShellWindow() },
            items: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut CollectCtx as isize));
        }
        ctx.items
    }

    pub fn focus(hwnd_raw: isize) -> Result<(), String> {
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            if SetForegroundWindow(hwnd).as_bool() {
                Ok(())
            } else {
                // Even if Windows rejects foreground theft, ShowWindow already restored it.
                Ok(())
            }
        }
    }

    pub fn close(hwnd_raw: isize) -> Result<(), String> {
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(|e| e.to_string())
        }
    }
}
