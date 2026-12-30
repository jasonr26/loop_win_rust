//! Tucks windows behind the edges of the screen, and slides them out when the pointer gets there.
//!
//! A hidden window must never get lost. So a file knows about each one before it is moved, all come back when LoopWin
//! quits, and while there are any, a second LoopWin waits to bring them back in case this one crashes.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use loopwin_core::action::Direction::Unstash;
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{Placement, WindowId};
use loopwin_core::settings::Settings;
use loopwin_core::stash::{Again, Around, Drift, Edge, File, Saved, Stash, Stashed, Step, is_stranded, reachable};
use loopwin_core::text::t;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GW_OWNER, GetAncestor, GetWindow, IsHungAppWindow, IsWindow,
};

use crate::mover::{self, Slide};
use crate::shared::{self, lock};
use crate::win;
use crate::{cover, mark, pin};

/// Starts the program that waits for a crash. The number of this process comes after it.
pub const GUARD: &str = "--guard";
/// How often to look at the pointer while something is stashed. Watching every movement would cost more.
const LOOK_EVERY: Duration = Duration::from_millis(40);
const LOOK_AT_SCREENS_EVERY: Duration = Duration::from_millis(500);
const LOOK_FOR_FULLSCREEN_EVERY: Duration = Duration::from_millis(200);
/// A program may still move a new window right after it opened.
const NEW_WINDOW_SETTLES: Duration = Duration::from_millis(300);

/// Only the main thread changes these. Never locked while calling a function that can reach other windows, since that
/// can end up back in our own window procedure.
static STASH: Mutex<Option<Stash>> = Mutex::new(None);
static BRING_BACK: AtomicBool = AtomicBool::new(false);
/// The last window in use that wasn't stashed, which gets the focus back.
static USED_BEFORE: AtomicIsize = AtomicIsize::new(0);

fn with_stash<R>(work: impl FnOnce(&mut Stash) -> R) -> R {
    work(lock(&STASH).get_or_insert_default())
}

/// Where a stashed window was before. `None` for all others.
pub fn before(window: HWND) -> Option<Placement> {
    with_stash(|s| s.get(window as WindowId).map(|w| w.before))
}

pub fn contains(window: HWND) -> bool {
    before(window).is_some()
}

/// Whether a stashed window is out now. `None` for all others.
pub fn is_out(window: HWND) -> Option<bool> {
    with_stash(|s| s.get(window as WindowId).map(|w| w.is_out))
}

/// The stashed window that something belongs to, such as a menu or a dialog, or else the whole window it is in.
fn owner_of(part: HWND) -> HWND {
    // SAFETY: a stale handle gives null
    let whole = unsafe { GetAncestor(part, GA_ROOT) };
    let mut window = whole;
    while !window.is_null() {
        if contains(window) {
            return window;
        }
        // SAFETY: a stale handle gives null
        window = unsafe { GetWindow(window, GW_OWNER) };
    }
    whole
}

/// The windows that a key can show now. Leaves out those that are minimized or on another virtual desktop.
pub fn within_reach() -> Stash {
    let mut stash = with_stash(|s| s.clone());
    stash.windows.retain(|w| win::is_ordinary(w.id as HWND));
    stash
}

pub fn count() -> usize {
    with_stash(|s| s.windows.len())
}

/// Asks the main thread to bring all windows back.
pub fn ask_for_all_back() {
    BRING_BACK.store(true, Ordering::Release);
}

fn path() -> PathBuf {
    shared::settings_path().with_file_name("stash.json")
}

pub fn now() -> u64 {
    // SAFETY: always safe to call
    unsafe { GetTickCount64() }
}

fn exists(w: &Saved) -> bool {
    let window = w.id as HWND;
    // SAFETY: safe with any value
    (unsafe { IsWindow(window) }) != 0
        && win::process_of(window) == w.process
        && win::program_name(window).is_some_and(|name| name.eq_ignore_ascii_case(&w.program))
}

