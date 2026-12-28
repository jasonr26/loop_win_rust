//! Starting with Windows, through the usual registry key.

use windows_sys::Win32::System::Registry::*;

use crate::win::wide;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "LoopWin";

fn command() -> Option<String> {
    Some(format!("\"{}\" --background", std::env::current_exe().ok()?.display()))
}

fn stored() -> Option<String> {
    let mut buffer = [0u16; 2048];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: the pointers outlive the call, and `size` is the size of `buffer`
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(KEY).as_ptr(),
            wide(NAME).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = buffer.iter().position(|&c| c == 0)?;
    (status == 0).then(|| String::from_utf16_lossy(&buffer[..length]))
}

pub fn is_enabled() -> bool {
    stored().is_some()
}

pub fn set_enabled(enabled: bool) -> bool {
    let (key, name) = (wide(KEY), wide(NAME));
    // SAFETY: the pointers outlive the calls, and the length counts the bytes of `value`
    let status = unsafe {
        if enabled {
            let Some(value) = command().map(|c| wide(&c)) else { return false };
            let bytes = size_of_val(value.as_slice()) as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast(), bytes)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        }
    };
    status == 0
}

/// Points Windows at this file, in case the app was moved.
pub fn update_path() {
    if stored().is_some_and(|s| Some(s) != command()) {
        set_enabled(true);
    }
}
