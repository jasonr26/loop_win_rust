//! Looks for Logitech mice and listens to the buttons that Windows doesn't see.
//!
//! Does nothing at all unless such a button is the trigger, or a trigger is being picked.

use std::collections::{BTreeSet, HashMap};
use std::ffi::CString;
use std::io;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use loopwin_core::hidpp::{Hub, LOGITECH_VENDOR, Link, Mouse};

use crate::hooks;
use crate::shared::lock;

/// How often to look for mice that were plugged in or woke up.
const SCAN_EVERY: Duration = Duration::from_secs(4);
/// How often to check that the mouse still reports its buttons here.
const CHECK_EVERY: Duration = Duration::from_secs(30);

#[derive(Clone, Default, PartialEq)]
struct Wanted {
    buttons: BTreeSet<u16>,
    recording: bool,
    /// Only find out which mice there are.
    looking: bool,
}

impl Wanted {
    fn is_empty(&self) -> bool {
        self.buttons.is_empty() && !self.recording && !self.looking
    }
}

#[derive(Clone, Default)]
pub struct Status {
    /// Mice that are being listened to.
    pub mice: Vec<Mouse>,
    /// Whether every mouse was looked at since listening started.
    pub ready: bool,
    /// Whether another app uses the trigger button too.
    pub shared: bool,
}

static WANTED: Mutex<Option<Wanted>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();
static STATUS: Mutex<Status> = Mutex::new(Status { mice: Vec::new(), ready: false, shared: false });
static STOPPING: Mutex<bool> = Mutex::new(false);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub fn status() -> Status {
    lock(&STATUS).clone()
}

fn update(change: impl FnOnce(&mut Wanted)) {
    change(lock(&WANTED).get_or_insert_default());
    CHANGED.notify_all();
}

pub fn set_wanted(buttons: BTreeSet<u16>) {
    update(|w| w.buttons = buttons);
}

pub fn set_recording(recording: bool) {
    update(|w| w.recording = recording);
}

/// Keeps [`status`] up to date even when no button is needed.
pub fn set_looking(looking: bool) {
    update(|w| w.looking = looking);
}

pub fn start() {
    let thread = std::thread::Builder::new().name("hid".into()).spawn(run).expect("could not start a thread");
    *lock(&THREAD) = Some(thread);
}

/// Gives the buttons back to the mouse. Waits for that, so a button isn't left dead after quitting.
pub fn stop() {
    {
        // Held so the thread can't miss this between checking and falling asleep
        let _wanted = lock(&WANTED);
        *lock(&STOPPING) = true;
        CHANGED.notify_all();
    }
    let thread = lock(&THREAD).take();
    if let Some(thread) = thread {
        let _ = thread.join();
    }
}

struct DeviceLink(HidDevice);

fn as_io(e: hidapi::HidError) -> io::Error {
    io::Error::other(e)
}

impl Link for DeviceLink {
    fn write(&mut self, message: &[u8]) -> io::Result<()> {
        self.0.write(message).map(|_| ()).map_err(as_io)
    }

    fn read(&mut self, buffer: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.0.read_timeout(buffer, timeout.as_millis().max(1) as i32).map_err(as_io)
    }
}