/// Puts windows back that the file knows about, wherever that information came from. Leaves those alone that a person
/// can reach, unless `all` is set.
fn rescue(all: bool) {
    let screens = win::screens();
    let in_use = win::front_window();
    for w in File::load(&path()).windows.iter().filter(|w| exists(w)) {
        let window = w.id as HWND;
        if all || is_stranded(&win::usual_frame(window), &screens) {
            put_back(window, w.returns_to(), &screens);
        }
    }
    mover::keep_in_front(in_use);
}

/// Where a window goes when it is brought back.
fn way_back(w: &Stashed, settings: &Settings, screens: &[Screen]) -> Placement {
    if settings.stash_returns_home {
        return w.before;
    }
    Placement { frame: w.at_edge(screens), maximized: false }
}

/// Brings a window back that isn't stashed any more.
fn bring_back(w: &Stashed, settings: &Settings, screens: &[Screen]) {
    let to = way_back(w, settings, screens);
    put_back(w.id as HWND, to, screens);
    // So that undo gives it its original place
    shared::history().add(w.id, w.before, &Unstash.into(), to);
}

fn put_back(window: HWND, before: Placement, screens: &[Screen]) {
    mover::put_back(window, Placement { frame: reachable(&before.frame, screens), ..before });
}

/// What the second LoopWin does. Returns whether this is one.
pub fn guard() -> bool {
    let mut arguments = std::env::args().skip_while(|a| a != GUARD).skip(1);
    let Some(id) = arguments.next().and_then(|a| a.parse().ok()) else { return false };
    // Forever
    win::wait_for_process(id, Duration::from_millis(u32::MAX.into()));
    rescue(false);
    pin::rescue();
    true
}

/// When Windows is about to end this program. Takes everything from the file, so it needs no lock.
pub fn session_ends() {
    rescue(true);
    pin::rescue();
}

pub struct Keeper {
    file: File,
    guard: Option<Child>,
    /// The settings that places depend on: the width of the strip, and where windows come back to.
    layout: (f64, bool),
    screens: Vec<Screen>,
    /// Other screens than before, which may still be changing.
    new_screens: Option<Vec<Screen>>,
    looked: Instant,
    looked_at_screens: Instant,
    looked_for_fullscreen: Instant,
    /// Hidden windows with a game or a video in front of them.
    under_fullscreen: Vec<WindowId>,
    /// A window that was just switched to, and when to look where it is.
    arrived: Option<(HWND, Instant)>,
}

impl Keeper {
    /// Also brings back what was left behind if the last LoopWin crashed.
    pub fn start() -> Self {
        rescue(false);
        let mut file = File::load(&path());
        let old = std::mem::take(&mut file.windows);
        if !old.is_empty() {
            for w in old.into_iter().filter(|w| !exists(w)) {
                file.add_closed(w);
            }
            let _ = file.save(&path());
        }
        let mut keeper = Self {
            file,
            guard: None,
            layout: layout(&shared::settings()),
            screens: Vec::new(),
            new_screens: None,
            looked: Instant::now(),
            looked_at_screens: Instant::now(),
            looked_for_fullscreen: Instant::now(),
            under_fullscreen: Vec::new(),
            arrived: None,
        };
        if !keeper.file.closed.is_empty() {
            for window in win::ordinary_windows() {
                keeper.fetch_if_stranded(window);
            }
        }
        keeper
    }

    fn save(&mut self) -> bool {
        let windows = with_stash(|s| s.windows.clone());
        let settings = shared::settings();
        let screens = if self.screens.is_empty() { win::screens() } else { self.screens.clone() };
        self.file.windows = windows.iter().map(|w| Saved::new(w, way_back(w, &settings, &screens))).collect();
        let saved = self.file.save(&path());
        let stashed: Vec<WindowId> = self.file.windows.iter().map(|w| w.id).collect();
        cover::keep_only(&stashed);
        mark::keep_only(&[stashed, pin::ids()].concat());
        crate::ui::refresh();
        saved.is_ok()
    }

