//! Lightweight native Win32 frozen backdrop curtains for multi-monitor LiteSnap capture.
//! Covers every monitor with its exact frozen screenshot (plus matching capture scrim) the
//! instant F1 is pressed, so no background windows, videos, or floating widgets keep moving
//! on any screen, and switching the interactive WebView overlay between monitors is flicker-free.

use super::capture::CapturedFrame;

#[cfg(windows)]
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct FreezeBackdropManager {
    #[cfg(windows)]
    hwnds: Arc<Mutex<Vec<isize>>>,
}

impl FreezeBackdropManager {
    pub fn show_all(&self, frames: &[CapturedFrame], dim: bool) {
        self.close_all();
        #[cfg(windows)]
        {
            let mut created = Vec::with_capacity(frames.len());
            for frame in frames {
                if let Ok(hwnd) = win::spawn_backdrop(frame, dim) {
                    created.push(hwnd);
                }
            }
            if let Ok(mut guard) = self.hwnds.lock() {
                *guard = created;
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (frames, dim);
        }
    }

    pub fn close_all(&self) -> bool {
        #[cfg(windows)]
        {
            let handles: Vec<isize> = self
                .hwnds
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            if handles.is_empty() {
                return false;
            }
            for hwnd in handles {
                win::destroy_backdrop(hwnd);
            }
            true
        }
        #[cfg(not(windows))]
        {
            false
        }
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
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            Graphics::Gdi::{
                BeginPaint, EndPaint, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
                DIB_RGB_COLORS, PAINTSTRUCT,
            },
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                GetWindowLongPtrW, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
                SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, GWLP_USERDATA,
                HWND_TOPMOST, IDC_CROSS, MA_NOACTIVATE, MSG, SWP_NOACTIVATE, SW_SHOWNOACTIVATE,
                WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_PAINT,
                WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    };

    use crate::litesnap::{capture::CapturedFrame, configure_native_window_attrs};

    const BACKDROP_CLASS: PCWSTR = w!("LiteSnapFreezeBackdrop");
    static REGISTER_CLASS: Once = Once::new();

    struct BackdropState {
        bgra: Vec<u8>,
        width: u32,
        height: u32,
    }

    fn ensure_class_registered() {
        REGISTER_CLASS.call_once(|| unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: BACKDROP_CLASS,
                hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        });
    }

    fn make_backdrop_pixels(bmp_bytes: &[u8], dim: bool) -> Vec<u8> {
        let mut pixels = if bmp_bytes.len() > 54 {
            bmp_bytes[54..].to_vec()
        } else {
            Vec::new()
        };
        if dim {
            // Blend matching capture scrim rgba(6, 8, 14, 0.42) in BGRA order using integer math.
            // out = src * 0.58 + scrim * 0.42  (148/256 ≈ 0.578, scrim*0.42 ≈ B:6, G:3, R:3)
            for px in pixels.chunks_exact_mut(4) {
                px[0] = (((px[0] as u16) * 148) >> 8).saturating_add(6) as u8;
                px[1] = (((px[1] as u16) * 148) >> 8).saturating_add(3) as u8;
                px[2] = (((px[2] as u16) * 148) >> 8).saturating_add(3) as u8;
                px[3] = 255;
            }
        }
        pixels
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const BackdropState;
                if !ptr.is_null() {
                    let st = &*ptr;
                    if !st.bgra.is_empty() {
                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: st.width as i32,
                                biHeight: -(st.height as i32),
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        let _ = SetDIBitsToDevice(
                            hdc,
                            0,
                            0,
                            st.width,
                            st.height,
                            0,
                            0,
                            0,
                            st.height,
                            st.bgra.as_ptr() as *const _,
                            &bmi,
                            DIB_RGB_COLORS,
                        );
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut BackdropState;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn spawn_backdrop(frame: &CapturedFrame, dim: bool) -> Result<isize, String> {
        ensure_class_registered();
        let x = frame.x;
        let y = frame.y;
        let width = frame.width;
        let height = frame.height;
        let bgra = make_backdrop_pixels(&frame.bmp_bytes, dim);

        let (tx, rx) = mpsc::channel::<Result<isize, String>>();
        std::thread::spawn(move || unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = match CreateWindowExW(
                ex_style,
                BACKDROP_CLASS,
                w!("LiteSnapFreeze"),
                WS_POPUP,
                x,
                y,
                width as i32,
                height as i32,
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

            let state = Box::new(BackdropState {
                bgra,
                width,
                height,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            configure_native_window_attrs(hwnd.0 as isize, false);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width as i32,
                height as i32,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = tx.send(Ok(hwnd.0 as isize));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

        rx.recv()
            .map_err(|e| e.to_string())?
    }

    pub fn destroy_backdrop(hwnd_raw: isize) {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}
