use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Uncompressed 32-bit top-down BGRA BMP (54-byte header + raw pixels) for <1ms handoff.
    pub bmp_bytes: Vec<u8>,
    /// Z-ordered visible window & child control rects in monitor-relative physical pixels.
    pub window_rects: Vec<WindowRect>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureMeta {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub mode: String,
    pub seq: u64,
    pub window_rects: Vec<WindowRect>,
}

#[allow(dead_code)]
pub fn capture_active_monitor() -> Result<CapturedFrame, String> {
    #[cfg(windows)]
    {
        win::capture_monitor_under_cursor()
    }
    #[cfg(not(windows))]
    {
        Err("Unsupported platform".to_string())
    }
}

pub fn capture_all_monitors() -> Result<(Vec<CapturedFrame>, usize), String> {
    #[cfg(windows)]
    {
        win::capture_all_monitors()
    }
    #[cfg(not(windows))]
    {
        Err("Unsupported platform".to_string())
    }
}

pub fn monitor_rect_under_cursor() -> Option<(i32, i32, u32, u32)> {
    #[cfg(windows)]
    {
        win::monitor_rect_under_cursor()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn encode_rgba_to_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((width * height) as usize);
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub fn rgba_to_bmp_bytes(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let pixel_bytes = width * height * 4;
    let file_size = 54u32.saturating_add(pixel_bytes);
    let mut buf = vec![0u8; 54 + pixel_bytes as usize];
    buf[0..2].copy_from_slice(b"BM");
    buf[2..6].copy_from_slice(&file_size.to_le_bytes());
    buf[10..14].copy_from_slice(&54u32.to_le_bytes());
    buf[14..18].copy_from_slice(&40u32.to_le_bytes());
    buf[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    buf[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes());
    buf[26..28].copy_from_slice(&1u16.to_le_bytes());
    buf[28..30].copy_from_slice(&32u16.to_le_bytes());
    buf[34..38].copy_from_slice(&pixel_bytes.to_le_bytes());
    for (dst, src) in buf[54..].chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    buf
}

pub fn decode_png_to_rgba(png_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; reader.output_buffer_size().ok_or("invalid png buffer")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in bytes.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        other => return Err(format!("Unsupported PNG color type: {:?}", other)),
    };
    Ok((rgba, info.width, info.height))
}

#[cfg(windows)]
mod win {
    use std::mem::size_of;

    use windows::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM, POINT, RECT},
            Graphics::{
                Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
                Gdi::{
                    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
                    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, MonitorFromPoint,
                    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
                    HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
                },
            },
            UI::WindowsAndMessaging::{
                EnumChildWindows, EnumWindows, GetClassNameW, GetCursorPos, GetShellWindow,
                GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
                GWL_EXSTYLE, WS_EX_TOOLWINDOW,
            },
        },
    };

    use super::{CapturedFrame, WindowRect};

    fn write_bmp_header(buf: &mut [u8], width: u32, height: u32, pixel_bytes: u32) {
        let file_size = 54u32.saturating_add(pixel_bytes);
        buf[0..2].copy_from_slice(b"BM");
        buf[2..6].copy_from_slice(&file_size.to_le_bytes());
        buf[6..10].copy_from_slice(&0u32.to_le_bytes());
        buf[10..14].copy_from_slice(&54u32.to_le_bytes());
        buf[14..18].copy_from_slice(&40u32.to_le_bytes());
        buf[18..22].copy_from_slice(&(width as i32).to_le_bytes());
        buf[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes());
        buf[26..28].copy_from_slice(&1u16.to_le_bytes());
        buf[28..30].copy_from_slice(&32u16.to_le_bytes());
        buf[30..34].copy_from_slice(&0u32.to_le_bytes());
        buf[34..38].copy_from_slice(&pixel_bytes.to_le_bytes());
        buf[38..54].fill(0);
    }

    struct RectCollectCtx {
        self_pid: u32,
        shell_hwnd: HWND,
        mon: RECT,
        rects: Vec<WindowRect>,
    }

    struct ChildCollectCtx {
        mon: RECT,
        parent: WindowRect,
        rects: Vec<WindowRect>,
    }

    fn clip_to_monitor(r: RECT, mon: RECT) -> Option<WindowRect> {
        let x1 = r.left.max(mon.left);
        let y1 = r.top.max(mon.top);
        let x2 = r.right.min(mon.right);
        let y2 = r.bottom.min(mon.bottom);
        let w = x2 - x1;
        let h = y2 - y1;
        if w < 24 || h < 24 {
            return None;
        }
        Some(WindowRect {
            x: x1 - mon.left,
            y: y1 - mon.top,
            w,
            h,
        })
    }

    fn is_cloaked(hwnd: HWND) -> bool {
        let mut cloaked: u32 = 0;
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut _,
                size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
        }
    }

    fn visual_rect(hwnd: HWND) -> Option<RECT> {
        let mut r = RECT::default();
        unsafe {
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut r as *mut RECT as *mut _,
                size_of::<RECT>() as u32,
            )
            .is_ok()
            {
                return Some(r);
            }
            if GetWindowRect(hwnd, &mut r).is_ok() {
                return Some(r);
            }
        }
        None
    }

    fn window_class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 64];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }

    unsafe extern "system" fn enum_child_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut ChildCollectCtx);
        if ctx.rects.len() >= 24 {
            return BOOL(0);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return BOOL(1);
        }
        let Some(clipped) = clip_to_monitor(r, ctx.mon) else {
            return BOOL(1);
        };
        // Skip child controls nearly identical to the parent or too tiny to be useful panels.
        if clipped.w < 48 || clipped.h < 32 {
            return BOOL(1);
        }
        let same_as_parent =
            (clipped.w - ctx.parent.w).abs() <= 6 && (clipped.h - ctx.parent.h).abs() <= 6;
        if same_as_parent {
            return BOOL(1);
        }
        ctx.rects.push(clipped);
        BOOL(1)
    }

    unsafe extern "system" fn enum_top_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut RectCollectCtx);
        if ctx.rects.len() >= 180 {
            return BOOL(0);
        }
        if hwnd == ctx.shell_hwnd
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || is_cloaked(hwnd)
        {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.self_pid {
            return BOOL(1);
        }

        let cls = window_class_name(hwnd);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Windows.UI.Core.CoreWindow" | "EdgeUiInputTopWndClass"
        ) {
            return BOOL(1);
        }

        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && cls != "Shell_TrayWnd" {
            return BOOL(1);
        }

        let Some(raw_rect) = visual_rect(hwnd) else {
            return BOOL(1);
        };
        let Some(clipped) = clip_to_monitor(raw_rect, ctx.mon) else {
            return BOOL(1);
        };

        // Collect notable child panes first (smaller/inner regions first) then the top-level window.
        let mut child_ctx = ChildCollectCtx {
            mon: ctx.mon,
            parent: clipped,
            rects: Vec::new(),
        };
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(enum_child_cb),
            LPARAM(&mut child_ctx as *mut ChildCollectCtx as isize),
        );
        // Sort inner children smallest-area first so nested panes snap before enclosing panels.
        child_ctx
            .rects
            .sort_by_key(|c| (c.w as i64) * (c.h as i64));
        for c in child_ctx.rects {
            ctx.rects.push(c);
        }
        ctx.rects.push(clipped);
        BOOL(1)
    }

    fn collect_window_rects(mon: RECT) -> Vec<WindowRect> {
        let mut ctx = RectCollectCtx {
            self_pid: std::process::id(),
            shell_hwnd: unsafe { GetShellWindow() },
            mon,
            rects: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_top_cb),
                LPARAM(&mut ctx as *mut RectCollectCtx as isize),
            );
        }
        ctx.rects
    }

    unsafe extern "system" fn enum_monitors_cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<RECT>);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            list.push(mi.rcMonitor);
        }
        BOOL(1)
    }

    pub fn monitor_rect_under_cursor() -> Option<(i32, i32, u32, u32)> {
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return None;
            }
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
                return None;
            }
            let r = mi.rcMonitor;
            Some((
                r.left,
                r.top,
                (r.right - r.left).max(1) as u32,
                (r.bottom - r.top).max(1) as u32,
            ))
        }
    }

    unsafe fn capture_monitor_rect(screen_dc: HDC, rect: RECT) -> Result<CapturedFrame, String> {
        let width = (rect.right - rect.left).max(1) as u32;
        let height = (rect.bottom - rect.top).max(1) as u32;
        let window_rects = collect_window_rects(rect);

        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC failed".to_string());
        }
        let bitmap = CreateCompatibleBitmap(screen_dc, width as i32, height as i32);
        if bitmap.is_invalid() {
            let _ = DeleteDC(mem_dc);
            return Err("CreateCompatibleBitmap failed".to_string());
        }

        let old = SelectObject(mem_dc, bitmap.into());
        let blt_ok = BitBlt(
            mem_dc,
            0,
            0,
            width as i32,
            height as i32,
            Some(screen_dc),
            rect.left,
            rect.top,
            SRCCOPY,
        );
        SelectObject(mem_dc, old);

        if blt_ok.is_err() {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem_dc);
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

        let pixel_bytes = width * height * 4;
        let mut bmp_bytes = vec![0u8; 54 + pixel_bytes as usize];
        write_bmp_header(&mut bmp_bytes[..54], width, height, pixel_bytes);

        let lines = GetDIBits(
            mem_dc,
            bitmap,
            0,
            height,
            Some(bmp_bytes[54..].as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem_dc);

        if lines == 0 {
            return Err("GetDIBits failed".to_string());
        }

        Ok(CapturedFrame {
            x: rect.left,
            y: rect.top,
            width,
            height,
            bmp_bytes,
            window_rects,
        })
    }

    pub fn capture_monitor_under_cursor() -> Result<CapturedFrame, String> {
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
                return Err("GetMonitorInfoW failed".to_string());
            }
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return Err("GetDC(NULL) failed".to_string());
            }
            let res = capture_monitor_rect(screen_dc, mi.rcMonitor);
            let _ = ReleaseDC(None, screen_dc);
            res
        }
    }

    pub fn capture_all_monitors() -> Result<(Vec<CapturedFrame>, usize), String> {
        unsafe {
            let active_bounds = monitor_rect_under_cursor();
            let mut rects: Vec<RECT> = Vec::new();
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(enum_monitors_cb),
                LPARAM(&mut rects as *mut Vec<RECT> as isize),
            );
            if rects.is_empty() {
                let single = capture_monitor_under_cursor()?;
                return Ok((vec![single], 0));
            }

            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return Err("GetDC(NULL) failed".to_string());
            }

            let mut frames = Vec::with_capacity(rects.len());
            for r in rects {
                if let Ok(frame) = capture_monitor_rect(screen_dc, r) {
                    frames.push(frame);
                }
            }
            let _ = ReleaseDC(None, screen_dc);

            if frames.is_empty() {
                return Err("Failed to capture any display monitor".to_string());
            }

            let active_idx = active_bounds
                .and_then(|(ax, ay, aw, ah)| {
                    frames
                        .iter()
                        .position(|f| f.x == ax && f.y == ay && f.width == aw && f.height == ah)
                })
                .unwrap_or(0);

            Ok((frames, active_idx))
        }
    }
}
