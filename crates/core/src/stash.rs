//! Windows that are tucked behind a screen edge, and when they slide out and back. Follows Loop's `StashManager`.
//!
//! The app asks [`Stash::decide`] many times a second what should happen, and moves the windows itself.

use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::action::Direction::{self, *};
use crate::geometry::{Rect, Screen};
use crate::session::{Placement, WindowId};
use crate::settings;

/// How long the pointer stays at a strip before the window slides out, in milliseconds.
const REST: u64 = 80;
/// How long it is away before the window hides again.
const LEAVE: u64 = 150;
/// How far the pointer may stray from a window that is out, at 100% scale.
const TOLERANCE: f64 = 15.0;
/// The most of a window that its strip shows.
const MOST_SHOWN: f64 = 0.2;
/// The part of each window along the edge that no other may cover, at 100% scale.
const FREE_PART: f64 = 100.0;
/// A window that shows less than this is as good as lost, at 100% scale.
const REACHABLE: f64 = 80.0;
/// How often a window that comes out of its hiding place by itself is put back.
const PATIENCE: u32 = 3;
/// Checks in a row that find a window somewhere else before that counts.
const SURE: u32 = 3;
const MAX_CLOSED: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Bottom,
}

impl Edge {
    pub fn of(direction: Direction) -> Option<Edge> {
        match direction {
            StashLeft => Some(Edge::Left),
            StashRight => Some(Edge::Right),
            StashBottom => Some(Edge::Bottom),
            _ => None,
        }
    }

    /// Where a window is when it has slid out: at the edge, and otherwise where it was.
    pub fn shown(self, window: &Rect, area: &Rect) -> Rect {
        let r = Rect { w: window.w.min(area.w), h: window.h.min(area.h), ..*window }.push_inside(area);
        match self {
            Edge::Left => Rect { x: area.x, ..r },
            Edge::Right => Rect { x: area.right() - r.w, ..r },
            Edge::Bottom => Rect { y: area.bottom() - r.h, ..r },
        }
    }

    /// Where it is when only a strip of it can be seen.
    pub fn hidden(self, shown: &Rect, area: &Rect, strip: f64) -> Rect {
        let strip = |size: f64| strip.min(size * MOST_SHOWN).max(1.0).round();
        match self {
            Edge::Left => Rect { x: area.x - shown.w + strip(shown.w), ..*shown },
            Edge::Right => Rect { x: area.right() - strip(shown.w), ..*shown },
            Edge::Bottom => Rect { y: area.bottom() - strip(shown.h), ..*shown },
        }
    }

    /// The part of a window along the edge.
    fn along(self, r: &Rect) -> (f64, f64) {
        if self == Edge::Bottom { (r.x, r.right()) } else { (r.y, r.bottom()) }
    }

    fn touches(self, r: &Rect, shown: &Rect) -> bool {
        let gap = match self {
            Edge::Left => r.x - shown.x,
            Edge::Right => r.right() - shown.right(),
            Edge::Bottom => r.bottom() - shown.bottom(),
        };
        gap.abs() <= 2.0
    }

    /// The screen to hide a window at. Behind an edge with another screen next to it, the window would show there.
    pub fn screen(self, window: &Rect, current: &Screen, screens: &[Screen]) -> Screen {
        let is_free = |s: &Screen| {
            let shown = self.shown(window, &s.work_area);
            is_out_of_sight(&self.hidden(&shown, &s.work_area, 1.0), s, screens)
        };
        if is_free(current) {
            return current.clone();
        }
        // The outermost one is always free
        let outwards = |s: &Screen| match self {
            Edge::Left => -s.bounds.x,
            Edge::Right => s.bounds.right(),
            Edge::Bottom => s.bounds.bottom(),
        };
        let free = screens.iter().filter(|s| is_free(s));
        free.max_by(|a, b| outwards(a).total_cmp(&outwards(b))).unwrap_or(current).clone()
    }
}

fn is_out_of_sight(hidden: &Rect, own: &Screen, screens: &[Screen]) -> bool {
    !screens.iter().any(|s| s.id != own.id && s.bounds.intersects(hidden))
}

