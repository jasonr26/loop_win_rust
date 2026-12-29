//! Looks for a newer version on GitHub, and replaces this one when asked to.
//!
//! Nothing is installed without a click. When anything goes wrong, this version stays in place.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use std::{fs, io};

use loopwin_core::update::{
    Download, Form, NEWEST, NEWEST_FROM_API, Release, Version, remember_told, told_about, unpack,
};

use crate::shared::{self, MENU_OPEN, WM_QUIT_APP, lock};
use crate::{net, ui, win};

/// The network may need a moment after Windows starts.
const FIRST_LOOK: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const LOOK_AGAIN_AFTER_FAILURE: Duration = Duration::from_secs(60 * 60);
const MAX_ANSWER: u64 = 1 << 20;

/// Builds that test updating ask another server, and update as soon as they can. Set only while building such a test.
const TEST_SERVER: Option<&str> = option_env!("LOOPWIN_TEST_UPDATES");

/// Arguments for the next version, from this one or from the setup.
pub const CHECK: &str = "--check";
const UPDATED: &str = "--updated";
const UPDATE_FAILED: &str = "--update-failed";
const AFTER: &str = "--after";

#[derive(Clone, Debug, Default)]
pub enum State {
    /// Not looked yet.
    #[default]
    Unknown,
    Looking,
    Newest,
    Found(Release),
    /// How much has arrived, from 0 to 1.
    Downloading(Release, f32),
    Installing(Release),
    /// What went wrong, and the release if it was about installing one.
    Failed(String, Option<Release>),
}

#[derive(Clone, Copy, PartialEq)]
enum Request {
    Look,
    Install,
}

static STATE: Mutex<State> = Mutex::new(State::Unknown);
static REQUEST: Mutex<Option<Request>> = Mutex::new(None);
static REQUESTED: Condvar = Condvar::new();

pub fn state() -> State {
    lock(&STATE).clone()
}

fn set_state(state: State) {
    *lock(&STATE) = state;
    ui::refresh();
}

/// The version that is waiting to be installed.
pub fn newer() -> Option<Version> {
    match &*lock(&STATE) {
        State::Found(r) | State::Failed(_, Some(r)) => Some(r.version),
        _ => None,
    }
}

pub fn look_now() {
    request(Request::Look);
}

pub fn install() {
    request(Request::Install);
}

fn request(what: Request) {
    *lock(&REQUEST) = Some(what);
    REQUESTED.notify_all();
}

/// Waits until the version that this one replaces has ended. Comes before anything else.
pub fn wait_for_old_version() {
    let mut arguments = std::env::args().skip_while(|a| a != AFTER).skip(1);
    if let Some(process) = arguments.next().and_then(|a| a.parse().ok()) {
        win::wait_for_process(process, Duration::from_secs(15));
    }
}

pub fn start() {
    let version = Version::current();
    if std::env::args().any(|a| a == UPDATED) {
        shared::notify(format!("LoopWin is now version {version}."));
    }
    if std::env::args().any(|a| a == UPDATE_FAILED) {
        shared::notify(format!("The update didn't work, so LoopWin {version} is still in place."));
    }
    std::thread::Builder::new().name("updates".into()).spawn(run).expect("could not start a thread");
}

fn run() {
    let mut next_look = Instant::now() + if TEST_SERVER.is_some() { Duration::ZERO } else { FIRST_LOOK };
    let mut cleaned = false;
    loop {
        let request = {
            // Also looks now and then whether the PC slept past the time, or the setting changed
            let wait = next_look.saturating_duration_since(Instant::now()).clamp(MOMENT, Duration::from_secs(600));
            let guard = lock(&REQUEST);
            let waited = REQUESTED.wait_timeout_while(guard, wait, |r| r.is_none());
            waited.unwrap_or_else(|e| e.into_inner()).0.take()
        };
        match request {
            Some(Request::Install) => install_found(),
            Some(Request::Look) => next_look = Instant::now() + look(true),
            None if Instant::now() >= next_look => {
                if !cleaned {
                    clean_up();
                    cleaned = true;
                }
                let wait = if shared::settings().check_updates || TEST_SERVER.is_some() {
                    look(false)
                } else {
                    Duration::from_secs(60)
                };
                next_look = Instant::now() + wait;
            }
            None => {}
        }
        if TEST_SERVER.is_some() && matches!(state(), State::Found(_)) {
            install_found();
        }
    }
}

const MOMENT: Duration = Duration::from_millis(50);

/// Returns how long to wait until the next time.
fn look(by_hand: bool) -> Duration {
    let before = state();
    set_state(State::Looking);
    let found = ask()
        .map_err(|e| format!("LoopWin couldn't reach GitHub: {}", describe(&e)))
        .and_then(|answer| read(&answer).ok_or_else(|| "GitHub gave an answer that LoopWin can't read.".into()));
    let (state, wait) = match found {
        Ok(release) if release.version > Version::current() => {
            if !by_hand {
                tell_about(release.version);
            }
            (State::Found(release), LOOK_EVERY)
        }
        Ok(_) => (State::Newest, LOOK_EVERY),
        Err(problem) if by_hand => (State::Failed(problem, None), LOOK_AGAIN_AFTER_FAILURE),
        // Nobody asked, so nobody is bothered
        Err(_) => (before, LOOK_AGAIN_AFTER_FAILURE),
    };
    set_state(state);
    wait
}

fn ask() -> io::Result<Vec<u8>> {
    let get = |url| net::get(url, MAX_ANSWER, |_| {});
    match get(TEST_SERVER.unwrap_or(NEWEST)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && TEST_SERVER.is_none() => get(NEWEST_FROM_API),
        answer => answer,
    }
}

