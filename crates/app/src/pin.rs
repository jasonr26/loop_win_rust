//! Keeps windows in front of all others, with a border around each, until they are unpinned or LoopWin ends.
//!
//! Windows does the work: such a window is "topmost". That would outlast LoopWin, so a file knows about each one before
//! it is put on top, and the LoopWin that waits for a crash takes them down again.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use loopwin_core::geometry::Rect;
use loopwin_core::pin::{File, Losses, Own, Pinned, alpha, inside_border, next_opacity};
use loopwin_core::session::WindowId;
use loopwin_core::text::t;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::overlay::create_bitmap;
use crate::shared::{self, lock};
use crate::{cover, frost, label, mark, mover, stash, win};

/// How often to look where the windows are.
const LOOK_EVERY: Duration = Duration::from_millis(40);
/// How much a window changes with each look when it turns solid by itself, in percent.
const FADE_BY: u8 = 20;
const ORDER_ONLY: SET_WINDOW_POS_FLAGS = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;

#[derive(Clone, Copy)]
struct Pin {
    window: Pinned,
    /// Not pinned by the person: a stashed window that would otherwise slide out behind a pinned one.
    passing: bool,
    losses: Losses,
    /// In percent, as the person set it.
    opacity: u8,
    /// What it has now. More while it is in use, if the person wants that.
    shown: u8,
    opacity_losses: Losses,
    /// Most of the window has about this color, so glass behind it gets that too.
    color: [u8; 3],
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

impl Pin {
    fn make_solid(&mut self) {
        (self.window.own, self.opacity, self.shown) = (None, 100, 100);
    }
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

/// Unpinned a moment ago. Watched for a while, so that none ends up on top after all.
static RELEASED: Mutex<Vec<(Pinned, Instant)>> = Mutex::new(Vec::new());
const WATCH_RELEASED: Duration = Duration::from_millis(1500);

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
    let windows = all().iter().map(|p| p.window).collect();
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

/// Leaves a window as it was before it was pinned.
fn give_back(p: &Pinned) {
    let window = p.id as HWND;
    if let Some(own) = p.own {
        restore_opacity(window, &own);
    }
    if !p.stays_on_top {
        take_down(window);
    }
}

/// Takes a window down, but not behind the others. It doesn't cover the one in use, unless it is that.
fn take_down(window: HWND) {
    let in_use = win::front_window();
    let goes_behind = in_use != window && win::is_ordinary(in_use) && !win::is_on_top(in_use);
    if goes_behind {
        // There it is no longer on top either
        put(window, in_use);
    }
    release(window);
}

/// Looks for a moment whether a window really is an ordinary one again.
pub fn watch_released(window: HWND) {
    let (id, process) = (window as WindowId, win::process_of(window));
    let mut released = lock(&RELEASED);
    released.retain(|(p, _)| p.id != id);
    released.push((Pinned { id, process, stays_on_top: false, own: None }, Instant::now()));
}

/// Makes a window an ordinary one again, in front of the other ordinary ones. Returns whether that worked.
///
/// Windows can ignore the plain request without an error, since LoopWin isn't the program in use.
pub fn release(window: HWND) -> bool {
    let is_free = || !win::is_on_top(window);
    if is_free() {
        return true;
    }
    put(window, HWND_NOTOPMOST);
    if is_free() || hangs(window) {
        return true;
    }
    mover::act_as_in_use();
    put(window, HWND_NOTOPMOST);
    if is_free() {
        return true;
    }
    // Behind an ordinary window or all others, nothing can stay on top. From there it comes to the front again.
    let ordinary = win::ordinary_windows().into_iter().find(|&w| w != window && !win::is_on_top(w));
    put(window, ordinary.unwrap_or(HWND_BOTTOM));
    if !is_free() {
        put(window, HWND_BOTTOM);
    }
    if win::front_window() == window {
        put(window, HWND_TOP);
    }
    is_free()
}

/// Takes down what the file knows about. Used when LoopWin didn't get to do it.
pub fn rescue() {
    let left = File::load(&path()).windows;
    if left.is_empty() {
        return;
    }
    // After a crash it can take a moment until another window is in use
    let started = Instant::now();
    while win::front_window().is_null() && started.elapsed() < Duration::from_millis(200) {
        std::thread::sleep(Duration::from_millis(10));
    }
    in_order(left.clone()).iter().filter(|p| exists(p)).for_each(give_back);
    let _ = File::default().save(&path());
    // While the windows of the crashed LoopWin disappear, Windows can name the wrong one as in use. So look once more.
    std::thread::sleep(Duration::from_millis(150));
    in_order(left).iter().filter(|p| exists(p) && !p.stays_on_top).for_each(|p| take_down(p.id as HWND));
}

/// Back to front, so that they keep their order when each goes right behind the same window.
fn in_order(mut windows: Vec<Pinned>) -> Vec<Pinned> {
    let front_to_back = win::ordinary_windows();
    windows.sort_by_key(|p| std::cmp::Reverse(front_to_back.iter().position(|&w| w as WindowId == p.id)));
    windows
}

/// Puts a window on top. The file knows about it first.
fn add(window: HWND, passing: bool) -> bool {
    let id = window as WindowId;
    let new = Pinned { id, process: win::process_of(window), stays_on_top: win::is_on_top(window), own: None };
    lock(&PINS).push(Pin {
        window: new,
        passing,
        losses: Losses::default(),
        opacity: 100,
        shown: 100,
        opacity_losses: Losses::default(),
        color: [255; 3],
        seen_at: None,
        still: None,
    });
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
        frost::remove(id);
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
            if let Some(own) = p.window.own {
                restore_opacity(window, &own);
            }
            // Even if it was on top before. Whoever unpins a window doesn't want that any more.
            forget(id);
            watch_released(window);
            if !release(window) {
                shared::notify(t("notice.still-on-top"));
            }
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

/// How opaque a pinned window is, in percent. `None` if it isn't pinned.
pub fn opacity(window: WindowId) -> Option<u8> {
    lock(&PINS).iter().find(|p| p.window.id == window && !p.passing).map(|p| p.opacity)
}

/// Lets more or less show through a pinned window. Says what is wrong if that doesn't work.
pub fn change_opacity(window: HWND, more_transparent: bool) -> Result<(), &'static str> {
    let now = opacity(window as WindowId).ok_or("notice.opacity-not-pinned")?;
    let settings = shared::settings();
    let (step, most) = (settings.transparency_step.round() as u8, settings.pin_transparency.round() as u8);
    set_opacity(window, next_opacity(now, more_transparent, step, 100 - most))
}

pub fn set_opacity(window: HWND, opacity: u8) -> Result<(), &'static str> {
    let id = window as WindowId;
    let is_new = |p: &Pin| p.window.id == id && (p.opacity, p.shown) != (opacity, opacity);
    let Some(p) = all().into_iter().find(is_new) else { return Ok(()) };
    if hangs(window) {
        return Err("notice.not-responding");
    }
    let own = match p.window.own {
        Some(own) => own,
        None => {
            let own = own_look(window).ok_or("notice.opacity-refused")?;
            // Now nothing else shows through it yet
            let color = main_color(window);
            change(id, |p| p.color = color);
            // The file knows about it first
            change(id, |p| p.window.own = Some(own));
            if !save() {
                change(id, |p| p.window.own = None);
                return Err("notice.pin-not-saved");
            }
            own
        }
    };
    if opacity == 100 {
        restore_opacity(window, &own);
        change(id, |p| p.window.own = None);
        save();
    } else if !let_through(window, &own, opacity) {
        restore_opacity(window, &own);
        change(id, Pin::make_solid);
        save();
        return Err("notice.opacity-refused");
    }
    change(id, |p| (p.opacity, p.shown) = (opacity, opacity));
    Ok(())
}

/// The color that most of a window has on the screen now, which usually is its background.
fn main_color(window: HWND) -> [u8; 3] {
    const SIZE: i32 = 32;
    let area = win::visible_rect(window);
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let mut color = if win::uses_dark_theme() { [32; 3] } else { [255; 3] };
    // SAFETY: plain GDI calls. The bitmap has SIZE * SIZE pixels, and everything made here is released.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        if let Some((bitmap, pixels)) = create_bitmap(dc, SIZE, SIZE) {
            let previous = SelectObject(dc, bitmap);
            SetStretchBltMode(dc, COLORONCOLOR);
            if StretchBlt(dc, 0, 0, SIZE, SIZE, screen, area.left, area.top, w, h, SRCCOPY) != 0 {
                GdiFlush();
                let pixels = std::slice::from_raw_parts(pixels, (SIZE * SIZE) as usize);
                color = [16, 8, 0].map(|shift| {
                    let mut all: Vec<u8> = pixels.iter().map(|p| (p >> shift) as u8).collect();
                    *all.select_nth_unstable(pixels.len() / 2).1
                });
            }
            SelectObject(dc, previous);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    color
}

fn is_layered(window: HWND) -> bool {
    // SAFETY: a stale handle gives zero
    (unsafe { GetWindowLongW(window, GWL_EXSTYLE) }) as u32 & WS_EX_LAYERED != 0
}

fn set_layered(window: HWND, layered: bool) {
    // SAFETY: a stale handle only makes these calls fail
    unsafe {
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let new = if layered { style | WS_EX_LAYERED } else { style & !WS_EX_LAYERED };
        if new != style {
            SetWindowLongW(window, GWL_EXSTYLE, new as i32);
        }
    }
}

/// What the app itself set. `None` if it draws a see-through window in a way that leaves nothing to change.
fn own_look(window: HWND) -> Option<Own> {
    if !is_layered(window) {
        return Some(Own { layered: false, alpha: 255, color_key: 0, flags: 0 });
    }
    let (mut color_key, mut alpha, mut flags) = (0, 255, 0);
    // SAFETY: the pointers outlive the call
    let known = unsafe { GetLayeredWindowAttributes(window, &mut color_key, &mut alpha, &mut flags) } != 0;
    let alpha = if flags & LWA_ALPHA != 0 { alpha } else { 255 };
    known.then_some(Own { layered: true, alpha, color_key, flags })
}

fn let_through(window: HWND, own: &Own, opacity: u8) -> bool {
    set_layered(window, true);
    let alpha = alpha(own.alpha, opacity);
    // SAFETY: a stale handle only makes this fail
    is_layered(window)
        && unsafe { SetLayeredWindowAttributes(window, own.color_key, alpha, own.flags | LWA_ALPHA) } != 0
}

fn restore_opacity(window: HWND, own: &Own) {
    // SAFETY: a stale handle only makes these calls fail
    unsafe {
        SetLayeredWindowAttributes(window, own.color_key, own.alpha, own.flags | LWA_ALPHA);
        // The rest waits for the app, so not if that hangs. It looks as before either way.
        if !own.layered && !hangs(window) {
            set_layered(window, false);
            let all = RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN;
            RedrawWindow(window, std::ptr::null(), std::ptr::null_mut(), all);
        }
    }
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
        if lock(&PINS).is_empty() && lock(&RELEASED).is_empty() {
            return u32::MAX;
        }
        (self.looked + LOOK_EVERY).saturating_duration_since(Instant::now()).as_millis() as u32 + 1
    }

