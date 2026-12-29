//! Moves windows on a thread of its own, so an app that is slow to respond can't freeze the menu.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use loopwin_core::action::{Action, Direction::*};
use loopwin_core::drag;
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{Placement, WindowId};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HWND, LPARAM, POINT, RECT, SetLastError};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::motion::{between, ease};
use crate::shared::{self, lock};
use crate::win;

pub struct Job {
    pub window: WindowId,
    pub before: Placement,
    pub action: Action,
    pub frame: Option<Rect>,
    pub screen: Screen,
    /// The usable area, with the gap at the screen edges taken off.
    pub bounds: Rect,
    /// For undo and original position.
    pub returns_to: Option<Placement>,
    pub focus: bool,
}

enum Task {
    Place(Box<Job>),
    /// Gives a dragged window this size, under the pointer.
    Resize {
        window: WindowId,
        size: (f64, f64),
        pointer: (f64, f64),
    },
}

/// A window that takes longer than this for one step can't glide.
const SLOW: Duration = Duration::from_millis(80);
/// The most that a glide goes on in one step, in seconds.
const LONGEST_STEP: f64 = 0.03;
/// Starts gently. The curves of the preview cover half of the way in the first few frames, which looks like a jump.
const GLIDE: [f64; 4] = [0.4, 0.0, 0.2, 1.0];
/// How much of the window stays beyond the pointer when a drag makes it smaller, at 100% scale.
const GRIP: f64 = 60.0;

/// Counts the frames of an animation.
struct Clock {
    duration: f64,
    passed: f64,
    last: Instant,
}

impl Clock {
    fn new(duration: f64) -> Self {
        Self { duration, passed: 0.0, last: Instant::now() }
    }

    /// Waits for the next frame and returns how far it is, from 0 to 1. `None` at the end, or when something else waits.
    fn next_frame(&mut self) -> Option<f64> {
        win::wait_for_next_frame();
        // After a hitch it goes on from where it was, instead of jumping ahead
        self.passed += self.last.elapsed().as_secs_f64().min(LONGEST_STEP) * 1000.0;
        self.last = Instant::now();
        let hurry = HURRY.load(Ordering::Acquire) || UNFINISHED.load(Ordering::Acquire) > 1;
        (self.passed < self.duration && !hurry).then(|| ease(self.passed / self.duration, GLIDE))
    }
}

/// How many tasks aren't done yet.
static UNFINISHED: AtomicUsize = AtomicUsize::new(0);
/// Asks a gliding window to go to its place at once.
static HURRY: AtomicBool = AtomicBool::new(false);

static TASKS: LazyLock<Mutex<Sender<Task>>> = LazyLock::new(|| {
    let (sender, receiver) = channel::<Task>();
    std::thread::Builder::new()
        .name("mover".into())
        .spawn(move || {
            for task in receiver {
                match task {
                    Task::Place(job) if run(&job) => shared::count(job.action.direction),
                    Task::Place(_) => {}
                    Task::Resize { window, size, pointer } => resize(window as HWND, size, pointer),
                }
                UNFINISHED.fetch_sub(1, Ordering::AcqRel);
            }
        })
        .expect("could not start a thread");
    Mutex::new(sender)
});

pub fn submit(job: Job) {
    send(Task::Place(Box::new(job)));
}

/// Gives a window that is being dragged another size, and keeps it under the pointer.
pub fn resize_dragged(window: HWND, size: (f64, f64), pointer: (f64, f64)) {
    send(Task::Resize { window: window as WindowId, size, pointer });
}

fn send(task: Task) {
    UNFINISHED.fetch_add(1, Ordering::AcqRel);
    let _ = lock(&TASKS).send(task);
}

/// Lets windows that are still on their way arrive, so nothing is measured halfway. Doesn't wait long for slow apps.
pub fn settle() {
    let started = Instant::now();
    HURRY.store(true, Ordering::Release);
    while UNFINISHED.load(Ordering::Acquire) > 0 && started.elapsed() < Duration::from_millis(150) {
        std::thread::sleep(Duration::from_millis(2));
    }
    HURRY.store(false, Ordering::Release);
}

