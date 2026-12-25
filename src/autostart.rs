use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "GigabyteRgbTray";

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn is_enabled() -> bool {
    let subkey = to_wide_null(RUN_SUBKEY);
    let name = to_wide_null(VALUE_NAME);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return false;
        }
        let status = RegQueryValueExW(
            hkey,
            name.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
        RegCloseKey(hkey);
        status == ERROR_SUCCESS
    }
}

pub fn set_enabled(enable: bool) -> Result<(), String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let name = to_wide_null(VALUE_NAME);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_WRITE,
            &mut hkey,
        );
        if status != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed with code {status}"));
        }

        let res = if enable {
            let exe_path = std::env::current_exe()
                .map_err(|e| format!("Failed to get current_exe: {e}"))?;
            let quoted = format!("\"{}\"", exe_path.display());
            let wide = to_wide_null(&quoted);
            let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
            let set_status = RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                byte_len,
            );
            if set_status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("RegSetValueExW failed with code {set_status}"))
            }
        } else {
            let del_status = RegDeleteValueW(hkey, name.as_ptr());
            if del_status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("RegDeleteValueW failed with code {del_status}"))
            }
        };

        RegCloseKey(hkey);
        res
    }
}
