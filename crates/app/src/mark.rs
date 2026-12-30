//! Makes the strips of stashed windows easy to see, also those of a white window in front of something white.
//!
//! Each strip gets a window right in front of it that clicks go straight through.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use loopwin_core::geometry::Rect;
use loopwin_core::session::WindowId;
use loopwin_core::settings::Settings;
use loopwin_core::stash::{Edge, Stashed};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GdiFlush, SelectObject};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::overlay::{blend, create_bitmap};
use crate::paint::{self, Canvas};
use crate::shared::lock;
use crate::{accent, cover, shared, win};

/// Room for the shadow, at 100% scale.
const MARGIN: f64 = 14.0;

/// The part of a stashed window that can be seen.
#[derive(Clone, Copy, PartialEq)]
pub struct Strip {
    edge: Edge,
    rect: Rect,
    /// The part of its screen where the mark may show.
    area: Rect,
    scale: f64,
    /// Of the corners of the window.
    radius: f64,
}

impl Strip {
    pub fn of(w: &Stashed) -> Self {
        let area = w.screen.work_area;
        let scale = w.screen.scale;
        let radius = win::corner_radius(w.id as HWND) * scale;
        Self { edge: w.edge, rect: w.hidden.intersection(&area), area, scale, radius }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Mark {
    window: isize,
    strip: Strip,
    look: Look,
}

/// What the settings say.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    /// At 100% scale.
    border: f64,
    color: [u8; 3],
}

impl Look {
    fn new(settings: &Settings) -> Self {
        Self { border: settings.stash_border, color: accent::paint(settings).start }
    }
}

static MARKS: LazyLock<Mutex<HashMap<WindowId, Mark>>> = LazyLock::new(Mutex::default);

/// Marks a strip, still so that nobody can see it. The strip then has to go right behind this. Returns false if it was
/// there before.
pub fn prepare(id: WindowId, strip: Strip, on_top: bool) -> bool {
    let known = lock(&MARKS).get(&id).copied();
    let window = known.map_or_else(cover::make_see_through, |m| m.window as HWND);
    if window.is_null() || strip.rect.area() <= 0.0 {
        return false;
    }
    let new = Mark { window: window as isize, strip, look: Look::new(&shared::settings()) };
    let changed = known != Some(new);
    if changed {
        draw(&new, 0.0);
        lock(&MARKS).insert(id, new);
    }
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
    // SAFETY: a stale handle only makes this fail
    unsafe { SetWindowPos(window, if on_top { HWND_TOPMOST } else { HWND_BOTTOM }, 0, 0, 0, 0, flags) };
    changed
}

fn draw(mark: &Mark, alpha: f64) {
    let Strip { edge, rect, area, scale, radius } = mark.strip;
    let margin = (MARGIN * scale).round();
    let all = rect.inset(-margin, -margin, -margin, -margin).intersection(&area);
    let (x, y) = (all.x.round(), all.y.round());
    let (w, h) = ((all.right().round() - x) as i32, (all.bottom().round() - y) as i32);
    let look = paint::Strip {
        rect: Rect { x: rect.x - x, y: rect.y - y, ..rect },
        edge,
        radius,
        border: (mark.look.border * scale).round().min(if edge == Edge::Bottom { rect.h } else { rect.w }),
        margin,
        color: mark.look.color,
    };
    // SAFETY: plain GDI calls. The bitmap has w * h pixels, and everything made here is released.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if let Some((bitmap, pixels)) = create_bitmap(dc, w, h) {
            let previous = SelectObject(dc, bitmap);
            let pixels = std::slice::from_raw_parts_mut(pixels, (w * h) as usize);
            paint::strip(&mut Canvas { pixels, width: w as usize, height: h as usize }, &look);
            GdiFlush();
            let (place, size, from) = (POINT { x: x as i32, y: y as i32 }, SIZE { cx: w, cy: h }, POINT::default());
            let window = mark.window as HWND;
            UpdateLayeredWindow(window, std::ptr::null_mut(), &place, &size, dc, &from, 0, &blend(alpha), ULW_ALPHA);
            SelectObject(dc, previous);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
    }
}

/// How much can be seen of it, from 0 to 1.
pub fn fade(id: WindowId, alpha: f64) {
    let mark = lock(&MARKS).get(&id).copied();
    mark.iter().for_each(|m| draw(m, alpha));
}

/// Draws them again if the color or the width of the border changed.
pub fn follow_settings(settings: &Settings) {
    if lock(&MARKS).is_empty() {
        return;
    }
    let look = Look::new(settings);
    let changed = |m: &mut Mark| (m.look != look).then(|| (m.look = look, *m).1);
    let marks: Vec<Mark> = lock(&MARKS).values_mut().filter_map(changed).collect();
    marks.iter().for_each(|m| draw(m, 1.0));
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

/// Removes those of windows that aren't stashed any more.
pub fn keep_only(stashed: &[WindowId]) {
    let gone: Vec<WindowId> = lock(&MARKS).keys().filter(|id| !stashed.contains(id)).copied().collect();
    gone.into_iter().for_each(remove);
}
