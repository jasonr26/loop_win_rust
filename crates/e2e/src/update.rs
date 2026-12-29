//! Lets the finished program update itself from a small server on this PC, and checks what is left afterwards.
//!
//! Usage: `loopwin-e2e update old.exe new-portable.zip [old-setup.exe new-setup.exe broken-setup.exe]`
//!
//! The old program has to be built with `LOOPWIN_TEST_UPDATES=http://127.0.0.1:47123/latest`, which makes it ask this
//! server and update by itself. The broken setup holds a program that doesn't start. With the setups, this installs
//! LoopWin and removes it again, so it stops if LoopWin is installed already.

use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{fs, thread};

use loopwin_core::update::unpack;
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};

const VERSION: &str = "99.0.0";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// What the server gives out: the setup, the portable zip, and whether to lie about their checksums.
#[derive(Clone, Default)]
struct Files {
    setup: Vec<u8>,
    portable: Vec<u8>,
    wrong: bool,
}

fn answer(files: &Files) -> String {
    let asset = |name: &str, bytes: &[u8]| {
        let mut digest = Sha256::digest(bytes);
        digest[0] ^= files.wrong as u8;
        let digest = digest.iter().fold(String::new(), |mut text, b| {
            let _ = write!(text, "{b:02x}");
            text
        });
        format!(r#"{{"name": "LoopWin-{VERSION}-{name}", "size": {}, "digest": "sha256:{digest}"}}"#, bytes.len())
    };
    let (setup, portable) = (asset("setup.exe", &files.setup), asset("portable.zip", &files.portable));
    format!(r#"{{"tag_name": "v{VERSION}", "body": "- A test", "assets": [{setup}, {portable}]}}"#)
}

/// Returns the list of files that were asked for.
fn serve(files: Arc<Mutex<Files>>) -> Arc<Mutex<Vec<String>>> {
    let listener = TcpListener::bind("127.0.0.1:47123").expect("another program uses the port of this test");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut piece = [0; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut piece) {
                    Ok(n) if n > 0 => request.extend_from_slice(&piece[..n]),
                    _ => break,
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let path = request.split(' ').nth(1).unwrap_or_default();
            let files = files.lock().unwrap().clone();
            let (status, bytes) = match path {
                "/latest" => ("200 OK", answer(&files).into_bytes()),
                "/v99.0.0/LoopWin-99.0.0-setup.exe" => ("200 OK", files.setup),
                "/v99.0.0/LoopWin-99.0.0-portable.zip" => ("200 OK", files.portable),
                _ => ("404 Not Found", Vec::new()),
            };
            log.lock().unwrap().push(path.to_owned());
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&bytes));
        }
    });
    asked
}

