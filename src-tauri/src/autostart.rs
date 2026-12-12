//! Launch at sign-in, on unless the user turns it off.
//!
//! Reinstalling over an older copy can remove the Windows startup entry, so
//! the entry is written again on every launch rather than only on the first.

use std::path::Path;

use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

/// Present once the user has switched launch at sign-in off in Settings.
const OFF_MARKER: &str = "autostart-off";

#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn ensure(app: &AppHandle, data_dir: &Path) {
    if data_dir.join(OFF_MARKER).exists() || disabled_in_task_manager() {
        return;
    }
    if let Err(e) = app.autolaunch().enable() {
        eprintln!("[autostart] enable failed: {e}");
    }
}

/// Remembers the choice made in Settings.
pub fn remember(data_dir: &Path, enabled: bool) {
    let marker = data_dir.join(OFF_MARKER);
    let result = if enabled {
        std::fs::remove_file(marker)
    } else {
        std::fs::write(marker, "")
    };
    if let Err(e) = result {
        if e.kind() != std::io::ErrorKind::NotFound {
            eprintln!("[autostart] choice not saved: {e}");
        }
    }
}

/// Task Manager keeps its own off switch beside the startup entry; an odd
/// first byte means off, and that choice stands.
#[cfg(windows)]
fn disabled_in_task_manager() -> bool {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            key: isize,
            subkey: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut u8,
            size: *mut u32,
        ) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const RRF_RT_REG_BINARY: u32 = 0x08;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    let name = wide("Yado Notch");
    let mut data = [0u8; 32];
    let mut size = data.len() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_BINARY,
            std::ptr::null_mut(),
            data.as_mut_ptr(),
            &mut size,
        )
    };
    status == 0 && size > 0 && data[0] & 1 == 1
}

#[cfg(not(windows))]
fn disabled_in_task_manager() -> bool {
    false
}
