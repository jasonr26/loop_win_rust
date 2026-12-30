//! What the threads share: the settings, and what the settings window needs to know about the rest.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock};

use loopwin_core::action::Direction;
use loopwin_core::input::{Trigger, TriggerKind};
use loopwin_core::keys::Chord;
use loopwin_core::session::History;
use loopwin_core::settings::Settings;
use loopwin_core::text::{self, tf};
use loopwin_core::usage::Usage;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Messages for the main window.
pub const WM_INPUT_EVENTS: u32 = WM_APP + 1;
pub const WM_TRAY: u32 = WM_APP + 2;
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 3;
pub const WM_NOTICE: u32 = WM_APP + 4;
pub const WM_REFRESH: u32 = WM_APP + 5;
/// Sent by the setup, so it can replace the program. Its number is also in `packaging/setup.nsi`.
pub const WM_QUIT_APP: u32 = WM_APP + 6;
/// A person started or stopped dragging a window by its title bar or edges. `lparam` is the window.
pub const WM_DRAG_START: u32 = WM_APP + 7;
pub const WM_DRAG_END: u32 = WM_APP + 8;
/// Another window came to the front. `lparam` is that window.
pub const WM_SWITCHED: u32 = WM_APP + 9;

static SETTINGS: LazyLock<RwLock<Arc<Settings>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Settings::load(&settings_path()))));
static HISTORY: LazyLock<Mutex<History>> = LazyLock::new(Mutex::default);
static USAGE: LazyLock<Mutex<Usage>> = LazyLock::new(|| Mutex::new(Usage::load(&usage_path())));
static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());
static MAIN_WINDOW: AtomicIsize = AtomicIsize::new(0);
static UNSAVED: AtomicBool = AtomicBool::new(false);
pub static PAUSED: AtomicBool = AtomicBool::new(false);
pub static MENU_OPEN: AtomicBool = AtomicBool::new(false);
/// The ring is on the screen, or a window is being dragged.
pub static BUSY: AtomicBool = AtomicBool::new(false);

/// A short message from the tray icon.
pub struct Notice {
    pub text: String,
    /// Whether a click on it opens the About page, where updates are.
    pub about_update: bool,
}

/// Locks even if another thread panicked while holding the lock, since a stuck keyboard hook would be worse.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn settings_path() -> PathBuf {
    let folder = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    folder.join("LoopWin").join("settings.json")
}

fn usage_path() -> PathBuf {
    settings_path().with_file_name("usage.json")
}

pub fn usage() -> Usage {
    lock(&USAGE).clone()
}

/// Counts an action that was carried out.
pub fn count(action: Direction) {
    let mut usage = lock(&USAGE);
    usage.add(action);
    // It is only a number for fun, so a full disk is no reason to bother anyone
    let _ = usage.save(&usage_path());
    drop(usage);
    crate::ui::refresh();
}

pub fn settings() -> Arc<Settings> {
    SETTINGS.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Puts new settings to use at once. They reach the disk with [`save_settings`].
pub fn apply_settings(new: Settings) {
    use_language(&new);
    *SETTINGS.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(new);
    UNSAVED.store(true, Ordering::Release);
    crate::hooks::configure();
    share_snapping();
}

/// Shows every text in the language that a person chose, or else in the one of Windows.
pub fn use_language(settings: &Settings) {
    static OF_WINDOWS: LazyLock<Vec<String>> = LazyLock::new(crate::win::languages);
    let wanted = text::pick(&settings.language, &OF_WINDOWS);
    // English is better than empty boxes
    text::set_language(if crate::ui::fonts::can_show(wanted) { wanted } else { "en" });
}

/// Only one of LoopWin and Windows snaps dragged windows, unless a person wants both.
pub fn share_snapping() {
    let s = settings();
    crate::win::pause_windows_snapping(s.drag_to_snap && !s.windows_snaps_too && !PAUSED.load(Ordering::Relaxed));
}

/// Whether something moves that a person looks at, so that the pictures in the settings should leave the way for it.
pub fn is_busy() -> bool {
    BUSY.load(Ordering::Relaxed) || !crate::mover::is_idle()
}

/// Whether LoopWin never ran here before. The first call also makes sure that it is no longer so.
pub fn is_first_start() -> bool {
    let first = !settings_path().exists();
    if first {
        UNSAVED.store(true, Ordering::Release);
        save_settings();
    }
    first
}

/// Writes the settings if they changed since the last time.
pub fn save_settings() {
    if UNSAVED.swap(false, Ordering::AcqRel)
        && let Err(e) = settings().save(&settings_path())
    {
        notify(tf("notice.not-saved", &[("problem", &e)]));
    }
}

pub fn triggers(s: &Settings) -> [Trigger; 2] {
    [
        Trigger {
            kind: TriggerKind::Click,
            chord: Chord::parse(&s.click_trigger),
            twice: s.click_twice,
            keeps_job: s.click_keeps_job,
        },
        Trigger {
            kind: TriggerKind::Hold,
            chord: Chord::parse(&s.hold_trigger),
            twice: s.hold_twice,
            keeps_job: s.hold_keeps_job,
        },
    ]
}

pub fn history() -> MutexGuard<'static, History> {
    lock(&HISTORY)
}

pub fn set_main_window(window: isize) {
    MAIN_WINDOW.store(window, Ordering::Release);
}

/// Wakes the main thread.
pub fn post(message: u32) {
    post_about(message, 0);
}

/// Wakes the main thread with something to say about a window.
pub fn post_about(message: u32, about: isize) {
    let window = MAIN_WINDOW.load(Ordering::Acquire);
    if window != 0 {
        // SAFETY: a stale handle only makes this fail
        unsafe { PostMessageW(window as _, message, 0, about) };
    }
}

pub fn notify(text: impl Into<String>) {
    lock(&NOTICES).push(Notice { text: text.into(), about_update: false });
    post(WM_NOTICE);
}

pub fn notify_about_update(text: impl Into<String>) {
    lock(&NOTICES).push(Notice { text: text.into(), about_update: true });
    post(WM_NOTICE);
}

pub fn take_notices() -> Vec<Notice> {
    std::mem::take(&mut lock(&NOTICES))
}