fn read(answer: &[u8]) -> Option<Release> {
    match TEST_SERVER {
        Some(server) => Release::with_files_at(answer, server.rsplit_once('/')?.0),
        None => Release::from_json(answer),
    }
}

fn tell_about(version: Version) {
    let path = shared::settings_path().with_file_name("told-about.txt");
    if told_about(&path) != Some(version) {
        let _ = remember_told(&path, version);
        shared::notify_about_update(format!("LoopWin {version} is out. Click here to see what's new."));
    }
}

fn install_found() {
    let (State::Found(release) | State::Failed(_, Some(release))) = state() else { return };
    let failed = |problem: String| set_state(State::Failed(problem, Some(release.clone())));
    let form = form();
    let Some(download) = release.download(form) else {
        return failed("This release has no file that LoopWin can install.".into());
    };
    let progress = |done: u64| {
        let share = done as f32 / download.size.max(1) as f32;
        set_state(State::Downloading(release.clone(), share.min(1.0)));
    };
    progress(0);
    let file = match net::get(&download.url, download.size, progress) {
        Ok(file) => file,
        Err(e) => return failed(format!("The download didn't work: {}", describe(&e))),
    };
    if !download.matches(&file) {
        return failed("The download isn't the same as the file on GitHub, so LoopWin didn't use it.".into());
    }
    set_state(State::Installing(release.clone()));
    // Nothing happens to an open menu
    while MENU_OPEN.load(Ordering::Relaxed) {
        std::thread::sleep(MOMENT);
    }
    let result = match form {
        Form::Setup => run_setup(download, &file),
        Form::Portable => replace_files(&file),
    };
    if let Err(e) = result {
        failed(format!("The update couldn't be installed: {}", describe(&e)));
    }
}

fn describe(e: &io::Error) -> String {
    let text = e.to_string();
    // The numbers of Windows are only useful when it has no words for them
    let text = text.split(" (os error").next().filter(|t| !t.is_empty()).unwrap_or(&text);
    let text = text.trim_end_matches('.').to_owned();
    match e.raw_os_error() {
        // Numbers from the network functions, whose words are elsewhere
        Some(12002) => "it took too long.".into(),
        Some(12007 | 12029 | 12030) => "there is no connection.".into(),
        Some(12175) => "the connection isn't safe.".into(),
        Some(n @ 12000..13000) => format!("network error {n}."),
        _ => text + ".",
    }
}

fn program() -> io::Result<(PathBuf, PathBuf)> {
    let exe = std::env::current_exe()?;
    let folder = exe.parent().ok_or(io::ErrorKind::NotFound)?.to_owned();
    Ok((exe, folder))
}

/// Tells an installed copy from one that was only extracted.
pub fn form() -> Form {
    let same = |a: &Path, b: &Path| fs::canonicalize(a).ok().is_some_and(|a| fs::canonicalize(b).ok() == Some(a));
    let installed = program().is_ok_and(|(_, folder)| {
        folder.join("uninstall.exe").exists()
            && win::install_folder().is_some_and(|installed| same(&folder, Path::new(&installed)))
    });
    if installed { Form::Setup } else { Form::Portable }
}

fn download_folder() -> PathBuf {
    std::env::temp_dir().join("LoopWin-update")
}

/// The setup closes LoopWin, replaces it, and starts it again. Returns only if that didn't happen.
fn run_setup(download: &Download, file: &[u8]) -> io::Result<()> {
    let folder = download_folder();
    fs::create_dir_all(&folder)?;
    let setup = folder.join(&download.name);
    fs::write(&setup, file)?;
    let status = Command::new(&setup).arg("/S").current_dir(&folder).status();
    let _ = fs::remove_file(&setup);
    let status = status?;
    Err(io::Error::other(format!("the setup stopped with number {}", status.code().unwrap_or(-1))))
}

/// Puts the new files in place of these, and starts the new version. Windows allows renaming a running program.
fn replace_files(zip: &[u8]) -> io::Result<()> {
    let files = unpack(zip).ok_or_else(|| io::Error::other("the download is incomplete"))?;
    let (exe, folder) = program()?;
    let (new, old) = (folder.join("loopwin.new.exe"), folder.join("loopwin.old.exe"));
    let put_new = || {
        fs::write(&new, &files[0].1)?;
        // Finds out now if Windows doesn't let it start
        if Command::new(&new).arg(CHECK).status()?.success() {
            Ok(())
        } else {
            Err(io::Error::other("the new version doesn't start on this PC"))
        }
    };
    let swap = || {
        put_new()?;
        let _ = fs::remove_file(&old);
        fs::rename(&exe, &old)?;
        let id = std::process::id().to_string();
        let started = fs::rename(&new, &exe)
            .and_then(|()| Command::new(&exe).args(["--background", UPDATED, AFTER, &id]).spawn());
        if started.is_err() {
            let _ = fs::remove_file(&exe);
            fs::rename(&old, &exe)?;
        }
        started
    };
    if let Err(e) = swap() {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    // Texts. LoopWin works without them.
    for (name, bytes) in &files[1..] {
        let _ = fs::write(folder.join(name), bytes);
    }
    shared::post(WM_QUIT_APP);
    Ok(())
}

/// Removes what the last update left behind.
fn clean_up() {
    let _ = fs::remove_dir_all(download_folder());
    if let Ok((_, folder)) = program() {
        let _ = fs::remove_file(folder.join("loopwin.old.exe"));
    }
}
