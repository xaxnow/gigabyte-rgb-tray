use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
};

const TASK_NAME: &str = "GigabyteRgbTray";
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "GigabyteRgbTray";
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn remove_legacy_run_key() {
    let subkey = to_wide_null(RUN_SUBKEY);
    let name = to_wide_null(VALUE_NAME);
    let mut hkey: HKEY = ptr::null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey)
            == ERROR_SUCCESS
        {
            let _ = RegDeleteValueW(hkey, name.as_ptr());
            RegCloseKey(hkey);
        }
    }
}

pub fn is_enabled() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Manages auto-start purely via Windows Task Scheduler (`LogonTrigger` + 15s delay
/// + `InteractiveToken` + `HighestAvailable`). Requires running as Administrator
/// when creating or deleting the task.
pub fn set_enabled(enable: bool) -> Result<(), String> {
    remove_legacy_run_key();

    if enable {
        let exe_path =
            std::env::current_exe().map_err(|e| format!("Failed to get current_exe: {e}"))?;
        let exe_str = exe_path.to_string_lossy();
        let work_dir = exe_path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <Delay>PT15S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{}</Command>
      <WorkingDirectory>{}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>"#,
            escape_xml(&exe_str),
            escape_xml(&work_dir)
        );

        let xml_path = std::env::temp_dir().join("gigabyte-rgb-tray-task.xml");
        let mut utf16_bytes = vec![0xFFu8, 0xFEu8]; // UTF-16 LE BOM
        for unit in xml.encode_utf16() {
            utf16_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        std::fs::write(&xml_path, utf16_bytes)
            .map_err(|e| format!("Failed to write task XML: {e}"))?;

        let output = Command::new("schtasks")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/XML",
                &xml_path.to_string_lossy(),
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let _ = std::fs::remove_file(&xml_path);

        match output {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(format!(
                "schtasks /Create failed (exit {:?}): {}",
                o.status.code(),
                String::from_utf8_lossy(&o.stderr)
            )),
            Err(e) => Err(format!("Failed to invoke schtasks: {e}")),
        }
    } else {
        let output = Command::new("schtasks")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        match output {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(format!(
                "schtasks /Delete failed (exit {:?}): {}",
                o.status.code(),
                String::from_utf8_lossy(&o.stderr)
            )),
            Err(e) => Err(format!("Failed to invoke schtasks: {e}")),
        }
    }
}
