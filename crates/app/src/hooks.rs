//! Listens to the keyboard and mouse everywhere, and passes what happens to [`Machine`].
//!
//! Low-level hooks hold up every key press and pointer movement until they return, so they run on their own thread and
//! only do quick work. Nothing that is typed is kept or logged.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};

use loopwin_core::input::{Event, Machine, RecordWhat};
use loopwin_core::keys::{Chord, Key};
use loopwin_core::session::MENU_RADIUS;
use loopwin_core::settings::Keybind;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::shared::{self, WM_DRAG_END, WM_DRAG_START, WM_INPUT_EVENTS, WM_SWITCHED, lock};
use crate::{hid, win};

const WM_UPDATE_HOOKS: u32 = WM_APP + 1;
const WM_REINSTALL: u32 = WM_APP + 2;
/// Asks for a click or press of the button in `wparam`. `lparam` is 1 if a person still holds it.
///
/// Windows handles one mouse event at a time. Sending one while a hook still looks at another stalls the pointer for a
/// third of a second, and then lets the other one through too. So these are sent once the hook has returned.
const WM_PRESS_BUTTON: u32 = WM_APP + 3;
const WM_PRESS_UNUSED_KEY: u32 = WM_APP + 4;
/// Marks input made by this app, so it isn't taken for a person's.
const OUR_INPUT: usize = 0x4C4F_4F50;
/// A key code that no keyboard has and Windows ignores.
const UNUSED_KEY: u16 = 0xE8;
/// Windows reports a left Ctrl that nobody pressed along with AltGr. This scan code tells it apart.
const ALTGR_CTRL: u32 = 0x21D;
/// How far the pointer may go on past the edge of the screen, in pixels.
const OVERSHOOT: f64 = 120.0;

static MACHINE: LazyLock<Mutex<Machine>> = LazyLock::new(Mutex::default);
static QUEUE: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
static POINTER: Mutex<Pointer> = Mutex::new(Pointer { origin: (0, 0), last: (0.0, 0.0), past_edge: (0.0, 0.0) });

struct Pointer {
    /// Where the menu was opened, or where the button that may open it was pressed.
    origin: (i32, i32),
    /// Where the pointer would be if screens had no edges.
    last: (f64, f64),
    /// How much of that is past the edge.
    past_edge: (f64, f64),
}

fn now() -> u64 {
    // SAFETY: always safe to call
    unsafe { GetTickCount64() }
}

fn is_held(key: Key) -> bool {
    // SAFETY: always safe to call
    key.logitech_control().is_some() || unsafe { GetAsyncKeyState(key.0 as i32) } < 0
}

pub fn pointer_origin() -> (i32, i32) {
    lock(&POINTER).origin
}

/// Runs something on the machine, then passes on the events it produced.
fn with_machine<R>(work: impl FnOnce(&mut Machine) -> R) -> R {
    let (result, events) = {
        let mut machine = lock(&MACHINE);
        let mouse_before = machine.needs_mouse();
        let recording_before = machine.is_recording();
        let deadline_before = machine.deadline();
        let result = work(&mut machine);
        if machine.needs_mouse() != mouse_before || machine.deadline() != deadline_before {
            post_to_hook_thread(WM_UPDATE_HOOKS);
        }
        if machine.is_recording() != recording_before {
            hid::set_recording(machine.is_recording());
        }
        (result, std::mem::take(&mut machine.events))
    };
    if events.is_empty() {
        return result;
    }

    let mut queue = lock(&QUEUE);
    for event in events {
        match event {
            Event::SuppressMenuKey => press_unused_key(),
            Event::SuppressMenuKeySoon => post_to_hook_thread(WM_PRESS_UNUSED_KEY),
            Event::Click(button) => post_about_button(button, false),
            Event::Press(button) => post_about_button(button, true),
            Event::Follow => {
                let origin = win::cursor_position();
                let last = (origin.0 as f64, origin.1 as f64);
                *lock(&POINTER) = Pointer { origin, last, past_edge: (0.0, 0.0) };
                let scale = win::screen_at(origin.0, origin.1).map_or(1.0, |s| s.scale);
                lock(&MACHINE).side_distance = (MENU_RADIUS - shared::settings().menu_thickness) * scale;
            }
            // Only the latest position matters
            Event::Pointer { .. } if matches!(queue.back(), Some(Event::Pointer { .. })) => {
                *queue.back_mut().unwrap() = event;
            }
            _ => queue.push_back(event),
        }
    }
    drop(queue);
    shared::post(WM_INPUT_EVENTS);
    result
}

