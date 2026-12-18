use std::{collections::HashMap, sync::RwLock};

#[derive(Default)]
pub struct IconCache {
    map: RwLock<HashMap<String, Option<String>>>,
}

impl IconCache {
    pub fn get_many(&self, paths: Vec<String>) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let mut missing = Vec::new();

        if let Ok(guard) = self.map.read() {
            for path in paths {
                let key = path.to_lowercase();
                if let Some(cached) = guard.get(&key) {
                    if let Some(data_url) = cached {
                        out.insert(path, data_url.clone());
                    }
                } else {
                    missing.push((path, key));
                }
            }
        }

        if missing.is_empty() {
            return out;
        }

        let extracted = extract_batch(&missing);
        if let Ok(mut guard) = self.map.write() {
            for (orig, key, value) in extracted {
                if let Some(ref url) = value {
                    out.insert(orig, url.clone());
                }
                guard.insert(key, value);
            }
        }
        out
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.map.write() {
            guard.clear();
        }
    }
}

fn extract_batch(items: &[(String, String)]) -> Vec<(String, String, Option<String>)> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        let com_inited = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        let res = items
            .iter()
            .map(|(orig, key)| (orig.clone(), key.clone(), win::extract_icon_data_url(orig)))
            .collect();
        if com_inited {
            unsafe { CoUninitialize() };
        }
        res
    }
    #[cfg(not(windows))]
    {
        items
            .iter()
            .map(|(orig, key)| (orig.clone(), key.clone(), None))
            .collect()
    }
}

#[cfg(windows)]
mod win {
    use std::{ffi::OsStr, mem::size_of, os::windows::ffi::OsStrExt};

    use base64::{engine::general_purpose::STANDARD, Engine};
    use windows::{
        core::PCWSTR,
        Win32::{
            Graphics::Gdi::{
                CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP,
                BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
            },
            Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
            UI::{
                Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON},
                WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO},
            },
        },
    };

    pub fn extract_icon_data_url(path: &str) -> Option<String> {
        let wide: Vec<u16> = OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut shfi = SHFILEINFOW::default();
        let ok = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut shfi),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if ok == 0 || shfi.hIcon.is_invalid() {
            return None;
        }
        let hicon = shfi.hIcon;
        let result = hicon_to_png(hicon);
        unsafe {
            let _ = DestroyIcon(hicon);
        }
        result.map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
    }

    fn hicon_to_png(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Vec<u8>> {
        let mut info = ICONINFO::default();
        unsafe { GetIconInfo(hicon, &mut info).ok()? };

        let color_bmp = info.hbmColor;
        let mask_bmp = info.hbmMask;
        let cleanup = || unsafe {
            if !color_bmp.is_invalid() {
                let _ = DeleteObject(color_bmp.into());
            }
            if !mask_bmp.is_invalid() {
                let _ = DeleteObject(mask_bmp.into());
            }
        };

        if color_bmp.is_invalid() {
            cleanup();
            return None;
        }

        let mut bmp = BITMAP::default();
        let got = unsafe {
            GetObjectW(
                color_bmp.into(),
                size_of::<BITMAP>() as i32,
                Some(&mut bmp as *mut BITMAP as *mut _),
            )
        };
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            cleanup();
            return None;
        }

        let w = bmp.bmWidth as usize;
        let h = bmp.bmHeight as usize;
        let hdc = unsafe { CreateCompatibleDC(None) };
        if hdc.is_invalid() {
            cleanup();
            return None;
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; w * h * 4];
        let lines = unsafe {
            GetDIBits(
                hdc,
                color_bmp,
                0,
                h as u32,
                Some(pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };

        if lines == 0 {
            unsafe {
                let _ = DeleteDC(hdc);
            }
            cleanup();
            return None;
        }

        // Convert BGRA -> RGBA and detect whether alpha channel is populated.
        let mut has_alpha = false;
        for chunk in pixels.chunks_exact_mut(4) {
            chunk.swap(0, 2);
            if chunk[3] != 0 {
                has_alpha = true;
            }
        }

        if !has_alpha && !mask_bmp.is_invalid() {
            let mut mask = vec![0u8; w * h * 4];
            let mask_lines = unsafe {
                GetDIBits(
                    hdc,
                    mask_bmp,
                    0,
                    h as u32,
                    Some(mask.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            };
            if mask_lines > 0 {
                for (px, mk) in pixels.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                    px[3] = if mk[0] == 0 { 255 } else { 0 };
                }
            } else {
                for px in pixels.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }

        unsafe {
            let _ = DeleteDC(hdc);
        }
        cleanup();

        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().ok()?;
            writer.write_image_data(&pixels).ok()?;
        }
        Some(out)
    }
}
