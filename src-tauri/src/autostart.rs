pub fn is_debug_build() -> bool {
    cfg!(debug_assertions)
}

pub fn is_enabled() -> bool {
    if is_debug_build() {
        return false;
    }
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
    if is_debug_build() {
        if enabled {
            return Err("autostart disabled in debug build".to_string());
        }
        // Always allow clearing a stale debug entry if one exists.
        #[cfg(windows)]
        {
            let _ = win::clear_if_debug_path();
        }
        return Ok(());
    }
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
            HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, REG_VALUE_TYPE,
        },
    };

    const RUN_SUBKEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const VALUE_NAME: windows::core::PCWSTR = w!("LiteLauncherAir");

    fn read_value() -> Option<String> {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, Some(0), KEY_READ, &mut hkey).is_err() {
                return None;
            }
            let mut data_type = REG_VALUE_TYPE::default();
            let mut len = 0u32;
            let ok = RegQueryValueExW(
                hkey,
                VALUE_NAME,
                None,
                Some(&mut data_type),
                None,
                Some(&mut len),
            )
            .is_ok();
            let mut result = None;
            if ok && len >= 2 {
                let mut buf = vec![0u8; len as usize];
                if RegQueryValueExW(
                    hkey,
                    VALUE_NAME,
                    None,
                    Some(&mut data_type),
                    Some(buf.as_mut_ptr()),
                    Some(&mut len),
                )
                .is_ok()
                {
                    let units: Vec<u16> = buf[..len as usize]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|&u| u != 0)
                        .collect();
                    result = Some(String::from_utf16_lossy(&units));
                }
            }
            let _ = RegCloseKey(hkey);
            result
        }
    }

    pub fn read_enabled() -> bool {
        let Some(val) = read_value() else {
            return false;
        };
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        val.to_lowercase()
            .contains(&exe.to_string_lossy().to_lowercase())
    }

    pub fn clear_if_debug_path() -> Result<(), String> {
        if let Some(val) = read_value() {
            if val.to_lowercase().contains(r"\target\debug\") {
                write_enabled(false)?;
            }
        }
        Ok(())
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
