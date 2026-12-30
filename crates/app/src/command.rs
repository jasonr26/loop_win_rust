//! Commands such as `loopwin run left-half`. A second LoopWin reads them, and passes them on to the one that is running.

use std::cell::RefCell;
use std::collections::VecDeque;

use loopwin_core::command::{self, Command};
use loopwin_core::text::t;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_UNKNOWN, GetFileType, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::controller::CLASS;
use crate::win::wide;

/// Tells our messages from those of other programs.
const MARK: usize = 0x4C6F_6F70;
const MOST_BYTES: u32 = 4096;

thread_local! {
    /// Commands for the main thread.
    static WAITING: RefCell<VecDeque<Command>> = const { RefCell::new(VecDeque::new()) };
}

/// Carries out the command that this program was started with, if there is one. Returns the number to end with.
pub fn from_arguments() -> Option<i32> {
    let words: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let first = words.first()?;
    // Those are between LoopWin and itself, the setup or Windows
    if first.starts_with("--") && first != "--help" {
        return None;
    }
    connect_to_terminal();
    let (result, number) = match command::parse(&words) {
        Ok(Command::Help) => (Ok(command::help()), 0),
        Ok(Command::List) => (Ok(command::list()), 0),
        Ok(_) => match send(&words.join(" ")) {
            Ok(()) => return Some(0),
            Err(problem) => (Err(t(problem).into()), 2),
        },
        Err(mistake) => (Err(mistake.to_string()), 1),
    };
    use std::io::Write;
    // A closed terminal is no reason to fail
    let _ = match result {
        Ok(text) => writeln!(std::io::stdout(), "{text}"),
        Err(text) => writeln!(std::io::stderr(), "{text}"),
    };
    Some(number)
}

/// A program with windows has no terminal of its own, so this writes to the one it was started from. Output that goes
/// into a file or another program stays as it is.
fn connect_to_terminal() {
    let is_connected = |which: STD_HANDLE| {
        // SAFETY: safe with any handle
        unsafe {
            let handle = GetStdHandle(which);
            !handle.is_null() && handle != INVALID_HANDLE_VALUE && GetFileType(handle) != FILE_TYPE_UNKNOWN
        }
    };
    let missing: Vec<_> = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].into_iter().filter(|w| !is_connected(*w)).collect();
    // SAFETY: the string outlives the call, and the handles stay open until the program ends
    unsafe {
        if missing.is_empty() || AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        let (access, share) = (GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE);
        let none = std::ptr::null_mut();
        let console = CreateFileW(wide("CONOUT$").as_ptr(), access, share, std::ptr::null(), OPEN_EXISTING, 0, none);
        if console == INVALID_HANDLE_VALUE {
            return;
        }
        for which in missing {
            SetStdHandle(which, console);
        }
    }
    // The terminal didn't wait, and shows its next prompt already
    println!();
}

/// Passes a command on. Returns the name of a text about what went wrong.
fn send(words: &str) -> Result<(), &'static str> {
    // SAFETY: the strings and the data outlive the calls, and Windows copies the data
    unsafe {
        let window = FindWindowW(wide(CLASS).as_ptr(), std::ptr::null());
        if window.is_null() {
            return Err("command.not-running");
        }
        // So that the settings can come to the front
        AllowSetForegroundWindow(ASFW_ANY);
        let data = COPYDATASTRUCT { dwData: MARK, cbData: words.len() as u32, lpData: words.as_ptr() as *mut _ };
        let mut answer = 0;
        let flags = SMTO_ABORTIFHUNG;
        let sent =
            SendMessageTimeoutW(window, WM_COPYDATA, 0, &raw const data as LPARAM, flags, 3000, &mut answer);
        if sent != 0 && answer == 1 { Ok(()) } else { Err("command.no-answer") }
    }
}

/// Reads a message from [`send`]. Returns whether it was one.
///
/// # Safety
/// `lparam` has to be what came with [`WM_COPYDATA`].
pub unsafe fn receive(lparam: LPARAM) -> bool {
    // SAFETY: Windows made a copy that is valid until this message is answered
    let bytes = unsafe {
        let Some(data) = (lparam as *const COPYDATASTRUCT).as_ref() else { return false };
        if data.dwData != MARK || data.lpData.is_null() || data.cbData > MOST_BYTES {
            return false;
        }
        std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)
    };
    let words = String::from_utf8_lossy(bytes);
    let Ok(command) = command::parse(&words.split_whitespace().collect::<Vec<_>>()) else { return false };
    WAITING.with_borrow_mut(|w| w.push_back(command));
    true
}

pub fn next() -> Option<Command> {
    WAITING.with_borrow_mut(VecDeque::pop_front)
}
