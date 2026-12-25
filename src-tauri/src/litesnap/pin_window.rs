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
        #[cfg(windows)]
        {
            self.prune_dead();
            if let Ok(guard) = self.hwnds.lock() {
                let any = guard.iter().any(|&h| win::is_click_through(h));
                self.click_through.store(any, Ordering::SeqCst);
                return any;
            }
        }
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
        #[cfg(windows)]
        {
            self.prune_dead();
            let any_active = self
                .hwnds
                .lock()
                .map(|g| g.iter().any(|&h| win::is_click_through(h)))
                .unwrap_or_else(|_| self.click_through.load(Ordering::SeqCst));
            // If ANY pin is currently click-through, cancel it for all pins in one press!
            let next = !any_active;
            self.click_through.store(next, Ordering::SeqCst);
            if let Ok(guard) = self.hwnds.lock() {
                for &hwnd in guard.iter() {
                    win::set_click_through(hwnd, next);
                }
            }
            next
        }
        #[cfg(not(windows))]
        {
            let next = !self.click_through.load(Ordering::SeqCst);
            self.click_through.store(next, Ordering::SeqCst);
            next
        }
    }

    pub fn disable_all_click_through(&self) {
        self.click_through.store(false, Ordering::SeqCst);
        #[cfg(windows)]
        {
            self.prune_dead();
            if let Ok(guard) = self.hwnds.lock() {
                for &hwnd in guard.iter() {
                    win::set_click_through(hwnd, false);
                }
            }
        }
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
            Graphics::{
                Dwm::{DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_WINDOW_CORNER_PREFERENCE},
                Gdi::{
                    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
                    CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse,
                    EndPaint, FillRect, FrameRect, GetMonitorInfoW, InvalidateRect,
                    MonitorFromPoint, RoundRect, SelectObject, SetBkMode, SetBrushOrgEx,
                    SetStretchBltMode, SetTextColor, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER,
                    BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
                    DEFAULT_PITCH, DIB_RGB_COLORS, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
                    FF_SWISS, FW_MEDIUM, FW_NORMAL, HALFTONE, MONITORINFO,
                    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_NULL, PS_SOLID,
                    SRCCOPY, TRANSPARENT,
                },
            },
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                HiDpi::GetDpiForWindow,
                Input::KeyboardAndMouse::{
                    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE,
                    TRACKMOUSEEVENT, VK_CONTROL,
                },
                WindowsAndMessaging::{
                    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
                    GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowLongW, GetWindowRect,
                    IsWindow, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
                    SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
                    SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage, CS_DBLCLKS,
                    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, GWL_EXSTYLE, HTBOTTOM, HTBOTTOMLEFT,
                    HTBOTTOMRIGHT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
                    HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, MSG,
                    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
                    SW_SHOWNOACTIVATE, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CLOSE,
                    WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_EXITSIZEMOVE,
                    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
                    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
                    WM_NCLBUTTONDOWN, WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_SIZE, WNDCLASSW,
                    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
                    WS_VISIBLE,
                },
            },
        },
    };

    use crate::{
        file_picker,
        litesnap::{capture, default_save_filename},
    };

    const PIN_CLASS: PCWSTR = w!("LiteLauncherAirPinWindow");
    const MENU_CLASS: PCWSTR = w!("LiteLauncherAirPinMenu");
    const WM_MOUSELEAVE: u32 = 0x02A3;
    static REGISTER_ONCE: Once = Once::new();

    const CMD_COPY: u32 = 1001;
    const CMD_SAVE: u32 = 1002;
    const CMD_RESET_SIZE: u32 = 1003;
    const CMD_TOGGLE_BORDER: u32 = 1004;
    const CMD_TOGGLE_CLICK_THROUGH: u32 = 1005;
    const CMD_CLOSE: u32 = 1006;
    const CMD_CLOSE_ALL: u32 = 1007;
    const CMD_BRING_FRONT: u32 = 1008;
    const CMD_SEND_BACK: u32 = 1009;
    const CMD_TOGGLE_TOPMOST: u32 = 1010;

    #[derive(Clone, Copy)]
    struct ResizeDrag {
        edge: u32,
        start_pt: POINT,
        start_rect: RECT,
    }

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
        always_on_top: bool,
        click_through: bool,
        all_hwnds: Arc<Mutex<Vec<isize>>>,
        active_menu: isize,
        resize_drag: Option<ResizeDrag>,
    }

    #[derive(Clone, Copy)]
    enum MenuEntryKind {
        Item {
            cmd: u32,
            label: &'static str,
            shortcut: &'static str,
            danger: bool,
        },
        Separator,
    }

    const MENU_ENTRIES: &[MenuEntryKind] = &[
        MenuEntryKind::Item {
            cmd: CMD_COPY,
            label: "复制图片",
            shortcut: "双击 · C",
            danger: false,
        },
        MenuEntryKind::Item {
            cmd: CMD_SAVE,
            label: "另存为 PNG...",
            shortcut: "Ctrl+S",
            danger: false,
        },
        MenuEntryKind::Item {
            cmd: CMD_RESET_SIZE,
            label: "重置原始大小",
            shortcut: "0",
            danger: false,
        },
        MenuEntryKind::Separator,
        MenuEntryKind::Item {
            cmd: CMD_BRING_FRONT,
            label: "置于最前",
            shortcut: "",
            danger: false,
        },
        MenuEntryKind::Item {
            cmd: CMD_SEND_BACK,
            label: "移至底层（贴图后）",
            shortcut: "",
            danger: false,
        },
        MenuEntryKind::Item {
            cmd: CMD_TOGGLE_TOPMOST,
            label: "始终置顶",
            shortcut: "",
            danger: false,
        },
        MenuEntryKind::Separator,
        MenuEntryKind::Item {
            cmd: CMD_TOGGLE_BORDER,
            label: "显示边框",
            shortcut: "",
            danger: false,
        },
        MenuEntryKind::Item {
            cmd: CMD_TOGGLE_CLICK_THROUGH,
            label: "点击穿透",
            shortcut: "Ctrl+Shift+T",
            danger: false,
        },
        MenuEntryKind::Separator,
        MenuEntryKind::Item {
            cmd: CMD_CLOSE,
            label: "关闭此贴图",
            shortcut: "Esc",
            danger: false,
        },
        MenuEntryKind::Item {
            cmd: CMD_CLOSE_ALL,
            label: "关闭全部贴图",
            shortcut: "",
            danger: true,
        },
    ];

    struct MenuWindowData {
        owner: HWND,
        scale: f64,
        hover_idx: Option<usize>,
        dragging_slider: bool,
        tracking_leave: bool,
    }

    #[inline]
    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
    }

    #[inline]
    fn sc(val: f64, scale: f64) -> i32 {
        (val * scale).round() as i32
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn to_wide_no_nul(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().collect()
    }

    fn menu_layout_metrics(scale: f64) -> (i32, i32, RECT, RECT, Vec<(usize, RECT)>) {
        let w = sc(226.0, scale);
        let pad_x = sc(12.0, scale);
        let top_pad = sc(8.0, scale);
        let slider_h = sc(52.0, scale);
        let sep_h = sc(9.0, scale);
        let row_h = sc(30.0, scale);

        let slider_track = RECT {
            left: sc(16.0, scale),
            top: top_pad + sc(32.0, scale),
            right: w - sc(16.0, scale),
            bottom: top_pad + sc(38.0, scale),
        };
        let slider_hit = RECT {
            left: sc(6.0, scale),
            top: top_pad + sc(22.0, scale),
            right: w - sc(6.0, scale),
            bottom: top_pad + slider_h,
        };

        let mut y = top_pad + slider_h + sep_h;
        let mut rows = Vec::with_capacity(MENU_ENTRIES.len());
        for (idx, entry) in MENU_ENTRIES.iter().enumerate() {
            match entry {
                MenuEntryKind::Separator => {
                    rows.push((
                        idx,
                        RECT {
                            left: pad_x,
                            top: y,
                            right: w - pad_x,
                            bottom: y + sep_h,
                        },
                    ));
                    y += sep_h;
                }
                MenuEntryKind::Item { .. } => {
                    rows.push((
                        idx,
                        RECT {
                            left: sc(6.0, scale),
                            top: y,
                            right: w - sc(6.0, scale),
                            bottom: y + row_h,
                        },
                    ));
                    y += row_h;
                }
            }
        }
        let total_h = y + sc(8.0, scale);
        (w, total_h, slider_track, slider_hit, rows)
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
            let encode_handle =
                std::thread::spawn(move || capture::encode_rgba_to_png(&rgba, w, h));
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
            let z_band = if data.always_on_top {
                HWND_TOPMOST
            } else {
                HWND_TOP
            };
            let _ = SetWindowPos(
                hwnd,
                Some(z_band),
                new_x,
                new_y,
                new_w,
                new_h,
                SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    unsafe fn bring_pin_to_front(hwnd: HWND, data: &PinWindowData) {
        let z = if data.always_on_top {
            HWND_TOPMOST
        } else {
            HWND_TOP
        };
        let _ = SetWindowPos(
            hwnd,
            Some(z),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }

    unsafe fn send_pin_to_back(hwnd: HWND, data: &PinWindowData) {
        if !data.always_on_top {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            return;
        }
        // Keep this pin floating above normal apps, while raising all other live topmost pins above it!
        let others: Vec<isize> = data
            .all_hwnds
            .lock()
            .map(|g| g.iter().copied().filter(|&h| h != hwnd.0 as isize).collect())
            .unwrap_or_default();
        for other_raw in others {
            let other = HWND(other_raw as *mut _);
            if IsWindow(Some(other)).as_bool() {
                let ex = GetWindowLongW(other, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TOPMOST.0) != 0 {
                    let _ = SetWindowPos(
                        other,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    unsafe fn execute_menu_command(owner: HWND, cmd: u32) {
        if !IsWindow(Some(owner)).as_bool() {
            return;
        }
        let ptr = GetWindowLongPtrW(owner, GWLP_USERDATA) as *mut PinWindowData;
        if ptr.is_null() {
            return;
        }
        let data = &mut *ptr;
        match cmd {
            CMD_COPY => copy_pin_to_clipboard(data),
            CMD_SAVE => save_pin_to_file_async(data),
            CMD_RESET_SIZE => {
                data.scale = 1.0;
                resize_pin_centered(owner, data);
            }
            CMD_BRING_FRONT => {
                bring_pin_to_front(owner, data);
            }
            CMD_SEND_BACK => {
                send_pin_to_back(owner, data);
            }
            CMD_TOGGLE_TOPMOST => {
                data.always_on_top = !data.always_on_top;
                let z = if data.always_on_top {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                let _ = SetWindowPos(
                    owner,
                    Some(z),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            CMD_TOGGLE_BORDER => {
                data.show_border = !data.show_border;
                let _ = InvalidateRect(Some(owner), None, false);
            }
            CMD_TOGGLE_CLICK_THROUGH => {
                let next = !data.click_through;
                set_click_through(owner.0 as isize, next);
            }
            CMD_CLOSE => {
                let _ = PostMessageW(Some(owner), WM_CLOSE, WPARAM(0), LPARAM(0));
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
                let _ = PostMessageW(Some(owner), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            _ => {}
        }
    }

    unsafe fn update_opacity_from_slider_x(menu_hwnd: HWND, mdata: &MenuWindowData, client_x: i32) {
        if !IsWindow(Some(mdata.owner)).as_bool() {
            return;
        }
        let owner_ptr = GetWindowLongPtrW(mdata.owner, GWLP_USERDATA) as *mut PinWindowData;
        if owner_ptr.is_null() {
            return;
        }
        let (_, _, track, _, _) = menu_layout_metrics(mdata.scale);
        let span = (track.right - track.left).max(1) as f64;
        let t = ((client_x - track.left) as f64 / span).clamp(0.0, 1.0);
        let next_opacity = (0.20 + t * 0.80).clamp(0.20, 1.0);
        let owner_data = &mut *owner_ptr;
        if (owner_data.opacity - next_opacity).abs() > 0.002 {
            owner_data.opacity = next_opacity;
            apply_layered_alpha(mdata.owner, owner_data);
            let _ = InvalidateRect(Some(menu_hwnd), None, false);
        }
    }

    unsafe extern "system" fn menu_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MenuWindowData;

        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
            }
            WM_KEYDOWN => {
                if (wparam.0 as u32) == 0x1B {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
            }
            WM_RBUTTONUP => {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                if !ptr.is_null() {
                    let mdata = &mut *ptr;
                    let cx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let (_, _, _, slider_hit, rows) = menu_layout_metrics(mdata.scale);
                    if cx >= slider_hit.left
                        && cx <= slider_hit.right
                        && cy >= slider_hit.top
                        && cy <= slider_hit.bottom
                    {
                        mdata.dragging_slider = true;
                        let _ = SetCapture(hwnd);
                        update_opacity_from_slider_x(hwnd, mdata, cx);
                        return LRESULT(0);
                    }
                    for (idx, r) in rows {
                        if let MenuEntryKind::Item { cmd, .. } = MENU_ENTRIES[idx] {
                            if cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom {
                                let owner = mdata.owner;
                                let _ = DestroyWindow(hwnd);
                                execute_menu_command(owner, cmd);
                                return LRESULT(0);
                            }
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                if !ptr.is_null() {
                    let mdata = &mut *ptr;
                    if !mdata.tracking_leave {
                        mdata.tracking_leave = true;
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    let cx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    if mdata.dragging_slider {
                        update_opacity_from_slider_x(hwnd, mdata, cx);
                        return LRESULT(0);
                    }
                    let (_, _, _, _, rows) = menu_layout_metrics(mdata.scale);
                    let mut next_hover = None;
                    for (idx, r) in rows {
                        if matches!(MENU_ENTRIES[idx], MenuEntryKind::Item { .. })
                            && cx >= r.left
                            && cx <= r.right
                            && cy >= r.top
                            && cy <= r.bottom
                        {
                            next_hover = Some(idx);
                            break;
                        }
                    }
                    if next_hover != mdata.hover_idx {
                        mdata.hover_idx = next_hover;
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                if !ptr.is_null() {
                    let mdata = &mut *ptr;
                    mdata.tracking_leave = false;
                    if mdata.hover_idx.is_some() {
                        mdata.hover_idx = None;
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                if !ptr.is_null() {
                    let mdata = &mut *ptr;
                    if mdata.dragging_slider {
                        mdata.dragging_slider = false;
                        let _ = ReleaseCapture();
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                return LRESULT(0);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    let mdata = &*ptr;
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    let w = (rc.right - rc.left).max(1);
                    let h = (rc.bottom - rc.top).max(1);

                    // Double-buffered GDI paint for crisp, zero-flicker hover & slider drag.
                    let mem_dc = CreateCompatibleDC(Some(hdc));
                    let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                    let old_bmp = SelectObject(mem_dc, mem_bmp.into());

                    let (opacity, show_border, always_on_top, click_through) =
                        if IsWindow(Some(mdata.owner)).as_bool() {
                            let op = GetWindowLongPtrW(mdata.owner, GWLP_USERDATA) as *const PinWindowData;
                            if !op.is_null() {
                                (
                                    (*op).opacity,
                                    (*op).show_border,
                                    (*op).always_on_top,
                                    (*op).click_through,
                                )
                            } else {
                                (1.0, true, true, false)
                            }
                        } else {
                            (1.0, true, true, false)
                        };

                    let s = mdata.scale;
                    let (_, _, track, _, rows) = menu_layout_metrics(s);

                    // Dark orchid surface background & subtle border
                    let bg_brush = CreateSolidBrush(rgb(24, 21, 36));
                    FillRect(mem_dc, &rc, bg_brush);
                    let _ = DeleteObject(bg_brush.into());

                    let border_brush = CreateSolidBrush(rgb(64, 54, 96));
                    let _ = FrameRect(mem_dc, &rc, border_brush);
                    let _ = DeleteObject(border_brush.into());

                    let font_face = to_wide("Microsoft YaHei UI");
                    let font_main = CreateFontW(
                        -sc(13.0, s),
                        0,
                        0,
                        0,
                        FW_NORMAL.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        CLEARTYPE_QUALITY,
                        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                        PCWSTR(font_face.as_ptr()),
                    );
                    let font_small = CreateFontW(
                        -sc(11.0, s),
                        0,
                        0,
                        0,
                        FW_MEDIUM.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        CLEARTYPE_QUALITY,
                        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                        PCWSTR(font_face.as_ptr()),
                    );

                    SetBkMode(mem_dc, TRANSPARENT);
                    let old_font = SelectObject(mem_dc, font_main.into());

                    // 1. Opacity header ("透明度" + live "85%")
                    let mut hdr_rc = RECT {
                        left: sc(14.0, s),
                        top: sc(8.0, s),
                        right: w - sc(14.0, s),
                        bottom: sc(28.0, s),
                    };
                    SetTextColor(mem_dc, rgb(236, 232, 250));
                    let mut lbl_op = to_wide_no_nul("透明度");
                    DrawTextW(mem_dc, &mut lbl_op, &mut hdr_rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                    let pct_str = format!("{}%", (opacity * 100.0).round() as i32);
                    let mut pct_w = to_wide_no_nul(&pct_str);
                    SetTextColor(mem_dc, rgb(192, 132, 252));
                    let _ = SelectObject(mem_dc, font_small.into());
                    DrawTextW(mem_dc, &mut pct_w, &mut hdr_rc, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);

                    // 2. Draggable Slider Track + Purple Fill + Crisp Thumb
                    let null_pen = CreatePen(PS_NULL, 0, COLORREF(0));
                    let old_pen = SelectObject(mem_dc, null_pen.into());

                    let track_bg = CreateSolidBrush(rgb(54, 48, 78));
                    let old_brush = SelectObject(mem_dc, track_bg.into());
                    let r_tr = sc(6.0, s);
                    let _ = RoundRect(mem_dc, track.left, track.top, track.right, track.bottom, r_tr, r_tr);

                    let norm = ((opacity - 0.20) / 0.80).clamp(0.0, 1.0);
                    let thumb_x = track.left + ((track.right - track.left) as f64 * norm).round() as i32;
                    let thumb_y = (track.top + track.bottom) / 2;

                    let fill_brush = CreateSolidBrush(rgb(147, 51, 234));
                    let _ = SelectObject(mem_dc, fill_brush.into());
                    let _ = RoundRect(
                        mem_dc,
                        track.left,
                        track.top,
                        thumb_x.max(track.left + sc(6.0, s)),
                        track.bottom,
                        r_tr,
                        r_tr,
                    );

                    // Thumb knob
                    let thumb_r = sc(if mdata.dragging_slider { 7.5 } else { 6.5 }, s);
                    let knob_pen = CreatePen(PS_SOLID, sc(2.0, s).max(1), rgb(168, 85, 247));
                    let knob_brush = CreateSolidBrush(rgb(255, 255, 255));
                    let _ = SelectObject(mem_dc, knob_pen.into());
                    let _ = SelectObject(mem_dc, knob_brush.into());
                    let _ = Ellipse(
                        mem_dc,
                        thumb_x - thumb_r,
                        thumb_y - thumb_r,
                        thumb_x + thumb_r,
                        thumb_y + thumb_r,
                    );

                    let _ = SelectObject(mem_dc, old_brush);
                    let _ = SelectObject(mem_dc, old_pen);
                    let _ = DeleteObject(track_bg.into());
                    let _ = DeleteObject(fill_brush.into());
                    let _ = DeleteObject(knob_brush.into());
                    let _ = DeleteObject(knob_pen.into());
                    let _ = DeleteObject(null_pen.into());

                    // Separator below slider
                    let sep_brush = CreateSolidBrush(rgb(48, 42, 70));
                    let top_sep_y = sc(8.0 + 52.0 + 4.0, s);
                    let top_sep = RECT {
                        left: sc(12.0, s),
                        top: top_sep_y,
                        right: w - sc(12.0, s),
                        bottom: top_sep_y + 1,
                    };
                    FillRect(mem_dc, &top_sep, sep_brush);

                    // 3. Action rows
                    let hover_brush = CreateSolidBrush(rgb(58, 42, 92));
                    let danger_hover_brush = CreateSolidBrush(rgb(82, 34, 48));
                    let null_pen2 = CreatePen(PS_NULL, 0, COLORREF(0));
                    let round_row = sc(8.0, s);

                    for (idx, r) in rows {
                        match MENU_ENTRIES[idx] {
                            MenuEntryKind::Separator => {
                                let mid_y = (r.top + r.bottom) / 2;
                                let sr = RECT {
                                    left: r.left,
                                    top: mid_y,
                                    right: r.right,
                                    bottom: mid_y + 1,
                                };
                                FillRect(mem_dc, &sr, sep_brush);
                            }
                            MenuEntryKind::Item {
                                cmd,
                                label,
                                shortcut,
                                danger,
                            } => {
                                let hovered = mdata.hover_idx == Some(idx);
                                if hovered {
                                    let op = SelectObject(mem_dc, null_pen2.into());
                                    let ob = SelectObject(
                                        mem_dc,
                                        if danger {
                                            danger_hover_brush.into()
                                        } else {
                                            hover_brush.into()
                                        },
                                    );
                                    let _ = RoundRect(
                                        mem_dc,
                                        r.left,
                                        r.top + 1,
                                        r.right,
                                        r.bottom - 1,
                                        round_row,
                                        round_row,
                                    );
                                    let _ = SelectObject(mem_dc, ob);
                                    let _ = SelectObject(mem_dc, op);
                                }

                                let is_toggle = matches!(
                                    cmd,
                                    CMD_TOGGLE_BORDER
                                        | CMD_TOGGLE_CLICK_THROUGH
                                        | CMD_TOGGLE_TOPMOST
                                );
                                let checked = (cmd == CMD_TOGGLE_BORDER && show_border)
                                    || (cmd == CMD_TOGGLE_CLICK_THROUGH && click_through)
                                    || (cmd == CMD_TOGGLE_TOPMOST && always_on_top);
                                let full_label = if is_toggle {
                                    if checked {
                                        format!("✓  {}", label)
                                    } else {
                                        format!("    {}", label)
                                    }
                                } else {
                                    label.to_string()
                                };

                                let mut text_rc = RECT {
                                    left: r.left + sc(10.0, s),
                                    top: r.top,
                                    right: r.right - sc(10.0, s),
                                    bottom: r.bottom,
                                };
                                let _ = SelectObject(mem_dc, font_main.into());
                                SetTextColor(
                                    mem_dc,
                                    if danger {
                                        rgb(253, 164, 175)
                                    } else if checked {
                                        rgb(216, 180, 254)
                                    } else {
                                        rgb(240, 237, 252)
                                    },
                                );
                                let mut w_lbl = to_wide_no_nul(&full_label);
                                DrawTextW(
                                    mem_dc,
                                    &mut w_lbl,
                                    &mut text_rc,
                                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                                );

                                if !shortcut.is_empty() {
                                    let _ = SelectObject(mem_dc, font_small.into());
                                    SetTextColor(mem_dc, rgb(148, 140, 176));
                                    let mut w_sc = to_wide_no_nul(shortcut);
                                    DrawTextW(
                                        mem_dc,
                                        &mut w_sc,
                                        &mut text_rc,
                                        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                                    );
                                }
                            }
                        }
                    }

                    let _ = SelectObject(mem_dc, old_font);
                    let _ = DeleteObject(font_main.into());
                    let _ = DeleteObject(font_small.into());
                    let _ = DeleteObject(sep_brush.into());
                    let _ = DeleteObject(hover_brush.into());
                    let _ = DeleteObject(danger_hover_brush.into());
                    let _ = DeleteObject(null_pen2.into());

                    let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
                    let _ = SelectObject(mem_dc, old_bmp);
                    let _ = DeleteObject(mem_bmp.into());
                    let _ = DeleteDC(mem_dc);
                }
                let _ = EndPaint(hwnd, &mut ps);
                return LRESULT(0);
            }
            WM_DESTROY => {
                if !ptr.is_null() {
                    let mdata = Box::from_raw(ptr);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    if IsWindow(Some(mdata.owner)).as_bool() {
                        let owner_ptr =
                            GetWindowLongPtrW(mdata.owner, GWLP_USERDATA) as *mut PinWindowData;
                        if !owner_ptr.is_null() && (*owner_ptr).active_menu == hwnd.0 as isize {
                            (*owner_ptr).active_menu = 0;
                        }
                    }
                }
                return LRESULT(0);
            }
            _ => {}
        }

        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe fn show_context_menu(owner: HWND, data: &mut PinWindowData) {
        // Close any previously open menu on this pin.
        if data.active_menu != 0 {
            let prev = HWND(data.active_menu as *mut _);
            if IsWindow(Some(prev)).as_bool() {
                let _ = DestroyWindow(prev);
            }
            data.active_menu = 0;
        }

        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        let dpi = GetDpiForWindow(owner).max(96);
        let scale = (dpi as f64) / 96.0;
        let (menu_w, menu_h, _, _, _) = menu_layout_metrics(scale);

        let mut work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            work = mi.rcWork;
        }

        let x = if pt.x + menu_w <= work.right - 6 {
            pt.x
        } else {
            (pt.x - menu_w).max(work.left + 6)
        };
        let y = if pt.y + menu_h <= work.bottom - 6 {
            pt.y
        } else {
            (pt.y - menu_h).max(work.top + 6)
        };

        let Ok(menu_hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            MENU_CLASS,
            w!(""),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            menu_w,
            menu_h,
            Some(owner),
            None,
            Some(hinstance.into()),
            None,
        ) else {
            return;
        };

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            menu_hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            size_of::<u32>() as u32,
        );

        let mdata = Box::new(MenuWindowData {
            owner,
            scale,
            hover_idx: None,
            dragging_slider: false,
            tracking_leave: false,
        });
        SetWindowLongPtrW(menu_hwnd, GWLP_USERDATA, Box::into_raw(mdata) as isize);
        data.active_menu = menu_hwnd.0 as isize;

        let _ = SetForegroundWindow(menu_hwnd);
        let _ = InvalidateRect(Some(menu_hwnd), None, false);
    }

    pub fn is_alive(hwnd_raw: isize) -> bool {
        unsafe { IsWindow(Some(HWND(hwnd_raw as *mut _))).as_bool() }
    }

    pub fn is_click_through(hwnd_raw: isize) -> bool {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if !IsWindow(Some(hwnd)).as_bool() {
                return false;
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            (ex & WS_EX_TRANSPARENT.0) != 0
        }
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
                // Return 8-direction resize hit zones along the 8px border (native resize cursors!)
                // and HTCAPTION in the interior for smooth dragging.
                if !ptr.is_null() {
                    let data = &*ptr;
                    let mut rc = RECT::default();
                    if GetWindowRect(hwnd, &mut rc).is_ok() {
                        let px = (lparam.0 & 0xFFFF) as i16 as i32;
                        let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                        let w = (rc.right - rc.left).max(1);
                        let h = (rc.bottom - rc.top).max(1);
                        let base_m = (8.0 * (data.cur_dpi.max(96) as f64 / 96.0)).round() as i32;
                        let m = base_m.clamp(6, (w / 4).min(h / 4).max(4));
                        let on_l = px < rc.left + m;
                        let on_r = px >= rc.right - m;
                        let on_t = py < rc.top + m;
                        let on_b = py >= rc.bottom - m;
                        let hit = match (on_l, on_r, on_t, on_b) {
                            (true, _, true, _) => HTTOPLEFT,
                            (_, true, true, _) => HTTOPRIGHT,
                            (true, _, _, true) => HTBOTTOMLEFT,
                            (_, true, _, true) => HTBOTTOMRIGHT,
                            (true, _, _, _) => HTLEFT,
                            (_, true, _, _) => HTRIGHT,
                            (_, _, true, _) => HTTOP,
                            (_, _, _, true) => HTBOTTOM,
                            _ => HTCAPTION,
                        };
                        return LRESULT(hit as isize);
                    }
                }
                return LRESULT(HTCAPTION as isize);
            }
            WM_MOUSEACTIVATE => {
                // Clicking any visible part of a buried pin immediately raises it to the top of all pins.
                if !ptr.is_null() {
                    bring_pin_to_front(hwnd, &*ptr);
                }
            }
            WM_NCLBUTTONDOWN => {
                if !ptr.is_null() {
                    bring_pin_to_front(hwnd, &*ptr);
                }
                let hit = wparam.0 as u32;
                let is_edge = matches!(
                    hit,
                    HTLEFT
                        | HTRIGHT
                        | HTTOP
                        | HTBOTTOM
                        | HTTOPLEFT
                        | HTTOPRIGHT
                        | HTBOTTOMLEFT
                        | HTBOTTOMRIGHT
                );
                if is_edge && !ptr.is_null() {
                    let data = &mut *ptr;
                    let mut start_pt = POINT::default();
                    let _ = GetCursorPos(&mut start_pt);
                    let mut start_rect = RECT::default();
                    if GetWindowRect(hwnd, &mut start_rect).is_ok() {
                        data.resize_drag = Some(ResizeDrag {
                            edge: hit,
                            start_pt,
                            start_rect,
                        });
                        let _ = SetCapture(hwnd);
                        return LRESULT(0);
                    }
                }
            }
            WM_MOUSEMOVE => {
                if !ptr.is_null() {
                    let data = &mut *ptr;
                    if let Some(drag) = data.resize_drag {
                        let mut cur = POINT::default();
                        if GetCursorPos(&mut cur).is_ok() {
                            let dx = cur.x - drag.start_pt.x;
                            let dy = cur.y - drag.start_pt.y;
                            let start_w = (drag.start_rect.right - drag.start_rect.left).max(1) as f64;
                            let start_h = (drag.start_rect.bottom - drag.start_rect.top).max(1) as f64;
                            let aspect = (data.orig_w.max(1) as f64) / (data.orig_h.max(1) as f64);
                            let dpi_ratio = (data.cur_dpi as f64) / (data.init_dpi.max(96) as f64);
                            let min_w = (48.0f64).max((data.orig_w as f64) * 0.15 * dpi_ratio);
                            let max_w = ((data.orig_w as f64) * 4.0 * dpi_ratio).max(min_w + 1.0);

                            let mut target_w = match drag.edge {
                                HTRIGHT => start_w + dx as f64,
                                HTLEFT => start_w - dx as f64,
                                HTBOTTOM => (start_h + dy as f64) * aspect,
                                HTTOP => (start_h - dy as f64) * aspect,
                                HTBOTTOMRIGHT => {
                                    let w_x = start_w + dx as f64;
                                    let w_y = (start_h + dy as f64) * aspect;
                                    if (w_x - start_w).abs() >= (w_y - start_w).abs() { w_x } else { w_y }
                                }
                                HTBOTTOMLEFT => {
                                    let w_x = start_w - dx as f64;
                                    let w_y = (start_h + dy as f64) * aspect;
                                    if (w_x - start_w).abs() >= (w_y - start_w).abs() { w_x } else { w_y }
                                }
                                HTTOPRIGHT => {
                                    let w_x = start_w + dx as f64;
                                    let w_y = (start_h - dy as f64) * aspect;
                                    if (w_x - start_w).abs() >= (w_y - start_w).abs() { w_x } else { w_y }
                                }
                                HTTOPLEFT => {
                                    let w_x = start_w - dx as f64;
                                    let w_y = (start_h - dy as f64) * aspect;
                                    if (w_x - start_w).abs() >= (w_y - start_w).abs() { w_x } else { w_y }
                                }
                                _ => start_w,
                            };

                            target_w = target_w.clamp(min_w, max_w);
                            let new_w = target_w.round().max(48.0) as i32;
                            let new_h = (target_w / aspect).round().max(48.0) as i32;

                            let new_x = match drag.edge {
                                HTLEFT | HTTOPLEFT | HTBOTTOMLEFT => drag.start_rect.right - new_w,
                                HTTOP | HTBOTTOM => {
                                    drag.start_rect.left + ((start_w.round() as i32 - new_w) / 2)
                                }
                                _ => drag.start_rect.left,
                            };
                            let new_y = match drag.edge {
                                HTTOP | HTTOPLEFT | HTTOPRIGHT => drag.start_rect.bottom - new_h,
                                HTLEFT | HTRIGHT => {
                                    drag.start_rect.top + ((start_h.round() as i32 - new_h) / 2)
                                }
                                _ => drag.start_rect.top,
                            };

                            data.scale = (new_w as f64 / ((data.orig_w.max(1) as f64) * dpi_ratio))
                                .clamp(0.15, 4.0);
                            let z_band = if data.always_on_top {
                                HWND_TOPMOST
                            } else {
                                HWND_TOP
                            };
                            let _ = SetWindowPos(
                                hwnd,
                                Some(z_band),
                                new_x,
                                new_y,
                                new_w,
                                new_h,
                                SWP_NOACTIVATE,
                            );
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                        return LRESULT(0);
                    }
                }
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if !ptr.is_null() {
                    let data = &mut *ptr;
                    if data.resize_drag.take().is_some() {
                        if msg == WM_LBUTTONUP {
                            let _ = ReleaseCapture();
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                        return LRESULT(0);
                    }
                }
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
                        // Crisp 1px border (orchid purple normally, warm amber-gray when click-through)
                        let border_color = if data.click_through {
                            rgb(245, 158, 11)
                        } else {
                            COLORREF(0x00EA3393) // BGR for #9333EA
                        };
                        let brush = CreateSolidBrush(border_color);
                        let _ = FrameRect(hdc, &rect, brush);
                        let _ = DeleteObject(brush.into());
                    }

                    // Clear, unmistakable hint pill while click-through is active so the user always knows how to exit!
                    if data.click_through && dst_w >= 110 && dst_h >= 34 {
                        let s = (data.cur_dpi.max(96) as f64) / 96.0;
                        let badge_w = sc(178.0, s).min(dst_w - sc(12.0, s));
                        let badge_h = sc(22.0, s);
                        let bx = sc(6.0, s);
                        let by = sc(6.0, s);
                        let pill_pen = CreatePen(PS_SOLID, 1, rgb(245, 158, 11));
                        let pill_brush = CreateSolidBrush(rgb(24, 21, 36));
                        let op = SelectObject(hdc, pill_pen.into());
                        let ob = SelectObject(hdc, pill_brush.into());
                        let r_pill = sc(10.0, s);
                        let _ = RoundRect(hdc, bx, by, bx + badge_w, by + badge_h, r_pill, r_pill);
                        let _ = SelectObject(hdc, ob);
                        let _ = SelectObject(hdc, op);
                        let _ = DeleteObject(pill_brush.into());
                        let _ = DeleteObject(pill_pen.into());

                        let face = to_wide("Microsoft YaHei UI");
                        let bfont = CreateFontW(
                            -sc(11.0, s),
                            0,
                            0,
                            0,
                            FW_MEDIUM.0 as i32,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET,
                            OUT_DEFAULT_PRECIS,
                            CLIP_DEFAULT_PRECIS,
                            CLEARTYPE_QUALITY,
                            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                            PCWSTR(face.as_ptr()),
                        );
                        let of = SelectObject(hdc, bfont.into());
                        SetBkMode(hdc, TRANSPARENT);
                        SetTextColor(hdc, rgb(253, 224, 71));
                        let mut brc = RECT {
                            left: bx + sc(8.0, s),
                            top: by,
                            right: bx + badge_w - sc(6.0, s),
                            bottom: by + badge_h,
                        };
                        let mut btxt = to_wide_no_nul("穿透中 · Ctrl+Shift+T 取消");
                        DrawTextW(hdc, &mut btxt, &mut brc, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                        let _ = SelectObject(hdc, of);
                        let _ = DeleteObject(bfont.into());
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_DESTROY => {
                if !ptr.is_null() {
                    let data = Box::from_raw(ptr);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    if data.active_menu != 0 {
                        let m = HWND(data.active_menu as *mut _);
                        if IsWindow(Some(m)).as_bool() {
                            let _ = DestroyWindow(m);
                        }
                    }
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
                let arrow_cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                let wc = WNDCLASSW {
                    style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: arrow_cursor,
                    lpszClassName: PIN_CLASS,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);

                let mc = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(menu_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: arrow_cursor,
                    lpszClassName: MENU_CLASS,
                    ..Default::default()
                };
                let _ = RegisterClassW(&mc);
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
                always_on_top: true,
                click_through,
                all_hwnds,
                active_menu: 0,
                resize_drag: None,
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
