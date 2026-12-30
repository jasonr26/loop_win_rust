//! Starting with Windows, and being found by terminals. Both are in the registry, for this account only.

use loopwin_core::command;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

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

/// The setup asks for this before it removes LoopWin.
pub const FORGET_PATH: &str = "--forget-path";
const ENVIRONMENT: &str = "Environment";
const PATH: &str = "Path";

/// How to start this program from anywhere, with quotes if it needs them.
pub fn program() -> String {
    let exe = std::env::current_exe().map(|e| e.display().to_string()).unwrap_or_else(|_| "loopwin.exe".into());
    if exe.contains(' ') { format!("\"{exe}\"") } else { exe }
}

fn folder() -> Option<String> {
    Some(std::env::current_exe().ok()?.parent()?.to_str()?.to_owned())
}

/// The folders where terminals look for programs, and how they are stored. `None` if they can't be read, since then
/// they must not be written either.
fn stored_path() -> Option<(String, REG_VALUE_TYPE)> {
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let (key, name) = (wide(ENVIRONMENT), wide(PATH));
    let mut buffer = vec![0u16; 1 << 16];
    let mut size = size_of_val(buffer.as_slice()) as u32;
    let mut kind = REG_EXPAND_SZ;
    let to = buffer.as_mut_ptr().cast();
    // SAFETY: the pointers outlive the call, and `size` is the size of `buffer`
    match unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), flags, &mut kind, to, &mut size) } {
        ERROR_SUCCESS => {
            let length = buffer.iter().position(|&c| c == 0)?;
            // Text that can't be read exactly couldn't be written back
            Some((String::from_utf16(&buffer[..length]).ok()?, kind))
        }
        ERROR_FILE_NOT_FOUND => Some((String::new(), REG_EXPAND_SZ)),
        _ => None,
    }
}

pub fn is_on_path() -> bool {
    let (Some((path, _)), Some(folder)) = (stored_path(), folder()) else { return false };
    command::is_on_path(&path, &folder)
}

/// Adds the folder of this program to where terminals look for programs, or takes it out. Returns whether that worked.
pub fn set_on_path(on: bool) -> bool {
    let (Some((path, kind)), Some(folder)) = (stored_path(), folder()) else { return false };
    // Such a folder would count as two
    if on && folder.contains(';') {
        return false;
    }
    let Some(new) = command::change_path(&path, &folder, on) else { return true };
    let (key, name, value) = (wide(ENVIRONMENT), wide(PATH), wide(&new));
    let bytes = size_of_val(value.as_slice()) as u32;
    // SAFETY: the pointers outlive the call, and the length counts the bytes of `value`
    let status = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), kind, value.as_ptr().cast(), bytes)
    };
    status == ERROR_SUCCESS
}

/// Tells Explorer, so that new terminals know. Takes a while if some other app doesn't answer.
pub fn announce_path() {
    let (about, mut answer) = (wide(ENVIRONMENT), 0);
    let (what, flags) = (about.as_ptr() as isize, SMTO_ABORTIFHUNG);
    // SAFETY: the pointers outlive the call
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what, flags, 1000, &mut answer) };
}
