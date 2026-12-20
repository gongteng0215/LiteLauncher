use crate::types::LaunchItem;

#[cfg(windows)]
mod win {
    use std::{
        ffi::OsStr,
        mem::size_of,
        os::windows::ffi::OsStrExt,
        path::Path,
        sync::Once,
        time::{Duration, Instant},
    };

    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW},
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW,
                GetWindowLongPtrW, PeekMessageW, RegisterClassW, SendMessageTimeoutW,
                SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, HWND_MESSAGE, MSG, PM_REMOVE,
                SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSW,
            },
        },
    };

    use crate::types::{ItemType, LaunchItem};

    const EVERYTHING_IPC_COPYDATAQUERYW: usize = 2;
    const EVERYTHING_IPC_FOLDER: u32 = 0x0000_0001;
    const EVERYTHING_IPC_DRIVE: u32 = 0x0000_0002;
    const REPLY_MSG_ID: u32 = 0x4C4C_0001;
    const REPLY_CLASS: PCWSTR = w!("LiteLauncherAirEverythingReply");
    static REGISTER_ONCE: Once = Once::new();

    #[repr(C)]
    struct ReplyState {
        done: bool,
        items: Vec<(bool, String, String)>, // (is_folder, filename, path)
    }

    pub fn find_everything_hwnd() -> Option<HWND> {
        unsafe {
            let candidates = [
                w!("EVERYTHING_TASKBAR_NOTIFICATION"),
                w!("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"),
            ];
            for cls in candidates {
                if let Ok(hwnd) = FindWindowW(cls, PCWSTR::null()) {
                    if !hwnd.is_invalid() {
                        return Some(hwnd);
                    }
                }
            }
            None
        }
    }

    fn read_wide_cstring(buf: &[u8], offset: usize) -> Option<String> {
        if offset >= buf.len() || !offset.is_multiple_of(2) {
            return None;
        }
        let mut units = Vec::new();
        let mut pos = offset;
        while pos + 1 < buf.len() {
            let u = u16::from_le_bytes([buf[pos], buf[pos + 1]]);
            if u == 0 {
                break;
            }
            units.push(u);
            pos += 2;
        }
        Some(String::from_utf16_lossy(&units))
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_COPYDATA {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ReplyState;
            if !ptr.is_null() {
                let state = &mut *ptr;
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                if cds.dwData == REPLY_MSG_ID as usize && !cds.lpData.is_null() && cds.cbData >= 28
                {
                    let data = std::slice::from_raw_parts(
                        cds.lpData as *const u8,
                        cds.cbData as usize,
                    );
                    let num_items = u32::from_le_bytes(data[20..24].try_into().unwrap()) as usize;
                    let header_size = 28usize;
                    let item_size = 12usize;
                    for i in 0..num_items {
                        let base = header_size + i * item_size;
                        if base + item_size > data.len() {
                            break;
                        }
                        let flags = u32::from_le_bytes(data[base..base + 4].try_into().unwrap());
                        let name_off =
                            u32::from_le_bytes(data[base + 4..base + 8].try_into().unwrap())
                                as usize;
                        let path_off =
                            u32::from_le_bytes(data[base + 8..base + 12].try_into().unwrap())
                                as usize;
                        let is_folder =
                            (flags & (EVERYTHING_IPC_FOLDER | EVERYTHING_IPC_DRIVE)) != 0;
                        if let (Some(name), Some(dir)) = (
                            read_wide_cstring(data, name_off),
                            read_wide_cstring(data, path_off),
                        ) {
                            if !name.is_empty() {
                                state.items.push((is_folder, name, dir));
                            }
                        }
                    }
                    state.done = true;
                    return LRESULT(1);
                }
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn query(query: &str, max_results: u32, base_score: i64) -> Vec<LaunchItem> {
        let Some(target_hwnd) = find_everything_hwnd() else {
            return Vec::new();
        };

        let hinstance = match unsafe { GetModuleHandleW(None) } {
            Ok(h) => h,
            Err(_) => return Vec::new(),
        };

        REGISTER_ONCE.call_once(|| unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: REPLY_CLASS,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        });

        let mut reply_state = Box::new(ReplyState {
            done: false,
            items: Vec::new(),
        });

        let reply_hwnd = match unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                REPLY_CLASS,
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(hinstance.into()),
                None,
            )
        } {
            Ok(h) => h,
            Err(_) => return Vec::new(),
        };

        unsafe {
            SetWindowLongPtrW(
                reply_hwnd,
                GWLP_USERDATA,
                &mut *reply_state as *mut ReplyState as isize,
            );
        }

        // Build EVERYTHING_IPC_QUERYW payload: 5 u32 header fields + null-terminated UTF-16 query.
        let wide_query: Vec<u16> = OsStr::new(query)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut payload = Vec::with_capacity(20 + wide_query.len() * 2);
        payload.extend_from_slice(&(reply_hwnd.0 as usize as u32).to_le_bytes());
        payload.extend_from_slice(&REPLY_MSG_ID.to_le_bytes());
        payload.extend_from_slice(&0u32.to_le_bytes()); // search_flags
        payload.extend_from_slice(&0u32.to_le_bytes()); // offset
        payload.extend_from_slice(&max_results.to_le_bytes());
        for u in &wide_query {
            payload.extend_from_slice(&u.to_le_bytes());
        }

        let cds = COPYDATASTRUCT {
            dwData: EVERYTHING_IPC_COPYDATAQUERYW,
            cbData: payload.len() as u32,
            lpData: payload.as_mut_ptr() as *mut _,
        };

        unsafe {
            let _ = SendMessageTimeoutW(
                target_hwnd,
                WM_COPYDATA,
                WPARAM(reply_hwnd.0 as usize),
                LPARAM(&cds as *const COPYDATASTRUCT as isize),
                SMTO_ABORTIFHUNG,
                180,
                None,
            );

            let deadline = Instant::now() + Duration::from_millis(160);
            let mut msg = MSG::default();
            while !reply_state.done && Instant::now() < deadline {
                let mut had_msg = false;
                while PeekMessageW(&mut msg, Some(reply_hwnd), 0, 0, PM_REMOVE).as_bool() {
                    had_msg = true;
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if !had_msg && !reply_state.done {
                    std::thread::sleep(Duration::from_millis(4));
                }
            }

            SetWindowLongPtrW(reply_hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(reply_hwnd);
        }

        let _ = size_of::<COPYDATASTRUCT>();
        let query_lower = query.to_lowercase();
        reply_state
            .items
            .into_iter()
            .enumerate()
            .map(|(idx, (is_folder, name, dir))| {
                let full_path = if dir.is_empty() {
                    name.clone()
                } else {
                    Path::new(&dir).join(&name).to_string_lossy().to_string()
                };
                let name_lower = name.to_lowercase();
                let match_bonus = if name_lower == query_lower {
                    120
                } else if name_lower.starts_with(&query_lower) {
                    60
                } else {
                    0
                };
                let score = (base_score + match_bonus - (idx as i64 * 3)).max(50);
                LaunchItem {
                    id: format!("ev:{}", full_path.to_lowercase()),
                    title: name,
                    subtitle: full_path.clone(),
                    target: full_path.clone(),
                    item_type: if is_folder {
                        ItemType::Folder
                    } else {
                        ItemType::File
                    },
                    keywords: String::new(),
                    pinned: false,
                    provider_id: "everything".to_string(),
                    score,
                    copy_value: None,
                    icon_path: Some(full_path),
                }
            })
            .collect()
    }
}

pub fn is_running() -> bool {
    #[cfg(windows)]
    {
        win::find_everything_hwnd().is_some()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn query_files(query: &str, max_results: u32, base_score: i64) -> Vec<LaunchItem> {
    #[cfg(windows)]
    {
        win::query(query, max_results, base_score)
    }
    #[cfg(not(windows))]
    {
        let _ = (query, max_results, base_score);
        Vec::new()
    }
}