struct Listener {
    /// Dropping this stops the listener.
    wanted: Sender<Wanted>,
    state: Arc<Mutex<ListenerState>>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct ListenerState {
    mice: Vec<Mouse>,
    ready: bool,
    shared: bool,
}

fn run() {
    let mut listeners: HashMap<CString, Listener> = HashMap::new();
    let mut api: Option<HidApi> = None;
    let mut sent = Wanted::default();
    loop {
        if *lock(&STOPPING) {
            close_all(&mut listeners);
            return;
        }
        let wanted = lock(&WANTED).clone().unwrap_or_default();
        if wanted.is_empty() {
            close_all(&mut listeners);
            *lock(&STATUS) = Status::default();
        } else {
            listeners.retain(|_, l| !l.thread.is_finished());
            if wanted != sent {
                for l in listeners.values() {
                    let _ = l.wanted.send(wanted.clone());
                }
            }
            scan(&mut api, &mut listeners, &wanted);
            publish_status(&listeners);
        }
        sent = wanted;

        // Statuses change soon after a start, so look again sooner until every mouse has answered
        let settled = sent.is_empty() || listeners.values().all(|l| lock(&l.state).ready);
        let guard = lock(&WANTED);
        if guard.clone().unwrap_or_default() == sent && !*lock(&STOPPING) {
            let wait = match (sent.is_empty(), settled) {
                (true, _) => Duration::from_secs(3600),
                (_, true) => SCAN_EVERY,
                _ => Duration::from_millis(200),
            };
            drop(CHANGED.wait_timeout(guard, wait));
        }
    }
}

fn close_all(listeners: &mut HashMap<CString, Listener>) {
    let threads: Vec<_> = listeners.drain().map(|(_, l)| l.thread).collect();
    for t in threads {
        let _ = t.join();
    }
}

fn publish_status(listeners: &HashMap<CString, Listener>) {
    let mut status = Status { ready: true, ..Default::default() };
    for l in listeners.values() {
        let s = lock(&l.state);
        status.mice.extend(s.mice.iter().cloned());
        status.ready &= s.ready;
        status.shared |= s.shared;
    }
    *lock(&STATUS) = status;
}

fn scan(api: &mut Option<HidApi>, listeners: &mut HashMap<CString, Listener>, wanted: &Wanted) {
    let found = match api {
        Some(a) => a.refresh_devices().is_ok(),
        None => {
            *api = HidApi::new().ok();
            api.is_some()
        }
    };
    let Some(api) = api.as_ref().filter(|_| found) else { return };
    for info in api.device_list() {
        // HID++ lives on a vendor page. Receivers have a second one there for short messages, which isn't needed.
        let (page, usage) = (info.usage_page(), info.usage());
        let speaks_hidpp = info.vendor_id() == LOGITECH_VENDOR && page >= 0xFF00 && (page, usage) != (0xFF00, 0x0001);
        if !speaks_hidpp || listeners.contains_key(info.path()) {
            continue;
        }
        let Ok(device) = info.open_device(api) else { continue };
        let (sender, receiver) = channel();
        let _ = sender.send(wanted.clone());
        let state = Arc::new(Mutex::new(ListenerState::default()));
        let for_thread = state.clone();
        let thread = std::thread::Builder::new()
            .name("mouse".into())
            .spawn(move || listen(DeviceLink(device), &receiver, &for_thread))
            .expect("could not start a thread");
        listeners.insert(info.path().to_owned(), Listener { wanted: sender, state, thread });
    }
}

fn listen(link: DeviceLink, wanted: &Receiver<Wanted>, state: &Mutex<ListenerState>) {
    let opened = Hub::open(link);
    lock(state).ready = true;
    let Ok(mut hub) = opened else { return };
    if !hub.has_devices() {
        // Maybe asleep, or not a mouse. Ending here makes the next scan try again, so wait a little first.
        let _ = wanted.recv_timeout(SCAN_EVERY);
        return;
    }
    lock(state).mice = hub.mice();

    let mut last_check = std::time::Instant::now();
    loop {
        loop {
            match wanted.try_recv() {
                Ok(w) => hub.listen(w.buttons, w.recording),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    pass_on(hub.close());
                    return;
                }
            }
        }
        if last_check.elapsed() > CHECK_EVERY {
            last_check = std::time::Instant::now();
            if hub.sync().is_err() {
                break;
            }
        }
        match hub.poll(Duration::from_millis(100)) {
            Ok(events) => pass_on(events),
            Err(_) => break,
        }
        lock(state).shared = !hub.shared().is_empty();
    }
    // The mouse went away. The next scan opens it again when it is back.
    pass_on(hub.release_all());
}

fn pass_on(events: Vec<loopwin_core::hidpp::ButtonEvent>) {
    for e in events {
        hooks::hidden_button(e.key, e.down);
    }
}
