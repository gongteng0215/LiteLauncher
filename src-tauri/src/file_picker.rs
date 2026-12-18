/// Picks a file/shortcut (with FOS_NODEREFERENCELINKS so .lnk identity is preserved)
/// or a folder using the native Win32 IFileOpenDialog on a dedicated STA thread.
pub fn pick_path(
    title: &str,
    pick_folder: bool,
    parent_hwnd: Option<isize>,
) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let title_owned = title.to_string();
        std::thread::spawn(move || win::show_dialog(&title_owned, pick_folder, parent_hwnd))
            .join()
            .map_err(|_| "file picker thread panicked".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (title, pick_folder, parent_hwnd);
        Err("Unsupported platform".to_string())
    }
}

#[cfg(windows)]
mod win {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt};

    use windows::{
        core::{HRESULT, PCWSTR},
        Win32::{
            Foundation::{ERROR_CANCELLED, HWND},
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            UI::Shell::{
                FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_NODEREFERENCELINKS,
                FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
            },
        },
    };

    pub fn show_dialog(
        title: &str,
        pick_folder: bool,
        parent_hwnd: Option<isize>,
    ) -> Result<Option<String>, String> {
        unsafe {
            let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let com_inited = com_hr.is_ok();
            let result = (|| -> Result<Option<String>, String> {
                let dialog: IFileOpenDialog =
                    CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| e.to_string())?;
                let mut opts = dialog.GetOptions().map_err(|e| e.to_string())?;
                opts |= FOS_NODEREFERENCELINKS | FOS_PATHMUSTEXIST;
                if pick_folder {
                    opts |= FOS_PICKFOLDERS;
                } else {
                    opts |= FOS_FILEMUSTEXIST;
                }
                dialog.SetOptions(opts).map_err(|e| e.to_string())?;

                let title_w: Vec<u16> = OsStr::new(title)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));

                let owner = parent_hwnd.map(|h| HWND(h as *mut _));
                if let Err(err) = dialog.Show(owner) {
                    if err.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                        return Ok(None);
                    }
                    return Err(err.to_string());
                }

                let item = dialog.GetResult().map_err(|e| e.to_string())?;
                let pwstr = item
                    .GetDisplayName(SIGDN_FILESYSPATH)
                    .map_err(|e| e.to_string())?;
                let path = pwstr.to_string().map_err(|e| e.to_string())?;
                CoTaskMemFree(Some(pwstr.0 as *const _));
                Ok(Some(path))
            })();

            if com_inited {
                CoUninitialize();
            }
            result
        }
    }
}
