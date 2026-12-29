//! Drives the finished program with simulated input and checks where a real window ends up.
//!
//! Usage: `loopwin-e2e path\to\loopwin.exe [show menu|show hold]`. Takes over the mouse and keyboard for a few seconds.
//! It uses its own settings, so yours are left alone, but quit LoopWin first.
//!
//! `loopwin-e2e update ...` tests updating instead, see `update.rs`.

#[cfg(windows)]
mod update;

#[cfg(not(windows))]
fn main() {
    eprintln!("This test only runs on Windows.");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("update") {
        update::main();
    }
    windows::main();
}

#[cfg(windows)]
mod windows {
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::channel;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    type Edges = [i32; 4];

    static BACK_CLICKS: AtomicU32 = AtomicU32::new(0);
    static LEFT_CLICKS: AtomicU32 = AtomicU32::new(0);
    static F13_PRESSES: AtomicU32 = AtomicU32::new(0);
    const F13: u16 = 0x7C;
    const HOME: Edges = [300, 200, 900, 650];

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn wait(ms: u64) {
        sleep(Duration::from_millis(ms));
    }

    unsafe extern "system" fn procedure(w: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            WM_XBUTTONDOWN => _ = BACK_CLICKS.fetch_add(1, Ordering::SeqCst),
            WM_LBUTTONDOWN => _ = LEFT_CLICKS.fetch_add(1, Ordering::SeqCst),
            WM_KEYDOWN if wparam == F13 as usize => _ = F13_PRESSES.fetch_add(1, Ordering::SeqCst),
            _ => {}
        }
        // SAFETY: passes on what Windows gave us
        unsafe { DefWindowProcW(w, message, wparam, lparam) }
    }

    /// Opens an ordinary window on a thread of its own, so that it responds while the test waits.
    fn open_window(title: &'static str) -> HWND {
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            // SAFETY: plain Win32 calls with strings that outlive them
            unsafe {
                let class = wide(title);
                let module = GetModuleHandleW(std::ptr::null());
                let info = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: module,
                    lpszClassName: class.as_ptr(),
                    hbrBackground: 6 as _,
                    hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&info);
                let (x, y, w, h) = (HOME[0], HOME[1], HOME[2] - HOME[0], HOME[3] - HOME[1]);
                let none = std::ptr::null_mut();
                let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
                let p = class.as_ptr();
                let window = CreateWindowExW(0, p, p, style, x, y, w, h, none, none, module, std::ptr::null());
                sender.send(window as isize).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&mut message, none, 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
            }
        });
        receiver.recv().unwrap() as HWND
    }

    fn send(input: INPUT) {
        // SAFETY: the pointer, count and size describe `input`
        assert_eq!(unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) }, 1, "could not send input");
        wait(15);
    }

    fn key(code: u16, down: bool) {
        let extended = matches!(code, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RCONTROL);
        let flags = if down { 0 } else { KEYEVENTF_KEYUP } | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
        let ki = KEYBDINPUT { wVk: code, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 };
        send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
    }

    fn tap(code: u16) {
        key(code, true);
        key(code, false);
    }

    fn mouse(flags: u32, data: i32) {
        let mi = MOUSEINPUT { dx: 0, dy: 0, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 };
        send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
    }

    fn click() {
        mouse(MOUSEEVENTF_LEFTDOWN, 0);
        mouse(MOUSEEVENTF_LEFTUP, 0);
    }

    /// Moves in small steps through real input, as a hand would.
    fn move_to(x: i32, y: i32) {
        let mut from = POINT::default();
        // SAFETY: the pointer outlives the call
        let (w, h) = unsafe {
            GetCursorPos(&mut from);
            (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
        };
        for i in 1..=9 {
            // The last ones repeat the end point, in case Wine reports an old position late
            if i > 6 {
                wait(50);
            }
            let i = i.min(6);
            let (px, py) = (from.x + (x - from.x) * i / 6, from.y + (y - from.y) * i / 6);
            // Rounded up, so the pointer lands on the exact pixel
            let mi = MOUSEINPUT {
                dx: (px * 65536 + w - 1) / w,
                dy: (py * 65536 + h - 1) / h,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                time: 0,
                dwExtraInfo: 0,
            };
            send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
            // Changes nothing on Windows. Wine otherwise jumps back to where the pointer of the X server is.
            // SAFETY: always safe to call
            unsafe { SetCursorPos(px, py) };
        }
    }

    fn edges(window: HWND) -> Edges {
        let mut r = RECT::default();
        // SAFETY: the pointers and size describe `r`
        unsafe {
            let size = size_of::<RECT>() as u32;
            if DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut r).cast(), size) != 0 {
                GetWindowRect(window, &mut r);
            }
        }
        [r.left, r.top, r.right, r.bottom]
    }

    fn put_home(window: HWND) {
        // SAFETY: the window exists for the whole test
        unsafe {
            ShowWindow(window, SW_RESTORE);
            let (w, h) = (HOME[2] - HOME[0], HOME[3] - HOME[1]);
            SetWindowPos(window, std::ptr::null_mut(), HOME[0], HOME[1], w, h, SWP_NOZORDER);
            SetForegroundWindow(window);
        }
        wait(150);
    }

    struct Checks {
        failed: u32,
    }

    impl Checks {
        fn check(&mut self, name: &str, ok: bool, details: String) {
            println!("{} {name}{}", if ok { "ok    " } else { "FAILED" }, if ok { String::new() } else { details });
            self.failed += u32::from(!ok);
        }

        fn is_at(&mut self, name: &str, window: HWND, wanted: Edges) {
            let started = Instant::now();
            let close = || edges(window).iter().zip(wanted).all(|(a, b)| (a - b).abs() <= 1);
            while !close() && started.elapsed() < Duration::from_secs(2) {
                wait(20);
            }
            // It should also stay there
            wait(150);
            self.check(name, close(), format!(": is at {:?}, not {wanted:?}", edges(window)));
        }
    }

    fn overlays() -> usize {
        let class = wide("LoopWinOverlay");
        let mut found = std::ptr::null_mut();
        let mut visible = 0;
        // SAFETY: the string outlives the calls
        unsafe {
            loop {
                found = FindWindowExW(std::ptr::null_mut(), found, class.as_ptr(), std::ptr::null());
                if found.is_null() {
                    return visible;
                }
                visible += (IsWindowVisible(found) != 0) as usize;
            }
        }
    }

    fn start(program: &str) -> Child {
        let folder = std::env::temp_dir().join("loopwin-e2e");
        std::fs::create_dir_all(folder.join("LoopWin")).unwrap();
        let settings =
            r#"{ "click_trigger": "F13", "hold_trigger": "Right Ctrl", "excluded_apps": [], "check_updates": false }"#;
        std::fs::write(folder.join("LoopWin").join("settings.json"), settings).unwrap();
        let _ = std::fs::remove_file(folder.join("LoopWin").join("usage.json"));
        let child = Command::new(program).arg("--background").env("APPDATA", folder).spawn().expect("could not start");
        wait(1200);
        child
    }

    pub fn main() {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        // SAFETY: always safe to call
        unsafe { SetProcessDPIAware() };
        let other = open_window("Other window");
        let window = open_window("Test window");
        let mut program = start(&arguments[0]);

        let mut work = RECT::default();
        // SAFETY: the pointer outlives the call
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) };
        let (l, t, r, b) = (work.left, work.top, work.right, work.bottom);
        let (mx, my) = (l + (r - l) / 2, t + (b - t) / 2);
        let left_half = [l, t, mx, b];

        if let Some(what) = arguments.get(2) {
            put_home(window);
            move_to(600, 450);
            if what == "hold" {
                key(VK_RCONTROL, true);
                tap(VK_UP);
                tap(VK_RIGHT);
            } else {
                tap(F13);
                move_to(680, 450);
            }
            wait(4000);
            let _ = program.kill();
            std::process::exit(0);
        }

        let mut c = Checks { failed: 0 };
        put_home(window);
        move_to(600, 450);

        tap(F13);
        wait(150);
        c.check("one click opens the menu and keeps it open", overlays() == 1, format!(": {} overlays", overlays()));
        move_to(520, 450);
        wait(150);
        c.check("moving shows a preview", overlays() == 2, format!(": {} overlays", overlays()));
        let clicks = LEFT_CLICKS.load(Ordering::SeqCst);
        click();
        c.is_at("a click places the window on the left half", window, left_half);
        c.check("that click doesn't reach the app", LEFT_CLICKS.load(Ordering::SeqCst) == clicks, String::new());
        c.check("neither does the trigger", F13_PRESSES.load(Ordering::SeqCst) == 0, String::new());
        wait(200);
        c.check("the menu closes", overlays() == 0, format!(": {} overlays", overlays()));

        let choose_left = || {
            move_to(mx / 2, my);
            tap(F13);
            move_to(mx / 2 - 80, my);
        };
        choose_left();
        click();
        c.is_at("choosing left again makes it a third", window, [l, t, l + (r - l + 1) / 3, b]);

        put_home(window);
        move_to(600, 450);
        tap(F13);
        move_to(660, 390);
        tap(F13);
        c.is_at("a second press of the trigger places it too", window, [mx, t, r, my]);

        put_home(window);
        let home = edges(window);
        move_to(600, 450);
        tap(F13);
        move_to(520, 450);
        tap(VK_ESCAPE);
        c.is_at("Esc changes nothing", window, home);
        c.check("and closes the menu", overlays() == 0, format!(": {} overlays", overlays()));
        tap(F13);
        move_to(600, 450);
        mouse(MOUSEEVENTF_RIGHTDOWN, 0);
        mouse(MOUSEEVENTF_RIGHTUP, 0);
        c.is_at("a right click changes nothing", window, home);

        move_to(600, 450);
        key(F13, true);
        move_to(600, 540);
        key(F13, false);
        c.is_at("pressing and dragging works in one go", window, [l, my, r, b]);

        put_home(window);
        move_to(600, 450);
        tap(F13);
        move_to(620, 450);
        click();
        wait(400);
        // SAFETY: the window exists
        c.check("the middle maximizes", unsafe { IsZoomed(window) } != 0, String::new());
        key(VK_RCONTROL, true);
        tap(VK_LEFT);
        key(VK_RCONTROL, false);
        c.is_at("holding Ctrl with an arrow moves a maximized window", window, left_half);
        key(VK_RCONTROL, true);
        tap(b'Z' as u16);
        key(VK_RCONTROL, false);
        wait(400);
        // SAFETY: the window exists
        c.check("undo maximizes it again", unsafe { IsZoomed(window) } != 0, String::new());

        put_home(window);
        move_to(600, 450);
        tap(F13);
        move_to(520, 450);
        mouse(MOUSEEVENTF_WHEEL, -120);
        click();
        c.is_at("the wheel goes to the next size", window, [l, t, l + (r - l + 1) / 3, b]);

        put_home(window);
        move_to(600, 450);
        BACK_CLICKS.store(0, Ordering::SeqCst);
        for button in [XBUTTON1, XBUTTON2] {
            mouse(MOUSEEVENTF_XDOWN, button as i32);
            mouse(MOUSEEVENTF_XUP, button as i32);
        }
        wait(200);
        let backs = BACK_CLICKS.load(Ordering::SeqCst);
        c.check("back and forward still reach the app", backs == 2, format!(": {backs} of 2"));

        let before = edges(other);
        put_home(window);
        move_to(600, 450);
        for _ in 0..5 {
            tap(F13);
            tap(F13);
        }
        wait(500);
        c.check(
            "opening and closing without moving does nothing",
            edges(window) == home,
            format!(": {:?}", edges(window)),
        );
        c.check("other windows never move", edges(other) == before, String::new());
        let usage = std::env::temp_dir().join("loopwin-e2e").join("LoopWin").join("usage.json");
        let usage = std::fs::read_to_string(usage).unwrap_or_default();
        c.check(
            "each placed window is counted, and nothing else",
            usage.contains("\"total\": 8,"),
            format!(": {usage}"),
        );
        let running = matches!(program.try_wait(), Ok(None));
        c.check("the program is still running", running, String::new());
        let _ = program.kill();

        if c.failed > 0 {
            println!("{} checks failed", c.failed);
        }
        std::process::exit(i32::from(c.failed > 0));
    }
}
