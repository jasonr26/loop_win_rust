//! Dragging a window by hand: whether it is being moved, and which screen edge it is over.

use crate::action::Direction::{self, *};
use crate::geometry::{Rect, Screen};
use crate::session::Placement;

/// How close to the edge the pointer has to be, at 100% scale. An edge that stops the pointer is easy to hit anyway.
const EDGE: f64 = 4.0;
/// The part of a side that belongs to each corner.
const CORNER: f64 = 1.0 / 8.0;

/// One drag, from pressing the button to letting go.
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    /// Where the window was before.
    pub start: Placement,
    /// The whole window then and now, with the invisible border around it.
    first: Rect,
    last: Rect,
    moves: bool,
}

impl Drag {
    pub fn new(start: Placement, whole: Rect) -> Self {
        Self { start, first: whole, last: whole, moves: false }
    }

    /// Whether the window is being moved. Windows reports resizing the same way, but that always changes the size.
    ///
    /// The first change can do both at once, since Windows gives a maximized window its size back.
    pub fn follow(&mut self, now: Rect) -> bool {
        let same_size = (now.w, now.h) == (self.last.w, self.last.h);
        let same_place = (now.x, now.y) == (self.last.x, self.last.y);
        self.moves |= same_size && !same_place;
        self.last = now;
        self.moves
    }

    pub fn moves(&self) -> bool {
        self.moves
    }

    /// What undo goes back to after this drag ended in a snap.
    pub fn before(&self, resized_by_us: bool, border: [i32; 4]) -> Placement {
        let same_size = (self.first.w, self.first.h) == (self.last.w, self.last.h);
        if self.start.maximized || resized_by_us || same_size {
            return self.start;
        }
        // Windows had snapped it, and gave it its own size back
        let [left, top, right, bottom] = border.map(f64::from);
        Placement { frame: self.last.inset(left, top, right, bottom), maximized: false }
    }
}

/// What letting go of a window here does. `None` away from the edges.
pub fn edge_action((x, y): (f64, f64), screen: &Screen) -> Option<Direction> {
    let b = screen.bounds;
    let near = EDGE * screen.scale;
    let (left, right) = (x < b.x + near, x >= b.right() - near);
    let (top, bottom) = (y < b.y + near, y >= b.bottom() - near);
    if !(left || right || top || bottom) {
        return None;
    }
    let (across, down) = ((x - b.x) / b.w, (y - b.y) / b.h);
    // Along the bottom there are thirds, so only its very ends are corners
    let at_left = left || (top && across < CORNER);
    let at_right = right || (top && across >= 1.0 - CORNER);
    let at_top = down < CORNER;
    let at_bottom = down >= 1.0 - CORNER;
    Some(match (at_left, at_right) {
        (true, _) if at_top => TopLeftQuarter,
        (true, _) if at_bottom => BottomLeftQuarter,
        (true, _) => LeftHalf,
        (_, true) if at_top => TopRightQuarter,
        (_, true) if at_bottom => BottomRightQuarter,
        (_, true) => RightHalf,
        _ if top => Maximize,
        _ if across < 1.0 / 3.0 => LeftThird,
        _ if across < 2.0 / 3.0 => HorizontalCenterThird,
        _ => RightThird,
    })
}

/// Where a window goes when it gets its old size back under the pointer.
pub fn with_size(now: Rect, (w, h): (f64, f64), (x, y): (f64, f64)) -> Rect {
    // The left edge stays when that keeps the pointer on the title bar, or else the pointer keeps its relative place
    let left = if x < now.x + w { now.x } else { x - (x - now.x) / now.w * w };
    let top = if y < now.y + h { now.y } else { y - (y - now.y) / now.h * h };
    Rect::new(left, top, w, h)
}

/// The size a window can have while it is dragged. Its corner stays where it is, so the size has to reach the pointer.
///
/// `room` is how much is left beyond the pointer, unless there was less.
pub fn size_while_dragged(now: Rect, (w, h): (f64, f64), (x, y): (f64, f64), room: f64) -> (f64, f64) {
    let reaching = |wanted: f64, now: f64, grip: f64| wanted.max((grip + room).min(now));
    (reaching(w, now.w, x - now.x), reaching(h, now.h, y - now.y))
}
