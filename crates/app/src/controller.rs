//! The main thread: owns the hidden main window, the tray icon and the overlays, and runs each opening of the menu.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use loopwin_core::action::{Action, Direction, Direction::*};
use loopwin_core::command::Command;
use loopwin_core::drag::{Drag, edge_action};
use loopwin_core::geometry::Rect;
use loopwin_core::input::{Event, TriggerKind};
use loopwin_core::session::{History, MIDDLE_SLOT, Session, nearest, slot_at};
use loopwin_core::settings::{Settings, Target};
use loopwin_core::stash::Edge;
use loopwin_core::text::t;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::mark;
use crate::motion::Look;
use crate::mover::{self, Job};
use crate::overlay::Overlay;
use crate::paint::Icon;
use crate::shared::{
    self, BUSY, MENU_OPEN, PAUSED, WM_DRAG_END, WM_DRAG_START, WM_INPUT_EVENTS, WM_NOTICE, WM_OPEN_SETTINGS,
    WM_QUIT_APP, WM_REFRESH, WM_SWITCHED, WM_TRAY,
};
use crate::stash::{self, Keeper};
use crate::tray::{Choice, Tray};
use crate::win::{self, wide};
use crate::{accent, command, hid, hooks, label, pin, startup, ui, updates};

/// How far below the pointer a label stays clear of the ring, at 100% scale.
const BELOW_RING: f64 = 88.0;

pub const CLASS: &str = "LoopWinMain";
/// Posted to ourselves when Explorer restarted.
const WM_ADD_TRAY: u32 = WM_APP + 20;
/// Posted to ourselves when a command came from a terminal or another app.
const WM_COMMANDS: u32 = WM_APP + 21;
/// Movement that turns a click into a flick, at 100% scale.
const CHOOSE_DISTANCE: f64 = 10.0;

thread_local! {
    /// Messages for the main window. Handled outside its window procedure, which Windows can call at odd times.
    static INBOX: RefCell<VecDeque<(u32, LPARAM)>> = const { RefCell::new(VecDeque::new()) };
}

pub fn run() {
    updates::wait_for_old_version();
    // SAFETY: plain Win32 calls with strings that outlive them
    unsafe {
        // Kept until the program ends
        CreateMutexW(std::ptr::null(), 0, wide("LoopWinSingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(wide(CLASS).as_ptr(), std::ptr::null());
            if !other.is_null() {
                AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(other, WM_OPEN_SETTINGS, 0, 0);
            }
            return;
        }
    }

    let window = create_window();
    shared::set_main_window(window as isize);
    let mut app = App {
        tray: Tray::new(window),
        overlay: Overlay::new(),
        open: None,
        drag: None,
        is_dragging: false,
        stash: Keeper::start(),
        pins: pin::Keeper::start(),
        settings: shared::settings(),
        notice_about_update: false,
    };
    hooks::set_choose_distance(CHOOSE_DISTANCE);
    accent::refresh(&app.settings);
    hid::start();
    hooks::start();
    hooks::configure();
    startup::update_path();
    shared::share_snapping();
    updates::start();
    if !std::env::args().any(|a| a == "--background") {
        ui::open();
    }
    app.run_loop();
}

fn create_window() -> HWND {
    let class = wide(CLASS);
    // SAFETY: the strings outlive the calls, which copy them
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let info = WNDCLASSW {
            lpfnWndProc: Some(window_procedure),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&info);
        // Never shown. An ordinary window rather than a message-only one, since those get no broadcasts.
        let none = std::ptr::null_mut();
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("LoopWin").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            none,
            none,
            module,
            std::ptr::null(),
        );
        WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
        window
    }
}

unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let put = |message, lparam| INBOX.with_borrow_mut(|i| i.push_back((message, lparam)));
    match message {
        WM_INPUT_EVENTS | WM_TRAY | WM_OPEN_SETTINGS | WM_NOTICE | WM_REFRESH | WM_DRAG_START | WM_DRAG_END
        | WM_SWITCHED => put(message, lparam),
        WM_QUIT_APP | WM_CLOSE => put(WM_QUIT_APP, 0),
        // SAFETY: `lparam` came with this message
        WM_COPYDATA => {
            let is_ours = unsafe { command::receive(lparam) };
            if is_ours {
                put(WM_COMMANDS, 0);
            }
            return is_ours as LRESULT;
        }
        WM_WTSSESSION_CHANGE => put(WM_REFRESH, 0),
        WM_POWERBROADCAST if wparam as u32 == PBT_APMRESUMEAUTOMATIC => put(WM_REFRESH, 0),
        WM_ENDSESSION if wparam != 0 => {
            // Windows ends the program as soon as this returns
            stash::session_ends();
            shared::save_settings();
            hid::stop();
        }
        _ => {
            thread_local!(static TASKBAR_CREATED: u32 =
                // SAFETY: the string outlives the call
                unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) });
            if message == TASKBAR_CREATED.with(|m| *m) {
                put(WM_ADD_TRAY, 0);
            }
            // SAFETY: passes on what Windows gave us
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
    }
    0
}

struct Opened {
    session: Session,
    origin: (i32, i32),
    /// When to show the menu if nothing is chosen before.
    show_at: Instant,
    scale: f64,
    /// What Esc takes back, since the keys for opacity work right away.
    before: Option<BeforeOpacity>,
}

struct BeforeOpacity {
    window: HWND,
    opacity: u8,
    /// Those keys also pinned it.
    pinned: bool,
}

/// A window that a person drags by its title bar.
struct Dragged {
    window: HWND,
    drag: Drag,
    settings: Arc<Settings>,
    /// The size it had before it was snapped, once it got that back, and the scale of the screen that is for.
    old_size: Option<((f64, f64), f64)>,
    /// The screen and the edge the pointer is at.
    edge: Option<(isize, Direction)>,
    /// What letting go does.
    snap: Option<Session>,
    /// When the button turned out to be up, though Windows didn't say that the drag is over.
    released: Option<Instant>,
    /// The invisible border around it, measured while it stood still.
    border: [i32; 4],
    handover: Handover,
}

/// Giving the old size back ends the drag of Windows and starts another, see [`mover::resize_dragged`].
#[derive(Clone, Copy, PartialEq)]
enum Handover {
    None,
    /// The end of the first drag is still to come.
    Asked,
    /// Now the start of the second one is.
    Between,
}

struct App {
    tray: Tray,
    overlay: Overlay,
    open: Option<Opened>,
    drag: Option<Dragged>,
    /// Whether any window is being dragged or resized, also one that LoopWin leaves alone.
    is_dragging: bool,
    stash: Keeper,
    pins: pin::Keeper,
    /// As they were when the menu opened.
    settings: Arc<Settings>,
    /// Whether the last message from the tray icon was about an update.
    notice_about_update: bool,
}