    /// Starts the second LoopWin, unless it runs already.
    pub fn start_guard(&mut self) {
        let runs = self.guard.as_mut().is_some_and(|g| matches!(g.try_wait(), Ok(None)));
        if !runs && let Ok(exe) = std::env::current_exe() {
            let id = std::process::id().to_string();
            self.guard = Command::new(exe).args([GUARD, &id]).creation_flags(CREATE_NO_WINDOW).spawn().ok();
        }
    }

    fn stop_guard(&mut self) {
        if let Some(mut guard) = self.guard.take() {
            let _ = guard.kill();
            let _ = guard.wait();
        }
    }

    /// Tucks a window away. `frame` is where it would be when it is out.
    pub fn add(&mut self, window: HWND, edge: Edge, before: Placement, frame: &Rect, screen: &Screen) -> bool {
        // SAFETY: safe with any value
        if unsafe { IsHungAppWindow(window) } != 0 {
            shared::notify(t("notice.not-responding"));
            return false;
        }
        if !mover::may_move(window) {
            shared::notify(t("notice.administrator"));
            return false;
        }
        let Some(program) = win::program_name(window) else {
            shared::notify(t("notice.no-program"));
            return false;
        };
        let settings = shared::settings();
        let owner = (win::process_of(window), program);
        let id = window as WindowId;
        self.screens = win::screens();
        self.new_screens = None;
        self.layout = layout(&settings);
        let new = Stashed::new(id, owner, edge, before, frame, screen.clone(), (&self.screens, settings.stash_strip));
        let slide = Slide::to_place(&new);
        let was_stashed = contains(window);
        let removed = with_stash(|s| s.add(new));
        if !self.save() {
            with_stash(|s| {
                s.remove(id);
                s.windows.extend(removed);
            });
            self.save();
            if was_stashed {
                put_back(window, before, &win::screens());
            }
            shared::notify(t("notice.stash-not-saved"));
            return false;
        }
        self.start_guard();
        for w in &removed {
            bring_back(w, &settings, &self.screens);
        }
        self.give_focus_away(&[id]);
        mover::slide(vec![slide]);
        true
    }

    /// Slides a stashed window out or back because of a key.
    pub fn show_or_hide(&mut self, again: Again) {
        let steps = with_stash(|s| s.show_or_hide(again));
        self.carry_out(&steps, true);
    }

    /// No longer looks after a window, and leaves it where it is.
    pub fn forget(&mut self, window: HWND) {
        if with_stash(|s| s.remove(window as WindowId)).is_some() {
            self.save();
        }
    }

    /// Windows that are wanted come to the front. The others stay behind the one in use.
    pub fn bring_all_back(&mut self, wanted: bool) {
        let mut windows = with_stash(|s| std::mem::take(&mut s.windows));
        if windows.is_empty() {
            return;
        }
        mover::settle();
        let screens = win::screens();
        let in_use = win::front_window();
        for w in &windows {
            bring_back(w, &shared::settings(), &screens);
        }
        self.save();
        if wanted {
            // The newest in front, unless one is in use already
            windows.sort_by_key(|w| w.id as HWND == in_use);
            mover::to_front(&windows.iter().map(|w| w.id as HWND).collect::<Vec<_>>());
        } else {
            mover::keep_in_front(in_use);
        }
    }

    /// Before LoopWin quits.
    pub fn stop(&mut self) {
        self.bring_all_back(false);
        self.stop_guard();
    }

    /// Someone switched to a window.
    pub fn switched_to(&mut self, window: HWND, menu_open: bool) {
        let owner = owner_of(window);
        if !contains(owner) {
            if win::is_ordinary(owner) {
                USED_BEFORE.store(owner as isize, Ordering::Release);
            }
            if !self.file.closed.is_empty() {
                self.arrived = Some((window, Instant::now() + NEW_WINDOW_SETTLES));
            }
            return;
        }
        // The news may be old by now
        if !menu_open && owner_of(win::front_window()) == owner {
            let steps = with_stash(|s| s.focused(owner as WindowId));
            self.carry_out(&steps, true);
        }
    }

