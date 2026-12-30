//! Moves windows on a thread of its own, so an app that is slow to respond can't freeze the menu.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use loopwin_core::action::{Action, Direction::*};
use loopwin_core::drag;
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{Placement, WindowId};
use loopwin_core::stash::Stashed;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HWND, LPARAM, POINT, RECT, SetLastError};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::motion::{between, ease};
use crate::shared::{self, lock};
use crate::{cover, mark, pin, stash, win};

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

/// Takes a window behind a screen edge, or out of there.
pub struct Slide {
    pub window: WindowId,
    pub to: Rect,
    /// Whether that hides it, so that it should also leave the way for other windows.
    pub hides: bool,
    /// Set if another screen is behind that edge. Then a picture of the window slides instead.
    pub shared_edge: bool,
    /// Where it seems to be while only its strip can be seen.
    pub hidden: Rect,
    /// The usable part of the screen it is stashed on, and the scale of that.
    pub area: Rect,
    pub scale: f64,
    /// Where its border may show, if not everywhere.
    pub limit: Option<Rect>,
}

impl Slide {
    /// Shows where the window is, unless it isn't stashed any more.
    fn mark(&self, frame: &Rect, style: mark::Style) {
        if stash::contains(self.window as HWND) {
            mark::show(self.window, frame, self.limit.as_ref(), style);
        }
    }

    /// Takes a stashed window to where it should be now.
    pub fn to_place(w: &Stashed) -> Self {
        Self {
            window: w.id,
            to: w.place(),
            hides: !w.is_out,
            shared_edge: w.waits_at.is_some(),
            hidden: w.hidden,
            area: w.screen.work_area,
            scale: w.screen.scale,
            limit: mark::limit(w),
        }
    }
}

enum Task {
    Slide(Vec<Slide>),
    Place(Box<Job>),
    /// Gives a dragged window this size, under the pointer. The border is the invisible one around it.
    Resize {
        window: WindowId,
        size: (f64, f64),
        border: [i32; 4],
    },
}

/// A window that takes longer than this for one step can't glide.
const SLOW: Duration = Duration::from_millis(80);
/// The most that a glide goes on in one step, in seconds.
const LONGEST_STEP: f64 = 0.03;
/// Starts gently. The curves of the preview cover half of the way in the first few frames, which looks like a jump.
const GLIDE: [f64; 4] = [0.4, 0.0, 0.2, 1.0];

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
                    Task::Slide(slides) => slide_all(&slides),
                    Task::Resize { window, size, border } => resize(window as HWND, size, border),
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
pub fn resize_dragged(window: HWND, size: (f64, f64), border: [i32; 4]) {
    send(Task::Resize { window: window as WindowId, size, border });
}

/// Moves several windows at the same time.
pub fn slide(slides: Vec<Slide>) {
    send(Task::Slide(slides));
}

