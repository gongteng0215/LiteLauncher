use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
};

use super::stitch::{StitchBuffer, StitchOutcome};

pub const LONG_CONTROLS_LABEL: &str = "litesnap-long-controls";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongCaptureProgress {
    pub active: bool,
    pub auto_scroll: bool,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct LongCaptureResult {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct ActiveSession {
    running: Arc<AtomicBool>,
    auto_scroll: Arc<AtomicBool>,
    buffer: Arc<Mutex<StitchBuffer>>,
    #[cfg(windows)]
    guide_hwnds: Option<(isize, isize)>,
}

#[derive(Default)]
pub struct LongCaptureManager {
    session: Mutex<Option<ActiveSession>>,
}

impl LongCaptureManager {
    pub fn is_active(&self) -> bool {
        self.session
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.running.load(Ordering::SeqCst)))
            .unwrap_or(false)
    }

    pub fn current_progress(&self) -> LongCaptureProgress {
        if let Ok(guard) = self.session.lock() {
            if let Some(ref s) = *guard {
                let (w, h, frames) = s
                    .buffer
                    .lock()
                    .map(|b| (b.width, b.height, b.frame_count))
                    .unwrap_or((0, 0, 0));
                return LongCaptureProgress {
                    active: s.running.load(Ordering::SeqCst),
                    auto_scroll: s.auto_scroll.load(Ordering::SeqCst),
                    width: w,
                    height: h,
                    frames,
                    status: "capturing".to_string(),
                };
            }
        }
        LongCaptureProgress {
            active: false,
            auto_scroll: false,
            width: 0,
            height: 0,
            frames: 0,
            status: "idle".to_string(),
        }
    }

    pub fn start(
        &self,
        app: &AppHandle,
        abs_x: i32,
        abs_y: i32,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        if width < 32 || height < 48 {
            return Err("选区过小，无法进行长截图".to_string());
        }
        self.cancel(app);

        // Wait for DWM compositor to present clean desktop after instant overlay hide,
        // and confirm two consecutive samples match so no fade/repaint ghost enters frame 0.
        std::thread::sleep(Duration::from_millis(75));
        let mut first_rgba = capture_region_rgba(abs_x, abs_y, width, height)?;
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(35));
            if let Ok(check) = capture_region_rgba(abs_x, abs_y, width, height) {
                if check == first_rgba {
                    break;
                }
                first_rgba = check;
            }
        }

        let running = Arc::new(AtomicBool::new(true));
        let auto_scroll = Arc::new(AtomicBool::new(false));
        let buffer = Arc::new(Mutex::new(StitchBuffer::new(width, height, first_rgba)));

        #[cfg(windows)]
        let guide_hwnds = win::spawn_guide_overlay(abs_x, abs_y, width as i32, height as i32).ok();

        if let Ok(mut guard) = self.session.lock() {
            *guard = Some(ActiveSession {
                running: Arc::clone(&running),
                auto_scroll: Arc::clone(&auto_scroll),
                buffer: Arc::clone(&buffer),
                #[cfg(windows)]
                guide_hwnds,
            });
        }

        show_controls_window(app, abs_x, abs_y, width as i32, height as i32)?;
        let initial_progress = self.current_progress();
        let _ = app.emit_to(LONG_CONTROLS_LABEL, "litesnap:long-progress", &initial_progress);

        let handle = app.clone();
        std::thread::spawn(move || {
            let mut idle_auto_ticks = 0u32;
            let mut last_auto_at = std::time::Instant::now() - Duration::from_millis(300);
            while running.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(65));
                if !running.load(Ordering::SeqCst) {
                    break;
                }

                let is_auto = auto_scroll.load(Ordering::SeqCst);
                if is_auto && last_auto_at.elapsed() >= Duration::from_millis(260) {
                    last_auto_at = std::time::Instant::now();
                    #[cfg(windows)]
                    win::send_wheel_scroll(
                        abs_x + (width as i32) / 2,
                        abs_y + (height as i32) / 2,
                        -360,
                    );
                    std::thread::sleep(Duration::from_millis(85));
                }

                let Ok(frame) = capture_region_rgba(abs_x, abs_y, width, height) else {
                    continue;
                };

                let (outcome, w, h, frames) = {
                    let Ok(mut buf) = buffer.lock() else {
                        continue;
                    };
                    let outcome = buf.merge_frame(&frame, height);
                    (outcome, buf.width, buf.height, buf.frame_count)
                };

                match outcome {
                    StitchOutcome::Appended { .. } | StitchOutcome::Prepended { .. } => {
                        idle_auto_ticks = 0;
                        let _ = handle.emit_to(
                            LONG_CONTROLS_LABEL,
                            "litesnap:long-progress",
                            LongCaptureProgress {
                                active: true,
                                auto_scroll: auto_scroll.load(Ordering::SeqCst),
                                width: w,
                                height: h,
                                frames,
                                status: "stitched".to_string(),
                            },
                        );
                    }
                    StitchOutcome::LimitReached => {
                        auto_scroll.store(false, Ordering::SeqCst);
                        let _ = handle.emit_to(
                            LONG_CONTROLS_LABEL,
                            "litesnap:long-progress",
                            LongCaptureProgress {
                                active: true,
                                auto_scroll: false,
                                width: w,
                                height: h,
                                frames,
                                status: "limit".to_string(),
                            },
                        );
                    }
                    StitchOutcome::Revisited | StitchOutcome::Duplicate | StitchOutcome::NoMatch => {
                        if is_auto {
                            idle_auto_ticks += 1;
                            if idle_auto_ticks >= 8 {
                                auto_scroll.store(false, Ordering::SeqCst);
                                idle_auto_ticks = 0;
                                let _ = handle.emit_to(
                                    LONG_CONTROLS_LABEL,
                                    "litesnap:long-progress",
                                    LongCaptureProgress {
                                        active: true,
                                        auto_scroll: false,
                                        width: w,
                                        height: h,
                                        frames,
                                        status: "reached-end".to_string(),
                                    },
                                );
                            }
                        }
                    }
                }
            }
        });

        Ok(())
    }

    pub fn set_auto_scroll(&self, app: &AppHandle, enabled: bool) -> LongCaptureProgress {
        if let Ok(guard) = self.session.lock() {
            if let Some(ref s) = *guard {
                s.auto_scroll.store(enabled, Ordering::SeqCst);
            }
        }
        let progress = self.current_progress();
        let _ = app.emit_to(LONG_CONTROLS_LABEL, "litesnap:long-progress", &progress);
        progress
    }

    pub fn finish(&self, _app: &AppHandle) -> Option<LongCaptureResult> {
        let session = self.session.lock().ok().and_then(|mut g| g.take())?;
        session.running.store(false, Ordering::SeqCst);
        session.auto_scroll.store(false, Ordering::SeqCst);
        #[cfg(windows)]
        if let Some(hwnds) = session.guide_hwnds {
            win::close_guide_overlay(hwnds);
        }

        let guard = session.buffer.lock().ok()?;
        Some(LongCaptureResult {
            width: guard.width,
            height: guard.height,
            rgba: guard.rgba.clone(),
        })
    }

    pub fn hide_controls(&self, app: &AppHandle) {
        hide_controls_window(app);
    }

    pub fn cancel(&self, app: &AppHandle) {
        if let Ok(mut guard) = self.session.lock() {
            if let Some(session) = guard.take() {
                session.running.store(false, Ordering::SeqCst);
                session.auto_scroll.store(false, Ordering::SeqCst);
                #[cfg(windows)]
                if let Some(hwnds) = session.guide_hwnds {
                    win::close_guide_overlay(hwnds);
                }
            }
        }
        hide_controls_window(app);
    }
}

