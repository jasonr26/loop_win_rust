//! What the threads share: the settings, and what the settings window needs to know about the rest.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock};

use loopwin_core::input::TriggerKind;
use loopwin_core::keys::Chord;
use loopwin_core::session::History;
use loopwin_core::settings::Settings;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Messages for the main window.
pub const WM_INPUT_EVENTS: u32 = WM_APP + 1;
pub const WM_TRAY: u32 = WM_APP + 2;
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 3;
pub const WM_NOTICE: u32 = WM_APP + 4;
pub const WM_REFRESH: u32 = WM_APP + 5;

static SETTINGS: LazyLock<RwLock<Arc<Settings>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Settings::load(&settings_path()))));
static HISTORY: LazyLock<Mutex<History>> = LazyLock::new(Mutex::default);
static NOTICES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static MAIN_WINDOW: AtomicIsize = AtomicIsize::new(0);
static UNSAVED: AtomicBool = AtomicBool::new(false);
pub static PAUSED: AtomicBool = AtomicBool::new(false);

/// Locks even if another thread panicked while holding the lock, since a stuck keyboard hook would be worse.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn settings_path() -> PathBuf {
    let folder = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    folder.join("LoopWin").join("settings.json")
}

pub fn settings() -> Arc<Settings> {
    SETTINGS.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Puts new settings to use at once. They reach the disk with [`save_settings`].
pub fn apply_settings(new: Settings) {
    *SETTINGS.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(new);
    UNSAVED.store(true, Ordering::Release);
    crate::hooks::configure();
}

/// Writes the settings if they changed since the last time.
pub fn save_settings() {
    if UNSAVED.swap(false, Ordering::AcqRel)
        && let Err(e) = settings().save(&settings_path())
    {
        notify(format!("The settings could not be saved: {e}"));
    }
}

pub fn triggers(settings: &Settings) -> [(TriggerKind, Chord); 2] {
    [
        (TriggerKind::Click, Chord::parse(&settings.click_trigger)),
        (TriggerKind::Hold, Chord::parse(&settings.hold_trigger)),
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
    let window = MAIN_WINDOW.load(Ordering::Acquire);
    if window != 0 {
        // SAFETY: a stale handle only makes this fail
        unsafe { PostMessageW(window as _, message, 0, 0) };
    }
}

/// Shows a short message from the tray icon.
pub fn notify(text: impl Into<String>) {
    lock(&NOTICES).push(text.into());
    post(WM_NOTICE);
}

pub fn take_notices() -> Vec<String> {
    std::mem::take(&mut lock(&NOTICES))
}