/// Brings a window to the front.
pub fn focus(window: HWND) {
    // SAFETY: the pointer and size describe `nothing`, and a stale window handle only makes the calls fail
    unsafe {
        // Windows only lets the program that received the last input do this, so send some that does nothing
        let nothing = INPUT { r#type: INPUT_MOUSE, ..std::mem::zeroed() };
        SendInput(1, &nothing, size_of::<INPUT>() as i32);
        SetForegroundWindow(window);
    }
}

/// Returns whether it worked.
fn run(job: &Job) -> bool {
    let window = job.window as HWND;
    // SAFETY: a stale window handle only makes these calls fail
    unsafe {
        if IsWindow(window) == 0 {
            return false;
        }
        match job.action.direction {
            Minimize => {
                ShowWindowAsync(window, SW_MINIMIZE);
                return true;
            }
            Close => {
                PostMessageW(window, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
                return true;
            }
            MinimizeOthers => {
                for other in win::ordinary_windows().into_iter().filter(|&w| w != window) {
                    ShowWindowAsync(other, SW_MINIMIZE);
                }
                return true;
            }
            _ => {}
        }
        if IsHungAppWindow(window) != 0 {
            shared::notify("That window isn't responding, so it couldn't be moved.");
            return false;
        }
        SetLastError(0);
    }
    if job.focus {
        // First, so that it glides in front of the others
        focus(window);
    }

    // With no gaps, a real maximize is better, since Windows then hides the borders and rounded corners
    let maximize = match job.returns_to {
        Some(p) => p.maximized,
        None if job.action.direction.switches_screen() => job.before.maximized,
        None => job.action.direction == Maximize && job.bounds == job.screen.work_area && can_maximize(window),
    };
    let moved = if maximize {
        let restored = job.returns_to.map_or(job.before.frame, |p| p.frame);
        show_maximized(window, restored, &job.screen)
    } else {
        match job.frame.map(|frame| glide(window, frame, job)) {
            Some(Some(frame)) => place(window, frame, &job.bounds),
            Some(None) => return false,
            None => false,
        }
    };
    // SAFETY: always safe to call
    if !moved && unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
        shared::notify("That window runs as administrator, so LoopWin can only move it if it does too.");
        return false;
    }
    shared::history().add(job.window, job.before, &job.action, win::placement(window));
    moved
}

/// Moves a window to its place in small steps, and returns where it should end up.
///
/// Returns `None` if a person took hold of the window meanwhile. Whatever goes wrong otherwise is left to [`place`].
fn glide(window: HWND, to: Rect, job: &Job) -> Option<Rect> {
    let settings = shared::settings();
    let duration = settings.animation.glide();
    // Windows has its own animation for maximized windows. On a screen with another scale, apps resize themselves.
    let same_scale = win::screen_of(window).is_some_and(|s| s.scale == job.screen.scale);
    // SAFETY: a stale handle gives zero
    let special = unsafe { IsZoomed(window) != 0 || IsIconic(window) != 0 };
    if !settings.glide || duration == 0.0 || !same_scale || special {
        return Some(to);
    }
    // Measured once, since the visible part is reported a little late while a window moves
    let border = win::invisible_border(window);
    let from = win::from_rect(win::visible_rect(window));
    let to = at_least_smallest_size(window, to, &job.bounds, border);
    if from.is_close_to(&to, 1.0) {
        return Some(to);
    }

    let mut clock = Clock::new(duration);
    let mut was_free = false;
    while let Some(t) = clock.next_frame() {
        // The drag that led here may not be quite over yet
        match is_held(window) {
            true if was_free => return None,
            held => was_free |= !held,
        }
        if !set_outer(window, between(&from, &to, t), border) || clock.last.elapsed() > SLOW {
            break;
        }
    }
    set_outer(window, to, border);
    win::wait_for_next_frame();
    Some(to)
}

/// Whether a person is dragging the window right now.
fn is_held(window: HWND) -> bool {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: `info` outlives the call, and a stale handle only makes it fail
    unsafe {
        let thread = GetWindowThreadProcessId(window, std::ptr::null_mut());
        GetGUIThreadInfo(thread, &mut info) != 0 && info.flags & GUI_INMOVESIZE != 0 && info.hwndMoveSize == window
    }
}

/// Asks the app how small the window can get, so it doesn't stick out of the screen on the way.
fn at_least_smallest_size(window: HWND, to: Rect, bounds: &Rect, [left, top, right, bottom]: [i32; 4]) -> Rect {
    if to.intersection(bounds) != to {
        return to;
    }
    let mut info = MINMAXINFO::default();
    let mut answer = 0;
    // SAFETY: Windows copies `info` to the app and back, and both pointers outlive the call
    let answered = unsafe {
        info.ptMinTrackSize = POINT { x: GetSystemMetrics(SM_CXMINTRACK), y: GetSystemMetrics(SM_CYMINTRACK) };
        info.ptMaxTrackSize = POINT { x: GetSystemMetrics(SM_CXMAXTRACK), y: GetSystemMetrics(SM_CYMAXTRACK) };
        info.ptMaxSize = info.ptMaxTrackSize;
        SendMessageTimeoutW(window, WM_GETMINMAXINFO, 0, (&raw mut info) as LPARAM, SMTO_ABORTIFHUNG, 50, &mut answer)
    };
    if answered == 0 {
        return to;
    }
    let smallest = info.ptMinTrackSize;
    let (w, h) = (f64::from(smallest.x - left - right), f64::from(smallest.y - top - bottom));
    Rect { w: to.w.max(w), h: to.h.max(h), ..to }.push_inside(bounds)
}

fn resize(window: HWND, size: (f64, f64), pointer: (f64, f64)) {
    // SAFETY: safe with any value
    if unsafe { IsHungAppWindow(window) } != 0 {
        return;
    }
    let now = win::from_rect(win::visible_rect(window));
    let wanted = drag::with_size(now, size, pointer);
    if wanted.is_close_to(&now, 1.0) {
        return;
    }
    let border = win::invisible_border(window);
    let settings = shared::settings();
    let duration = if settings.glide { settings.animation.glide() } else { 0.0 };
    let mut clock = Clock::new(duration);
    if win::is_drag_button_held() {
        // Windows keeps putting the window where the pointer took hold of it, so a place set here would make it jump
        // back and forth. Only its size changes, and it stays big enough to reach the pointer.
        let room = GRIP * win::screen_of(window).map_or(1.0, |s| s.scale);
        let wanted = drag::size_while_dragged(now, size, pointer, room);
        while let Some(t) = clock.next_frame() {
            let step = |from: f64, to: f64| from + (to - from) * t;
            // Letting go leads to another call, for the rest of the way
            if !win::is_drag_button_held() {
                return;
            }
            if !set_size(window, (step(now.w, wanted.0), step(now.h, wanted.1)), border) || clock.last.elapsed() > SLOW
            {
                break;
            }
        }
        if win::is_drag_button_held() {
            set_size(window, wanted, border);
        }
        return;
    }
    // It was let go, so nobody else moves it now
    while let Some(t) = clock.next_frame() {
        if win::is_drag_button_held() && is_held(window) {
            return;
        }
        if !set_outer(window, between(&now, &wanted, t), border) || clock.last.elapsed() > SLOW {
            break;
        }
    }
    set_outer(window, wanted, border);
}

/// Changes the size of the visible part of a window, and leaves its place alone.
fn set_size(window: HWND, (w, h): (f64, f64), [left, top, right, bottom]: [i32; 4]) -> bool {
    let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    let (w, h) = (w.round() as i32 + left + right, h.round() as i32 + top + bottom);
    // SAFETY: a stale window handle only makes this fail
    unsafe { SetWindowPos(window, std::ptr::null_mut(), 0, 0, w, h, flags) != 0 }
}

fn can_maximize(window: HWND) -> bool {
    // SAFETY: a stale handle gives zero
    unsafe { GetWindowLongW(window, GWL_STYLE) as u32 & WS_MAXIMIZEBOX != 0 }
}

/// Puts the visible part of a window exactly at `frame`.
fn place(window: HWND, frame: Rect, bounds: &Rect) -> bool {
    // SAFETY: a stale window handle only makes these calls fail
    unsafe {
        if IsZoomed(window) != 0 || IsIconic(window) != 0 {
            restore_at(window, frame);
        }
        // Moving to a screen with another scale makes the app resize itself, so check and correct once
        for _ in 0..2 {
            if !set_outer(window, frame, win::invisible_border(window)) {
                return false;
            }
            if win::placement(window).frame.is_close_to(&frame, 1.0) {
                return true;
            }
        }
    }
    // Some apps have a smallest size or resize in steps. Keep those on the screen.
    let actual = win::placement(window).frame;
    let inside = actual.push_inside(bounds);
    if frame.intersection(bounds) == frame && inside != actual {
        set_outer(window, inside, win::invisible_border(window));
    }
    true
}

fn set_outer(window: HWND, frame: Rect, [left, top, right, bottom]: [i32; 4]) -> bool {
    let (x, y) = (frame.x.round() as i32, frame.y.round() as i32);
    let (w, h) = (frame.right().round() as i32 - x, frame.bottom().round() as i32 - y);
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // SAFETY: a stale window handle only makes this fail
    unsafe {
        SetWindowPos(window, std::ptr::null_mut(), x - left, y - top, w + left + right, h + top + bottom, flags) != 0
    }
}

/// Un-maximizes straight into place, instead of flashing at the old size first.
fn restore_at(window: HWND, frame: Rect) {
    let (dx, dy) = win::screens()
        .iter()
        .find(|s| s.bounds.intersects(&frame))
        .map_or((0.0, 0.0), |s| (s.work_area.x - s.bounds.x, s.work_area.y - s.bounds.y));
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `p` outlives the calls
    unsafe {
        if GetWindowPlacement(window, &mut p) == 0 {
            return;
        }
        p.flags = 0;
        p.showCmd = SW_RESTORE as u32;
        p.rcNormalPosition = RECT {
            left: (frame.x - dx) as i32,
            top: (frame.y - dy) as i32,
            right: (frame.right() - dx) as i32,
            bottom: (frame.bottom() - dy) as i32,
        };
        if SetWindowPlacement(window, &p) == 0 {
            ShowWindow(window, SW_RESTORE);
        }
    }
}

fn show_maximized(window: HWND, restored: Rect, screen: &Screen) -> bool {
    let already_there = win::screen_of(window).is_some_and(|s| s.id == screen.id);
    if win::is_maximized(window) && already_there {
        return true;
    }
    // A window maximizes on the screen it is on
    let start = if restored.intersects(&screen.work_area) { restored } else { restored.centered_in(&screen.work_area) };
    if !already_there && !place(window, start, &screen.work_area) {
        return false;
    }
    // SAFETY: a stale window handle only makes these calls fail
    unsafe {
        ShowWindow(window, SW_MAXIMIZE);
        IsZoomed(window) != 0
    }
}
