//! Windows that are tucked behind a screen edge, and when they slide out and back. Follows Loop's `StashManager`.
//!
//! The app asks [`Stash::decide`] many times a second what should happen, and moves the windows itself.

use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::action::Direction::{self, *};
use crate::frame;
use crate::geometry::{Rect, Screen};
use crate::session::{Placement, WindowId};
use crate::settings::{self, Settings};

/// How long the pointer stays at a strip before the window slides out, in milliseconds.
const REST: u64 = 80;
/// The same where the pointer may only be on its way to the next screen.
const REST_BETWEEN_SCREENS: u64 = 250;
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
/// How far a window that is out of sight stays away from the screens, so that its shadow can't be seen either.
const FAR: f64 = 60.0;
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

    /// What a window becomes that comes back from there.
    pub fn half(self) -> Direction {
        match self {
            Edge::Left => LeftHalf,
            Edge::Right => RightHalf,
            Edge::Bottom => Maximize,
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

    /// The outermost screen on this side, unless the current one has no other behind its edge.
    pub fn outer_screen(self, window: &Rect, current: &Screen, screens: &[Screen]) -> Screen {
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

/// Where a window waits that would show on the next screen if it was behind the edge: in sight of none.
fn waiting_place(shown: &Rect, own: &Screen, screens: &[Screen]) -> Rect {
    let far = (FAR * own.scale).round();
    let b = own.bounds;
    let highest = screens.iter().map(|s| s.bounds.y).fold(b.y, f64::min);
    let lowest = screens.iter().map(|s| s.bounds.bottom()).fold(b.bottom(), f64::max);
    let middle = shown.centered_in(&b);
    let (x, y) = (middle.x.round(), middle.y.round());
    let above = |top: f64| Rect { x, y: top - far - shown.h, ..*shown };
    let below = |bottom: f64| Rect { x, y: bottom + far, ..*shown };
    let left = Rect { x: b.x - far - shown.w, y, ..*shown };
    let right = Rect { x: b.right() + far, y, ..*shown };
    let places = [above(b.y), below(b.bottom()), left, right, above(highest), below(lowest)];
    let mut free = places.iter().filter(|p| screens.iter().all(|s| distance(p, &s.bounds) >= far));
    // Windows counts it to the closest screen. On one with another scale, the app would change its size.
    let is_closest = |p: &&Rect| {
        let own_distance = distance(p, &b);
        screens.iter().all(|s| s.id == own.id || distance(p, &s.bounds) > own_distance)
    };
    *free.clone().find(is_closest).or_else(|| free.next()).unwrap_or(&places[4])
}

fn distance(a: &Rect, b: &Rect) -> f64 {
    let x = (b.x - a.right()).max(a.x - b.right()).max(0.0);
    let y = (b.y - a.bottom()).max(a.y - b.bottom()).max(0.0);
    x.hypot(y)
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
    /// Where it seems to be while only a strip of it can be seen.
    pub hidden: Rect,
    /// Where it really is then, if another screen is right behind the edge. LoopWin draws the strip itself.
    pub waits_at: Option<Rect>,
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
        (screens, strip): (&[Screen], f64),
    ) -> Self {
        let mut s = Self {
            id,
            process,
            program,
            edge,
            before,
            shown: edge.shown(from, &screen.work_area),
            hidden: Rect::default(),
            waits_at: None,
            screen,
            is_out: false,
            summoned: false,
            left_at: None,
            misplaced: 0,
            put_back: 0,
        };
        s.hide_behind(screens, strip);
        s
    }

    fn hide_behind(&mut self, screens: &[Screen], strip: f64) {
        self.hidden = self.edge.hidden(&self.shown, &self.screen.work_area, strip * self.screen.scale);
        self.waits_at = (!is_out_of_sight(&self.hidden, &self.screen, screens))
            .then(|| waiting_place(&self.shown, &self.screen, screens));
    }

    /// Where it should be now.
    pub fn place(&self) -> Rect {
        if self.is_out { self.shown } else { self.waits_at.unwrap_or(self.hidden) }
    }

    /// The half at its edge, or all of the screen, with the usual gaps. If its screen is gone, on the one closest to
    /// where it was before.
    pub fn half(&self, fixed_size: bool, settings: &Settings, screens: &[Screen]) -> (Screen, Rect) {
        let (x, y) = reachable(&self.before.frame, screens).center();
        let own = screens.iter().find(|s| s.id == self.screen.id);
        let closest = || screens.iter().find(|s| contains(&s.bounds, (x, y))).or(screens.first());
        let screen = own.or_else(closest).unwrap_or(&self.screen).clone();
        let gap = settings.screen_gap * screen.scale;
        let action = self.edge.half().into();
        let input = frame::Input {
            bounds: screen.work_area.inset(gap, gap, gap, gap),
            window: Some(self.shown),
            fixed_size,
            base: None,
            undo: None,
            initial: None,
            unstash: None,
            others: &[],
            step: 0.0,
            gap: settings.window_gap * screen.scale,
        };
        let raw = frame::raw(&action, &input).unwrap_or(self.shown);
        let frame = frame::finish(&action, raw, &input);
        (screen, frame)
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

/// What the same key again does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Again {
    Show(WindowId),
    Hide(WindowId),
}

#[derive(Clone, Debug, Default)]
pub struct Stash {
    pub windows: Vec<Stashed>,
    /// The strip under the pointer, and since when.
    resting: Option<(WindowId, u64)>,
    /// Hidden with a key while the pointer was at its strip, which therefore doesn't count until it has left.
    dismissed: Option<WindowId>,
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

    /// What to do with the windows that are already at an edge, and where the one is that this is about. Shows the newest,
    /// then each older one, and then hides the last.
    pub fn again(&self, edge: Edge, screen: &Screen) -> Option<(Again, Rect)> {
        let mut there = self.windows.iter().rev().filter(|w| w.edge == edge && w.screen.id == screen.id);
        let newest = there.clone().next()?;
        Some(match there.find(|w| w.is_out) {
            None => (Again::Show(newest.id), newest.shown),
            Some(out) => there.next().map_or((Again::Hide(out.id), out.shown), |w| (Again::Show(w.id), w.shown)),
        })
    }

    /// Returns what that changes.
    pub fn show_or_hide(&mut self, again: Again) -> Vec<Step> {
        match again {
            Again::Show(id) => self.focused(id),
            Again::Hide(id) => {
                let Some(w) = self.get_mut(id).filter(|w| w.is_out) else { return Vec::new() };
                w.is_out = false;
                self.dismissed = Some(id);
                vec![Step { id, out: false }]
            }
        }
    }

    /// Which windows slide out or back now. Assumes that they do.
    pub fn decide(&mut self, around: &Around) -> Vec<Step> {
        let mut steps = Vec::new();
        let is_here = |w: &Stashed| w.misplaced == 0 && !around.away.contains(&w.id);

        let is_left = |id| !self.get(id).is_some_and(|w| w.strip_contains(around.pointer));
        if self.dismissed.is_some_and(is_left) {
            self.dismissed = None;
        }
        let dismissed = self.dismissed;
        let over_one = self.windows.iter().any(|w| w.is_out && is_here(w) && contains(&w.shown, around.pointer));
        let length = |w: &Stashed| {
            let (start, end) = w.edge.along(&w.shown);
            end - start
        };
        let at_strip = self
            .windows
            .iter()
            .rev()
            .filter(|w| !w.is_out && is_here(w) && w.strip_contains(around.pointer) && dismissed != Some(w.id))
            .min_by(|a, b| length(a).total_cmp(&length(b)))
            .map(|w| w.id)
            .filter(|_| !over_one && !around.quiet);
        self.resting = match (self.resting, at_strip) {
            (Some((id, since)), Some(now)) if id == now => Some((id, since)),
            (_, now) => now.map(|id| (id, around.now)),
        };
        let rest = |id| match self.get(id) {
            Some(w) if w.waits_at.is_some() => REST_BETWEEN_SCREENS,
            _ => REST,
        };
        let comes_out = self.resting.filter(|&(id, since)| around.now - since >= rest(id)).map(|(id, _)| id);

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
        let frame = match w.waits_at {
            // That place says nothing about the one at the edge
            Some(_) if !w.is_out => Rect { w: now.frame.w, h: now.frame.h, ..w.shown },
            _ => now.frame,
        };
        w.shown = w.edge.shown(&frame, &w.screen.work_area);
        w.hide_behind(screens, strip);
        if now.frame.is_close_to(&w.place(), 2.0) {
            return Drift::None;
        }
        w.put_back += 1;
        if w.put_back > PATIENCE { Drift::Gone } else { Drift::Correct }
    }

    /// Fits everything to other screens or another strip. Returns windows to move to their places, and those that can't
    /// stay because their screen isn't there any more.
    pub fn rearrange(&mut self, screens: &[Screen], strip: f64) -> (Vec<WindowId>, Vec<Stashed>) {
        let mut moved = Vec::new();
        let mut gone = Vec::new();
        for mut w in std::mem::take(&mut self.windows) {
            let Some(s) = screens.iter().find(|s| s.id == w.screen.id) else {
                gone.push(w);
                continue;
            };
            let places = |w: &Stashed| (w.place(), w.hidden);
            let old = places(&w);
            w.screen = s.clone();
            w.shown = w.edge.shown(&w.shown, &s.work_area);
            w.hide_behind(screens, strip);
            if places(&w) != old {
                moved.push(w.id);
            }
            self.windows.push(w);
        }
        (moved, gone)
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
    /// Where it goes when it is brought back, if that isn't where it was before.
    #[serde(default)]
    pub returns_to: Option<([f64; 4], bool)>,
}

impl Saved {
    pub fn new(window: &Stashed, returns_to: Placement) -> Self {
        let f = returns_to.frame;
        let elsewhere = returns_to != window.before;
        Self { returns_to: elsewhere.then_some(([f.x, f.y, f.w, f.h], returns_to.maximized)), ..Self::from(window) }
    }

    pub fn before(&self) -> Placement {
        let [x, y, w, h] = self.frame;
        Placement { frame: Rect::new(x, y, w, h), maximized: self.maximized }
    }

    pub fn returns_to(&self) -> Placement {
        let Some(([x, y, w, h], maximized)) = self.returns_to else { return self.before() };
        Placement { frame: Rect::new(x, y, w, h), maximized }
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
            returns_to: None,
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
