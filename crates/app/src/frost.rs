//! Frosted glass behind transparent windows. What is behind them then shows as soft colors, and doesn't mix with their
//! text.
//!
//! Each gets a window right behind it that only blurs what it covers. If the compositor of Windows can't draw that, there
//! is an older way that isn't official and always blurs a lot. Without both, a window is simply transparent.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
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
    look: Look,
    /// Drawn by the compositor.
    composed: bool,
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

/// What glass looks like.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    /// How far colors run into each other, in pixels.
    blur: f64,
    /// It is filled with this color, up to an opacity from 0 to 1.
    color: [u8; 3],
    density: f64,
}

impl Look {
    /// For an amount from 0 to 1. More of it first only blurs more, and later also hides more.
    pub fn new(amount: f64, color: [u8; 3], scale: f64) -> Self {
        const FILLS_FROM: f64 = 0.6;
        const MOST_BLUR: f64 = 30.0;
        // Even little blur changes much, so it grows slowly at first
        let blur = (amount / FILLS_FROM).min(1.0).powf(1.5) * MOST_BLUR * scale;
        let density = (amount - FILLS_FROM).max(0.0) / (1.0 - FILLS_FROM) * 0.9;
        Self { blur, color, density }
    }
}

/// Puts glass behind a window that is at `frame`, or takes it along. The radius is that of the corners at 100% scale.
pub fn show(id: WindowId, frame: &Rect, radius: f64, look: Look) {
    let frame = Rect { x: frame.x.round(), y: frame.y.round(), w: frame.w.round(), h: frame.h.round() };
    let known = lock(&GLASSES).get(&id).copied();
    let (glass, composed) = known.map_or_else(make, |g| (g.window as HWND, g.composed));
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
    if known.is_none_or(|g| g.look != look) {
        if composed {
            cover::frost(glass, look.blur, look.color, look.density);
        } else {
            let [r, g, b] = look.color.map(|c| (f64::from(c) * look.density).round() as u8);
            cover::tint(glass, u32::from_be_bytes([(look.density * 255.0).round() as u8, r, g, b]));
        }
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
    lock(&GLASSES).insert(id, Glass { window: glass as isize, frame, radius, look, composed });
}

pub fn remove(id: WindowId) {
    let glass = lock(&GLASSES).remove(&id);
    if let Some(glass) = glass {
        cover::close(glass.window as HWND);
    }
}

/// Also says whether the compositor draws it.
fn make() -> (HWND, bool) {
    static CAN_COMPOSE: AtomicBool = AtomicBool::new(true);
    let mut window = std::ptr::null_mut();
    if CAN_COMPOSE.load(Ordering::Relaxed) {
        window = cover::make_glass(true);
        if !window.is_null() && !cover::compose(window) {
            CAN_COMPOSE.store(false, Ordering::Relaxed);
            cover::close(window);
            window = std::ptr::null_mut();
        }
    }
    let composed = !window.is_null();
    if !composed {
        window = cover::make_glass(false);
        blur(window);
    }
    set(window, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
    (window, composed)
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
