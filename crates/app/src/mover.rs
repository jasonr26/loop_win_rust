//! Moves windows on a thread of its own, so an app that is slow to respond can't freeze the menu.

use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};

use loopwin_core::action::{Action, Direction::*};
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{Placement, WindowId};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HWND, RECT, SetLastError};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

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

static JOBS: LazyLock<Mutex<Sender<Job>>> = LazyLock::new(|| {
    let (sender, receiver) = channel::<Job>();
    std::thread::Builder::new()
        .name("mover".into())
        .spawn(move || {
            for job in receiver {
                if run(&job) {
                    shared::count(job.action.direction);
                }
            }
        })
        .expect("could not start a thread");
    Mutex::new(sender)
});

pub fn submit(job: Job) {
    let _ = lock(&JOBS).send(job);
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
        job.frame.is_some_and(|frame| place(window, frame, &job.bounds))
    };
    // SAFETY: always safe to call
    if !moved && unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
        shared::notify("That window runs as administrator, so LoopWin can only move it if it does too.");
        return false;
    }
    shared::history().add(job.window, job.before, &job.action, win::placement(window));
    if job.focus {
        focus(window);
    }
    moved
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
            if !set_outer(window, frame) {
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
        set_outer(window, inside);
    }
    true
}

fn set_outer(window: HWND, frame: Rect) -> bool {
    let [left, top, right, bottom] = win::invisible_border(window);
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