/// Whether too little of a window can be seen to take hold of it.
pub fn is_stranded(frame: &Rect, screens: &[Screen]) -> bool {
    !screens.iter().any(|s| {
        let seen = frame.intersection(&s.work_area);
        let enough = |seen: f64, whole: f64| seen >= (REACHABLE * s.scale).min(whole * 0.5);
        seen.area() > 0.0 && enough(seen.w, frame.w) && enough(seen.h, frame.h)
    })
}

/// The same frame if it can be reached there, or else one on the closest screen.
pub fn reachable(frame: &Rect, screens: &[Screen]) -> Rect {
    if !is_stranded(frame, screens) {
        return *frame;
    }
    let (x, y) = frame.center();
    let distance = |s: &Screen| {
        let b = s.bounds;
        (x - x.clamp(b.x, b.right())).hypot(y - y.clamp(b.y, b.bottom()))
    };
    let Some(s) = screens.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))) else { return *frame };
    let a = s.work_area;
    Rect { w: frame.w.min(a.w), h: frame.h.min(a.h), ..*frame }.push_inside(&a)
}

/// One stashed window.
#[derive(Clone, Debug, PartialEq)]
pub struct Stashed {
    pub id: WindowId,
    /// The program it belongs to, by number and file name. Windows uses the numbers of closed windows again.
    pub process: u32,
    pub program: String,
    pub edge: Edge,
    pub screen: Screen,
    /// Where it goes when it is brought back.
    pub before: Placement,
    pub shown: Rect,
    pub hidden: Rect,
    pub is_out: bool,
    /// Whether it came out because it was switched to, so the pointer may be anywhere.
    summoned: bool,
    left_at: Option<u64>,
    misplaced: u32,
    put_back: u32,
}

impl Stashed {
    pub fn new(
        id: WindowId,
        (process, program): (u32, String),
        edge: Edge,
        before: Placement,
        from: &Rect,
        screen: Screen,
        strip: f64,
    ) -> Self {
        let mut s = Self {
            id,
            process,
            program,
            edge,
            before,
            shown: edge.shown(from, &screen.work_area),
            hidden: Rect::default(),
            screen,
            is_out: false,
            summoned: false,
            left_at: None,
            misplaced: 0,
            put_back: 0,
        };
        s.hide_behind(strip);
        s
    }

    fn hide_behind(&mut self, strip: f64) {
        self.hidden = self.edge.hidden(&self.shown, &self.screen.work_area, strip * self.screen.scale);
    }

    /// Where it should be now.
    pub fn place(&self) -> Rect {
        if self.is_out { self.shown } else { self.hidden }
    }

    fn strip_contains(&self, at: (f64, f64)) -> bool {
        contains(&self.hidden.intersection(&self.screen.bounds), at)
    }

    /// Whether both can be pointed at. Where they overlap, the shorter one comes out.
    fn fits_beside(&self, other: &Stashed) -> bool {
        if self.edge != other.edge || self.screen.id != other.screen.id {
            return true;
        }
        let (a, b) = (self.edge.along(&self.shown), other.edge.along(&other.shown));
        let (long, short) = if a.1 - a.0 >= b.1 - b.0 { (a, b) } else { (b, a) };
        let apart = short.0 >= long.1 || long.0 >= short.1;
        apart || (short.0 - long.0).max(long.1 - short.1) >= FREE_PART * self.screen.scale
    }
}

fn contains(r: &Rect, (x, y): (f64, f64)) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

/// What goes on around the stashed windows.
#[derive(Clone, Debug, Default)]
pub struct Around {
    pub now: u64,
    pub pointer: (f64, f64),
    /// The window that belongs to what is under the pointer, such as the owner of a menu.
    pub pointed: Option<WindowId>,
    /// The same for the window in use.
    pub focused: Option<WindowId>,
    /// Something is being dragged, or a menu or dialog of a stashed window is open.
    pub busy: bool,
    /// Nothing may come out, for example over a game.
    pub quiet: bool,
    /// Windows that can't be seen now: minimized, or on another virtual desktop.
    pub away: Vec<WindowId>,
}