pub fn take_events() -> VecDeque<Event> {
    std::mem::take(&mut lock(&QUEUE))
}

/// Applies the current settings.
pub fn configure() {
    let settings = shared::settings();
    let triggers = shared::triggers(&settings);
    hid::set_wanted(triggers.iter().flat_map(|t| t.chord.keys()).filter_map(Key::logitech_control).collect());
    with_machine(|m| {
        let chords = |list: &[Keybind]| -> Vec<Chord> { list.iter().map(|k| Chord::parse(&k.keys)).collect() };
        m.configure(triggers, chords(&settings.keybinds), chords(&settings.shortcuts), settings.shift_reverses_cycles);
        m.wait_ms = settings.button_wait_ms;
        // SAFETY: always safe to call
        m.twice_ms = unsafe { GetDoubleClickTime() } as u64;
    });
}

pub fn set_paused(paused: bool) {
    with_machine(|m| {
        m.reset();
        m.paused = paused;
    });
}

pub fn set_choose_distance(pixels: f64) {
    lock(&MACHINE).choose_distance = pixels;
}

pub fn abort() {
    with_machine(Machine::abort);
}

/// After unlocking or waking up. Windows may have dropped the hooks, and key releases may have been missed.
pub fn refresh() {
    with_machine(Machine::reset);
    post_to_hook_thread(WM_REINSTALL);
}

pub fn start_recording(what: RecordWhat) {
    with_machine(|m| m.start_recording(what));
}

pub fn stop_recording() {
    with_machine(Machine::stop_recording);
}

/// A button that Windows doesn't know about, read from the mouse by [`hid`].
pub fn hidden_button(key: Key, down: bool) {
    with_machine(|m| {
        if down {
            m.key_down(key, now(), is_held);
        } else {
            m.key_up(key, now());
        }
    });
}

/// Keeps Windows from opening the Start menu, or an app its menu bar, when Win or Alt is let go.
fn press_unused_key() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: UNUSED_KEY, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: OUR_INPUT },
        },
    };
    let inputs = [key(0), key(KEYEVENTF_KEYUP)];
    // SAFETY: the pointer, count and size describe `inputs`
    unsafe { SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32) };
}

/// Gives a click that was held back to the app under the pointer.
fn press_button(button: Key, steps: &[bool]) {
    let input = |&down: &bool| {
        let (press, release, data) = match button {
            Key::MIDDLE_BUTTON => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
            Key::BACK_BUTTON => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1),
            _ => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2),
        };
        let flags = if down { press } else { release };
        let mi = MOUSEINPUT { dx: 0, dy: 0, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: OUR_INPUT };
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
    };
    let inputs: Vec<INPUT> = steps.iter().map(input).collect();
    // SAFETY: the pointer, count and size describe `inputs`
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
}

fn post_to_hook_thread(message: u32) {
    post_with(message, 0, 0);
}

fn post_about_button(button: Key, held: bool) {
    post_with(WM_PRESS_BUTTON, button.0 as WPARAM, held as LPARAM);
}

fn post_with(message: u32, wparam: WPARAM, lparam: LPARAM) {
    let thread = HOOK_THREAD.load(Ordering::Acquire);
    if thread != 0 {
        // SAFETY: a stale thread id only makes this fail
        unsafe { PostThreadMessageW(thread, message, wparam, lparam) };
    }
}

pub fn start() {
    std::thread::Builder::new().name("hooks".into()).spawn(run).expect("could not start a thread");
}

