//! Makes stashed and pinned windows easy to tell, also a white one in front of something white: a border and a soft
//! shadow.
//!
//! Each gets a window right in front of it that clicks go straight through.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::WindowId;
use loopwin_core::stash::Stashed;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GdiFlush, SelectObject};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::overlay::{blend, create_bitmap};
use crate::paint::{self, Canvas};
use crate::shared::{self, lock};
use crate::{accent, cover, win};

/// Room for the shadow, at 100% scale.
const MARGIN: f64 = 14.0;

/// How the mark of one window looks. In pixels, but whole ones only where it matters.
#[derive(Clone, Copy, PartialEq)]
pub struct Style {
    border: f64,
    margin: f64,
    /// Of the corners of the window.
    radius: f64,
    color: [u8; 3],
}

impl Style {
    pub fn of(window: HWND, scale: f64) -> Self {
        Self::with(window, scale, shared::settings().stash_border)
    }

    pub fn of_pinned(window: HWND, scale: f64, maximized: bool) -> Self {
        let style = Self::with(window, scale, shared::settings().pin_border);
        // Windows makes the corners square then
        Self { radius: if maximized { 0.0 } else { style.radius }, ..style }
    }

    pub fn border(&self) -> f64 {
        self.border
    }

    fn with(window: HWND, scale: f64, border: f64) -> Self {
        let settings = shared::settings();
        Self {
            border: (border * scale).round(),
            margin: (MARGIN * scale).round(),
            radius: win::corner_radius(window) * scale,
            color: accent::paint(&settings).start,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Mark {
    window: isize,
    /// What can be seen of the window with its shadow.
    seen: Rect,
    /// Where the window starts within that, and its size.
    inner: Rect,
    style: Style,
}

static MARKS: LazyLock<Mutex<HashMap<WindowId, Mark>>> = LazyLock::new(Mutex::default);

/// Marks a window that is at `frame`. Nothing shows outside of `within`, if that is given. Call [`attach`] or put the
/// window behind it afterwards.
pub fn show(id: WindowId, frame: &Rect, within: Option<&Rect>, style: Style) {
    // Rounded in the same way as the window itself, so that they move together
    let frame = Rect { x: frame.x.round(), y: frame.y.round(), w: frame.w.round(), h: frame.h.round() };
    let m = style.margin + style.border;
    let whole = frame.inset(-m, -m, -m, -m);
    let seen = within.map_or(whole, |area| whole.intersection(area));
    if seen.w < 1.0 || seen.h < 1.0 {
        return remove(id);
    }
    let known = lock(&MARKS).get(&id).copied();
    let window = known.map_or_else(cover::make_see_through, |m| m.window as HWND);
    if window.is_null() {
        return;
    }
    let inner = Rect { x: frame.x - seen.x, y: frame.y - seen.y, ..frame };
    let new = Mark { window: window as isize, seen, inner, style };
    let flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER;
    match known {
        Some(old) if old == new => return,
        // Windows only has to move the picture it has, which is much faster
        Some(old) if old == (Mark { seen: Rect { x: old.seen.x, y: old.seen.y, ..seen }, ..new }) => {
            // SAFETY: a stale handle only makes this fail
            unsafe { SetWindowPos(window, std::ptr::null_mut(), seen.x as i32, seen.y as i32, 0, 0, flags) };
        }
        _ => draw(&new),
    }
    lock(&MARKS).insert(id, new);
    if known.is_none() {
        // SAFETY: a stale handle only makes this fail
        unsafe { SetWindowPos(window, std::ptr::null_mut(), 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_SHOWWINDOW) };
    }
}

fn draw(mark: &Mark) {
    let (x, y, w, h) = (mark.seen.x as i32, mark.seen.y as i32, mark.seen.w as i32, mark.seen.h as i32);
    let Style { border, margin, radius, color } = mark.style;
    let look = paint::Outline { rect: mark.inner, radius, border, margin, color };
    // SAFETY: plain GDI calls. The bitmap has w * h pixels, and everything made here is released.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if let Some((bitmap, pixels)) = create_bitmap(dc, w, h) {
            let previous = SelectObject(dc, bitmap);
            let pixels = std::slice::from_raw_parts_mut(pixels, (w * h) as usize);
            paint::outline(&mut Canvas { pixels, width: w as usize, height: h as usize }, &look);
            GdiFlush();
            let (place, size, from) = (POINT { x, y }, SIZE { cx: w, cy: h }, POINT::default());
            let window = mark.window as HWND;
            UpdateLayeredWindow(window, std::ptr::null_mut(), &place, &size, dc, &from, 0, &blend(1.0), ULW_ALPHA);
            SelectObject(dc, previous);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
    }
}

/// Puts the mark right in front of its window, unless it is there already.
pub fn attach(id: WindowId) {
    let Some(mark) = lock(&MARKS).get(&id).map(|m| m.window as HWND) else { return };
    let window = id as HWND;
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // SAFETY: a stale handle only makes these calls fail
    unsafe {
        let on_top = win::is_on_top(window);
        let is_there = GetWindow(mark, GW_HWNDNEXT) == window && win::is_on_top(mark) == on_top;
        if is_there || IsWindow(window) == 0 {
            return;
        }
        let put = |after: HWND| SetWindowPos(mark, after, 0, 0, 0, 0, flags);
        let before = GetWindow(window, GW_HWNDPREV);
        put(HWND_TOPMOST);
        if !on_top {
            // Now in front of all windows that aren't always on top
            put(HWND_NOTOPMOST);
        }
        if !before.is_null() && before != mark && win::is_on_top(before) == on_top {
            put(before);
        }
    }
}

/// Shows the strip of a hidden window with its mark, in front of all windows.
pub fn rest(id: WindowId, hidden: Rect, area: Rect, style: Style) {
    if cover::frame(id) != Some(hidden) {
        cover::rest(id, hidden, area);
    }
    // Not past the area, or it would be in front of the taskbar
    show(id, &hidden, Some(&area), style);
    if lock(&MARKS).get(&id).is_some_and(|m| !win::is_on_top(m.window as HWND)) {
        to_front(id);
    }
}

/// Puts the mark in front of all windows.
pub fn to_front(id: WindowId) {
    let Some(mark) = lock(&MARKS).get(&id).map(|m| m.window as HWND) else { return };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // SAFETY: a stale handle only makes this fail
    unsafe { SetWindowPos(mark, HWND_TOPMOST, 0, 0, 0, 0, flags) };
}

/// Where the mark of a window may show, if it would reach another screen otherwise.
pub fn limit(w: &Stashed) -> Option<Rect> {
    let room = ((MARGIN + shared::settings().stash_border) * w.screen.scale).ceil();
    let reaches = |r: &Rect, other: &Rect| r.inset(-room, -room, -room, -room).intersects(other);
    let is_near = |s: Screen| s.id != w.screen.id && (reaches(&w.shown, &s.bounds) || reaches(&w.hidden, &s.bounds));
    (w.waits_at.is_some() || win::screens().into_iter().any(is_near)).then_some(w.screen.work_area)
}

/// Brings the mark of a window that rests up to date with the settings and with its place.
pub fn follow(w: &Stashed) {
    let style = Style::of(w.id as HWND, w.screen.scale);
    if !w.is_out {
        return rest(w.id, w.hidden, w.screen.work_area, style);
    }
    show(w.id, &win::placement(w.id as HWND).frame, limit(w).as_ref(), style);
    attach(w.id);
}

/// Hides those of windows that can't be seen themselves now, such as the ones on another virtual desktop.
pub fn hide_only(away: &[WindowId]) {
    // Copied, since showing one can take a moment
    let marks: Vec<(WindowId, Mark)> = lock(&MARKS).iter().map(|(id, mark)| (*id, *mark)).collect();
    for (id, mark) in marks {
        let window = mark.window as HWND;
        // SAFETY: safe with any value
        unsafe {
            let hide = away.contains(&id);
            if hide == (IsWindowVisible(window) != 0) {
                ShowWindow(window, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
        }
    }
}

pub fn remove(id: WindowId) {
    let mark = lock(&MARKS).remove(&id);
    if let Some(mark) = mark {
        cover::close(mark.window as HWND);
    }
}

/// Removes those of windows that need none any more.
pub fn keep_only(marked: &[WindowId]) {
    let gone: Vec<WindowId> = lock(&MARKS).keys().filter(|id| !marked.contains(id)).copied().collect();
    gone.into_iter().for_each(remove);
}
