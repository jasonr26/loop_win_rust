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
    /// Where it was the last time, with its invisible border. The same place again means that it stands still.
    seen_at: Option<Rect>,
    still: Option<Still>,
}

/// What was measured while a window stood still. What Windows says about its visible part is late while it moves.
#[derive(Clone, Copy)]
struct Still {
    frame: Rect,
    invisible: [i32; 4],
    scale: f64,
    maximized: bool,
}

/// Only the main thread adds and removes these. Not locked while calling other windows, like the stash.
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
    lock(&PINS).push(Pin { window: new, was_on_top, passing, losses: Losses::default(), seen_at: None, still: None });
    if !save() {
        lock(&PINS).retain(|p| p.window.id != id);
        return false;
    }
    if !passing {
        follower::watch();
    }
    put(window, HWND_TOPMOST);
    true
}

fn forget(id: WindowId) {
    {
        let _drawing = lock(&DRAWING);
        lock(&PINS).retain(|p| p.window.id != id);
        if !stash::contains(id as HWND) {
            mark::remove(id);
        }
    }
    follower::watch();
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
            follower::watch();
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
                let now = win::from_rect(win::window_rect(window));
                change(id, |p| p.seen_at = Some(now));
                follow(id, p.seen_at == Some(now));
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
        {
            let _drawing = lock(&DRAWING);
            lock(&PINS).clear();
            pins.iter().for_each(|p| mark::remove(p.window.id));
        }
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

/// Held while a border is drawn or removed, since two threads do that. Whoever has it must not wait for the main thread.
static DRAWING: Mutex<()> = Mutex::new(());

/// Shows the border where the window is now, if it can be seen.
fn follow(id: WindowId, is_still: bool) {
    let _drawing = lock(&DRAWING);
    let window = id as HWND;
    let Some(p) = all().into_iter().find(|p| p.window.id == id && !p.passing) else { return };
    if stash::contains(window) {
        // That one has a border of its own
        return;
    }
    let width = shared::settings().pin_border;
    let screen = win::screen_of(window).filter(|s| width > 0.0 && win::is_ordinary(window) && !win::covers(window, s));
    let Some(screen) = screen else { return mark::remove(id) };
    let area = screen.work_area;
    let maximized = win::is_maximized(window);
    let (outer, visible) = (win::window_rect(window), win::visible_rect(window));
    let known = p.still.filter(|s| !is_still && s.scale == screen.scale && !s.maximized);
    let invisible = match known {
        Some(still) => still.invisible,
        None if is_still => win::invisible_border(window),
        None => {
            // The size is right even while the place is late. The same at both sides, and none at the top.
            let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
            let (w, h) = (w - (visible.right - visible.left), h - (visible.bottom - visible.top));
            let most = (24.0 * screen.scale) as i32;
            if !maximized && (!(0..=most * 2).contains(&w) || !(0..=most).contains(&h)) {
                return;
            }
            [w / 2, 0, w / 2, h]
        }
    };
    let frame = if maximized { area } else { without(&win::from_rect(outer), invisible) };
    let style = mark::Style::of_pinned(window, screen.scale, maximized);
    let only_moves =
        p.still.is_some_and(|s| !is_still && frame != s.frame && (frame.w, frame.h) == (s.frame.w, s.frame.h));
    if is_still {
        change(id, |p| p.still = Some(Still { frame, invisible, scale: screen.scale, maximized }));
    }
    if only_moves {
        // Always the same picture, which Windows can move at once
        mark::show(id, &frame, None, style);
    } else {
        // Neither over the taskbar nor on the next screen, unless the window itself is there
        let within = (frame.intersection(&area) == frame).then_some(area);
        mark::show(id, &inside_border(&frame, &area, style.border()), within.as_ref(), style);
    }
    mark::attach(id);
}

fn without(outer: &Rect, [left, top, right, bottom]: [i32; 4]) -> Rect {
    outer.inset(left.into(), top.into(), right.into(), bottom.into())
}

/// Moves the borders along as soon as Windows says that a pinned window moved, on a thread that does nothing else.
mod follower {
    use std::sync::LazyLock;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};

    use super::*;

    const WM_WATCH: u32 = WM_APP + 1;
    const WM_FOLLOW: u32 = WM_APP + 2;

    static THREAD: LazyLock<u32> = LazyLock::new(|| {
        let (sender, id) = mpsc::channel();
        std::thread::Builder::new()
            .name("borders".into())
            .spawn(move || run(&sender))
            .expect("could not start a thread");
        id.recv().unwrap_or(0)
    });
    /// Several moves can come before a border has followed the first. Then only the last one counts.
    static IS_ASKED: AtomicBool = AtomicBool::new(false);

    /// Call this after the pinned windows changed.
    pub fn watch() {
        post(*THREAD, WM_WATCH);
    }

    fn post(thread: u32, message: u32) {
        // SAFETY: a stale thread id only makes this fail
        unsafe { PostThreadMessageW(thread, message, 0, 0) };
    }

    fn run(started: &mpsc::Sender<u32>) {
        let mut hooks: Vec<HWINEVENTHOOK> = Vec::new();
        // SAFETY: plain Win32 calls. The hooks are removed on the thread that set them, which pumps messages.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let mut message = MSG::default();
            // Creates the message queue, so nothing posted from here on is lost
            PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            let _ = started.send(GetCurrentThreadId());
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                match message.message {
                    WM_WATCH => {
                        hooks.drain(..).for_each(|h| {
                            UnhookWinEvent(h);
                        });
                        let mut threads: Vec<(u32, u32)> = ids().into_iter().map(owner).collect();
                        threads.sort_unstable();
                        threads.dedup();
                        // Only their threads, since every program reports each move of the pointer too
                        for (process, thread) in threads.into_iter().filter(|t| t.1 != 0) {
                            let (event, none) = (EVENT_OBJECT_LOCATIONCHANGE, std::ptr::null_mut());
                            let flags = WINEVENT_OUTOFCONTEXT;
                            hooks.push(SetWinEventHook(event, event, none, Some(moved), process, thread, flags));
                        }
                    }
                    WM_FOLLOW => {
                        IS_ASKED.store(false, Ordering::Release);
                        ids().into_iter().for_each(|id| follow(id, false));
                    }
                    _ => {}
                }
            }
        }
    }

    fn owner(window: WindowId) -> (u32, u32) {
        let mut process = 0;
        // SAFETY: a stale handle gives zero, and the pointer outlives the call
        let thread = unsafe { GetWindowThreadProcessId(window as HWND, &mut process) };
        (process, thread)
    }

    unsafe extern "system" fn moved(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
        if object == OBJID_WINDOW && contains(window as WindowId) && !IS_ASKED.swap(true, Ordering::AcqRel) {
            // SAFETY: this runs on the thread that gets the message
            post(unsafe { GetCurrentThreadId() }, WM_FOLLOW);
        }
    }
}
