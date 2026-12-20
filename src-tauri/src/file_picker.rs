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

/// Opens a native Win32 "Save As" dialog with custom filter label/pattern and default extension.
pub fn pick_save_file(
    title: &str,
    default_dir: Option<&str>,
    default_filename: &str,
    filter_name: &str,
    filter_spec: &str,
    default_ext: &str,
) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let title_owned = title.to_string();
        let dir_owned = default_dir.map(|s| s.to_string());
        let name_owned = default_filename.to_string();
        let fn_owned = filter_name.to_string();
        let fs_owned = filter_spec.to_string();
        let ext_owned = default_ext.to_string();
        std::thread::spawn(move || {
            win::show_save_file_dialog(
                &title_owned,
                dir_owned.as_deref(),
                &name_owned,
                &fn_owned,
                &fs_owned,
                &ext_owned,
            )
        })
        .join()
        .map_err(|_| "save dialog thread panicked".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (title, default_dir, default_filename, filter_name, filter_spec, default_ext);
        Err("Unsupported platform".to_string())
    }
}

/// Opens a native Win32 "Save As" dialog for saving a PNG image, pre-filled with
/// `default_dir` and `default_filename`. Returns `Ok(None)` if the user cancels.
pub fn pick_save_png(
    title: &str,
    default_dir: Option<&str>,
    default_filename: &str,
) -> Result<Option<String>, String> {
    pick_save_file(title, default_dir, default_filename, "PNG Image (*.png)", "*.png", "png")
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
                Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileOpenDialog,
                IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_OVERWRITEPROMPT,
                FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
            },
        },
    };

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn show_save_file_dialog(
        title: &str,
        default_dir: Option<&str>,
        default_filename: &str,
        filter_name: &str,
        filter_spec: &str,
        default_ext: &str,
    ) -> Result<Option<String>, String> {
        unsafe {
            let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let com_inited = com_hr.is_ok();
            let result = (|| -> Result<Option<String>, String> {
                let dialog: IFileSaveDialog =
                    CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| e.to_string())?;
                let mut opts = dialog.GetOptions().map_err(|e| e.to_string())?;
                opts |= FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM;
                dialog.SetOptions(opts).map_err(|e| e.to_string())?;

                let fn_w = to_wide_null(filter_name);
                let fs_w = to_wide_null(filter_spec);
                let ext_w = to_wide_null(default_ext);
                let filter = [COMDLG_FILTERSPEC {
                    pszName: PCWSTR(fn_w.as_ptr()),
                    pszSpec: PCWSTR(fs_w.as_ptr()),
                }];
                let _ = dialog.SetFileTypes(&filter);
                let _ = dialog.SetFileTypeIndex(1);
                let _ = dialog.SetDefaultExtension(PCWSTR(ext_w.as_ptr()));

                let title_w = to_wide_null(title);
                let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));

                let name_w = to_wide_null(default_filename);
                let _ = dialog.SetFileName(PCWSTR(name_w.as_ptr()));

                if let Some(dir) = default_dir {
                    let _ = std::fs::create_dir_all(dir);
                    let dir_w = to_wide_null(dir);
                    if let Ok(folder) =
                        SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(dir_w.as_ptr()), None)
                    {
                        let _ = dialog.SetFolder(&folder);
                    }
                }

                if let Err(err) = dialog.Show(None) {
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
