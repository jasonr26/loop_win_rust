//! The icon next to the clock.

use std::sync::Mutex;
use std::sync::atomic::Ordering;

use loopwin_core::text::{t, tf};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::shared::{PAUSED, WM_TRAY, lock};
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

/// The color of the dot that reminds of an update.
pub const DOT: [u8; 3] = [232, 72, 32];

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

/// What shows when the pointer rests on the icon.
fn tip() -> String {
    let name = if PAUSED.load(Ordering::Relaxed) { t("tray.paused") } else { "LoopWin" };
    match updates::waiting() {
        Some(version) => format!("{name}\n{}", tf("update.found", &[("version", &version)])),
        None => name.into(),
    }
}

/// The icon in the size that Windows wants now, with a dot while an update waits.
fn icon(with_dot: bool) -> HICON {
    /// The last icon with a dot, and its size.
    static DOTTED: Mutex<Option<(i32, usize)>> = Mutex::new(None);
    // SAFETY: number 1 is the icon that the build script puts in the program
    let (plain, size) = unsafe {
        let size = GetSystemMetrics(SM_CXSMICON);
        (LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as _, IMAGE_ICON, size, size, LR_SHARED), size)
    };
    if !with_dot {
        return plain;
    }
    let mut dotted = lock(&DOTTED);
    match *dotted {
        Some((made_for, icon)) if made_for == size => icon as HICON,
        _ => match add_dot(plain, size) {
            Some(icon) => {
                *dotted = Some((size, icon as usize));
                icon
            }
            None => plain,
        },
    }
}

/// A copy of an icon with a dot in its top right corner, and a clear ring around the dot.
fn add_dot(icon: HICON, size: i32) -> Option<HICON> {
    let side = usize::try_from(size).ok()?;
    let mut pixels = vec![0u8; side * side * 4];
    // SAFETY: the buffer has room for `size` rows of 32-bit pixels, and both bitmaps are deleted
    unsafe {
        let mut parts = ICONINFO::default();
        if GetIconInfo(icon, &mut parts) == 0 {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        let screen = GetDC(std::ptr::null_mut());
        let rows =
            GetDIBits(screen, parts.hbmColor, 0, size as u32, pixels.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
        ReleaseDC(std::ptr::null_mut(), screen);
        DeleteObject(parts.hbmColor);
        DeleteObject(parts.hbmMask);
        if rows != size {
            return None;
        }
    }
    let radius = size as f32 * 0.25;
    let ring = radius + size as f32 / 16.0;
    for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let away = (x - (size as f32 - radius)).hypot(y - radius);
        // How much of the pixel is inside
        let within = |r: f32| (r - away + 0.5).clamp(0.0, 1.0);
        let dot = within(radius);
        if dot > 0.0 {
            pixel[..3].copy_from_slice(&[DOT[2], DOT[1], DOT[0]]);
            pixel[3] = (dot * 255.0) as u8;
        } else {
            pixel[3] = (f32::from(pixel[3]) * (1.0 - within(ring))) as u8;
        }
    }
    // Windows takes what is clear from the pixels, but wants the mask as well
    let mask = vec![0u8; side.div_ceil(16) * 2 * side];
    // SAFETY: both buffers have the size that goes with the numbers
    let made = unsafe { CreateIcon(std::ptr::null_mut(), size, size, 1, 32, mask.as_ptr(), pixels.as_ptr()) };
    (!made.is_null()).then_some(made)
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
            hIcon: icon(updates::waiting().is_some()),
            szTip: copy_text(&tip()),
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
        let data = NOTIFYICONDATAW { uFlags: NIF_ICON | NIF_TIP, ..self.data() };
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
            if let Some(version) = updates::waiting() {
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