pub fn is_idle() -> bool {
    UNFINISHED.load(Ordering::Acquire) == 0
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

/// Windows only lets the program that received the last input change which window is in front, so this sends some that
/// does nothing.
pub fn act_as_in_use() {
    // SAFETY: the pointer and size describe `nothing`
    unsafe {
        let nothing = INPUT { r#type: INPUT_MOUSE, ..std::mem::zeroed() };
        SendInput(1, &nothing, size_of::<INPUT>() as i32);
    }
}

/// Brings a window to the front.
pub fn focus(window: HWND) {
    act_as_in_use();
    // SAFETY: a stale window handle only makes this fail
    unsafe { SetForegroundWindow(window) };
}

/// Brings a window in front of the others, without the keyboard.
pub fn raise(window: HWND) {
    raise_with(window, SWP_ASYNCWINDOWPOS);
}

fn raise_with(window: HWND, more: SET_WINDOW_POS_FLAGS) {
    // SAFETY: a stale window handle only makes these calls fail
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | more;
        // Windows ignores a plain request to go to the front from a program that isn't in use
        let was_on_top = win::is_on_top(window);
        for place in if was_on_top { &[HWND_TOPMOST][..] } else { &[HWND_TOPMOST, HWND_NOTOPMOST] } {
            SetWindowPos(window, *place, 0, 0, 0, 0, flags);
        }
        if !was_on_top {
            pin::watch_released(window);
        }
    }
}

/// Whether Windows lets LoopWin move a window. Tries it without a change.
pub fn may_move(window: HWND) -> bool {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: a stale window handle only makes this fail
    unsafe {
        SetLastError(0);
        SetWindowPos(window, std::ptr::null_mut(), 0, 0, 0, 0, flags) != 0 || GetLastError() != ERROR_ACCESS_DENIED
    }
}

fn slide_all(slides: &[Slide]) {
    struct Moving<'a> {
        slide: &'a Slide,
        from: Rect,
        to: Rect,
        border: [i32; 4],
        style: mark::Style,
    }
    let settings = shared::settings();
    let mut moving = Vec::new();
    for s in slides {
        let window = s.window as HWND;
        // SAFETY: a stale window handle only makes these calls fail
        unsafe {
            if IsWindow(window) == 0 || IsHungAppWindow(window) != 0 || IsIconic(window) != 0 {
                continue;
            }
            if IsZoomed(window) != 0 {
                // Without switching to it, which would slide it out again
                restore_at(window, win::placement(window).frame, SW_SHOWNOACTIVATE);
            }
        }
        let border = win::invisible_border(window);
        let style = mark::Style::of(window, s.scale);
        let mut from = win::from_rect(win::visible_rect(window));
        if s.shared_edge {
            // From where it can be seen, which may be only a picture already
            from = cover::frame(s.window).unwrap_or(if from.intersects(&s.area) { from } else { s.hidden });
            if settings.glide {
                moving.push(Moving { slide: s, from, to: if s.hides { s.hidden } else { s.to }, border, style });
            }
            continue;
        }
        let scale = |screen: Option<Screen>| screen.map(|s| s.scale);
        if settings.glide && scale(win::screen_of(window)) == scale(win::screen_showing(&s.to)) {
            moving.push(Moving { slide: s, from, to: s.to, border, style });
        }
    }
    // Behind the window itself at first. By the next frame it shows the same, so nobody sees the window leave.
    let mut leaving = false;
    for m in moving.iter().filter(|m| m.slide.hides && !is_held(m.slide.window as HWND)) {
        if m.slide.shared_edge {
            cover::show(m.slide.window, m.from, m.slide.area);
            leaving = true;
        }
    }
    if leaving {
        win::wait_for_next_frame();
        for m in moving.iter().filter(|m| m.slide.hides && m.slide.shared_edge) {
            let window = m.slide.window as HWND;
            if !is_held(window) {
                place(window, m.slide.to, &m.slide.to);
            }
        }
    }
    // The window itself slides out from under its strip
    slides.iter().filter(|s| !s.hides && !s.shared_edge).for_each(|s| cover::remove(s.window));
    let mut clock = Clock::new(settings.animation.glide());
    while !moving.is_empty()
        && let Some(t) = clock.next_frame()
    {
        moving.retain(|m| {
            let (window, now) = (m.slide.window as HWND, between(&m.from, &m.to, t));
            // Someone took hold of it
            if is_held(window) {
                mark::remove(m.slide.window);
                return false;
            }
            let goes_on = m.slide.shared_edge || set_outer(window, now, m.border);
            if m.slide.shared_edge {
                cover::show(m.slide.window, now, m.slide.area);
            }
            m.slide.mark(&now, m.style);
            mark::attach(m.slide.window);
            goes_on
        });
        if clock.last.elapsed() > SLOW {
            break;
        }
    }
    let mut arrived = Vec::new();
    for s in slides {
        let window = s.window as HWND;
        // SAFETY: safe with any value
        if is_held(window) || unsafe { IsHungAppWindow(window) } != 0 {
            if is_held(window) {
                mark::remove(s.window);
                arrived.push(s.window);
            }
            continue;
        }
        place(window, s.to, &s.to);
        let style = mark::Style::of(window, s.scale);
        // It may have been closed or brought back meanwhile
        if s.hides && stash::contains(window) {
            mark::rest(s.window, s.hidden, s.area, style);
        } else {
            s.mark(&win::placement(window).frame, style);
            mark::attach(s.window);
            arrived.push(s.window);
        }
        // Going to the back would end that it is always on top
        // SAFETY: a stale window handle only makes these calls fail
        unsafe {
            if s.hides && !win::is_on_top(window) {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                SetWindowPos(window, HWND_BOTTOM, 0, 0, 0, 0, flags);
            }
        }
    }
    if arrived.iter().any(|&id| cover::frame(id).is_some()) {
        // The window itself is there now
        win::wait_for_next_frame();
        arrived.into_iter().for_each(cover::remove);
    }
}

