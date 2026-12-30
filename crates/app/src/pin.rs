//! Keeps windows in front of all others, with a border around each, until they are unpinned or LoopWin ends.
//!
//! Windows does the work: such a window is "topmost". That would outlast LoopWin, so a file knows about each one before
//! it is put on top, and the LoopWin that waits for a crash takes them down again.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use loopwin_core::geometry::Rect;
use loopwin_core::pin::{File, Losses, Pinned, inside_border};
use loopwin_core::session::WindowId;
use loopwin_core::text::t;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::shared::{self, lock};
use crate::{cover, mark, mover, stash, win};

/// How often to look where the windows are.
const LOOK_EVERY: Duration = Duration::from_millis(40);
const ORDER_ONLY: SET_WINDOW_POS_FLAGS = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;

#[derive(Clone, Copy)]
struct Pin {
    window: Pinned,
    /// It was on top before, so it stays there afterwards.
    was_on_top: bool,
    /// Not pinned by the person: a stashed window that would otherwise slide out behind a pinned one.
    passing: bool,
    losses: Losses,
    /// Where it was the last time. The border only shows while it stands still, or it would lag behind.
    seen_at: Option<Rect>,
}

/// Only the main thread changes these. Not locked while calling other windows, like the stash.
static PINS: Mutex<Vec<Pin>> = Mutex::new(Vec::new());

fn all() -> Vec<Pin> {
    lock(&PINS).clone()
}

fn change(id: WindowId, change: impl FnOnce(&mut Pin)) {
    if let Some(pin) = lock(&PINS).iter_mut().find(|p| p.window.id == id) {
        change(pin);
    }
}

/// The windows that a person pinned.
pub fn ids() -> Vec<WindowId> {
    lock(&PINS).iter().filter(|p| !p.passing).map(|p| p.window.id).collect()
}

pub fn contains(window: WindowId) -> bool {
    ids().contains(&window)
}

fn path() -> PathBuf {
    shared::settings_path().with_file_name("pins.json")
}

fn save() -> bool {
    let windows = all().iter().filter(|p| !p.was_on_top).map(|p| p.window).collect();
    File { windows }.save(&path()).is_ok()
}

fn exists(p: &Pinned) -> bool {
    // SAFETY: safe with any value
    (unsafe { IsWindow(p.id as HWND) }) != 0 && win::process_of(p.id as HWND) == p.process
}

fn hangs(window: HWND) -> bool {
    // SAFETY: safe with any value
    unsafe { IsHungAppWindow(window) != 0 }
}

/// Puts a window right behind another one, or in front of or behind all of a kind. Doesn't wait for an app that hangs.
fn put(window: HWND, after: HWND) {
    let flags = if hangs(window) { ORDER_ONLY | SWP_ASYNCWINDOWPOS } else { ORDER_ONLY };
    // SAFETY: a stale window handle only makes this fail
    unsafe { SetWindowPos(window, after, 0, 0, 0, 0, flags) };
}

/// Takes a window down, but not behind the others. It doesn't cover the one in use, unless it is that.
fn take_down(window: HWND) {
    let in_use = win::front_window();
    let goes_behind = in_use != window && win::is_ordinary(in_use) && !win::is_on_top(in_use);
    // Behind an ordinary window it is no longer on top either
    put(window, if goes_behind { in_use } else { HWND_NOTOPMOST });
}

/// Takes down what the file knows about. Used when LoopWin didn't get to do it.
pub fn rescue() {
    let left = File::load(&path()).windows;
    if left.is_empty() {
        return;
    }
    for p in in_order(left).iter().filter(|p| exists(p)) {
        take_down(p.id as HWND);
    }
    let _ = File::default().save(&path());
}

/// Back to front, so that they keep their order when each goes right behind the same window.
fn in_order(mut windows: Vec<Pinned>) -> Vec<Pinned> {
    let front_to_back = win::ordinary_windows();
    windows.sort_by_key(|p| std::cmp::Reverse(front_to_back.iter().position(|&w| w as WindowId == p.id)));
    windows
}

/// Puts a window on top. The file knows about it first.
fn add(window: HWND, passing: bool) -> bool {
    let was_on_top = win::is_on_top(window);
    let id = window as WindowId;
    let new = Pinned { id, process: win::process_of(window) };
    lock(&PINS).push(Pin { window: new, was_on_top, passing, losses: Losses::default(), seen_at: None });
    if !save() {
        lock(&PINS).retain(|p| p.window.id != id);
        return false;
    }
    put(window, HWND_TOPMOST);
    true
}

