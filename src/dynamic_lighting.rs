use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
};

const LIGHTING_SUBKEY: &str = "Software\\Microsoft\\Lighting";
const VALUE_NAME: &str = "AmbientLightingEnabled";
const PERSONALIZE_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const SYSTEM_LIGHT_VALUE: &str = "SystemUsesLightTheme";

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn is_system_dark_mode() -> bool {
    let subkey = to_wide_null(PERSONALIZE_SUBKEY);
    let name = to_wide_null(SYSTEM_LIGHT_VALUE);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return false;
        }
        let mut value: u32 = 1;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            hkey,
            name.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut value as *mut u32 as *mut u8,
            &mut data_len,
        );
        RegCloseKey(hkey);
        status == ERROR_SUCCESS && value == 0
    }
}

pub fn is_enabled() -> bool {
    let subkey = to_wide_null(LIGHTING_SUBKEY);
    let name = to_wide_null(VALUE_NAME);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return false;
        }
        let mut value: u32 = 0;
        let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            hkey,
            name.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut value as *mut u32 as *mut u8,
            &mut data_len,
        );
        RegCloseKey(hkey);
        status == ERROR_SUCCESS && value != 0
    }
}

pub fn set_enabled(enable: bool) -> Result<(), String> {
    let subkey = to_wide_null(LIGHTING_SUBKEY);
    let name = to_wide_null(VALUE_NAME);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        let status = RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey);
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyW failed with code {status}"));
        }

        let value: u32 = if enable { 1 } else { 0 };
        let set_status = RegSetValueExW(
            hkey,
            name.as_ptr(),
            0,
            REG_DWORD,
            &value as *const u32 as *const u8,
            std::mem::size_of::<u32>() as u32,
        );
        RegCloseKey(hkey);

        if set_status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("RegSetValueExW failed with code {set_status}"))
        }
    }
}