    /// Goes on with everything.
    pub fn tick(&mut self, is_adjusting: bool) {
        let nothing_to_do = lock(&PINS).is_empty() && lock(&RELEASED).is_empty();
        if self.looked.elapsed() < LOOK_EVERY || nothing_to_do {
            return;
        }
        self.looked = Instant::now();
        label::tick();
        let is_adjusting = is_adjusting || label::is_shown();
        let released = {
            let mut released = lock(&RELEASED);
            released.retain(|(p, since)| {
                since.elapsed() < WATCH_RELEASED && !lock(&PINS).iter().any(|o| o.window.id == p.id)
            });
            released.clone()
        };
        for (p, _) in released.iter().filter(|(p, _)| exists(p)) {
            release(p.id as HWND);
        }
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
                keep_opacity(p);
                fade(id, is_adjusting);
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
            if let Some(own) = p.window.own {
                restore_opacity(p.window.id as HWND, &own);
            }
            forget(p.window.id);
            return;
        }
        change(p.window.id, |now| now.losses = p.losses);
        put(p.window.id as HWND, HWND_TOPMOST);
    }

    /// Before LoopWin quits.
    pub fn stop(&mut self) {
        label::hide();
        let pins = all();
        in_order(pins.iter().map(|p| p.window).collect()).iter().for_each(give_back);
        {
            let _drawing = lock(&DRAWING);
            lock(&PINS).clear();
            for p in &pins {
                mark::remove(p.window.id);
                frost::remove(p.window.id);
            }
        }
        save();
    }
}