    /// Some programs open a window where the last one was closed. That is out of reach if it was stashed then.
    fn fetch_if_stranded(&mut self, window: HWND) {
        let Some(program) = win::program_name(window).filter(|_| win::is_ordinary(window) && !contains(window)) else {
            return;
        };
        let screens = win::screens();
        let frame = win::usual_frame(window);
        if let Some(before) = self.file.take_closed(&program, &frame, &screens) {
            put_back(window, before, &screens);
            self.save();
        }
    }

    /// How long until there is something to do.
    pub fn wait(&self) -> u32 {
        let mut wait = u32::MAX;
        let mut until = |at: Instant| {
            wait = wait.min(at.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
        };
        if let Some((_, at)) = self.arrived {
            until(at);
        }
        if count() > 0 {
            until(self.looked + LOOK_EVERY);
        }
        wait
    }

    /// Goes on with everything. `holds` is set while the menu is open or a window is being dragged.
    pub fn tick(&mut self, holds: bool) {
        if let Some((window, _)) = self.arrived.take_if(|(_, at)| *at <= Instant::now()) {
            self.fetch_if_stranded(window);
        }
        if BRING_BACK.swap(false, Ordering::AcqRel) {
            self.bring_all_back(true);
        }
        if self.looked.elapsed() < LOOK_EVERY || count() == 0 {
            return;
        }
        self.looked = Instant::now();
        // Nothing is where it belongs while it still moves
        if !mover::is_idle() {
            return;
        }
        let settings = shared::settings();
        if self.follow_screens(&settings) || holds {
            return;
        }
        let away = self.check_places(&settings);
        let unseen = [&away[..], &self.under_fullscreen()].concat();
        cover::hide_only(&unseen);
        mark::hide_only(&unseen);
        if mover::is_idle() {
            with_stash(|s| s.windows.clone()).iter().filter(|w| !unseen.contains(&w.id)).for_each(mark::follow);
        }
        let around = self.around(away);
        let steps = with_stash(|s| s.decide(&around));
        self.carry_out(&steps, settings.stash_focus);
    }

    /// Those whose strips would show in front of a game or a video.
    fn under_fullscreen(&mut self) -> Vec<WindowId> {
        if self.looked_for_fullscreen.elapsed() >= LOOK_FOR_FULLSCREEN_EVERY {
            self.looked_for_fullscreen = Instant::now();
            let windows = win::ordinary_windows();
            let is_under = |w: &Stashed| {
                let strip = w.hidden.intersection(&w.screen.work_area);
                // A small pinned window may be in front of the video
                let counts = |o: HWND| !contains(o) && (!pin::contains(o as WindowId) || win::covers(o, &w.screen));
                let is_there = |o: &&HWND| counts(**o) && win::placement(**o).frame.intersects(&strip);
                windows.iter().find(is_there).is_some_and(|&o| win::covers(o, &w.screen))
            };
            let hidden = with_stash(|s| s.windows.clone()).into_iter().filter(|w| !w.is_out);
            self.under_fullscreen = hidden.filter(is_under).map(|w| w.id).collect();
        }
        // Some may have come out since then
        self.under_fullscreen.retain(|&id| with_stash(|s| s.get(id).is_some_and(|w| !w.is_out)));
        self.under_fullscreen.clone()
    }

    /// Returns whether the screens are changing.
    fn follow_screens(&mut self, settings: &Settings) -> bool {
        if self.looked_at_screens.elapsed() >= LOOK_AT_SCREENS_EVERY {
            self.looked_at_screens = Instant::now();
            let screens = win::screens();
            if screens == self.screens || screens.is_empty() {
                self.new_screens = None;
            } else if self.new_screens.as_ref() == Some(&screens) {
                // Windows has finished its own moving about by now
                self.screens = screens;
                self.new_screens = None;
                self.rearrange(settings);
                return true;
            } else {
                self.new_screens = Some(screens);
            }
        }
        if layout(settings) != self.layout && self.new_screens.is_none() {
            self.rearrange(settings);
        }
        self.new_screens.is_some()
    }

    fn rearrange(&mut self, settings: &Settings) {
        self.layout = layout(settings);
        let (moved, gone) = with_stash(|s| s.rearrange(&self.screens, settings.stash_strip));
        let in_use = win::front_window();
        for w in &gone {
            bring_back(w, settings, &self.screens);
        }
        if !gone.is_empty() {
            mover::keep_in_front(in_use);
        }
        self.save();
        slide_to_places(&moved);
    }

    /// Looks for windows that were closed or moved. Returns those that can't be seen.
    fn check_places(&mut self, settings: &Settings) -> Vec<WindowId> {
        let windows = with_stash(|s| s.windows.clone());
        let mut away = Vec::new();
        for w in &windows {
            let window = w.id as HWND;
            // SAFETY: safe with any value
            if unsafe { IsWindow(window) } == 0 || win::process_of(window) != w.process {
                with_stash(|s| s.remove(w.id));
                if !w.is_out {
                    self.file.add_closed(Saved::from(w));
                }
                self.save();
            } else if !win::is_ordinary(window) || mover::is_held(window) {
                away.push(w.id);
            } else {
                let place = win::placement(window);
                let drift = with_stash(|s| s.check(w.id, &place, &self.screens, settings.stash_strip));
                if with_stash(|s| s.get(w.id).is_some_and(|now| now.shown != w.shown)) {
                    // The file says where it comes back to
                    self.save();
                }
                match drift {
                    Drift::None => {}
                    Drift::Correct => slide_to_places(&[w.id]),
                    Drift::Gone => {
                        self.forget(window);
                        if !place.maximized && is_stranded(&place.frame, &self.screens) {
                            bring_back(w, settings, &self.screens);
                        }
                    }
                }
            }
        }
        away
    }

    fn around(&self, away: Vec<WindowId>) -> Around {
        let (x, y) = win::cursor_position();
        let front = win::front_window();
        let focused = owner_of(front);
        Around {
            now: now(),
            pointer: (x.into(), y.into()),
            pointed: Some(owner_of(win::part_at(x, y)) as WindowId),
            focused: Some(focused as WindowId),
            busy: win::is_any_button_held() || (contains(focused) && (front != focused || win::is_in_menu(front))),
            quiet: win::is_ordinary(front) && win::is_fullscreen(front),
            away,
        }
    }

    fn carry_out(&mut self, steps: &[Step], focus: bool) {
        if steps.is_empty() {
            return;
        }
        let hiding: Vec<WindowId> = steps.iter().filter(|s| !s.out).map(|s| s.id).collect();
        let slides = with_stash(|s| {
            let slide = |step: &Step| s.get(step.id).map(Slide::to_place);
            steps.iter().filter_map(slide).collect()
        });
        if let Some(s) = steps.iter().find(|s| s.out) {
            pin::lift(s.id as HWND);
        }
        match steps.iter().find(|s| s.out) {
            Some(s) if focus => mover::focus(s.id as HWND),
            Some(s) => {
                self.give_focus_away(&hiding);
                mover::raise(s.id as HWND);
            }
            None => self.give_focus_away(&hiding),
        }
        mover::slide(slides);
    }

    /// Typing into a hidden window would be a nasty surprise.
    fn give_focus_away(&self, from: &[WindowId]) {
        let front = owner_of(win::front_window());
        if !from.contains(&(front as WindowId)) {
            return;
        }
        let used_before = USED_BEFORE.load(Ordering::Acquire) as HWND;
        let is_fine = |&w: &HWND| win::is_ordinary(w) && !contains(w) && !from.contains(&(w as WindowId));
        let next = Some(used_before).filter(is_fine).or_else(|| win::ordinary_windows().into_iter().find(is_fine));
        mover::focus(next.unwrap_or_else(win::desktop));
    }
}

fn layout(s: &Settings) -> (f64, bool) {
    (s.stash_strip, s.stash_returns_home)
}

fn slide_to_places(ids: &[WindowId]) {
    let slides: Vec<Slide> = with_stash(|s| {
        let slide = |&id: &WindowId| s.get(id).map(Slide::to_place);
        ids.iter().filter_map(slide).collect()
    });
    if !slides.is_empty() {
        mover::slide(slides);
    }
}
