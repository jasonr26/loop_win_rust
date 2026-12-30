//! A few words on the screen for a moment, such as how transparent a window is now. Clicks go straight through.
//!
//! Only the main thread uses this.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use loopwin_core::geometry::Rect;
use loopwin_core::text;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::overlay::{blend, create_bitmap};
use crate::paint::{self, Canvas};
use crate::shared::lock;
use crate::win::{self, wide};
use crate::{cover, ui};

const STAYS: Duration = Duration::from_millis(1300);
const FADES: Duration = Duration::from_millis(200);
/// At 100% scale.
const LETTERS: f64 = 19.0;
const ROOM: (f64, f64) = (18.0, 10.0);

struct Label {
    window: isize,
    since: Instant,
}

static LABEL: Mutex<Option<Label>> = Mutex::new(None);

/// Shows a text around this point, but not past the area.
pub fn show(text: &str, (x, y): (f64, f64), area: &Rect, scale: f64) {
    let known = lock(&LABEL).take().map(|l| l.window as HWND);
    let window = known.unwrap_or_else(cover::make_label);
    if window.is_null() {
        return;
    }
    draw(window, text, (x, y), area, scale);
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
    // SAFETY: a stale handle only makes this fail
    unsafe { SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, flags) };
    *lock(&LABEL) = Some(Label { window: window as isize, since: Instant::now() });
}

pub fn is_shown() -> bool {
    lock(&LABEL).is_some()
}

/// Lets it disappear once it was there for a while.
pub fn tick() {
    let Some((window, age)) = lock(&LABEL).as_ref().map(|l| (l.window as HWND, l.since.elapsed())) else { return };
    let left = (STAYS + FADES).saturating_sub(age);
    if left.is_zero() {
        hide();
    } else if left < FADES {
        let none = std::ptr::null_mut();
        let blend = blend(left.as_secs_f64() / FADES.as_secs_f64());
        let same = std::ptr::null();
        // SAFETY: without a picture, Windows keeps the one it has
        unsafe {
            UpdateLayeredWindow(window, none, same, std::ptr::null(), none, std::ptr::null(), 0, &blend, ULW_ALPHA)
        };
    }
}

pub fn hide() {
    let label = lock(&LABEL).take();
    if let Some(label) = label {
        cover::close(label.window as HWND);
    }
}

/// The font for the language of LoopWin, which has the letters of all its texts.
fn font(height: i32) -> HFONT {
    /// Only for this program, until it ends.
    static OWN: LazyLock<()> = LazyLock::new(|| {
        for bytes in ui::fonts::BOLD {
            let count = 0;
            // SAFETY: the bytes stay as long as the program, and `count` outlives the call
            unsafe {
                AddFontMemResourceEx(bytes.as_ptr().cast(), bytes.len() as u32, std::ptr::null_mut(), &count);
            }
        }
    });
    let name = match text::language() {
        "zh-Hans" => "Noto Sans SC Thin",
        "zh-Hant" => "Noto Sans TC Thin",
        _ => "Segoe UI Semibold",
    };
    LazyLock::force(&OWN);
    let mut font = LOGFONTW {
        lfHeight: -height,
        lfWeight: FW_SEMIBOLD as i32,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: ANTIALIASED_QUALITY,
        ..Default::default()
    };
    for (to, from) in font.lfFaceName.iter_mut().zip(wide(name)) {
        *to = from;
    }
    // SAFETY: `font` outlives the call
    unsafe { CreateFontIndirectW(&font) }
}

fn draw(window: HWND, text: &str, (x, y): (f64, f64), area: &Rect, scale: f64) {
    let letters: Vec<u16> = text.encode_utf16().collect();
    let count = letters.len() as i32;
    // SAFETY: plain GDI calls. The bitmap has w * h pixels, and everything made here is released.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let font = font((LETTERS * scale).round() as i32);
        let old_font = SelectObject(dc, font);
        let mut words = SIZE::default();
        GetTextExtentPoint32W(dc, letters.as_ptr(), count, &mut words);
        let (room_x, room_y) = ((ROOM.0 * scale).round() as i32, (ROOM.1 * scale).round() as i32);
        let (w, h) = (words.cx + room_x * 2, words.cy + room_y * 2);
        if let Some((bitmap, pixels)) = create_bitmap(dc, w, h) {
            let previous = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0xFF_FFFF);
            TextOutW(dc, room_x, room_y, letters.as_ptr(), count);
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(pixels, (w * h) as usize);
            paint::label(&mut Canvas { pixels, width: w as usize, height: h as usize }, win::uses_dark_theme());
            let within = |v: f64, size: i32, from: f64, to: f64| {
                (v - f64::from(size) / 2.0).min(to - f64::from(size)).max(from).round() as i32
            };
            let place = POINT { x: within(x, w, area.x, area.right()), y: within(y, h, area.y, area.bottom()) };
            let (size, from) = (SIZE { cx: w, cy: h }, POINT::default());
            UpdateLayeredWindow(window, std::ptr::null_mut(), &place, &size, dc, &from, 0, &blend(1.0), ULW_ALPHA);
            SelectObject(dc, previous);
            DeleteObject(bitmap);
        }
        SelectObject(dc, old_font);
        DeleteObject(font);
        DeleteDC(dc);
    }
}