/// Some apps set their style anew, for example after a full-screen video. If one insists, it stays opaque.
fn keep_opacity(mut p: Pin) {
    let (id, window) = (p.window.id, p.window.id as HWND);
    let Some(own) = p.window.own.filter(|_| p.opacity < 100 && !is_layered(window) && !hangs(window)) else { return };
    if p.opacity_losses.again(stash::now()) && let_through(window, &own, p.shown) {
        change(id, |now| now.opacity_losses = p.opacity_losses);
    } else {
        change(id, Pin::make_solid);
        save();
    }
}

/// Brings a transparent window closer to how it should be now: solid while it is in use, if the person wants that. Not
/// while they set how transparent it is, since they have to see that.
fn fade(id: WindowId, is_adjusting: bool) {
    let Some(p) = all().into_iter().find(|p| p.window.id == id && p.opacity < 100) else { return };
    let window = id as HWND;
    let is_solid = !is_adjusting && shared::settings().pin_solid_in_use && win::is_used(window);
    let wanted = if is_solid { 100 } else { p.opacity };
    let shown = wanted.clamp(p.shown.saturating_sub(FADE_BY), p.shown.saturating_add(FADE_BY));
    let Some(own) = p.window.own.filter(|_| shown != p.shown && !hangs(window)) else { return };
    if let_through(window, &own, shown) {
        change(id, |p| p.shown = shown);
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
    let settings = shared::settings();
    let is_frosted = p.opacity < 100 && settings.pin_frosted && frost::is_possible();
    if !is_frosted {
        frost::remove(id);
    }
    if stash::contains(window) {
        // That one has a border of its own, and waits partly out of sight
        return frost::remove(id);
    }
    let screen = win::screen_of(window).filter(|s| win::is_ordinary(window) && !win::covers(window, s));
    let Some(screen) = screen.filter(|_| is_frosted || settings.pin_border > 0.0) else {
        frost::remove(id);
        return mark::remove(id);
    };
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
    if is_frosted {
        let radius = if maximized { 0.0 } else { win::corner_radius(window) };
        frost::show(id, &frame, radius, frost::Look::new(settings.frost / 100.0, p.color, screen.scale));
    }
    if settings.pin_border <= 0.0 {
        return mark::remove(id);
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
