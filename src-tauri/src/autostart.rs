pub fn is_enabled() -> bool {
    #[cfg(windows)]
    {
        win::read_enabled()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::write_enabled(enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("Unsupported platform".to_string())
    }
}

#[cfg(windows)]
mod win {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt};

    use windows::{
        core::w,
        Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
            HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
        },
    };

    const RUN_SUBKEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const VALUE_NAME: windows::core::PCWSTR = w!("LiteLauncher");

    pub fn read_enabled() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, Some(0), KEY_READ, &mut hkey).is_err() {
                return false;
            }
            let exists = RegQueryValueExW(hkey, VALUE_NAME, None, None, None, None).is_ok();
            let _ = RegCloseKey(hkey);
            exists
        }
    }

    pub fn write_enabled(enabled: bool) -> Result<(), String> {
        unsafe {
            let mut hkey = HKEY::default();
            RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, Some(0), KEY_WRITE, &mut hkey)
                .ok()
                .map_err(|e| e.to_string())?;
            let res = if enabled {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let quoted = format!("\"{}\"", exe.to_string_lossy());
                let wide: Vec<u16> = OsStr::new(&quoted)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let bytes: Vec<u8> = wide.iter().flat_map(|u| u.to_le_bytes()).collect();
                RegSetValueExW(hkey, VALUE_NAME, Some(0), REG_SZ, Some(&bytes))
                    .ok()
                    .map_err(|e| e.to_string())
            } else {
                let _ = RegDeleteValueW(hkey, VALUE_NAME);
                Ok(())
            };
            let _ = RegCloseKey(hkey);
            res
        }
    }
}