/// Slides a window out, or back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub id: WindowId,
    pub out: bool,
}

/// What is wrong with the place of a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drift {
    None,
    /// It has to be moved to its place again.
    Correct,
    /// Someone moved it elsewhere, so it isn't stashed any more.
    Gone,
}

#[derive(Debug, Default)]
pub struct Stash {
    pub windows: Vec<Stashed>,
    /// The strip under the pointer, and since when.
    resting: Option<(WindowId, u64)>,
}

impl Stash {
    pub fn get(&self, id: WindowId) -> Option<&Stashed> {
        self.windows.iter().find(|w| w.id == id)
    }

    fn get_mut(&mut self, id: WindowId) -> Option<&mut Stashed> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    pub fn remove(&mut self, id: WindowId) -> Option<Stashed> {
        let at = self.windows.iter().position(|w| w.id == id)?;
        Some(self.windows.remove(at))
    }

    /// Adds a window, and returns those that have to make room for it.
    pub fn add(&mut self, mut new: Stashed) -> Vec<Stashed> {
        if let Some(old) = self.remove(new.id) {
            new.before = old.before;
        }
        let (stay, go) = self.windows.drain(..).partition(|w| w.fits_beside(&new));
        self.windows = stay;
        self.windows.push(new);
        go
    }

    /// Which windows slide out or back now. Assumes that they do.
    pub fn decide(&mut self, around: &Around) -> Vec<Step> {
        let mut steps = Vec::new();
        let is_here = |w: &Stashed| w.misplaced == 0 && !around.away.contains(&w.id);

        let over_one = self.windows.iter().any(|w| w.is_out && is_here(w) && contains(&w.shown, around.pointer));
        let length = |w: &Stashed| {
            let (start, end) = w.edge.along(&w.shown);
            end - start
        };
        let at_strip = self
            .windows
            .iter()
            .rev()
            .filter(|w| !w.is_out && is_here(w) && w.strip_contains(around.pointer))
            .min_by(|a, b| length(a).total_cmp(&length(b)))
            .map(|w| w.id)
            .filter(|_| !over_one && !around.quiet);
        self.resting = match (self.resting, at_strip) {
            (Some((id, since)), Some(now)) if id == now => Some((id, since)),
            (_, now) => now.map(|id| (id, around.now)),
        };
        let comes_out = self.resting.filter(|(_, since)| around.now - since >= REST).map(|(id, _)| id);

        for w in self.windows.iter_mut().filter(|w| w.is_out && is_here(w)) {
            let near = {
                let t = -TOLERANCE * w.screen.scale;
                contains(&w.shown.inset(t, t, t, t), around.pointer)
                    || w.strip_contains(around.pointer)
                    || around.pointed == Some(w.id)
            };
            if comes_out.is_none() {
                if near {
                    w.summoned = false;
                }
                if near || around.busy || (w.summoned && around.focused == Some(w.id)) {
                    w.left_at = None;
                    continue;
                }
                if around.now - *w.left_at.get_or_insert(around.now) < LEAVE {
                    continue;
                }
            }
            w.is_out = false;
            steps.push(Step { id: w.id, out: false });
        }
        if let Some(id) = comes_out {
            self.come_out(id, false);
            steps.push(Step { id, out: true });
        }
        steps
    }

    /// A window was switched to, for example with Alt + Tab. Returns what that changes.
    pub fn focused(&mut self, id: WindowId) -> Vec<Step> {
        if self.get(id).is_none_or(|w| w.is_out) {
            return Vec::new();
        }
        let mut steps = Vec::new();
        for w in self.windows.iter_mut().filter(|w| w.is_out) {
            w.is_out = false;
            steps.push(Step { id: w.id, out: false });
        }
        self.come_out(id, true);
        steps.push(Step { id, out: true });
        steps
    }