/// Puts windows in front of all others, the last one first, and switches to that one.
pub fn to_front(windows: &[HWND]) {
    // SAFETY: safe with any value
    let can_come = |&&w: &&HWND| unsafe { IsHungAppWindow(w) == 0 && IsIconic(w) == 0 };
    let windows: Vec<HWND> = windows.iter().filter(can_come).copied().collect();
    // One after the other, so that they end up in this order
    windows.iter().for_each(|&w| raise_with(w, 0));
    if let Some(&last) = windows.last() {
        focus(last);
    }
}

/// Switches back to the window that was in use, in case another came in front of it.
pub fn keep_in_front(window: HWND) {
    if !window.is_null() && win::front_window() != window && win::is_ordinary(window) {
        focus(window);
    }
}

/// Puts a window somewhere at once, without waiting for an app that hangs. One that is minimized stays so.
pub fn put_back(window: HWND, to: Placement) {
    // SAFETY: a stale window handle only makes these calls fail, and `p` outlives them
    unsafe {
        let hangs = IsHungAppWindow(window) != 0;
        let (minimized, visible) = (IsIconic(window) != 0, IsWindowVisible(window) != 0);
        if minimized || !visible || to.maximized {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(window, &mut p) == 0 {
                return;
            }
            p.rcNormalPosition = relative_to_work_area(&to.frame);
            p.flags = if hangs { WPF_ASYNCWINDOWPLACEMENT } else { 0 };
            if minimized && to.maximized {
                p.flags |= WPF_RESTORETOMAXIMIZED;
            }
            p.showCmd = match (visible, minimized) {
                (false, _) => SW_HIDE,
                (_, true) => SW_SHOWMINNOACTIVE,
                _ => SW_SHOWMAXIMIZED,
            } as u32;
            if SetWindowPlacement(window, &p) == 0 {
                ShowWindowAsync(window, p.showCmd as i32);
            }
        } else if hangs {
            let [left, top, right, bottom] = win::invisible_border(window);
            let (x, y) = (to.frame.x as i32 - left, to.frame.y as i32 - top);
            let (w, h) = (to.frame.w as i32 + left + right, to.frame.h as i32 + top + bottom);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
            SetWindowPos(window, std::ptr::null_mut(), x, y, w, h, flags);
        } else {
            place(window, to.frame, &to.frame);
        }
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
                for other in win::ordinary_windows().into_iter().filter(|&w| w != window && !stash::contains(w)) {
                    ShowWindowAsync(other, SW_MINIMIZE);
                }
                return true;
            }
            _ => {}
        }
        if IsHungAppWindow(window) != 0 {
            shared::notify(loopwin_core::text::t("notice.not-responding"));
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
        shared::notify(loopwin_core::text::t("notice.administrator"));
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
pub fn is_held(window: HWND) -> bool {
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

/// Gives a window that was snapped its old size back, under the pointer.
///
/// While Windows drags a window, it sets its own place and its own size with every move of the mouse. Whatever is set
/// from outside flips back at once. So this ends that drag, moves the window itself for a moment, and then lets
/// Windows take hold of it again, now with the new size.
fn resize(window: HWND, size: (f64, f64), border: [i32; 4]) {
    // SAFETY: safe with any value
    if unsafe { IsHungAppWindow(window) } != 0 {
        return;
    }
    let mut dragged = win::is_drag_button_held() && is_held(window);
    let (mut now, mut start) = (visible_part(window, border), grip());
    if dragged {
        (now, start) = caught_up(window, border);
        if !is_held(window) {
            // Let go meanwhile
            dragged = false;
            (now, start) = (visible_part(window, border), grip());
        } else if !let_go(window) {
            // The size comes back once the person lets go
            return;
        }
    }
    if dragged {
        // Windows takes the end of a drag as a change of mind, and puts the window back to where the drag began
        set_outer(window, now, border);
    }
    let wanted = drag::with_size(now, size, start);
    let mut pointer = if dragged { grip() } else { start };
    let at_pointer =
        |frame: Rect, (x, y): (f64, f64)| Rect { x: frame.x + x - start.0, y: frame.y + y - start.1, ..frame };
    if !wanted.is_close_to(&now, 1.0) {
        let settings = shared::settings();
        let mut clock = Clock::new(if settings.glide { settings.animation.glide() } else { 0.0 });
        let mut held = dragged;
        // Follows the pointer until the button goes up
        let mut under_pointer = |frame: Rect| {
            held = held && win::is_drag_button_held();
            if held {
                pointer = grip();
            }
            at_pointer(frame, pointer)
        };
        while let Some(t) = clock.next_frame() {
            if !dragged && is_held(window) {
                return;
            }
            if !set_outer(window, under_pointer(between(&now, &wanted, t)), border) || clock.last.elapsed() > SLOW {
                break;
            }
        }
        set_outer(window, under_pointer(wanted), border);
    }
    if dragged && win::is_drag_button_held() {
        // Windows goes on from where the pointer is then, so the window has to be there too
        for _ in 0..5 {
            if grip() == pointer {
                break;
            }
            pointer = grip();
            set_outer(window, at_pointer(wanted, pointer), border);
        }
        take_hold(window);
    }
}

/// Where a dragged window is, and the pointer position that belongs to it.
///
/// The window follows the pointer a little late, so this waits for a moment in which the pointer rests. If there is
/// none, the difference is only what the pointer moves in about a millisecond.
fn caught_up(window: HWND, border: [i32; 4]) -> (Rect, (f64, f64)) {
    const REST: Duration = Duration::from_millis(5);
    const PATIENCE: Duration = Duration::from_millis(40);
    let started = Instant::now();
    let (mut pointer, mut since) = (grip(), started);
    loop {
        std::thread::sleep(Duration::from_millis(1));
        let now = visible_part(window, border);
        let next = grip();
        if (next == pointer && since.elapsed() >= REST) || started.elapsed() > PATIENCE || !is_held(window) {
            return (now, pointer);
        }
        if next != pointer {
            (pointer, since) = (next, Instant::now());
        }
    }
}

fn grip() -> (f64, f64) {
    let (x, y) = win::cursor_position();
    (x as f64, y as f64)
}

/// The visible part of a window, from a border that was measured while it stood still.
fn visible_part(window: HWND, [left, top, right, bottom]: [i32; 4]) -> Rect {
    win::from_rect(win::window_rect(window)).inset(left as f64, top as f64, right as f64, bottom as f64)
}

/// Ends the drag that Windows does, though the button is still down. Returns whether that worked.
fn let_go(window: HWND) -> bool {
    const PATIENCE: Duration = Duration::from_millis(100);
    let started = Instant::now();
    let mut answer = 0;
    // SAFETY: the pointer outlives the call
    unsafe {
        SendMessageTimeoutW(window, WM_CANCELMODE, 0, 0, SMTO_ABORTIFHUNG, PATIENCE.as_millis() as u32, &mut answer);
    }
    while is_held(window) {
        if started.elapsed() > PATIENCE {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// Lets Windows drag the window again, from where the pointer is now.
fn take_hold(window: HWND) {
    let (x, y) = win::cursor_position();
    let place = (y << 16) | (x & 0xFFFF);
    // SAFETY: a stale window handle only makes these calls fail
    unsafe {
        PostMessageW(window, WM_NCLBUTTONDOWN, HTCAPTION as usize, place as LPARAM);
        // If the button went up meanwhile, the window would stick to the pointer
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(60) {
            std::thread::sleep(Duration::from_millis(3));
            if !win::is_drag_button_held() {
                std::thread::sleep(Duration::from_millis(30));
                if is_held(window) && !win::is_drag_button_held() {
                    PostMessageW(window, WM_CANCELMODE, 0, 0);
                }
                return;
            }
            if is_held(window) {
                return;
            }
        }
    }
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
            restore_at(window, frame, SW_RESTORE);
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

/// What Windows wants for the usual place of a window.
fn relative_to_work_area(frame: &Rect) -> RECT {
    let (dx, dy) = win::screens()
        .iter()
        .find(|s| s.bounds.intersects(frame))
        .map_or((0.0, 0.0), |s| (s.work_area.x - s.bounds.x, s.work_area.y - s.bounds.y));
    RECT {
        left: (frame.x - dx) as i32,
        top: (frame.y - dy) as i32,
        right: (frame.right() - dx) as i32,
        bottom: (frame.bottom() - dy) as i32,
    }
}

/// Un-maximizes straight into place, instead of flashing at the old size first.
fn restore_at(window: HWND, frame: Rect, how: SHOW_WINDOW_CMD) {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `p` outlives the calls
    unsafe {
        if GetWindowPlacement(window, &mut p) == 0 {
            return;
        }
        p.flags = 0;
        p.showCmd = how as u32;
        p.rcNormalPosition = relative_to_work_area(&frame);
        if SetWindowPlacement(window, &p) == 0 {
            ShowWindow(window, how);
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
