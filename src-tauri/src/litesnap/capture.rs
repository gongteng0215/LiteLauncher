use serde::Serialize;

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Uncompressed 32-bit top-down BGRA BMP (54-byte header + raw pixels) for <1ms handoff.
    pub bmp_bytes: Vec<u8>,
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
}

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

    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
            GetDIBits, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, BITMAPINFO,
            BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST,
            SRCCOPY,
        },
        UI::WindowsAndMessaging::GetCursorPos,
    };

    use super::CapturedFrame;

    fn write_bmp_header(buf: &mut [u8], width: u32, height: u32, pixel_bytes: u32) {
        let file_size = 54u32.saturating_add(pixel_bytes);
        buf[0..2].copy_from_slice(b"BM");
        buf[2..6].copy_from_slice(&file_size.to_le_bytes());
        buf[6..10].copy_from_slice(&0u32.to_le_bytes());
        buf[10..14].copy_from_slice(&54u32.to_le_bytes());
        // BITMAPINFOHEADER (40 bytes)
        buf[14..18].copy_from_slice(&40u32.to_le_bytes());
        buf[18..22].copy_from_slice(&(width as i32).to_le_bytes());
        // Negative height = top-down DIB matching GetDIBits biHeight = -height
        buf[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes());
        buf[26..28].copy_from_slice(&1u16.to_le_bytes()); // planes
        buf[28..30].copy_from_slice(&32u16.to_le_bytes()); // bpp (BGRA/BGRX)
        buf[30..34].copy_from_slice(&0u32.to_le_bytes()); // BI_RGB
        buf[34..38].copy_from_slice(&pixel_bytes.to_le_bytes());
        buf[38..54].fill(0);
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
            let rect = mi.rcMonitor;
            let width = (rect.right - rect.left).max(1) as u32;
            let height = (rect.bottom - rect.top).max(1) as u32;

            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return Err("GetDC(NULL) failed".to_string());
            }
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(None, screen_dc);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let bitmap = CreateCompatibleBitmap(screen_dc, width as i32, height as i32);
            if bitmap.is_invalid() {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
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
                let _ = ReleaseDC(None, screen_dc);
                return Err("BitBlt failed".to_string());
            }

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // top-down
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
            let _ = ReleaseDC(None, screen_dc);

            if lines == 0 {
                return Err("GetDIBits failed".to_string());
            }

            Ok(CapturedFrame {
                x: rect.left,
                y: rect.top,
                width,
                height,
                bmp_bytes,
            })
        }
    }
}