fn forget(id: WindowId) {
    lock(&PINS).retain(|p| p.window.id != id);
    if !stash::contains(id as HWND) {
        mark::remove(id);
    }
    save();
}

/// Pins a window, or unpins it. Returns whether that worked.
pub fn toggle(window: HWND) -> bool {
    let id = window as WindowId;
    let known = all().into_iter().find(|p| p.window.id == id);
    match known {
        Some(p) if p.passing => {
            // It is on top for the moment already
            change(id, |p| p.passing = false);
            return true;
        }
        Some(p) => {
            if !p.was_on_top {
                put(window, HWND_NOTOPMOST);
            }
            forget(id);
            return true;
        }
        None => {}
    }
    let problem = if hangs(window) {
        "notice.not-responding"
    } else if !mover::may_move(window) {
        "notice.administrator"
    } else if !add(window, false) {
        "notice.pin-not-saved"
    } else {
        return true;
    };
    shared::notify(t(problem));
    false
}

/// Lets a stashed window slide out in front of the pinned ones. [`Keeper::tick`] takes it down later.
pub fn lift(window: HWND) {
    if !ids().is_empty() && !win::is_on_top(window) && !hangs(window) {
        add(window, true);
    }
}

pub struct Keeper {
    looked: Instant,
}

impl Keeper {
    /// Also takes down what was left on top if the last LoopWin crashed.
    pub fn start() -> Self {
        rescue();
        Self { looked: Instant::now() }
    }

    /// How long until there is something to do.
    pub fn wait(&self) -> u32 {
        if lock(&PINS).is_empty() {
            return u32::MAX;
        }
        (self.looked + LOOK_EVERY).saturating_duration_since(Instant::now()).as_millis() as u32 + 1
    }

    /// Goes on with everything.
    pub fn tick(&mut self) {
        if self.looked.elapsed() < LOOK_EVERY || lock(&PINS).is_empty() {
            return;
        }
        self.looked = Instant::now();
        for p in all() {
            let (id, window) = (p.window.id, p.window.id as HWND);
            if !exists(&p.window) {
                forget(id);
            } else if p.passing {
                take_down_if_hidden(window);
            } else if !win::is_on_top(window) {
                self.lost(p);
            } else {
                follow(p);
            }
        }
        if mover::is_idle() {
            cover::keep_in_front_of(&ids());
        }
    }

    /// Something took a window down. Browsers do that when a video leaves the full screen, for example.
    fn lost(&self, mut p: Pin) {
        if !p.losses.again(stash::now()) {
            forget(p.window.id);
            return;
        }
        change(p.window.id, |now| now.losses = p.losses);
        put(p.window.id as HWND, HWND_TOPMOST);
    }

    /// Before LoopWin quits.
    pub fn stop(&mut self) {
        let pins = all();
        for p in in_order(pins.iter().filter(|p| !p.was_on_top).map(|p| p.window).collect()) {
            take_down(p.id as HWND);
        }
        lock(&PINS).clear();
        pins.iter().for_each(|p| mark::remove(p.window.id));
        save();
    }
}

fn take_down_if_hidden(window: HWND) {
    match stash::is_out(window) {
        Some(true) => return,
        Some(false) if !mover::is_idle() => return,
        // Behind all others, like every window that hides
        Some(false) => put(window, HWND_BOTTOM),
        None => take_down(window),
    }
    forget(window as WindowId);
}

/// Shows the border where the window is now, if it can be seen and stands still.
fn follow(p: Pin) {
    let (id, window) = (p.window.id, p.window.id as HWND);
    if stash::contains(window) {
        // That one has a border of its own
        return;
    }
    let width = shared::settings().pin_border;
    let screen = win::screen_of(window)
        .filter(|s| width > 0.0 && win::is_ordinary(window) && !mover::is_held(window) && !win::covers(window, s));
    let Some(screen) = screen else {
        change(id, |p| p.seen_at = None);
        return mark::remove(id);
    };
    let area = screen.work_area;
    let maximized = win::is_maximized(window);
    let frame = if maximized { area } else { win::from_rect(win::visible_rect(window)) };
    if p.seen_at != Some(frame) {
        change(id, |p| p.seen_at = Some(frame));
        return mark::remove(id);
    }
    let style = mark::Style::of_pinned(window, screen.scale, maximized);
    // Neither over the taskbar nor on the next screen, unless the window itself is there
    let within = (frame.intersection(&area) == frame).then_some(area);
    mark::show(id, &inside_border(&frame, &area, style.border()), within.as_ref(), style);
    mark::attach(id);
}
