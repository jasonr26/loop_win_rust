//! Frosted glass behind transparent windows. What is behind them then shows as soft colors, and doesn't mix with their
//! text.
//!
//! Each gets a window right behind it that only blurs what it covers. Windows does the blurring, but has no official way
//! to ask for a plain blur. Without it, a window is simply transparent.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{LazyLock, Mutex};

use loopwin_core::geometry::Rect;
use loopwin_core::session::WindowId;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

use crate::cover;
use crate::shared::lock;
use crate::win::{self, wide};

#[derive(Clone, Copy)]
struct Glass {
    window: isize,
    frame: Rect,
    radius: f64,
    tint: u32,
}

static GLASSES: LazyLock<Mutex<HashMap<WindowId, Glass>>> = LazyLock::new(Mutex::default);

/// Whether Windows blurs now. It draws a plain color instead if the person or the battery saver turned that off.
pub fn is_possible() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: `power` outlives the call
    let saves_power = unsafe { GetSystemPowerStatus(&mut power) != 0 && power.SystemStatusFlag == 1 };
    // SAFETY: always safe to call
    let is_remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 };
    SET_ATTRIBUTE.is_some() && !saves_power && !is_remote && win::allows_transparency()
}

/// The filling of glass, for a density from 0 to 1.
pub fn tint(color: [u8; 3], density: f64) -> u32 {
    let [r, g, b] = color.map(|c| (f64::from(c) * density).round() as u32);
    ((density * 255.0).round() as u32) << 24 | r << 16 | g << 8 | b
}

/// Puts glass behind a window that is at `frame`, or takes it along. The radius is that of the corners at 100% scale.
pub fn show(id: WindowId, frame: &Rect, radius: f64, tint: u32) {
    let frame = Rect { x: frame.x.round(), y: frame.y.round(), w: frame.w.round(), h: frame.h.round() };
    let known = lock(&GLASSES).get(&id).copied();
    let glass = known.map_or_else(make, |g| g.window as HWND);
    if glass.is_null() {
        return;
    }
    if known.is_none_or(|g| g.radius != radius) {
        let corners = match radius {
            0.0 => DWMWCP_DONOTROUND,
            4.0 => DWMWCP_ROUNDSMALL,
            _ => DWMWCP_ROUND,
        };
        set(glass, DWMWA_WINDOW_CORNER_PREFERENCE, corners as u32);
    }
    if known.map_or(0, |g| g.tint) != tint {
        cover::tint(glass, tint);
    }
    // SAFETY: a stale handle only makes these calls fail
    unsafe {
        let is_behind = known.is_some() && GetWindow(id as HWND, GW_HWNDNEXT) == glass;
        if known.is_none_or(|g| g.frame != frame) || !is_behind {
            let order = if is_behind { SWP_NOZORDER } else { 0 };
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW | order;
            let (x, y, w, h) = (frame.x as i32, frame.y as i32, frame.w as i32, frame.h as i32);
            SetWindowPos(glass, id as HWND, x, y, w, h, flags);
        }
    }
    lock(&GLASSES).insert(id, Glass { window: glass as isize, frame, radius, tint });
}

pub fn remove(id: WindowId) {
    let glass = lock(&GLASSES).remove(&id);
    if let Some(glass) = glass {
        cover::close(glass.window as HWND);
    }
}

fn make() -> HWND {
    let window = cover::make_glass();
    if !window.is_null() {
        set(window, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        blur(window);
    }
    window
}

fn set(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
    // SAFETY: the pointer outlives the call. Older versions of Windows only refuse what they don't know.
    unsafe { DwmSetWindowAttribute(window, attribute as u32, (&raw const value).cast(), 4) };
}

/// The words that Windows' own programs use for this. The slower "acrylic" blur lags behind a window that moves.
#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct Attribute {
    kind: u32,
    data: *mut c_void,
    size: usize,
}

const ACCENT_POLICY: u32 = 19;
const ENABLE_BLUR_BEHIND: u32 = 3;

type SetAttribute = unsafe extern "system" fn(HWND, *mut Attribute) -> BOOL;

static SET_ATTRIBUTE: LazyLock<Option<SetAttribute>> = LazyLock::new(|| {
    // SAFETY: user32 is always loaded, and the function has had this form since Windows 10 came out
    unsafe {
        let library = GetModuleHandleW(wide("user32.dll").as_ptr());
        let function = GetProcAddress(library, c"SetWindowCompositionAttribute".as_ptr().cast())?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, SetAttribute>(function))
    }
});

fn blur(window: HWND) {
    let Some(set_attribute) = *SET_ATTRIBUTE else { return };
    let mut policy = AccentPolicy { state: ENABLE_BLUR_BEHIND, flags: 0, color: 0, animation: 0 };
    let size = size_of::<AccentPolicy>();
    let mut attribute = Attribute { kind: ACCENT_POLICY, data: (&raw mut policy).cast(), size };
    // SAFETY: the pointers outlive the call, and the size is right
    unsafe { set_attribute(window, &mut attribute) };
}