/// The number of the running LoopWin, and its file.
fn running() -> Option<(u32, PathBuf, HWND)> {
    let mut id = 0;
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the pointers outlive the calls, and the handle is closed
    unsafe {
        let window = FindWindowW(wide("LoopWinMain").as_ptr(), std::ptr::null());
        if window.is_null() {
            return None;
        }
        GetWindowThreadProcessId(window, &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
        CloseHandle(process);
        (ok != 0).then(|| (id, PathBuf::from(String::from_utf16_lossy(&path[..length as usize])), window))
    }
}

/// A path can also be written in a short form, such as `C:\Users\RUNNER~1`.
fn same(a: &Path, b: &Path) -> bool {
    fs::canonicalize(a).is_ok_and(|a| fs::canonicalize(b).is_ok_and(|b| a == b))
}

fn quit() {
    if let Some((_, _, window)) = running() {
        // SAFETY: safe with any window
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
    wait_until(5, || running().is_none());
    // Windows lets go of the file a moment later
    thread::sleep(Duration::from_millis(500));
}

fn wait_until(seconds: u64, mut done: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while !done() {
        if started.elapsed() > Duration::from_secs(seconds) {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    true
}

fn installed(name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LoopWin");
    let (out, none) = (buffer.as_mut_ptr().cast(), std::ptr::null_mut());
    // SAFETY: the pointers outlive the call, and `size` is the size of `buffer`
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, none, out, &mut size)
    };
    let end = buffer.iter().position(|&c| c == 0)?;
    (status == 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}

/// A portable zip in which one of the files is something else.
fn zip_with(program: &[u8]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for name in loopwin_core::update::PORTABLE_FILES {
        zip.start_file(format!("LoopWin/{name}"), options).unwrap();
        zip.write_all(if name == "loopwin.exe" { program } else { b"text" }).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

struct Test {
    files: Arc<Mutex<Files>>,
    asked: Arc<Mutex<Vec<String>>>,
    data: PathBuf,
    failed: u32,
}

impl Test {
    fn check(&mut self, name: &str, ok: bool) {
        println!("{} {name}", if ok { "ok    " } else { "FAILED" });
        if !ok {
            println!("       running: {:?}, asked for: {:?}", running(), self.asked.lock().unwrap());
        }
        self.failed += u32::from(!ok);
    }

    /// Starts the program and waits until it has fetched the update with this ending.
    fn start(&mut self, program: &Path, files: Files, ending: &str) -> u32 {
        *self.files.lock().unwrap() = files;
        self.asked.lock().unwrap().clear();
        let child = Command::new(program).arg("--background").env("APPDATA", &self.data).spawn();
        let id = child.expect("could not start the old program").id();
        let asked = self.asked.clone();
        let fetched = wait_until(20, || asked.lock().unwrap().iter().any(|p| p.ends_with(ending)));
        self.check("the old program finds the update", fetched);
        id
    }

    /// Checks that an update which can't work leaves everything as it was.
    fn stays(&mut self, what: &str, program: &Path, old: &[u8], files: Files, ending: &str) {
        println!("{what}");
        self.start(program, files, ending);
        thread::sleep(Duration::from_secs(4));
        self.check("the old program is still running", running().is_some_and(|r| same(&r.1, program)));
        self.check("its file hasn't changed", fs::read(program).is_ok_and(|bytes| bytes == old));
        let left = ["loopwin.new.exe", "loopwin.old.exe"].iter().any(|n| program.with_file_name(n).exists());
        self.check("nothing is left behind", !left);
        quit();
    }

    /// Checks that the old version comes back after the setup already replaced it.
    fn returns(&mut self, what: &str, program: &Path, old: &[u8], files: Files, ending: &str) {
        println!("{what}");
        let id = self.start(program, files, ending);
        // Or it would try again and again
        self.files.lock().unwrap().wrong = true;
        let restarted = wait_until(40, || running().is_some_and(|r| r.0 != id && same(&r.1, program)));
        self.check("the old program runs again", restarted);
        self.check("its file hasn't changed", fs::read(program).is_ok_and(|bytes| bytes == old));
        self.check("nothing is left behind", !program.with_file_name("loopwin.old.exe").exists());
        thread::sleep(Duration::from_secs(3));
        quit();
    }

    /// Checks that the new version takes over.
    fn updates(&mut self, what: &str, program: &Path, new: &[u8], files: Files, ending: &str) {
        println!("{what}");
        let settings = self.data.join("LoopWin").join("settings.json");
        let before = fs::read(&settings).unwrap();
        let id = self.start(program, files, ending);
        let restarted = wait_until(40, || running().is_some_and(|r| r.0 != id && same(&r.1, program)));
        self.check("the new version starts from the same place", restarted);
        self.check("its file is the new one", fs::read(program).is_ok_and(|bytes| bytes == new));
        self.check("the settings are kept", fs::read(&settings).unwrap() == before);
        // The new version tidies up a little later
        let old = program.with_file_name("loopwin.old.exe");
        self.check("the old file is removed", wait_until(40, || !old.exists()));
        quit();
    }
}

pub fn main() -> ! {
    let given: Vec<PathBuf> = std::env::args_os().skip(2).map(PathBuf::from).collect();
    if running().is_some() || (given.len() > 2 && installed("InstallLocation").is_some()) {
        eprintln!("Quit and remove LoopWin first.");
        std::process::exit(2);
    }
    let folder = std::env::temp_dir().join("loopwin-e2e-update");
    let _ = fs::remove_dir_all(&folder);
    let data = folder.join("data");
    fs::create_dir_all(data.join("LoopWin")).unwrap();
    let settings = r#"{ "click_trigger": "F13", "window_gap": 7.0, "check_updates": false }"#;
    fs::write(data.join("LoopWin").join("settings.json"), settings).unwrap();

    let old = fs::read(&given[0]).expect("the old program");
    let portable = fs::read(&given[1]).expect("the new portable version");
    let new = unpack(&portable).expect("the new portable version is complete")[0].1.clone();
    assert!(old != new, "both programs are the same");

    let files = Arc::new(Mutex::new(Files::default()));
    let mut t = Test { asked: serve(files.clone()), files, data, failed: 0 };

    let program = folder.join("My apps").join("loopwin.exe");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(&program, &old).unwrap();
    fs::write(program.with_file_name("mine.txt"), "mine").unwrap();
    let zip = "portable.zip";
    let good = Files { portable: portable.clone(), ..Default::default() };
    t.stays("Portable, wrong checksum", &program, &old, Files { wrong: true, ..good.clone() }, zip);
    let broken = Files { portable: zip_with(b"This is not a program"), ..Default::default() };
    t.stays("Portable, new version doesn't start", &program, &old, broken, zip);
    t.updates("Portable", &program, &new, good, zip);
    let mine = fs::read(program.with_file_name("mine.txt")).is_ok_and(|text| text == b"mine");
    t.check("other files in the folder are left alone", mine);
    let readme = fs::read(program.with_file_name("README.md")).is_ok_and(|text| text.starts_with(b"# LoopWin"));
    t.check("the texts are there too", readme);

    if let [_, _, old_setup, new_setup, broken_setup] = given.as_slice() {
        let install = |setup: &Path| Command::new(setup).arg("/S").status().is_ok_and(|s| s.success());
        println!("Setup");
        t.check("the old version installs", install(old_setup));
        let program = PathBuf::from(installed("InstallLocation").expect("installed")).join("loopwin.exe");
        let ending = "setup.exe";
        let good = Files { setup: fs::read(new_setup).expect("the new setup"), ..Default::default() };
        t.stays("Setup, wrong checksum", &program, &old, Files { wrong: true, ..good.clone() }, ending);
        let broken = Files { setup: b"This is not a program".to_vec(), ..Default::default() };
        t.stays("Setup, download isn't a program", &program, &old, broken, ending);
        let broken = Files { setup: fs::read(broken_setup).expect("the broken setup"), ..Default::default() };
        t.returns("Setup, new version doesn't start", &program, &old, broken, ending);
        t.updates("Setup", &program, &new, good, ending);
        let removed = Command::new(program.with_file_name("uninstall.exe")).arg("/S").status().is_ok();
        t.check("LoopWin can be removed", removed && wait_until(15, || !program.exists()));
    }

    let _ = fs::remove_dir_all(&folder);
    if t.failed > 0 {
        println!("{} checks failed", t.failed);
    }
    std::process::exit(i32::from(t.failed > 0));
}