    fn come_out(&mut self, id: WindowId, summoned: bool) {
        self.resting = None;
        if let Some(w) = self.get_mut(id) {
            (w.is_out, w.summoned, w.left_at) = (true, summoned, None);
        }
    }

    /// Compares where a window is with where it should be.
    pub fn check(&mut self, id: WindowId, now: &Placement, screens: &[Screen], strip: f64) -> Drift {
        let Some(w) = self.get_mut(id) else { return Drift::None };
        let place = w.place();
        if !now.maximized && now.frame.is_close_to(&place, 2.0) {
            w.misplaced = 0;
            return Drift::None;
        }
        w.misplaced += 1;
        if w.misplaced < SURE {
            return Drift::None;
        }
        let stays = match w.is_out {
            true => w.edge.touches(&now.frame, &w.shown),
            false => is_stranded(&now.frame, screens),
        };
        if now.maximized || !stays {
            return Drift::Gone;
        }
        // It has another size, or it was moved along the edge
        w.misplaced = 0;
        w.shown = w.edge.shown(&now.frame, &w.screen.work_area);
        w.hide_behind(strip);
        if now.frame.is_close_to(&w.place(), 2.0) {
            return Drift::None;
        }
        w.put_back += 1;
        if w.put_back > PATIENCE { Drift::Gone } else { Drift::Correct }
    }

    /// Fits everything to other screens or another strip. Returns windows to move to their places, and those that can't
    /// stay because their edge isn't there any more.
    pub fn rearrange(&mut self, screens: &[Screen], strip: f64) -> (Vec<WindowId>, Vec<Stashed>) {
        let mut moved = Vec::new();
        let (stay, go) = std::mem::take(&mut self.windows).into_iter().partition(|w| {
            let Some(s) = screens.iter().find(|s| s.id == w.screen.id) else { return false };
            let shown = w.edge.shown(&w.shown, &s.work_area);
            is_out_of_sight(&w.edge.hidden(&shown, &s.work_area, 1.0), s, screens)
        });
        self.windows = stay;
        for w in &mut self.windows {
            let s = screens.iter().find(|s| s.id == w.screen.id).expect("only those with a screen stayed");
            let place = w.place();
            w.screen = s.clone();
            w.shown = w.edge.shown(&w.shown, &s.work_area);
            w.hide_behind(strip);
            if w.place() != place {
                moved.push(w.id);
            }
        }
        (moved, go)
    }
}

/// What the file knows about a stashed window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub id: WindowId,
    pub process: u32,
    pub program: String,
    pub frame: [f64; 4],
    pub maximized: bool,
}

impl Saved {
    pub fn before(&self) -> Placement {
        let [x, y, w, h] = self.frame;
        Placement { frame: Rect::new(x, y, w, h), maximized: self.maximized }
    }
}

impl From<&Stashed> for Saved {
    fn from(w: &Stashed) -> Self {
        let f = w.before.frame;
        Self {
            id: w.id,
            process: w.process,
            program: w.program.clone(),
            frame: [f.x, f.y, f.w, f.h],
            maximized: w.before.maximized,
        }
    }
}

/// Kept on disk, so that stashed windows can be brought back even after a crash.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub windows: Vec<Saved>,
    /// Windows that were closed while they were hidden. Many programs open the next one at the same place.
    pub closed: Vec<Saved>,
}

impl File {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        settings::write_file(path, &serde_json::to_string_pretty(self)?)
    }

    pub fn add_closed(&mut self, window: Saved) {
        self.closed.retain(|c| c.program != window.program || c.frame != window.frame);
        self.closed.push(window);
        let too_many = self.closed.len().saturating_sub(MAX_CLOSED);
        self.closed.drain(..too_many);
    }

    /// Where a window belongs that a program opened out of reach, because it was closed there.
    pub fn take_closed(&mut self, program: &str, frame: &Rect, screens: &[Screen]) -> Option<Placement> {
        if !is_stranded(frame, screens) {
            return None;
        }
        let at = self.closed.iter().rposition(|c| c.program.eq_ignore_ascii_case(program))?;
        Some(self.closed.remove(at).before())
    }
}