fn show_controls_window(
    app: &AppHandle,
    abs_x: i32,
    abs_y: i32,
    width: i32,
    height: i32,
) -> Result<(), String> {
    let ctrl_w = 510i32;
    let ctrl_h = 46i32;

    #[cfg(windows)]
    let (mon_left, mon_top, mon_right, mon_bottom) =
        win::monitor_work_area_at(abs_x + width / 2, abs_y + height / 2);
    #[cfg(not(windows))]
    let (mon_left, mon_top, mon_right, mon_bottom) = (0, 0, 1920, 1040);

    let pos_x = (abs_x + (width - ctrl_w) / 2)
        .max(mon_left + 10)
        .min((mon_right - ctrl_w - 10).max(mon_left + 10));

    let below_y = abs_y + height + 10;
    let above_y = abs_y - ctrl_h - 10;
    let pos_y = if below_y + ctrl_h <= mon_bottom - 8 {
        below_y
    } else if above_y >= mon_top + 8 {
        above_y
    } else {
        (mon_bottom - ctrl_h - 12).max(mon_top + 8)
    };

    if let Some(win) = app.get_webview_window(LONG_CONTROLS_LABEL) {
        #[cfg(windows)]
        if let Ok(hwnd) = win.hwnd() {
            super::configure_native_window_attrs(hwnd.0 as isize, true);
        }
        let _ = win.set_position(PhysicalPosition::new(pos_x, pos_y));
        let _ = win.set_size(PhysicalSize::new(ctrl_w as u32, ctrl_h as u32));
        let _ = win.set_always_on_top(true);
        let _ = win.show();
        return Ok(());
    }

    let win = WebviewWindowBuilder::new(
        app,
        LONG_CONTROLS_LABEL,
        WebviewUrl::App("index.html#/litesnap-long-controls".into()),
    )
    .title("LiteSnap Long Capture")
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(true)
    .focused(false)
    .visible(false)
    .build()
    .map_err(|e| e.to_string())?;

    #[cfg(windows)]
    if let Ok(hwnd) = win.hwnd() {
        super::configure_native_window_attrs(hwnd.0 as isize, true);
    }
    let _ = win.set_position(PhysicalPosition::new(pos_x, pos_y));
    let _ = win.set_size(PhysicalSize::new(ctrl_w as u32, ctrl_h as u32));
    let _ = win.show();
    Ok(())
}

