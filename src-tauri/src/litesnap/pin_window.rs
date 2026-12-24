use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

#[derive(Default)]
pub struct PinManager {
    #[cfg(windows)]
    hwnds: Arc<Mutex<Vec<isize>>>,
    visible: AtomicBool,
    click_through: AtomicBool,
}

impl PinManager {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            hwnds: Arc::new(Mutex::new(Vec::new())),
            visible: AtomicBool::new(true),
            click_through: AtomicBool::new(false),
        }
    }

    pub fn count(&self) -> usize {
        #[cfg(windows)]
        {
            self.prune_dead();
            self.hwnds.lock().map(|g| g.len()).unwrap_or(0)
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    pub fn is_click_through(&self) -> bool {
        self.click_through.load(Ordering::SeqCst)
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::SeqCst)
    }

    pub fn spawn_pin(
        &self,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
        screen_x: Option<i32>,
        screen_y: Option<i32>,
    ) -> Result<(), String> {
        #[cfg(windows)]
        {
            let click_through = self.click_through.load(Ordering::SeqCst);
            let all_hwnds = Arc::clone(&self.hwnds);
            let hwnd = win::spawn_pin_window(
                rgba,
                width,
                height,
                screen_x,
                screen_y,
                click_through,
                all_hwnds,
            )?;
            if let Ok(mut guard) = self.hwnds.lock() {
                guard.push(hwnd);
            }
            self.visible.store(true, Ordering::SeqCst);
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = (rgba, width, height, screen_x, screen_y);
            Err("Unsupported platform".to_string())
        }
    }

    pub fn toggle_visibility(&self) -> bool {
        let next = !self.visible.load(Ordering::SeqCst);
        self.visible.store(next, Ordering::SeqCst);
        #[cfg(windows)]
        {
            self.prune_dead();
            if let Ok(guard) = self.hwnds.lock() {
                for &hwnd in guard.iter() {
                    win::set_visible(hwnd, next);
                }
            }
        }
        next
    }

    pub fn toggle_click_through(&self) -> bool {
        let next = !self.click_through.load(Ordering::SeqCst);
        self.click_through.store(next, Ordering::SeqCst);
        #[cfg(windows)]
        {
            self.prune_dead();
            if let Ok(guard) = self.hwnds.lock() {
                for &hwnd in guard.iter() {
                    win::set_click_through(hwnd, next);
                }
            }
        }
        next
    }

    pub fn close_all(&self) -> usize {
        #[cfg(windows)]
        {
            let list: Vec<isize> = self
                .hwnds
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            let count = list.len();
            for hwnd in list {
                win::close_pin(hwnd);
            }
            self.visible.store(true, Ordering::SeqCst);
            self.click_through.store(false, Ordering::SeqCst);
            count
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    #[cfg(windows)]
    fn prune_dead(&self) {
        if let Ok(mut guard) = self.hwnds.lock() {
            guard.retain(|&h| win::is_alive(h));
        }
    }
}

#[cfg(windows)]
mod win {
    use std::{
        ffi::OsStr,
        mem::size_of,
        os::windows::ffi::OsStrExt,
        sync::{mpsc, Arc, Mutex, Once},
    };

    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
            Graphics::Gdi::{
                BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FrameRect, GetMonitorInfoW,
                InvalidateRect, MonitorFromPoint, SetBrushOrgEx, SetStretchBltMode, StretchDIBits,
                BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, MONITORINFO,
                MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY,
            },
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                HiDpi::GetDpiForWindow,
                Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL},
                WindowsAndMessaging::{
                    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW,
                    GetWindowLongW, GetWindowRect, IsWindow, PostMessageW, PostQuitMessage,
                    RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes,
                    SetWindowLongPtrW, SetWindowLongW, SetWindowPos, ShowWindow, TrackPopupMenu,
                    TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA,
                    GWL_EXSTYLE, HTCAPTION, HWND_TOPMOST, LWA_ALPHA, MF_CHECKED, MF_POPUP,
                    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SWP_NOACTIVATE, SWP_NOMOVE,
                    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, TPM_LEFTALIGN,
                    TPM_NONOTIFY, TPM_RETURNCMD, TPM_TOPALIGN, WM_CLOSE, WM_CONTEXTMENU,
                    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_KEYDOWN,
                    WM_LBUTTONDBLCLK, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
                    WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_SIZE, WNDCLASSW, WS_EX_LAYERED,
                    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
                },
            },
        },
    };

    use crate::{
        file_picker,
        litesnap::{capture, default_save_filename},
    };

    const PIN_CLASS: PCWSTR = w!("LiteLauncherAirPinWindow");
    static REGISTER_ONCE: Once = Once::new();

    const CMD_COPY: u32 = 1001;
    const CMD_SAVE: u32 = 1002;
    const CMD_RESET_SIZE: u32 = 1003;
    const CMD_TOGGLE_BORDER: u32 = 1004;
    const CMD_TOGGLE_CLICK_THROUGH: u32 = 1005;
    const CMD_CLOSE: u32 = 1006;
    const CMD_CLOSE_ALL: u32 = 1007;
    const CMD_OPACITY_100: u32 = 1010;
    const CMD_OPACITY_85: u32 = 1011;
    const CMD_OPACITY_70: u32 = 1012;
    const CMD_OPACITY_50: u32 = 1013;
    const CMD_OPACITY_30: u32 = 1014;

    struct PinWindowData {
        bgra: Vec<u8>,
        rgba: Vec<u8>,
        orig_w: i32,
        orig_h: i32,
        scale: f64,
        init_dpi: u32,
        cur_dpi: u32,
        opacity: f64,
        show_border: bool,
        click_through: bool,
        all_hwnds: Arc<Mutex<Vec<isize>>>,
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe fn apply_layered_alpha(hwnd: HWND, data: &PinWindowData) {
        let eff_opacity = if data.click_through {
            data.opacity.min(0.80)
        } else {
            data.opacity
        };
        let alpha = (eff_opacity.clamp(0.20, 1.0) * 255.0).round() as u8;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
    }

    fn copy_pin_to_clipboard(data: &PinWindowData) {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_image(arboard::ImageData {
                width: data.orig_w as usize,
                height: data.orig_h as usize,
                bytes: std::borrow::Cow::Borrowed(&data.rgba),
            });
        }
    }

    fn save_pin_to_file_async(data: &PinWindowData) {
        let rgba = data.rgba.clone();
        let w = data.orig_w.max(1) as u32;
        let h = data.orig_h.max(1) as u32;
        std::thread::spawn(move || {
            let filename = default_save_filename("LiteSnap_Pin");
            let encode_handle = std::thread::spawn(move || capture::encode_rgba_to_png(&rgba, w, h));
            let Ok(Some(target)) = file_picker::pick_save_png("保存贴图", None, &filename) else {
                return;
            };
            if let Ok(Ok(png)) = encode_handle.join() {
                let _ = std::fs::write(&target, &png);
            }
        });
    }

    unsafe fn resize_pin_centered(hwnd: HWND, data: &PinWindowData) {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            let old_w = rect.right - rect.left;
            let old_h = rect.bottom - rect.top;
            let dpi_ratio = (data.cur_dpi as f64) / (data.init_dpi.max(96) as f64);
            let new_w = ((data.orig_w as f64) * data.scale * dpi_ratio)
                .round()
                .max(48.0) as i32;
            let new_h = ((data.orig_h as f64) * data.scale * dpi_ratio)
                .round()
                .max(48.0) as i32;
            let new_x = rect.left + (old_w - new_w) / 2;
            let new_y = rect.top + (old_h - new_h) / 2;
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                new_x,
                new_y,
                new_w,
                new_h,
                SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    unsafe fn show_context_menu(hwnd: HWND, data: &mut PinWindowData) {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let Ok(opacity_menu) = CreatePopupMenu() else {
            let _ = DestroyMenu(menu);
            return;
        };

        let cur_pct = (data.opacity * 100.0).round() as i32;
        let presets: &[(u32, i32, &str)] = &[
            (CMD_OPACITY_100, 100, "100%（不透明）"),
            (CMD_OPACITY_85, 85, "85%"),
            (CMD_OPACITY_70, 70, "70%"),
            (CMD_OPACITY_50, 50, "50%"),
            (CMD_OPACITY_30, 30, "30%"),
        ];
        for &(cmd, pct, label) in presets {
            let w_lbl = to_wide(label);
            let flag = MF_STRING | if (cur_pct - pct).abs() <= 5 { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(opacity_menu, flag, cmd as usize, PCWSTR(w_lbl.as_ptr()));
        }

        let add_item = |m, flags, id: usize, text: &str| {
            let w_text = to_wide(text);
            let _ = AppendMenuW(m, flags, id, PCWSTR(w_text.as_ptr()));
        };

        add_item(menu, MF_STRING, CMD_COPY as usize, "复制图片 (双击 / C)");
        add_item(menu, MF_STRING, CMD_SAVE as usize, "另存为 PNG... (Ctrl+S)");
        add_item(menu, MF_STRING, CMD_RESET_SIZE as usize, "重置原始大小 (0)");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        let op_title = format!("透明度 · {}% (Ctrl+滚轮)", cur_pct);
        add_item(menu, MF_POPUP, opacity_menu.0 as usize, &op_title);
        add_item(
            menu,
            MF_STRING | if data.show_border { MF_CHECKED } else { MF_UNCHECKED },
            CMD_TOGGLE_BORDER as usize,
            "显示边框",
        );
        add_item(
            menu,
            MF_STRING | if data.click_through { MF_CHECKED } else { MF_UNCHECKED },
            CMD_TOGGLE_CLICK_THROUGH as usize,
            "点击穿透 (Ctrl+Shift+T)",
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add_item(menu, MF_STRING, CMD_CLOSE as usize, "关闭此贴图 (Esc)");
        add_item(menu, MF_STRING, CMD_CLOSE_ALL as usize, "关闭全部贴图");

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        )
        .0 as u32;

        let _ = DestroyMenu(menu);

        match chosen {
            CMD_COPY => copy_pin_to_clipboard(data),
            CMD_SAVE => save_pin_to_file_async(data),
            CMD_RESET_SIZE => {
                data.scale = 1.0;
                resize_pin_centered(hwnd, data);
            }
            CMD_TOGGLE_BORDER => {
                data.show_border = !data.show_border;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            CMD_OPACITY_100 => {
                data.opacity = 1.0;
                apply_layered_alpha(hwnd, data);
            }
            CMD_OPACITY_85 => {
                data.opacity = 0.85;
                apply_layered_alpha(hwnd, data);
            }
            CMD_OPACITY_70 => {
                data.opacity = 0.70;
                apply_layered_alpha(hwnd, data);
            }
            CMD_OPACITY_50 => {
                data.opacity = 0.50;
                apply_layered_alpha(hwnd, data);
            }
            CMD_OPACITY_30 => {
                data.opacity = 0.30;
                apply_layered_alpha(hwnd, data);
            }
            CMD_TOGGLE_CLICK_THROUGH => {
                let next = !data.click_through;
                set_click_through(hwnd.0 as isize, next);
            }
            CMD_CLOSE => {
                let _ = DestroyWindow(hwnd);
            }
            CMD_CLOSE_ALL => {
                let list: Vec<isize> = data
                    .all_hwnds
                    .lock()
                    .map(|mut g| std::mem::take(&mut *g))
                    .unwrap_or_default();
                for h in list {
                    close_pin(h);
                }
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
    }

    pub fn is_alive(hwnd_raw: isize) -> bool {
        unsafe { IsWindow(Some(HWND(hwnd_raw as *mut _))).as_bool() }
    }

    pub fn set_visible(hwnd_raw: isize, visible: bool) {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    pub fn set_click_through(hwnd_raw: isize, enabled: bool) {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if !IsWindow(Some(hwnd)).as_bool() {
                return;
            }
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinWindowData;
            if !ptr.is_null() {
                (*ptr).click_through = enabled;
            }
            let mut ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if enabled {
                ex |= WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
            } else {
                ex &= !WS_EX_TRANSPARENT.0;
                ex |= WS_EX_LAYERED.0;
            }
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex as i32);
            if !ptr.is_null() {
                apply_layered_alpha(hwnd, &*ptr);
            } else {
                let alpha = if enabled { 205 } else { 255 };
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    pub fn close_pin(hwnd_raw: isize) {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PinWindowData;

        match msg {
            WM_NCHITTEST => {
                // Returning HTCAPTION allows native smooth left-drag without DPI resize drift.
                return LRESULT(HTCAPTION as isize);
            }
            WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => {
                // Double-click copies the pinned image to clipboard (consistent with original LiteSnap).
                if !ptr.is_null() {
                    copy_pin_to_clipboard(&*ptr);
                }
                return LRESULT(0);
            }
            WM_RBUTTONUP | WM_NCRBUTTONUP | WM_CONTEXTMENU => {
                // Right-click opens full native menu (copy, save, reset size, opacity, border, click-through, close).
                if !ptr.is_null() {
                    show_context_menu(hwnd, &mut *ptr);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u32;
                let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                if vk == 0x1B {
                    // Escape: close pin
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                if !ptr.is_null() {
                    let data = &mut *ptr;
                    if vk == 0x43 {
                        // C / Ctrl+C: copy image
                        copy_pin_to_clipboard(data);
                        return LRESULT(0);
                    }
                    if vk == 0x53 && ctrl_down {
                        // Ctrl+S: save PNG
                        save_pin_to_file_async(data);
                        return LRESULT(0);
                    }
                    if vk == 0x30 || vk == 0x60 {
                        // 0 / Numpad 0: reset original size
                        data.scale = 1.0;
                        resize_pin_centered(hwnd, data);
                        return LRESULT(0);
                    }
                }
            }
            WM_ERASEBKGND => {
                return LRESULT(1);
            }
            WM_SIZE | WM_EXITSIZEMOVE => {
                let _ = InvalidateRect(Some(hwnd), None, false);
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                // Keep the full image cleanly scaled and repainted when dragged across mixed-DPI monitors
                // (e.g., 150% primary -> 100% secondary) so nothing ever clips or gets cut off.
                if !ptr.is_null() {
                    let data = &mut *ptr;
                    let new_dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
                    if new_dpi >= 96 {
                        data.cur_dpi = new_dpi;
                    }
                    let suggested = *(lparam.0 as *const RECT);
                    let dpi_ratio = (data.cur_dpi as f64) / (data.init_dpi.max(96) as f64);
                    let new_w = ((data.orig_w as f64) * data.scale * dpi_ratio)
                        .round()
                        .max(48.0) as i32;
                    let new_h = ((data.orig_h as f64) * data.scale * dpi_ratio)
                        .round()
                        .max(48.0) as i32;
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        new_w,
                        new_h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    return LRESULT(0);
                }
            }
            WM_MOUSEWHEEL => {
                if !ptr.is_null() {
                    let data = &mut *ptr;
                    let delta = ((wparam.0 >> 16) as u16) as i16;
                    let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    if ctrl_down {
                        // Ctrl + Wheel: smoothly adjust opacity (20% - 100%)
                        let step = if delta > 0 { 0.08 } else { -0.08 };
                        data.opacity = (data.opacity + step).clamp(0.20, 1.0);
                        apply_layered_alpha(hwnd, data);
                        return LRESULT(0);
                    }
                    let factor = if delta > 0 { 1.10 } else { 1.0 / 1.10 };
                    let next_scale = (data.scale * factor).clamp(0.15, 4.0);
                    if (next_scale - data.scale).abs() > 0.001 {
                        data.scale = next_scale;
                        resize_pin_centered(hwnd, data);
                    }
                    return LRESULT(0);
                }
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    let data = &*ptr;
                    let mut rect = RECT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rect);
                    let dst_w = (rect.right - rect.left).max(1);
                    let dst_h = (rect.bottom - rect.top).max(1);

                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: data.orig_w,
                            biHeight: -data.orig_h,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };

                    SetStretchBltMode(hdc, HALFTONE);
                    let _ = SetBrushOrgEx(hdc, 0, 0, None);
                    StretchDIBits(
                        hdc,
                        0,
                        0,
                        dst_w,
                        dst_h,
                        0,
                        0,
                        data.orig_w,
                        data.orig_h,
                        Some(data.bgra.as_ptr() as *const _),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );

                    if data.show_border || data.click_through {
                        // Crisp 1px border (orchid purple normally, muted gray when click-through)
                        let border_color = if data.click_through {
                            COLORREF(0x00888888)
                        } else {
                            COLORREF(0x00EA3393) // BGR for #9333EA
                        };
                        let brush = CreateSolidBrush(border_color);
                        let _ = FrameRect(hdc, &rect, brush);
                        let _ = DeleteObject(brush.into());
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_DESTROY => {
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }

        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn spawn_pin_window(
        rgba: Vec<u8>,
        width: u32,
        height: u32,
        screen_x: Option<i32>,
        screen_y: Option<i32>,
        click_through: bool,
        all_hwnds: Arc<Mutex<Vec<isize>>>,
    ) -> Result<isize, String> {
        let mut bgra = rgba.clone();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }

        let (tx, rx) = mpsc::channel::<Result<isize, String>>();
        std::thread::spawn(move || unsafe {
            let hinstance = match GetModuleHandleW(None) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            };

            REGISTER_ONCE.call_once(|| {
                let wc = WNDCLASSW {
                    style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: PIN_CLASS,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
            });

            let anchor_pt = match (screen_x, screen_y) {
                (Some(x), Some(y)) => POINT { x, y },
                _ => {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    pt
                }
            };
            let mut work = RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            };
            let hmon = MonitorFromPoint(anchor_pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                work = mi.rcWork;
            }
            let max_w = ((work.right - work.left) as f64 * 0.88).max(200.0);
            let max_h = ((work.bottom - work.top) as f64 * 0.88).max(200.0);
            let init_scale = (1.0f64)
                .min(max_w / (width.max(1) as f64))
                .min(max_h / (height.max(1) as f64));
            let init_w = ((width as f64) * init_scale).round().max(48.0) as i32;
            let init_h = ((height as f64) * init_scale).round().max(48.0) as i32;

            let (raw_x, raw_y) = match (screen_x, screen_y) {
                (Some(x), Some(y)) => (x, y),
                _ => (anchor_pt.x - init_w / 2, anchor_pt.y - init_h / 2),
            };
            let x = raw_x.clamp(work.left + 8, (work.right - init_w - 8).max(work.left + 8));
            let y = raw_y.clamp(work.top + 8, (work.bottom - init_h - 8).max(work.top + 8));

            let mut ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
            if click_through {
                ex_style |= WS_EX_TRANSPARENT;
            }

            let hwnd = match CreateWindowExW(
                ex_style,
                PIN_CLASS,
                w!("LiteSnap Pin"),
                WS_POPUP | WS_VISIBLE,
                x,
                y,
                init_w,
                init_h,
                None,
                None,
                Some(hinstance.into()),
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            };

            let spawn_dpi = GetDpiForWindow(hwnd).max(96);
            let data = Box::new(PinWindowData {
                bgra,
                rgba,
                orig_w: width as i32,
                orig_h: height as i32,
                scale: init_scale,
                init_dpi: spawn_dpi,
                cur_dpi: spawn_dpi,
                opacity: 1.0,
                show_border: true,
                click_through,
                all_hwnds,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(data) as isize);

            let alpha = if click_through { 205 } else { 255 };
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(Some(hwnd), None, false);

            let _ = tx.send(Ok(hwnd.0 as isize));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

        rx.recv()
            .map_err(|_| "pin window thread exited unexpectedly".to_string())?
    }
}
