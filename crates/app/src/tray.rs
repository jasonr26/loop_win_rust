//! The icon next to the clock.

use std::sync::atomic::Ordering;

use loopwin_core::text::{t, tf};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::shared::{PAUSED, WM_TRAY};
use crate::win::{cursor_position, wide};
use crate::{startup, stash, updates};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Update,
    Settings,
    BringBack,
    Pause,
    StartWithWindows,
    Quit,
}

const CHOICES: [Choice; 6] =
    [Choice::Update, Choice::Settings, Choice::Pause, Choice::StartWithWindows, Choice::Quit, Choice::BringBack];

pub struct Tray {
    window: HWND,
}

fn copy_text<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    for (to, from) in out[..N - 1].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
    out
}

impl Tray {
    pub fn new(window: HWND) -> Self {
        let tray = Self { window };
        tray.add();
        tray
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uCallbackMessage: WM_TRAY,
            // SAFETY: number 1 is the icon that the build script puts in the program
            hIcon: unsafe {
                let size = GetSystemMetrics(SM_CXSMICON);
                LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as _, IMAGE_ICON, size, size, LR_SHARED)
            },
            szTip: copy_text(if PAUSED.load(Ordering::Relaxed) { t("tray.paused") } else { "LoopWin" }),
            ..Default::default()
        }
    }

    /// Also called when Explorer restarts, which forgets all icons.
    pub fn add(&self) {
        let data = NOTIFYICONDATAW { uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, ..self.data() };
        // SAFETY: `data` outlives the call
        unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    pub fn update(&self) {
        let data = NOTIFYICONDATAW { uFlags: NIF_TIP, ..self.data() };
        // SAFETY: `data` outlives the call
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    pub fn remove(&self) {
        // SAFETY: the data outlives the call
        unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }

    pub fn notify(&self, text: &str) {
        let data = NOTIFYICONDATAW {
            uFlags: NIF_INFO,
            szInfoTitle: copy_text("LoopWin"),
            szInfo: copy_text(text),
            dwInfoFlags: NIIF_INFO,
            ..self.data()
        };
        // SAFETY: `data` outlives the call
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    /// Shows the menu and waits until it closes.
    pub fn menu(&self) -> Option<Choice> {
        let (x, y) = cursor_position();
        let checked = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        // SAFETY: the menu is destroyed at the end, and the strings are copied
        let picked = unsafe {
            let menu = CreatePopupMenu();
            let add = |id: usize, flags, text: &str| {
                AppendMenuW(menu, MF_STRING | flags, id, wide(text).as_ptr());
            };
            if let Some(version) = updates::newer() {
                add(1, 0, &tf("tray.update", &[("version", &version)]));
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
            add(2, 0, t("tray.settings"));
            if stash::count() > 0 {
                add(6, 0, t("tray.bring-back"));
            }
            add(3, checked(PAUSED.load(Ordering::Relaxed)), t("tray.pause"));
            add(4, checked(startup::is_enabled()), t("general.start-with-windows"));
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            add(5, 0, t("tray.quit"));
            SetMenuDefaultItem(menu, 2, 0);
            // Without this the menu stays open when clicking elsewhere
            SetForegroundWindow(self.window);
            let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, self.window, std::ptr::null());
            DestroyMenu(menu);
            picked
        };
        CHOICES.get((picked as usize).wrapping_sub(1)).copied()
    }
}