impl App {
    fn run_loop(&mut self) {
        let mut message = MSG::default();
        loop {
            // SAFETY: `message` outlives the calls
            unsafe {
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            while let Some((message, lparam)) = INBOX.with_borrow_mut(VecDeque::pop_front) {
                self.on_message(message, lparam);
            }
            MENU_OPEN.store(self.open.is_some(), Ordering::Relaxed);

            self.follow_drag();
            self.is_dragging &= win::is_any_button_held();
            self.stash.tick(self.open.is_some() || self.is_dragging);
            self.pins.tick(self.open.as_ref().is_some_and(|o| o.before.is_some()));

            let busy = self.open.is_some() || self.is_dragging || self.overlay.is_animating();
            BUSY.store(busy, Ordering::Relaxed);
            if self.overlay.is_animating() {
                self.overlay.tick();
                win::wait_for_next_frame();
                continue;
            }
            let wait = match &self.open {
                Some(o) if o.show_at > Instant::now() => (o.show_at - Instant::now()).as_millis() as u32 + 1,
                Some(_) => {
                    self.refresh_look();
                    if self.overlay.is_animating() {
                        continue;
                    }
                    u32::MAX
                }
                // Nothing tells us about the pointer, so look often
                None if self.drag.is_some() => 10,
                None => u32::MAX,
            };
            // SAFETY: waits for messages only, so there are no handles to pass
            unsafe {
                let wait = wait.min(self.stash.wait()).min(self.pins.wait());
                MsgWaitForMultipleObjectsEx(0, std::ptr::null(), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }

    fn on_message(&mut self, message: u32, lparam: LPARAM) {
        match message {
            WM_INPUT_EVENTS => {
                for event in hooks::take_events() {
                    self.on_event(event);
                }
            }
            WM_OPEN_SETTINGS => ui::open(),
            WM_NOTICE => {
                for notice in shared::take_notices() {
                    self.tray.notify(&notice.text);
                    self.notice_about_update = notice.about_update;
                }
            }
            WM_COMMANDS => {
                while let Some(command) = command::next() {
                    self.on_command(command);
                }
            }
            WM_REFRESH => {
                hooks::refresh();
                self.tray.update();
            }
            WM_DRAG_START => {
                self.is_dragging = true;
                self.drag_started(lparam as HWND);
            }
            WM_DRAG_END => {
                self.is_dragging = false;
                self.drag_ended(lparam as HWND);
            }
            WM_SWITCHED => self.stash.switched_to(lparam as HWND, self.open.is_some()),
            WM_ADD_TRAY => self.tray.add(),
            WM_QUIT_APP => self.quit(),
            WM_TRAY => match lparam as u32 {
                WM_LBUTTONUP => ui::open(),
                NIN_BALLOONUSERCLICK if self.notice_about_update => ui::open_about(),
                WM_RBUTTONUP => {
                    if let Some(choice) = self.tray.menu() {
                        self.on_choice(choice);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn on_choice(&mut self, choice: Choice) {
        match choice {
            Choice::Update => ui::open_about(),
            Choice::Settings => ui::open(),
            Choice::Pause => self.set_paused(!PAUSED.load(Ordering::Relaxed)),
            Choice::StartWithWindows => {
                if !startup::set_enabled(!startup::is_enabled()) {
                    self.tray.notify(t("notice.start-refused"));
                }
            }
            Choice::BringBack => self.stash.bring_all_back(true),
            Choice::Quit => self.quit(),
        }
    }

    fn on_command(&mut self, command: Command) {
        match command {
            Command::Run(action) => self.run_action(&action),
            Command::Settings => ui::open(),
            Command::Pause => self.set_paused(true),
            Command::Resume => self.set_paused(false),
            Command::Quit => self.quit(),
            // Answered where they come from
            Command::List | Command::Help => {}
        }
    }

    fn set_paused(&mut self, paused: bool) {
        PAUSED.store(paused, Ordering::Relaxed);
        hooks::set_paused(paused);
        shared::share_snapping();
        self.tray.update();
    }

    fn quit(&mut self) -> ! {
        self.tray.remove();
        self.stash.stop();
        self.pins.stop();
        shared::save_settings();
        win::pause_windows_snapping(false);
        hid::stop();
        std::process::exit(0);
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Open(kind) => self.open(kind),
            Event::Pointer { dx, dy } => {
                let Some(o) = &mut self.open else { return };
                let slot = slot_at(dx, dy, self.settings.menu_thickness, o.scale);
                if o.session.select_slot(slot, &self.settings, &shared::history()) {
                    self.refresh_look();
                }
            }
            Event::Keybind { index, repeat, reverse } => {
                let Some(o) = &mut self.open else { return };
                let pins = o.session.action.as_ref().is_some_and(|a| a.direction == Pin);
                let changed = o.session.press_keybind(index, repeat, reverse, &self.settings, &shared::history());
                match &o.session.action {
                    Some(a) if changed && a.direction.moves_focus() => self.move_focus(),
                    Some(a) if changed && a.direction.changes_opacity() => {
                        let direction = a.direction;
                        self.change_opacity_now(direction, pins, repeat);
                    }
                    _ => self.refresh_look(),
                }
            }
            Event::Step(by) => {
                let Some(o) = &mut self.open else { return };
                if o.session.step(by, &self.settings, &shared::history()) {
                    self.refresh_look();
                }
            }
            Event::Shortcut { index, repeat } => self.run_shortcut(index, repeat),
            Event::Commit => self.commit(),
            Event::Cancel => {
                if let Some(before) = self.open.take().and_then(|o| o.before) {
                    if before.pinned {
                        pin::toggle(before.window);
                    } else {
                        let _ = pin::set_opacity(before.window, before.opacity);
                    }
                }
                self.overlay.hide();
                label::hide();
            }
            // Already taken care of where they come from
            Event::SuppressMenuKey | Event::SuppressMenuKeySoon | Event::Follow | Event::Click(_) | Event::Press(_) => {
            }
            Event::Recorded(chord) => ui::recorded(chord),
        }
    }

    fn open(&mut self, kind: TriggerKind) {
        self.drag = None;
        mover::settle();
        self.settings = shared::settings();
        let settings = self.settings.clone();
        let (x, y) = hooks::pointer_origin();
        let target = match kind {
            TriggerKind::Click => settings.click_target,
            TriggerKind::Hold => settings.hold_target,
        };
        let window = match target {
            Target::UnderPointer => win::window_at(x, y).or_else(win::focused_window),
            Target::Focused => win::focused_window(),
        };
        if window.is_some_and(|w| is_excluded(w, &settings)) {
            hooks::abort();
            return;
        }
        let under_pointer = win::screen_at(x, y);
        let own_screen = window.and_then(win::screen_of);
        let screen = match settings.move_to_pointer_screen {
            true => under_pointer.clone(),
            false => own_screen.or(under_pointer.clone()),
        };
        let (Some(screen), Some(pointer_screen)) = (screen, under_pointer) else {
            hooks::abort();
            return;
        };

        hooks::set_choose_distance(CHOOSE_DISTANCE * pointer_screen.scale);
        let mut history = shared::history();
        history.retain(|id| {
            // SAFETY: safe with any value
            unsafe { IsWindow(id as HWND) != 0 }
        });
        let mut session = Session::new(window.map(win::describe), screen, win::screens(), &mut history);
        session.stash = stash::within_reach();
        drop(history);

        let delay = match kind {
            TriggerKind::Click => 0,
            // The button was already held for a while
            TriggerKind::Hold if settings.hold_waits() => 0,
            TriggerKind::Hold => settings.hold_menu_delay_ms,
        };
        accent::refresh(&settings);
        self.open = Some(Opened {
            session,
            origin: (x, y),
            show_at: Instant::now() + Duration::from_millis(delay),
            scale: pointer_screen.scale,
            before: None,
        });
        self.overlay.begin(&settings, pointer_screen.scale);
        self.refresh_look();
    }

    fn refresh_look(&mut self) {
        let Some(o) = &mut self.open else { return };
        let chosen = o.session.action.is_some();
        if chosen {
            // Whatever comes next should show at once
            o.show_at = Instant::now();
        }
        if !chosen && o.show_at > Instant::now() {
            return;
        }
        let look = look(&o.session, o.origin, o.scale, &self.settings);
        self.overlay.show(look);
    }

    fn commit(&mut self) {
        let Some(o) = self.open.take() else { return };
        self.overlay.hide();
        let done =
            o.session.slot().is_none() && o.session.action.as_ref().is_some_and(|a| a.direction.changes_opacity());
        if !done {
            self.place(&o.session);
        }
    }

    /// A key for that works at once, and again while it is held, so that a person sees what they get.
    fn change_opacity_now(&mut self, direction: Direction, pins: bool, repeat: bool) {
        let Some(o) = &mut self.open else { return };
        if let Some(window) = o.session.window.as_ref().map(|w| w.id as HWND) {
            // The key to pin came right before this one, and would only work after letting go
            let pinned = pins && !pin::contains(window as isize) && {
                self.stash.start_guard();
                pin::toggle(window)
            };
            if pinned {
                shared::count(Pin);
            }
            if o.before.is_none()
                && let Some(opacity) = pin::opacity(window as isize)
            {
                o.before = Some(BeforeOpacity { window, opacity, pinned });
            }
            change_opacity(window, direction, repeat, Some((o.origin, o.scale)));
        }
        self.refresh_look();
    }

    /// Does what was chosen.
    fn place(&mut self, s: &Session) {
        if let (Some(again), Some(action)) = (s.again, &s.action) {
            self.stash.show_or_hide(again);
            shared::count(action.direction);
            return;
        }
        if s.action.as_ref().is_some_and(|a| a.direction == UnstashAll) {
            self.stash.bring_all_back(true);
            shared::count(UnstashAll);
            return;
        }
        let (Some(window), Some(action)) = (&s.window, &s.action) else { return };
        if action.direction == NoAction {
            return;
        }
        if action.direction == Pin {
            self.stash.start_guard();
            if pin::toggle(window.id as HWND) {
                shared::count(Pin);
            }
            return;
        }
        if action.direction.changes_opacity() {
            change_opacity(window.id as HWND, action.direction, false, None);
            return;
        }
        if action.direction.moves_focus() {
            if let Some(next) = neighbor(window.id as HWND, action.direction) {
                mover::focus(next);
                shared::count(action.direction);
            }
            return;
        }
        let returns_to = s.returns_to(&shared::history());
        let moves = action.direction.has_frame() || action.direction.switches_screen();
        if moves && s.frame.is_none() && returns_to.is_none() {
            return;
        }
        let handle = window.id as HWND;
        if let (Some(edge), Some(frame)) = (Edge::of(action.direction), s.frame) {
            if self.stash.add(handle, edge, window.before(), &frame, &s.screen) {
                shared::count(action.direction);
            }
            return;
        }
        // One that only gets another size stays stashed, and so does one that is minimized for a while or closes
        if moves && (!action.direction.is_incremental() || action.direction.is_move()) {
            self.stash.forget(handle);
        }
        mover::submit(Job {
            window: window.id,
            before: window.before(),
            action: action.clone(),
            frame: s.frame,
            screen: s.screen.clone(),
            bounds: s.bounds(&self.settings),
            returns_to,
            focus: self.settings.focus_after_move,
        });
    }

    fn run_shortcut(&mut self, index: usize, repeat: bool) {
        let settings = shared::settings();
        let Some(action) = settings.shortcuts.get(index).map(|k| &k.action) else { return };
        if !repeat || action.direction.repeats() {
            self.run_action(action);
        }
    }

    /// Places the window in use without the ring.
    fn run_action(&mut self, action: &Action) {
        if self.open.is_some() {
            return;
        }
        self.settings = shared::settings();
        self.drag = None;
        let window = win::focused_window();
        if window.is_some_and(|w| is_excluded(w, &self.settings)) {
            return;
        }
        // Keys say nothing about where the pointer is, so the window stays on its own screen. With none in use, a stashed
        // one can still come out.
        let (x, y) = win::cursor_position();
        let Some(screen) = window.and_then(win::screen_of).or_else(|| win::screen_at(x, y)) else { return };
        mover::settle();
        let mut history = shared::history();
        let mut session = Session::new(window.map(win::describe), screen, win::screens(), &mut history);
        session.stash = stash::within_reach();
        session.choose(action, &self.settings, &history);
        drop(history);
        self.place(&session);
    }

    fn drag_started(&mut self, window: HWND) {
        // That of a pinned one follows it. Any other would stay where it is.
        if !pin::contains(window as isize) || stash::contains(window) {
            mark::remove(window as isize);
        }
        if let Some(d) = &mut self.drag
            && d.window == window
            && d.handover != Handover::None
        {
            d.handover = Handover::None;
            return;
        }
        let settings = shared::settings();
        let wanted = settings.drag_to_snap || settings.restore_on_drag;
        if !wanted || self.open.is_some() || PAUSED.load(Ordering::Relaxed) || !win::is_ordinary(window) {
            return;
        }
        // Not asked for full-screen windows, which have no title bar to drag
        if is_excluded(window, &settings) {
            return;
        }
        self.drag = Some(Dragged {
            window,
            drag: Drag::new(win::placement(window), win::from_rect(win::window_rect(window))),
            settings,
            old_size: None,
            edge: None,
            snap: None,
            released: None,
            border: win::invisible_border(window),
            handover: Handover::None,
        });
    }

    fn follow_drag(&mut self) {
        let Some(d) = &mut self.drag else { return };
        // SAFETY: safe with any value
        if unsafe { IsWindow(d.window) } == 0 {
            self.drop_drag();
            return;
        }
        let held = win::is_drag_button_held();
        if !d.drag.moves() {
            if !d.drag.follow(win::from_rect(win::window_rect(d.window))) {
                return;
            }
            if !held {
                // It is moved with the keyboard, or already let go
                self.drag = None;
                return;
            }
            d.give_old_size_back();
        }
        if held {
            d.released = None;
        } else if d.handover == Handover::Between {
            // Let go between the two drags, so nothing else says so
            let window = d.window;
            self.drag_ended(window);
            return;
        } else if d.released.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(1) {
            self.drop_drag();
            return;
        }
        // Between letting go and the end of the drag, the pointer may already be somewhere else
        if !held || !d.settings.drag_to_snap {
            return;
        }
        let had_preview = d.snap.is_some();
        if !d.look_at_edge() {
            return;
        }
        let Some(snap) = &d.snap else {
            self.overlay.hide();
            return;
        };
        if !had_preview {
            accent::refresh(&d.settings);
            self.overlay.begin(&d.settings, snap.screen.scale);
        }
        self.overlay.show(Look {
            menu: false,
            origin: win::cursor_position(),
            scale: snap.screen.scale,
            angle: None,
            lit: false,
            icon: Icon::None,
            preview: snap.frame.filter(|_| d.settings.show_preview),
        });
    }

    /// Forgets about the drag, and leaves the window where it is.
    fn drop_drag(&mut self) {
        if self.drag.take().is_some_and(|d| d.snap.is_some()) {
            self.overlay.hide();
        }
    }

    fn drag_ended(&mut self, window: HWND) {
        if let Some(d) = &mut self.drag
            && d.window == window
            && d.handover == Handover::Asked
            && win::is_drag_button_held()
        {
            d.handover = Handover::Between;
            return;
        }
        let Some(mut d) = self.drag.take_if(|d| d.window == window) else { return };
        if d.snap.is_some() {
            self.overlay.hide();
        }
        // Esc ends a drag while the button is still down, and Windows puts the window back
        if !d.drag.moves() || win::is_drag_button_held() {
            return;
        }
        if d.snap.is_none() && d.settings.drag_to_snap {
            // A quick flick can end before anyone looked
            d.look_at_edge();
        }
        if let Some(Session { frame: Some(frame), action: Some(action), .. }) = &d.snap {
            self.stash.forget(window);
            let snap = d.snap.as_ref().unwrap();
            mover::submit(Job {
                window: window as isize,
                before: d.drag.before(d.old_size.is_some(), d.border),
                action: action.clone(),
                frame: Some(*frame),
                screen: snap.screen.clone(),
                bounds: snap.bounds(&d.settings),
                returns_to: None,
                focus: false,
            });
        } else if let Some((size, scale)) = d.old_size
            && win::screen_of(window).is_some_and(|s| s.scale == scale)
        {
            // Some apps don't let go of a drag early
            mover::resize_dragged(window, size, d.border);
        }
    }

    /// Focuses the next window right away, and goes on with that one.
    fn move_focus(&mut self) {
        let Some(o) = &mut self.open else { return };
        let current = o.session.window.as_ref().map(|w| w.id as HWND);
        let direction = o.session.action.as_ref().map_or(NoAction, |a| a.direction);
        if let Some(next) = current.and_then(|w| neighbor(w, direction)) {
            mover::focus(next);
            let screen = win::screen_of(next).unwrap_or_else(|| o.session.screen.clone());
            o.session = Session::new(Some(win::describe(next)), screen, win::screens(), &mut shared::history());
        }
        self.refresh_look();
    }
}

fn pointer() -> (f64, f64) {
    let (x, y) = win::cursor_position();
    (x as f64, y as f64)
}

impl Dragged {
    fn give_old_size_back(&mut self) {
        if !self.settings.restore_on_drag {
            return;
        }
        let before = shared::history().before_snap(self.window as isize, &self.drag.start);
        let (Some(before), Some(screen)) = (before, win::screen_of(self.window)) else { return };
        // It may have had that size on a screen with another scale
        let (x, y) = before.center();
        let scale = win::screen_at(x as i32, y as i32).map_or(1.0, |s| screen.scale / s.scale);
        let size = (before.w * scale, before.h * scale);
        self.old_size = Some((size, screen.scale));
        self.handover = Handover::Asked;
        mover::resize_dragged(self.window, size, self.border);
    }

    /// Works out what letting go here does. Returns whether that changed.
    fn look_at_edge(&mut self) -> bool {
        let at = pointer();
        let screen = win::screen_at(at.0 as i32, at.1 as i32);
        let found = screen.and_then(|s| edge_action(at, &s).map(|a| (s, a)));
        let edge = found.as_ref().map(|(s, a)| (s.id, *a));
        if edge == self.edge {
            return false;
        }
        self.edge = edge;
        self.snap = found.map(|(screen, direction)| {
            // The real history would take this for a window that was moved by hand
            let mut history = History::default();
            let window = win::describe(self.window);
            let mut session = Session::new(Some(window), screen, win::screens(), &mut history);
            session.choose(&direction.into(), &self.settings, &history);
            session
        });
        true
    }
}

fn is_excluded(window: HWND, settings: &Settings) -> bool {
    if settings.ignore_fullscreen && win::is_fullscreen(window) {
        return true;
    }
    !settings.excluded_apps.is_empty()
        && win::program_name(window)
            .is_some_and(|name| settings.excluded_apps.iter().any(|a| a.trim().eq_ignore_ascii_case(&name)))
}

/// Also shows how transparent the window is now: next to the ring, or without one in the middle of the window.
fn change_opacity(window: HWND, direction: Direction, repeat: bool, ring: Option<((i32, i32), f64)>) {
    let done = pin::change_opacity(window, direction == MoreTransparent);
    if let (Ok(()), Some(opacity)) = (done, pin::opacity(window as isize)) {
        let screen = match ring {
            Some(((x, y), _)) => win::screen_at(x, y),
            None => win::screen_of(window),
        };
        if let Some(screen) = screen {
            let area = screen.work_area;
            let at = match ring {
                Some(((x, y), scale)) => {
                    let (x, y, away) = (f64::from(x), f64::from(y), BELOW_RING * scale);
                    (x, if y + away * 1.3 < area.bottom() { y + away } else { y - away })
                }
                None => win::from_rect(win::visible_rect(window)).intersection(&area).center(),
            };
            let text = t("pin.now").replace("{percent}", &(100 - opacity).to_string());
            label::show(&text, at, &area, screen.scale);
        }
    }
    match done {
        Ok(()) if !repeat => shared::count(direction),
        Err(problem) if !repeat => shared::notify(t(problem)),
        _ => {}
    }
}

fn neighbor(window: HWND, side: Direction) -> Option<HWND> {
    let frame = |w: HWND| win::from_rect(win::visible_rect(w));
    let others = win::ordinary_windows().into_iter().filter(|&w| w != window && !stash::contains(w));
    nearest(side, &frame(window), others, |&w| frame(w))
}

/// What to show for the current choice.
pub fn look(s: &Session, origin: (i32, i32), scale: f64, settings: &Settings) -> Look {
    let direction = s.action.as_ref().map(|a| a.direction);
    let on_screen = s.frame.map(|f| relative(&f, &s.screen.work_area));
    let angle = match s.slot() {
        Some(MIDDLE_SLOT) => None,
        Some(slot) => Some(slot as f64 * 45.0),
        None => s.action.as_ref().and_then(|a| angle_of(a, on_screen)),
    };
    let icon = match direction {
        Some(UnstashAll) => Icon::None,
        _ if s.window.is_none() && s.again.is_none() => Icon::Warning,
        None | Some(NoAction) => Icon::None,
        Some(Pin) => Icon::Pin { takes_off: s.window.as_ref().is_some_and(|w| pin::contains(w.id)) },
        Some(MoreTransparent | LessTransparent) => {
            let opacity = s.window.as_ref().and_then(|w| pin::opacity(w.id));
            opacity.map_or(Icon::Warning, |o| Icon::Opacity(f64::from(o) / 100.0))
        }
        Some(Minimize | MinimizeOthers) => Icon::Minimize,
        Some(Close) => Icon::Close,
        Some(d @ (StashLeft | StashRight | StashBottom)) => angle_of(&d.into(), None).map_or(Icon::None, Icon::Arrow),
        Some(_) => match (on_screen, angle) {
            (Some(r), _) => Icon::Frame { x: r.x, y: r.y, w: r.w, h: r.h },
            (None, Some(a)) => Icon::Arrow(a),
            _ => Icon::None,
        },
    };
    Look {
        menu: settings.show_menu,
        origin,
        scale,
        angle,
        lit: s.action.is_some(),
        icon,
        preview: s.frame.filter(|_| settings.show_preview && (s.window.is_some() || s.again.is_some())),
    }
}

/// A frame as fractions of the screen, cut off at its edges.
fn relative(frame: &Rect, screen: &Rect) -> Rect {
    let r = frame.intersection(screen);
    Rect::new((r.x - screen.x) / screen.w, (r.y - screen.y) / screen.h, r.w / screen.w, r.h / screen.h)
}

/// Which way an action goes, to light that side of the ring. `None` for actions around the middle.
fn angle_of(action: &Action, on_screen: Option<Rect>) -> Option<f64> {
    let fixed = match action.direction {
        FocusUp | TopScreen | MoveUp | GrowTop => 0.0,
        FocusRight | RightScreen | NextScreen | MoveRight | GrowRight | StashRight => 90.0,
        FocusDown | BottomScreen | MoveDown | GrowBottom | StashBottom => 180.0,
        FocusLeft | LeftScreen | PreviousScreen | MoveLeft | GrowLeft | StashLeft => 270.0,
        _ => {
            let (x, y) = on_screen?.center();
            let (dx, dy) = (x - 0.5, y - 0.5);
            // Rounded to an eighth of a turn, like the slots
            return (dx.hypot(dy) > 0.06).then(|| (dx.atan2(-dy).to_degrees() / 45.0).round() * 45.0);
        }
    };
    Some(fixed)
}