fn run() {
    // SAFETY: plain Win32 calls on a thread that pumps messages for as long as the hooks are installed
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let mut message = MSG::default();
        // Creates the message queue, so nothing posted from here on is lost
        PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        HOOK_THREAD.store(GetCurrentThreadId(), Ordering::Release);

        let module = GetModuleHandleW(std::ptr::null());
        let install_keyboard = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0);
        let mut keyboard = install_keyboard();
        if keyboard.is_null() {
            shared::notify("Windows didn't let LoopWin listen to the keyboard. Try starting it again.");
        }
        let (first, last) = (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND);
        SetWinEventHook(first, last, std::ptr::null_mut(), Some(window_hook), 0, 0, WINEVENT_OUTOFCONTEXT);
        let front = EVENT_SYSTEM_FOREGROUND;
        SetWinEventHook(front, front, std::ptr::null_mut(), Some(window_hook), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut mouse: HHOOK = std::ptr::null_mut();
        let mut timer = 0;
        loop {
            let (needed, deadline) = {
                let machine = lock(&MACHINE);
                (machine.needs_mouse(), machine.deadline())
            };
            if timer != 0 {
                KillTimer(std::ptr::null_mut(), timer);
                timer = 0;
            }
            if let Some(at) = deadline {
                timer = SetTimer(std::ptr::null_mut(), 0, at.saturating_sub(now()) as u32, None);
            }
            if needed && mouse.is_null() {
                mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0);
            } else if !needed && !mouse.is_null() {
                UnhookWindowsHookEx(mouse);
                mouse = std::ptr::null_mut();
            }
            if GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) <= 0 {
                return;
            }
            if message.message == WM_TIMER {
                with_machine(|m| m.tick(now()));
            } else if message.message == WM_PRESS_BUTTON {
                let button = Key(message.wParam as u32);
                // It may have been let go meanwhile. Pressing it now would leave it held for good.
                let held = message.lParam == 1 && lock(&MACHINE).is_pressed(button);
                press_button(button, if held { &[true] } else { &[true, false] });
            } else if message.message == WM_PRESS_UNUSED_KEY {
                press_unused_key();
            } else if message.message == WM_REINSTALL {
                UnhookWindowsHookEx(keyboard);
                keyboard = install_keyboard();
                if !mouse.is_null() {
                    UnhookWindowsHookEx(mouse);
                    mouse = std::ptr::null_mut();
                }
            }
        }
    }
}

unsafe extern "system" fn window_hook(_: HWINEVENTHOOK, event: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW {
        let message = match event {
            EVENT_SYSTEM_MOVESIZESTART => WM_DRAG_START,
            EVENT_SYSTEM_MOVESIZEEND => WM_DRAG_END,
            _ => WM_SWITCHED,
        };
        shared::post_about(message, window as isize);
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows passes a valid pointer when the code is HC_ACTION
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo != OUR_INPUT && info.scanCode != ALTGR_CTRL {
            let key = Key(info.vkCode);
            let swallow = match wparam as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => with_machine(|m| m.key_down(key, now(), is_held)),
                WM_KEYUP | WM_SYSKEYUP => with_machine(|m| m.key_up(key, now())),
                _ => false,
            };
            if swallow {
                return 1;
            }
        }
    }
    // SAFETY: passes on what Windows gave us
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows passes a valid pointer when the code is HC_ACTION
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if info.dwExtraInfo != OUR_INPUT && on_mouse(wparam as u32, info) {
            return 1;
        }
    }
    // SAFETY: passes on what Windows gave us
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn on_mouse(message: u32, info: &MSLLHOOKSTRUCT) -> bool {
    let high_word = (info.mouseData >> 16) as u16;
    let side_button = if high_word == XBUTTON1 { Key::BACK_BUTTON } else { Key::FORWARD_BUTTON };
    let down = |key| with_machine(|m| m.mouse_down(key, now(), is_held));
    let up = |key| with_machine(|m| m.mouse_up(key, now()));
    match message {
        WM_MOUSEMOVE => {
            on_move(info.pt);
            false
        }
        WM_LBUTTONDOWN => down(Key::LEFT_BUTTON),
        WM_LBUTTONUP => up(Key::LEFT_BUTTON),
        WM_RBUTTONDOWN => down(Key::RIGHT_BUTTON),
        WM_RBUTTONUP => up(Key::RIGHT_BUTTON),
        WM_MBUTTONDOWN => down(Key::MIDDLE_BUTTON),
        WM_MBUTTONUP => up(Key::MIDDLE_BUTTON),
        WM_XBUTTONDOWN => down(side_button),
        WM_XBUTTONUP => up(side_button),
        WM_MOUSEWHEEL => with_machine(|m| m.wheel(high_word as i16 as i32, now())),
        _ => false,
    }
}

/// Follows the pointer past the edge of the screen, so every direction can be chosen with the menu in a corner.
fn on_move(to: POINT) {
    if !lock(&MACHINE).follows_pointer() {
        return;
    }
    let (dx, dy) = {
        let mut pointer = lock(&POINTER);
        let next = (to.x as f64 + pointer.past_edge.0, to.y as f64 + pointer.past_edge.1);
        let inside = win::nearest_on_screen(next);
        let limit = |past: f64| past.clamp(-OVERSHOOT, OVERSHOOT);
        pointer.past_edge = (limit(next.0 - inside.0), limit(next.1 - inside.1));
        let last = std::mem::replace(&mut pointer.last, next);
        (next.0 - last.0, next.1 - last.1)
    };
    with_machine(|m| m.pointer_moved(dx, dy, now()));
}