fn hide_controls_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LONG_CONTROLS_LABEL) {
        let _ = win.hide();
    }
}

pub fn capture_region_rgba(x: i32, y: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        win::capture_region_rgba(x, y, width, height)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y, width, height);
        Err("Unsupported platform".to_string())
    }
}

#[cfg(windows)]
mod win {
    use std::{
        mem::size_of,
        sync::{mpsc, Once},
    };

    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
            Graphics::Gdi::{
                BeginPaint, BitBlt, CombineRgn, CreateCompatibleBitmap, CreateCompatibleDC,
                CreateRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect,
                GetDC, GetDIBits, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject,
                SetWindowRgn, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO,
                MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, RGN_DIFF, SRCCOPY,
            },
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Input::KeyboardAndMouse::{
                    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT,
                },
                WindowsAndMessaging::{
                    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
                    IsWindow, PostMessageW, PostQuitMessage, RegisterClassW, SetCursorPos,
                    SetLayeredWindowAttributes, TranslateMessage, LWA_ALPHA, MSG, WM_CLOSE,
                    WM_DESTROY, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
                },
            },
        },
    };

    const GUIDE_CLASS: PCWSTR = w!("LiteLauncherAirLongCaptureGuide");
    const SCRIM_CLASS: PCWSTR = w!("LiteLauncherAirLongCaptureScrim");
    static REGISTER_GUIDE: Once = Once::new();

    fn monitor_full_rect_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info).as_bool() {
                let r = info.rcMonitor;
                return (r.left, r.top, r.right, r.bottom);
            }
            (0, 0, 1920, 1080)
        }
    }

    pub fn monitor_work_area_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info).as_bool() {
                let r = info.rcWork;
                return (r.left, r.top, r.right, r.bottom);
            }
            (0, 0, 1920, 1040)
        }
    }

    pub fn capture_region_rgba(x: i32, y: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
        unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return Err("GetDC failed".to_string());
            }
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(None, screen_dc);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let bmp = CreateCompatibleBitmap(screen_dc, width as i32, height as i32);
            if bmp.is_invalid() {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                return Err("CreateCompatibleBitmap failed".to_string());
            }
            let old = SelectObject(mem_dc, bmp.into());
            let ok = BitBlt(
                mem_dc,
                0,
                0,
                width as i32,
                height as i32,
                Some(screen_dc),
                x,
                y,
                SRCCOPY,
            );
            SelectObject(mem_dc, old);

            if ok.is_err() {
                let _ = DeleteObject(bmp.into());
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                return Err("BitBlt failed".to_string());
            }

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let lines = GetDIBits(
                mem_dc,
                bmp,
                0,
                height,
                Some(pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);

            if lines == 0 {
                return Err("GetDIBits failed".to_string());
            }
            for px in pixels.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            Ok(pixels)
        }
    }

    pub fn send_wheel_scroll(target_x: i32, target_y: i32, delta: i32) {
        unsafe {
            let _ = SetCursorPos(target_x, target_y);
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: delta as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let _ = SendInput(&[input], size_of::<INPUT>() as i32);
        }
    }

    unsafe extern "system" fn scrim_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            // Dark scrim RGB(6, 8, 14) -> BGR 0x000E0806 (matches screenshot overlay scrim)
            let brush = CreateSolidBrush(COLORREF(0x000E0806));
            let _ = FillRect(hdc, &rect, brush);
            let _ = DeleteObject(brush.into());
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe extern "system" fn guide_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rect = RECT::default();
                let _ = GetClientRect(hwnd, &mut rect);
                // Orchid purple frame (#9d63ff -> BGR 0x00FF639D)
                let brush = CreateSolidBrush(COLORREF(0x00FF639D));
                let _ = FillRect(hdc, &rect, brush);
                let _ = DeleteObject(brush.into());
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn spawn_guide_overlay(x: i32, y: i32, w: i32, h: i32) -> Result<(isize, isize), String> {
        let border = 3i32;
        let gx = x - border;
        let gy = y - border;
        let gw = w + border * 2;
        let gh = h + border * 2;
        let (mon_l, mon_t, mon_r, mon_b) = monitor_full_rect_at(x + w / 2, y + h / 2);
        let mon_w = (mon_r - mon_l).max(1);
        let mon_h = (mon_b - mon_t).max(1);

        let (tx, rx) = mpsc::channel::<Result<(isize, isize), String>>();
        std::thread::spawn(move || unsafe {
            let hinst = match GetModuleHandleW(None) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            };
            REGISTER_GUIDE.call_once(|| {
                let wc_scrim = WNDCLASSW {
                    lpfnWndProc: Some(scrim_proc),
                    hInstance: hinst.into(),
                    lpszClassName: SCRIM_CLASS,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc_scrim);

                let wc_guide = WNDCLASSW {
                    lpfnWndProc: Some(guide_proc),
                    hInstance: hinst.into(),
                    lpszClassName: GUIDE_CLASS,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc_guide);
            });

            let ex_style = WS_EX_TOPMOST
                | WS_EX_TRANSPARENT
                | WS_EX_LAYERED
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW;

            // 1. Full-monitor dimmed scrim with a crystal-clear cutout for the live capture area.
            let scrim_hwnd = match CreateWindowExW(
                ex_style,
                SCRIM_CLASS,
                w!("LiteSnap Long Scrim"),
                WS_POPUP | WS_VISIBLE,
                mon_l,
                mon_t,
                mon_w,
                mon_h,
                None,
                None,
                Some(hinst.into()),
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            };
            let scrim_outer = CreateRectRgn(0, 0, mon_w, mon_h);
            let scrim_hole = CreateRectRgn(
                gx - mon_l,
                gy - mon_t,
                gx + gw - mon_l,
                gy + gh - mon_t,
            );
            let scrim_rgn = CreateRectRgn(0, 0, 0, 0);
            let _ = CombineRgn(Some(scrim_rgn), Some(scrim_outer), Some(scrim_hole), RGN_DIFF);
            let _ = SetWindowRgn(scrim_hwnd, Some(scrim_rgn), true);
            let _ = DeleteObject(scrim_outer.into());
            let _ = DeleteObject(scrim_hole.into());
            let _ = SetLayeredWindowAttributes(scrim_hwnd, COLORREF(0), 107, LWA_ALPHA);
            crate::litesnap::configure_native_window_attrs(scrim_hwnd.0 as isize, true);

            // 2. Crisp 3px orchid-purple hollow border around the capture area.
            let guide_hwnd = match CreateWindowExW(
                ex_style,
                GUIDE_CLASS,
                w!("LiteSnap Guide"),
                WS_POPUP | WS_VISIBLE,
                gx,
                gy,
                gw,
                gh,
                None,
                None,
                Some(hinst.into()),
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    let _ = PostMessageW(Some(scrim_hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            };

            let outer = CreateRectRgn(0, 0, gw, gh);
            let inner = CreateRectRgn(border, border, gw - border, gh - border);
            let ring = CreateRectRgn(0, 0, 0, 0);
            let _ = CombineRgn(Some(ring), Some(outer), Some(inner), RGN_DIFF);
            let _ = SetWindowRgn(guide_hwnd, Some(ring), true);
            let _ = DeleteObject(outer.into());
            let _ = DeleteObject(inner.into());
            let _ = SetLayeredWindowAttributes(guide_hwnd, COLORREF(0), 235, LWA_ALPHA);
            crate::litesnap::configure_native_window_attrs(guide_hwnd.0 as isize, true);

            let _ = tx.send(Ok((guide_hwnd.0 as isize, scrim_hwnd.0 as isize)));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

        rx.recv()
            .map_err(|_| "guide window thread exited".to_string())?
    }

    pub fn close_guide_overlay((guide_raw, scrim_raw): (isize, isize)) {
        unsafe {
            let scrim = HWND(scrim_raw as *mut _);
            if IsWindow(Some(scrim)).as_bool() {
                let _ = PostMessageW(Some(scrim), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            let guide = HWND(guide_raw as *mut _);
            if IsWindow(Some(guide)).as_bool() {
                let _ = PostMessageW(Some(guide), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}
