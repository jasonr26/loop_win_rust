//! Drives the finished program with simulated input and checks where a real window ends up.
//!
//! Usage: `loopwin-e2e path\to\loopwin.exe [buttons|stash|pin|screens|commands|show menu|show hold]`. Takes over the mouse and keyboard for a few seconds.
//! It uses its own settings, so yours are left alone, but quit LoopWin first.
//!
//! `buttons` tests triggers that keep their normal job, double clicks and shortcuts without the menu.
//!
//! `stash` tests tucking windows behind the screen edges, and that all of them come back.
//!
//! `pin` tests windows that stay in front of all others, also together with stashed ones.
//!
//! `commands` tests commands such as `loopwin run left-half`.
//!
//! `screens` tests the same at the edge between two screens. It needs a second one right beside the main one.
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
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::channel;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    type Edges = [i32; 4];

    static BACK_CLICKS: AtomicU32 = AtomicU32::new(0);
    static LEFT_CLICKS: AtomicU32 = AtomicU32::new(0);
    static MIDDLE_DOWNS: AtomicU32 = AtomicU32::new(0);
    static MIDDLE_UPS: AtomicU32 = AtomicU32::new(0);
    static F13_PRESSES: AtomicU32 = AtomicU32::new(0);
    const F13: u16 = 0x7C;
    const HOME: Edges = [300, 200, 900, 650];

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn wait(ms: u64) {
        sleep(Duration::from_millis(ms));
    }

    fn is_wine() -> bool {
        // SAFETY: the strings outlive the calls, and this library is always loaded
        unsafe {
            GetProcAddress(GetModuleHandleW(wide("ntdll").as_ptr()), c"wine_get_version".as_ptr().cast()).is_some()
        }
    }

    /// Whether Windows snaps windows that are dragged to an edge.
    fn windows_snaps() -> bool {
        let mut on = 0i32;
        // SAFETY: the pointer outlives the call
        unsafe { SystemParametersInfoW(SPI_GETDOCKMOVING, 0, (&raw mut on).cast(), 0) };
        on != 0
    }

    /// "Show window contents while dragging". Without it, a window only moves once it is let go.
    fn shows_dragged_windows() -> bool {
        let mut on = 0i32;
        // SAFETY: the pointer outlives the call
        unsafe { SystemParametersInfoW(SPI_GETDRAGFULLWINDOWS, 0, (&raw mut on).cast(), 0) };
        on != 0
    }

    /// Only until the person signs out.
    fn show_dragged_windows(on: bool) {
        // SAFETY: this one takes no pointer
        unsafe { SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, on as u32, std::ptr::null_mut(), 0) };
    }

    fn announce(window: HWND, event: u32) {
        // SAFETY: always safe to call
        unsafe { NotifyWinEvent(event, window, OBJID_WINDOW, 0) };
    }

    /// The window for which a plain request to leave the top does nothing, as can happen with Windows itself.
    static STUBBORN: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn procedure(w: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            WM_XBUTTONDOWN => _ = BACK_CLICKS.fetch_add(1, Ordering::SeqCst),
            WM_MBUTTONDOWN => _ = MIDDLE_DOWNS.fetch_add(1, Ordering::SeqCst),
            WM_MBUTTONUP => _ = MIDDLE_UPS.fetch_add(1, Ordering::SeqCst),
            WM_LBUTTONDOWN => _ = LEFT_CLICKS.fetch_add(1, Ordering::SeqCst),
            // Wine moves windows like Windows does, but doesn't tell other programs
            WM_ENTERSIZEMOVE if is_wine() => announce(w, EVENT_SYSTEM_MOVESIZESTART),
            WM_EXITSIZEMOVE if is_wine() => announce(w, EVENT_SYSTEM_MOVESIZEEND),
            WM_ACTIVATE if is_wine() && wparam as u32 & 0xFFFF != WA_INACTIVE => announce(w, EVENT_SYSTEM_FOREGROUND),
            WM_KEYDOWN if wparam == F13 as usize => _ = F13_PRESSES.fetch_add(1, Ordering::SeqCst),
            WM_WINDOWPOSCHANGING if STUBBORN.load(Ordering::SeqCst) == w as isize => {
                // SAFETY: Windows passes a valid pointer with this message
                let change = unsafe { &mut *(lparam as *mut WINDOWPOS) };
                if change.hwndInsertAfter == HWND_NOTOPMOST {
                    change.flags |= SWP_NOZORDER;
                }
            }
            _ => {}
        }
        // SAFETY: passes on what Windows gave us
        unsafe { DefWindowProcW(w, message, wparam, lparam) }
    }

    /// Opens an ordinary window on a thread of its own, so that it responds while the test waits.
    fn open_window(title: &'static str) -> HWND {
        open_window_at(title, HOME)
    }

    fn open_window_at(title: &'static str, place: Edges) -> HWND {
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
                let (x, y, w, h) = (place[0], place[1], place[2] - place[0], place[3] - place[1]);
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

    impl Checks {
        fn finish(&self) -> ! {
            if self.failed > 0 {
                println!("{} checks failed", self.failed);
            }
            std::process::exit(i32::from(self.failed > 0));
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

    /// Whether a window has a border right in front of it, or `None` if there is no border anywhere.
    fn has_border(window: HWND) -> Option<bool> {
        let class = wide("LoopWinMark");
        let mut found = std::ptr::null_mut();
        let mut any = None;
        // SAFETY: the string outlives the calls, and a stale handle gives null
        unsafe {
            loop {
                found = FindWindowExW(std::ptr::null_mut(), found, class.as_ptr(), std::ptr::null());
                if found.is_null() {
                    return any;
                }
                if IsWindowVisible(found) != 0 {
                    let (mark, inside) = (edges(found), edges(window));
                    let around =
                        mark[0] < inside[0] && mark[1] < inside[1] && mark[2] > inside[2] && mark[3] > inside[3];
                    any = Some(any == Some(true) || (around && GetWindow(found, GW_HWNDNEXT) == window));
                }
            }
        }
    }

    /// The visible windows that LoopWin made for a purpose.
    fn helpers(class: &str) -> Vec<HWND> {
        let class = wide(class);
        let mut found = Vec::new();
        let mut last = std::ptr::null_mut();
        loop {
            // SAFETY: the string outlives the call, and a null window means the first one
            last = unsafe { FindWindowExW(std::ptr::null_mut(), last, class.as_ptr(), std::ptr::null()) };
            if last.is_null() {
                return found;
            }
            // SAFETY: safe with any value
            if unsafe { IsWindowVisible(last) } != 0 {
                found.push(last);
            }
        }
    }

    /// Whether frosted glass is right behind a window and as large as what can be seen of it.
    fn is_frosted(window: HWND) -> bool {
        // SAFETY: a stale handle gives null
        let next = unsafe { GetWindow(window, GW_HWNDNEXT) };
        helpers("LoopWinGlass").contains(&next) && edges(next) == edges(window) && is_on_top(next)
    }

    /// What Windows blends the window with, unless it is solid.
    fn opacity(window: HWND) -> Option<u8> {
        let (mut color, mut alpha, mut flags) = (0, 0, 0);
        // SAFETY: the pointers outlive the call
        let known = unsafe {
            GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0
                && GetLayeredWindowAttributes(window, &mut color, &mut alpha, &mut flags) != 0
        };
        known.then_some(alpha)
    }

    /// Whether the strip of a hidden window is what can be seen at a point, with its border beside it.
    fn strip_shows(x: i32, y: i32) -> bool {
        let mut name = [0u16; 32];
        // SAFETY: the pointer and size describe `name`
        let n = unsafe { GetClassNameW(WindowFromPoint(POINT { x, y }), name.as_mut_ptr(), 32) };
        let class = wide("LoopWinMark");
        // SAFETY: the string outlives the calls
        let has_mark = unsafe {
            let mut mark = FindWindowExW(std::ptr::null_mut(), std::ptr::null_mut(), class.as_ptr(), std::ptr::null());
            while !mark.is_null() {
                let e = edges(mark);
                let on_top = GetWindowLongW(mark, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
                if IsWindowVisible(mark) != 0 && on_top && e[0] <= x && x < e[2] && e[1] <= y && y < e[3] {
                    break;
                }
                mark = FindWindowExW(std::ptr::null_mut(), mark, class.as_ptr(), std::ptr::null());
            }
            !mark.is_null()
        };
        has_mark && String::from_utf16_lossy(&name[..n as usize]) == "LoopWinCover"
    }

    /// A strip has to show in front of a maximized window, but not in front of a video. `point` is on the strip.
    fn check_in_front(c: &mut Checks, hidden: HWND, other: HWND, (x, y): (i32, i32)) {
        let before = edges(hidden);
        // SAFETY: the windows exist
        unsafe {
            ShowWindow(other, SW_MAXIMIZE);
            SetForegroundWindow(other);
        }
        wait(700);
        c.check("the strip shows in front of a maximized window", strip_shows(x, y), String::new());
        c.check("which stays in use", front() == other && edges(hidden) == before, String::new());
        // SAFETY: the windows exist, and `info` outlives the call
        let style = unsafe {
            ShowWindow(other, SW_RESTORE);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut info);
            let (s, style) = (info.rcMonitor, GetWindowLongW(other, GWL_STYLE));
            SetWindowLongW(other, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as i32);
            SetWindowPos(other, HWND_TOP, s.left, s.top, s.right - s.left, s.bottom - s.top, SWP_FRAMECHANGED);
            style
        };
        wait(700);
        c.check("but not in front of a full-screen one", !strip_shows(x, y), String::new());
        // SAFETY: the window exists
        unsafe { SetWindowLongW(other, GWL_STYLE, style) };
        put_home(other);
        wait(700);
        c.check("and it is back afterwards", strip_shows(x, y), String::new());
    }

    /// Every place a window is at while something happens.
    fn watch(window: HWND, during: impl FnOnce()) -> Vec<Edges> {
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            let id = window as isize;
            let stop = &stop;
            let seen = s.spawn(move || {
                let mut seen = vec![edges(id as HWND)];
                while !stop.load(Ordering::SeqCst) {
                    let now = edges(id as HWND);
                    if seen.last() != Some(&now) {
                        seen.push(now);
                    }
                    wait(2);
                }
                seen
            });
            during();
            stop.store(true, Ordering::SeqCst);
            seen.join().unwrap()
        })
    }

    /// Takes a window by its title bar and drags it, without letting go.
    fn drag(window: HWND, x: i32, y: i32) {
        let [left, top, right, _] = edges(window);
        move_to(left + (right - left) / 4, top + 12);
        mouse(MOUSEEVENTF_LEFTDOWN, 0);
        move_to(x, y);
    }

    /// Moves there again first, since Wine soon falls back to where the pointer of the X server is.
    fn drop_at(x: i32, y: i32) {
        move_to(x, y);
        mouse(MOUSEEVENTF_LEFTUP, 0);
    }

    fn size([left, top, right, bottom]: Edges) -> (i32, i32) {
        (right - left, bottom - top)
    }

    fn start(program: &str, glide: bool) -> Child {
        start_with(
            program,
            &format!(r#""click_trigger": "F13", "hold_trigger": "Right Ctrl", "glide": {glide}, "drag_to_snap": true"#),
        )
    }

    fn start_with(program: &str, settings: &str) -> Child {
        let folder = std::env::temp_dir().join("loopwin-e2e");
        std::fs::create_dir_all(folder.join("LoopWin")).unwrap();
        let settings = format!(r#"{{ "check_updates": false, "language": "en", {settings} }}"#);
        std::fs::write(folder.join("LoopWin").join("settings.json"), settings).unwrap();
        let _ = std::fs::remove_file(folder.join("LoopWin").join("usage.json"));
        let child = Command::new(program).arg("--background").env("APPDATA", folder).spawn().expect("could not start");
        wait(2500);
        child
    }

    /// How often the app got the middle button pressed and let go since the last time.
    fn middle_clicks() -> (u32, u32) {
        wait(100);
        (MIDDLE_DOWNS.swap(0, Ordering::SeqCst), MIDDLE_UPS.swap(0, Ordering::SeqCst))
    }

    fn middle(down: bool) {
        mouse(if down { MOUSEEVENTF_MIDDLEDOWN } else { MOUSEEVENTF_MIDDLEUP }, 0);
    }

    fn middle_click() {
        middle(true);
        middle(false);
    }

    fn buttons(program: &str, window: HWND, [l, t, r, b]: Edges) -> ! {
        let mut c = Checks { failed: 0 };
        let (mx, left_third) = (l + (r - l) / 2, l + (r - l + 1) / 3);
        let left_half = [l, t, mx, b];
        let shortcuts = r#""shortcuts": [
            { "keys": "Ctrl + Alt + Left", "action": { "direction": "Cycle", "steps": [
                { "direction": "LeftHalf" }, { "direction": "LeftThird" }] } },
            { "keys": "X", "action": { "direction": "Maximize" } }]"#;
        let mut child = start_with(program, &format!(r#""hold_trigger": "Middle mouse button", {shortcuts}"#));

        put_home(window);
        let home = edges(window);
        move_to(600, 450);
        middle_clicks();
        middle_click();
        let got = middle_clicks();
        c.check("a quick middle click reaches the app once", got == (1, 1), format!(": {got:?}"));
        // Windows waits for LoopWin before it goes on, so this shows if the pointer stalls
        let started = Instant::now();
        for _ in 0..5 {
            middle_click();
        }
        let took = started.elapsed();
        c.check("without stalling the mouse", took < Duration::from_millis(700), format!(": {took:?}"));
        let got = middle_clicks();
        c.check("and so do five in a row", got == (5, 5), format!(": {got:?}"));
        wait(300);
        c.check("and opens no menu", overlays() == 0, format!(": {} overlays", overlays()));

        middle(true);
        wait(400);
        c.check("holding the button opens the menu", overlays() == 1, format!(": {} overlays", overlays()));
        move_to(520, 450);
        middle(false);
        c.is_at("letting go at a side places the window", window, left_half);
        let got = middle_clicks();
        c.check("the app gets nothing of that", got == (0, 0), format!(": {got:?}"));

        put_home(window);
        move_to(600, 450);
        middle(true);
        move_to(600, 540);
        middle(false);
        c.is_at("pressing and dragging works at once", window, [l, t + (b - t) / 2, r, b]);
        middle_clicks();

        put_home(window);
        move_to(600, 450);
        middle(true);
        wait(400);
        middle(false);
        c.is_at("holding without moving changes nothing", window, home);
        let got = middle_clicks();
        c.check("and isn't a click either", got == (0, 0), format!(": {got:?}"));

        let press = || {
            key(VK_LCONTROL, true);
            key(VK_LMENU, true);
            let started = Instant::now();
            tap(VK_LEFT);
            let took = started.elapsed();
            let shown = overlays();
            key(VK_LMENU, false);
            key(VK_LCONTROL, false);
            (shown, took)
        };
        let (shown, took) = press();
        c.is_at("a shortcut places the window without the menu", window, left_half);
        c.check("and shows nothing", shown == 0, format!(": {shown} overlays"));
        c.check("without stalling the keyboard", took < Duration::from_millis(200), format!(": {took:?}"));
        press();
        c.is_at("pressing it again goes to the next size", window, [l, t, left_third, b]);
        put_home(window);
        tap(b'X' as u16);
        c.is_at("a shortcut without Ctrl, Alt or Win is ignored", window, home);
        let _ = child.kill();
        let _ = child.wait();

        let twice = r#""click_trigger": "Middle mouse button", "click_twice": true, "hold_trigger": """#;
        child = start_with(program, twice);
        put_home(window);
        move_to(600, 450);
        middle_clicks();
        middle_click();
        wait(900);
        let got = middle_clicks();
        c.check("with a double click, a single one reaches the app", got == (1, 1), format!(": {got:?}"));
        c.check("without a menu", overlays() == 0, format!(": {} overlays", overlays()));
        middle_click();
        middle_click();
        wait(150);
        c.check("the double click opens the menu", overlays() == 1, format!(": {} overlays", overlays()));
        move_to(520, 450);
        click();
        c.is_at("and a click places the window", window, left_half);
        let got = middle_clicks();
        c.check("the app gets nothing of the double click", got == (0, 0), format!(": {got:?}"));
        put_home(window);
        move_to(600, 450);
        middle(true);
        move_to(500, 500);
        let got = middle_clicks();
        c.check("dragging with the button reaches the app", got == (1, 0), format!(": {got:?}"));
        middle(false);
        let got = middle_clicks();
        c.check("and so does letting go", got == (0, 1), format!(": {got:?}"));
        c.check("the program is still running", matches!(child.try_wait(), Ok(None)), String::new());
        let _ = child.kill();
        c.finish()
    }

    fn hold_and_press(code: u16) {
        key(VK_RCONTROL, true);
        tap(code);
        key(VK_RCONTROL, false);
    }

    fn hold_shift_and_press(code: u16) {
        key(VK_RCONTROL, true);
        key(VK_SHIFT, true);
        tap(code);
        key(VK_SHIFT, false);
        key(VK_RCONTROL, false);
    }

    fn front() -> HWND {
        // SAFETY: always safe to call
        unsafe { GetForegroundWindow() }
    }

    /// Whether one window is in front of another.
    fn is_above(window: HWND, other: HWND) -> bool {
        let mut below = window;
        while !below.is_null() {
            // SAFETY: a stale handle gives null
            below = unsafe { GetWindow(below, GW_HWNDNEXT) };
            if below == other {
                return true;
            }
        }
        false
    }

    /// Every LoopWin that runs: the real one, and the one that waits for a crash.
    fn quit(program: &mut Child) -> bool {
        // SAFETY: the string outlives the calls
        unsafe { PostMessageW(FindWindowW(wide("LoopWinMain").as_ptr(), std::ptr::null()), WM_CLOSE, 0, 0) };
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            if !matches!(program.try_wait(), Ok(None)) {
                return true;
            }
            wait(50);
        }
        false
    }

    /// Makes the screen smaller, or puts it back. Returns its new size.
    fn change_screen(smaller: bool) -> Option<(i32, i32)> {
        let none = std::ptr::null_mut();
        // SAFETY: the pointers outlive the calls
        unsafe {
            if !smaller {
                ChangeDisplaySettingsExW(std::ptr::null(), std::ptr::null(), none, 0, std::ptr::null());
                return None;
            }
            let now = (GetSystemMetrics(SM_CXSCREEN) as u32, GetSystemMetrics(SM_CYSCREEN) as u32);
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..std::mem::zeroed() };
            let mut i = 0;
            while EnumDisplaySettingsW(std::ptr::null(), i, &mut mode) != 0 {
                i += 1;
                let size = (mode.dmPelsWidth, mode.dmPelsHeight);
                let fits = size.0 < now.0 && size.0 >= 1000 && size.1 <= now.1 && size.1 >= 700;
                if fits
                    && ChangeDisplaySettingsExW(std::ptr::null(), &mode, none, 0, std::ptr::null())
                        == DISP_CHANGE_SUCCESSFUL
                {
                    return Some((size.0 as i32, size.1 as i32));
                }
            }
            None
        }
    }

    fn stash(program: &str, window: HWND, other: HWND, [l, t, r, b]: Edges) -> ! {
        const STRIP: i32 = 20;
        const SETTINGS: &str = r#""hold_trigger": "Right Ctrl", "stash_returns_home": true"#;
        let mut c = Checks { failed: 0 };
        let file = std::env::temp_dir().join("loopwin-e2e").join("LoopWin").join("stash.json");
        let _ = std::fs::remove_file(&file);
        let mut child = start_with(program, SETTINGS);
        let (a, d, s, w) = (b'A' as u16, b'D' as u16, b'S' as u16, b'W' as u16);
        let (away_x, away_y) = (l + (r - l) * 3 / 4, t + 60);

        put_home(other);
        put_home(window);
        let home = edges(window);
        let (width, height) = size(home);
        let middle = (home[1] + home[3]) / 2;
        let hidden_left = [l + STRIP - width, home[1], l + STRIP, home[3]];
        let shown_left = [l, home[1], l + width, home[3]];
        move_to(away_x, away_y);
        let seen = watch(window, || {
            hold_and_press(a);
            wait(700);
        });
        c.is_at("a key hides the window behind the left edge", window, hidden_left);
        c.check("with a border", strip_shows(l + 5, middle), String::new());
        c.check("it glides there", seen.len() > 5, format!(": {seen:?}"));
        c.check("the window used before gets the keyboard", front() == other, String::new());
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        c.check("a file knows where it belongs", saved.contains(&home[0].to_string()), format!(": {saved}"));
        check_in_front(&mut c, window, other, (l + 5, middle));

        move_to(l, middle);
        wait(100);
        c.is_at("pointing at the edge slides it out", window, shown_left);
        c.check("ready to use", front() == window, String::new());
        c.check("still with its border", has_border(window) == Some(true), format!(": {:?}", has_border(window)));
        move_to(l + width / 2, middle);
        c.is_at("it stays while the pointer is on it", window, shown_left);
        move_to(away_x, away_y);
        c.is_at("and hides when the pointer leaves", window, hidden_left);
        c.check("giving the keyboard back", front() == other, String::new());
        move_to(l, home[1] / 2);
        c.is_at("the edge beside it does nothing", window, hidden_left);
        move_to(away_x, away_y);

        // SAFETY: the window exists
        unsafe { SetForegroundWindow(window) };
        c.is_at("switching to it slides it out too", window, shown_left);
        move_to(away_x - 40, away_y);
        c.is_at("and it stays, wherever the pointer is", window, shown_left);
        // SAFETY: the window exists
        unsafe { SetForegroundWindow(other) };
        c.is_at("until another window is used", window, hidden_left);

        hold_and_press(a);
        c.is_at("the same key again shows it", window, shown_left);
        c.check("ready to use too", front() == window, String::new());
        move_to(away_x, away_y);
        c.is_at("wherever the pointer is", window, shown_left);
        hold_and_press(a);
        c.is_at("and once more hides it", window, hidden_left);
        c.is_at("without a change to the other window", other, home);
        // SAFETY: the window exists
        unsafe { SetWindowPos(other, HWND_TOP, 350, 450, 600, 250, 0) };
        wait(200);
        let low = edges(other);
        hold_shift_and_press(a);
        let low_left = [l + STRIP - (low[2] - low[0]), low[1], l + STRIP, low[3]];
        c.is_at("with Shift, another one goes to the same edge", other, low_left);
        c.is_at("and the first stays there", window, hidden_left);
        hold_and_press(a);
        c.is_at("the key shows the newest", other, [l, low[1], l + low[2] - low[0], low[3]]);
        hold_and_press(a);
        c.is_at("then the older one", window, shown_left);
        c.is_at("instead of it", other, low_left);
        // SAFETY: the window exists
        unsafe { SetForegroundWindow(other) };
        wait(500);
        hold_and_press(w);
        c.is_at("that one comes back to where it was", other, low);
        hold_shift_and_press(a);
        c.is_at("another one can go there again", other, low_left);
        hold_shift_and_press(w);
        c.is_at("one key brings all of them back", window, home);
        c.is_at("the other one too", other, low);
        // SAFETY: the window exists
        unsafe { SetForegroundWindow(window) };
        wait(300);
        hold_and_press(a);
        c.is_at("then stashing works as before", window, hidden_left);
        put_home(other);

        // SAFETY: the window exists
        unsafe { SetForegroundWindow(window) };
        wait(500);
        hold_and_press(d);
        let hidden_right = [r - STRIP, home[1], r - STRIP + width, home[3]];
        move_to(away_x, away_y);
        c.is_at("it can go to the right edge from there", window, hidden_right);
        move_to(r - 1, middle);
        c.is_at("and come out", window, [r - width, home[1], r, home[3]]);
        hold_and_press(w);
        c.is_at("a key brings it back to where it was", window, home);
        move_to(l, middle);
        c.is_at("then the edge does nothing any more", window, home);
        move_to(away_x, away_y);

        hold_and_press(s);
        c.is_at("the bottom edge works", window, [home[0], b - STRIP, home[2], b - STRIP + height]);
        move_to((home[0] + home[2]) / 2, b - 1);
        c.is_at("in the same way", window, [home[0], b - height, home[2], b]);
        hold_and_press(b'Z' as u16);
        c.is_at("undo brings it back too", window, home);

        hold_and_press(a);
        wait(500);
        move_to(l, middle);
        wait(500);
        drag(window, 500, 300);
        c.check("without a border while it is dragged", has_border(window).is_none(), String::new());
        drop_at(500, 300);
        wait(200);
        let dropped = edges(window);
        move_to(away_x, away_y);
        c.is_at("dragging it away takes it out of the stash", window, dropped);
        c.check("and the border is gone", has_border(window).is_none(), String::new());

        // SAFETY: the window exists
        unsafe { ShowWindow(window, SW_MAXIMIZE) };
        wait(200);
        hold_and_press(a);
        wait(600);
        let now = edges(window);
        c.check("a maximized window can be stashed", now[2] == l + STRIP && now[0] < l, format!(": {now:?}"));
        c.check("LoopWin quits", quit(&mut child), String::new());
        wait(300);
        // SAFETY: the window exists
        c.check("and maximizes it again", unsafe { IsZoomed(window) } != 0, format!(": {:?}", edges(window)));

        child = start_with(program, SETTINGS);
        put_home(other);
        put_home(window);
        hold_and_press(a);
        c.is_at("it works again after a restart", window, hidden_left);
        // SAFETY: the window exists
        unsafe { SetForegroundWindow(other) };
        hold_and_press(d);
        c.is_at("another one goes to another edge", other, hidden_right);
        move_to(l, middle);
        c.is_at("the first comes out", window, shown_left);
        move_to(r - 1, middle);
        c.is_at("and hides when the other does", window, hidden_left);
        c.is_at("which is out now", other, [r - width, home[1], r, home[3]]);
        move_to(away_x, away_y);
        wait(700);
        let _ = child.kill();
        let _ = child.wait();
        c.is_at("a crash brings hidden windows back", window, home);
        c.is_at("all of them", other, home);

        child = start_with(program, SETTINGS);
        put_home(window);
        hold_and_press(a);
        c.is_at("it hides once more", window, hidden_left);
        // SAFETY: the window exists, and its thread closes it
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
        wait(400);
        let next = open_window_at("Next window", hidden_left);
        // SAFETY: the window exists
        unsafe { SetForegroundWindow(next) };
        c.is_at("a window that opens where a hidden one was closed is brought in reach", next, home);
        hold_and_press(d);
        wait(600);
        if let Some((width, height)) = change_screen(true) {
            wait(2500);
            let now = edges(next);
            let at_edge = now[0] < width && now[2] > width && now[3] <= height;
            c.check("a hidden window follows when the screen gets smaller", at_edge, format!(": {now:?} on {width}"));
            change_screen(false);
            wait(2500);
            c.is_at("and when it gets larger again", next, [r - STRIP, now[1], r - STRIP + home[2] - home[0], now[3]]);
        } else {
            println!("skipped: this screen can't change its size");
        }
        hold_and_press(w);
        // SAFETY: the window exists
        unsafe { SetForegroundWindow(next) };
        wait(600);
        hold_and_press(w);
        c.is_at("then it comes back", next, home);
        c.check("LoopWin still runs", matches!(child.try_wait(), Ok(None)), String::new());
        hold_and_press(a);
        c.is_at("that one can hide too", next, hidden_left);
        c.check("LoopWin quits again", quit(&mut child), String::new());
        c.is_at("and leaves nothing hidden", next, home);
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        c.check("nor in the file", saved.contains("\"windows\": []"), format!(": {saved}"));

        // As it is without a change to the settings
        const DEFAULTS: &str = r#""hold_trigger": "Right Ctrl""#;
        let shown_right = [r - width, home[1], r, home[3]];
        let shown_bottom = [home[0], b - height, home[2], b];
        let use_window = |w: HWND| {
            // SAFETY: the window exists
            unsafe { SetForegroundWindow(w) };
            wait(600);
        };
        child = start_with(program, DEFAULTS);
        use_window(next);
        hold_and_press(a);
        wait(500);
        use_window(next);
        hold_and_press(w);
        move_to(away_x, away_y);
        c.is_at("it comes back to where it slides out", next, shown_left);
        wait(600);
        c.is_at("and stays there", next, shown_left);
        hold_and_press(b'Z' as u16);
        c.is_at("undo gives it its original place", next, home);
        let third = open_window("Third window");
        use_window(other);
        hold_and_press(d);
        wait(500);
        use_window(next);
        hold_and_press(s);
        wait(500);
        use_window(third);
        hold_shift_and_press(w);
        c.is_at("all at once do the same", next, shown_bottom);
        c.is_at("each at its edge", other, shown_right);
        wait(300);
        c.check("the newest one is ready to use", front() == next, String::new());
        let order = (is_above(next, other), is_above(other, third));
        c.check("and all are in front", order == (true, true), format!(": {order:?}"));
        put_home(next);
        put_home(other);
        let stash_both = || {
            use_window(other);
            hold_and_press(d);
            wait(500);
            use_window(next);
            hold_and_press(s);
            wait(600);
            use_window(third);
        };
        let is_behind = || front() == third && is_above(third, other) && is_above(third, next);
        stash_both();
        c.check("LoopWin quits once more", quit(&mut child), String::new());
        c.is_at("which brings them back in the same way", other, shown_right);
        c.is_at("from each edge", next, shown_bottom);
        c.check("behind the window in use", is_behind(), String::new());
        put_home(next);
        put_home(other);
        child = start_with(program, DEFAULTS);
        stash_both();
        let _ = child.kill();
        let _ = child.wait();
        c.is_at("and so does a crash", other, shown_right);
        c.is_at("for both", next, shown_bottom);
        c.check("behind the window in use as well", is_behind(), String::new());
        c.finish()
    }

    fn is_on_top(window: HWND) -> bool {
        // SAFETY: a stale handle gives zero
        unsafe { GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
    }

    /// Switches to a window, as a click on it would.
    fn switch_to(window: HWND) {
        // SAFETY: the window exists
        unsafe {
            SetForegroundWindow(window);
            SetWindowPos(window, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        }
        wait(500);
    }

    fn pin(program: &str, window: HWND, other: HWND, [l, t, r, b]: Edges) -> ! {
        const STRIP: i32 = 20;
        // Wine lets go of the simulated trigger as soon as the ring opens, so it stays closed
        const SETTINGS: &str = r#""hold_trigger": "Right Ctrl", "stash_returns_home": true, "show_menu": false"#;
        let mut c = Checks { failed: 0 };
        let file = std::env::temp_dir().join("loopwin-e2e").join("LoopWin").join("pins.json");
        let _ = std::fs::remove_file(&file);
        // Larger steps than usual, which are easier to tell apart
        let mut child = start_with(program, &format!(r#"{SETTINGS}, "transparency_step": 10"#));
        let (a, d, w, pin) = (b'A' as u16, b'D' as u16, b'W' as u16, b'T' as u16);
        put_home(other);
        put_home(window);
        let home = edges(window);
        let (width, middle) = (home[2] - home[0], (home[1] + home[3]) / 2);
        let (away_x, away_y) = (l + (r - l) * 3 / 4, t + 60);
        move_to(away_x, away_y);

        hold_and_press(pin);
        wait(400);
        c.check("a key pins the window", is_on_top(window), String::new());
        c.is_at("where it is", window, home);
        c.check("with a border", has_border(window) == Some(true), format!(": {:?}", has_border(window)));
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        c.check("a file knows about it", saved.contains(&(window as isize).to_string()), format!(": {saved}"));
        switch_to(other);
        c.check("another window can be used", front() == other, String::new());
        c.check("but stays behind it", is_above(window, other) && !is_on_top(other), String::new());
        c.check("the border is still there", has_border(window) == Some(true), format!(": {:?}", has_border(window)));

        switch_to(window);
        hold_and_press(VK_LEFT);
        let mx = l + (r - l) / 2;
        c.is_at("a pinned window can snap", window, [l, t, mx, b]);
        wait(300);
        c.check("and stays pinned", is_on_top(window), String::new());
        let class = wide("LoopWinMark");
        // SAFETY: the string outlives the call
        let mark = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        let now = if mark.is_null() { [0; 4] } else { edges(mark) };
        let is_inside = now[0] == l && now[1] == t && now[2] > mx && now[3] == b;
        c.check("its border stays on the screen", is_inside, format!(": {now:?}"));
        put_home(window);
        drag(window, 500, 300);
        wait(30);
        c.check(
            "with its border while it is dragged",
            has_border(window) == Some(true),
            format!(": {:?}", has_border(window)),
        );
        // How far the border is behind, right after each step
        let mut late = Vec::new();
        for step in 1..=60 {
            move_to(500 + step * 6, 300 + step * 2);
            wait(8);
            // SAFETY: the string outlives the call
            let mark = edges(unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) });
            let now = edges(window);
            late.push(((mark[0] + mark[2]) - (now[0] + now[2])).abs() / 2);
        }
        let on_time = late.iter().filter(|&&d| d <= 1).count();
        println!("       border in place at {on_time} of 60 steps, at most {:?} px behind", late.iter().max());
        c.check("right around it", on_time >= 50, format!(": {late:?}"));
        drop_at(500, 300);
        wait(400);
        c.check("and afterwards", has_border(window) == Some(true), format!(": {:?}", has_border(window)));
        put_home(window);

        // As some apps do when a video leaves the full screen
        // SAFETY: the window exists
        unsafe { SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        wait(300);
        c.check("it stays pinned when something takes it down", is_on_top(window), String::new());
        // SAFETY: the window exists
        unsafe { ShowWindow(window, SW_MINIMIZE) };
        wait(300);
        c.check("a minimized one has no border", has_border(window).is_none(), String::new());
        // SAFETY: the window exists
        unsafe { ShowWindow(window, SW_RESTORE) };
        wait(400);
        c.check("until it is back", has_border(window) == Some(true), format!(": {:?}", has_border(window)));

        // See-through, right away while the trigger is held
        let (less, more) = (0xBD, 0xBB);
        c.check("nothing shows through at first", opacity(window).is_none(), String::new());
        // Wine lets go of the trigger when the label comes up, so that is there before the rest
        hold_and_press(less);
        wait(200);
        key(VK_RCONTROL, true);
        for _ in 0..2 {
            tap(less);
        }
        wait(200);
        c.check("a key lets something show through", opacity(window) == Some(179), format!(": {:?}", opacity(window)));
        c.check("which a label says", helpers("LoopWinLabel").len() == 1, String::new());
        c.check("with frosted glass behind it", is_frosted(window), String::new());
        key(VK_RCONTROL, false);
        wait(200);
        c.check("once for each press", opacity(window) == Some(179), format!(": {:?}", opacity(window)));
        c.check("and leaves the window pinned", is_on_top(window), String::new());
        hold_and_press(more);
        wait(200);
        c.check("another key takes it back", opacity(window) == Some(204), format!(": {:?}", opacity(window)));
        hold_and_press(0x6D);
        wait(200);
        c.check("the number pad works too", opacity(window) == Some(179), format!(": {:?}", opacity(window)));
        key(VK_RCONTROL, true);
        for _ in 0..12 {
            tap(less);
        }
        wait(200);
        c.check("some of it always stays", opacity(window) == Some(51), format!(": {:?}", opacity(window)));
        tap(VK_ESCAPE);
        wait(200);
        key(VK_RCONTROL, false);
        c.check("Esc takes the changes back", opacity(window) == Some(179), format!(": {:?}", opacity(window)));
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        c.check("the file knows how it was", saved.contains("\"layered\": false"), format!(": {saved}"));
        // As an app does that sets its style anew
        // SAFETY: the window exists
        unsafe {
            let style = GetWindowLongW(window, GWL_EXSTYLE);
            SetWindowLongW(window, GWL_EXSTYLE, style & !(WS_EX_LAYERED as i32));
        }
        wait(300);
        c.check(
            "it comes back when an app removes it",
            opacity(window) == Some(179),
            format!(": {:?}", opacity(window)),
        );

        hold_and_press(pin);
        wait(300);
        c.check("the window is solid once it is unpinned", opacity(window).is_none(), String::new());
        c.check("and the glass is gone", helpers("LoopWinGlass").is_empty(), String::new());
        hold_and_press(less);
        wait(200);
        c.check("and only a pinned one changes", opacity(window).is_none(), String::new());
        key(VK_RCONTROL, true);
        tap(pin);
        tap(less);
        key(VK_RCONTROL, false);
        wait(300);
        c.check(
            "both keys can follow each other",
            is_on_top(window) && opacity(window) == Some(230),
            format!(": {:?}", opacity(window)),
        );

        hold_and_press(pin);
        wait(300);
        c.check("the same key again unpins it", !is_on_top(window), String::new());
        c.check("and removes the border", has_border(window).is_none(), String::new());
        switch_to(other);
        c.check("then others can cover it", is_above(other, window), String::new());

        switch_to(window);
        hold_and_press(pin);
        wait(200);
        STUBBORN.store(window as isize, Ordering::SeqCst);
        hold_and_press(pin);
        wait(300);
        c.check("it can be unpinned when Windows ignores the plain way", !is_on_top(window), String::new());
        c.check("and is still in front", is_above(window, other) && front() == window, String::new());
        STUBBORN.store(0, Ordering::SeqCst);
        // SAFETY: the window exists
        unsafe { SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        hold_and_press(pin);
        hold_and_press(pin);
        wait(300);
        c.check("nor does one stay that was on top before", !is_on_top(window), String::new());
        switch_to(other);
        c.check("others can cover it again", is_above(other, window), String::new());

        // A stashed window behind a pinned one that covers its edge
        hold_and_press(a);
        let hidden = [l + STRIP - width, home[1], l + STRIP, home[3]];
        let shown = [l, home[1], l + width, home[3]];
        c.is_at("another window hides at the edge", other, hidden);
        switch_to(window);
        hold_and_press(pin);
        hold_and_press(VK_LEFT);
        wait(700);
        switch_to(window);
        c.check("its strip shows in front of a pinned window", strip_shows(l + 5, middle), String::new());
        move_to(l, middle);
        c.is_at("it still slides out", other, shown);
        c.check("in front of the pinned one", is_above(other, window), String::new());
        c.check("which stays pinned", is_on_top(window), String::new());
        move_to(away_x, away_y);
        c.is_at("it hides again", other, hidden);
        wait(300);
        c.check("and isn't on top any more", !is_on_top(other), String::new());
        move_to(l, middle);
        wait(600);
        hold_and_press(w);
        move_to(away_x, away_y);
        c.is_at("a key brings it back", other, home);
        wait(300);
        c.check("as an ordinary window", !is_on_top(other) && is_above(window, other), String::new());

        // A pinned window that is stashed itself
        put_home(window);
        hold_and_press(d);
        c.is_at("a pinned window can hide", window, [r - STRIP, home[1], r - STRIP + width, home[3]]);
        c.check("and stays pinned there", is_on_top(window), String::new());
        move_to(r - 1, middle);
        c.is_at("it slides out", window, [r - width, home[1], r, home[3]]);
        c.check("still pinned", is_on_top(window), String::new());
        hold_and_press(w);
        move_to(away_x, away_y);
        c.is_at("and comes back", window, home);
        wait(400);
        c.check("with its border", is_on_top(window) && has_border(window) == Some(true), String::new());

        // SAFETY: the windows exist
        unsafe { SetWindowPos(other, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        switch_to(other);
        hold_and_press(pin);
        wait(300);
        c.check("one that was always on top can be pinned too", has_border(other) == Some(true), String::new());
        hold_and_press(less);
        wait(200);
        c.check("and let something through", opacity(other) == Some(230), format!(": {:?}", opacity(other)));
        c.check("LoopWin quits", quit(&mut child), String::new());
        wait(200);
        c.check("which unpins the window", !is_on_top(window), String::new());
        c.check("but leaves the other as it was", is_on_top(other) && opacity(other).is_none(), String::new());
        // SAFETY: the windows exist
        unsafe { SetWindowPos(other, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };

        child = start_with(program, SETTINGS);
        switch_to(window);
        hold_and_press(pin);
        wait(300);
        switch_to(other);
        c.check("it works again after a restart", is_on_top(window) && is_above(window, other), String::new());
        switch_to(window);
        hold_and_press(less);
        wait(200);
        c.check("see-through as well, by 5%", opacity(window) == Some(242), format!(": {:?}", opacity(window)));
        switch_to(other);
        let _ = child.kill();
        let _ = child.wait();
        let started = Instant::now();
        while is_on_top(window) && started.elapsed() < Duration::from_secs(3) {
            wait(50);
        }
        c.check("a crash unpins it too", !is_on_top(window), String::new());
        c.check("and makes it solid", opacity(window).is_none(), format!(": {:?}", opacity(window)));
        wait(200);
        c.check(
            "behind the window in use",
            front() == other && is_above(other, window),
            format!(": in use {}, behind {}", front() == other, is_above(other, window)),
        );
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        c.check("and the file is empty", saved.contains("\"windows\": []"), format!(": {saved}"));

        child = start_with(program, &format!(r#"{SETTINGS}, "pin_transparency": 45, "transparency_step": 25"#));
        switch_to(window);
        let got = command(program, "run pin");
        wait(300);
        c.check("a command pins too", got.0 == 0 && is_on_top(window), format!(": {got:?}"));
        let seen = [(); 3].map(|()| {
            command(program, "run more-transparent");
            wait(200);
            opacity(window)
        });
        c.check("step and limit are as set", seen == [Some(191), Some(140), Some(140)], format!(": {seen:?}"));
        wait(1600);
        c.check("the label goes away", helpers("LoopWinLabel").is_empty(), String::new());
        c.check("LoopWin still runs", matches!(child.try_wait(), Ok(None)), String::new());
        c.check("and quits", quit(&mut child), String::new());
        wait(200);
        c.check("without a pin left", !is_on_top(window) && !is_on_top(other), String::new());

        let more = r#""pin_solid_in_use": true, "pin_frosted": false, "pin_border": 0, "transparency_step": 50"#;
        child = start_with(program, &format!("{SETTINGS}, {more}"));
        let [_, _, right, bottom] = edges(window);
        move_to(right + 60, bottom - 20);
        switch_to(window);
        command(program, "run pin");
        command(program, "run more-transparent");
        wait(300);
        c.check("what a person sets shows at once", opacity(window) == Some(128), format!(": {:?}", opacity(window)));
        c.check("without glass", helpers("LoopWinGlass").is_empty(), String::new());
        wait(1800);
        c.check("then it is solid while in use", opacity(window) == Some(255), format!(": {:?}", opacity(window)));
        switch_to(other);
        wait(400);
        c.check("and transparent otherwise", opacity(window) == Some(128), format!(": {:?}", opacity(window)));
        move_to(right - 40, bottom - 20);
        wait(400);
        c.check("solid under the pointer", opacity(window) == Some(255), format!(": {:?}", opacity(window)));
        move_to(right + 60, bottom - 20);
        wait(400);
        c.check("until that leaves", opacity(window) == Some(128), format!(": {:?}", opacity(window)));
        c.check("and quits again", quit(&mut child), String::new());
        wait(200);
        c.check("with a solid window", opacity(window).is_none(), format!(": {:?}", opacity(window)));
        c.finish()
    }

    /// The strips that LoopWin draws itself, from left to right.
    fn strips() -> Vec<Edges> {
        let class = wide("LoopWinCover");
        let mut window = std::ptr::null_mut();
        let mut strips = Vec::new();
        loop {
            // SAFETY: the string outlives the call, and a null window means the first one
            window = unsafe { FindWindowExW(std::ptr::null_mut(), window, class.as_ptr(), std::ptr::null()) };
            if window.is_null() {
                strips.sort();
                return strips;
            }
            // SAFETY: safe with any value
            if unsafe { IsWindowVisible(window) } != 0 {
                strips.push(edges(window));
            }
        }
    }

    /// The other screen has to be right beside the main one, at the same height.
    fn screens(program: &str, window: HWND, other: HWND) -> ! {
        const STRIP: i32 = 20;
        let mut c = Checks { failed: 0 };
        // SAFETY: always safe to call
        let (width, left, all) = unsafe {
            (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN))
        };
        if left != 0 || all <= width {
            println!("skipped: this needs a second screen on the right of the main one, not {left}, {width} of {all}");
            std::process::exit(0);
        }
        // SAFETY: always safe to call
        let screen_of = |w: HWND| unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONULL) };
        // SAFETY: always safe to call
        let closest_to = |w: HWND| unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) };
        // SAFETY: safe with any value
        let focus = |w: HWND| unsafe { SetForegroundWindow(w) };
        let settings = r#""hold_trigger": "Right Ctrl", "stash_returns_home": true"#;
        let mut child = start_with(program, settings);
        put_home(other);
        put_home(window);
        let (a, d, w) = (b'A' as u16, b'D' as u16, b'W' as u16);
        let home = edges(window);
        let (own_width, _) = size(home);
        let middle = (home[1] + home[3]) / 2;
        let own_screen = closest_to(window);
        let at_edge = [width - STRIP, home[1], width, home[3]];
        let shown = [width - own_width, home[1], width, home[3]];
        let check_hidden = |c: &mut Checks, name: &str, window: HWND, expected: &[Edges], screen| {
            wait(700);
            let (now, strips) = (edges(window), strips());
            let hidden = screen_of(window).is_null() && closest_to(window) == screen;
            c.check(name, hidden && strips == expected, format!(": {now:?}, strips {strips:?}"));
        };

        move_to(700, 60);
        hold_and_press(d);
        check_hidden(&mut c, "a window hides at the edge between two screens", window, &[at_edge], own_screen);
        c.check("the window used before gets the keyboard", front() == other, String::new());
        check_in_front(&mut c, window, other, (width - 5, middle));
        move_to(width + 5, middle);
        check_hidden(&mut c, "the other side of the edge does nothing", window, &[at_edge], own_screen);
        move_to(width - 5, middle);
        c.is_at("pointing at the strip slides it out", window, shown);
        c.check("without a strip", strips().is_empty(), format!(": {:?}", strips()));
        c.check("ready to use", front() == window, String::new());
        move_to(width + 300, middle);
        check_hidden(&mut c, "going to the other screen hides it", window, &[at_edge], own_screen);
        focus(window);
        c.is_at("switching to it slides it out", window, shown);
        focus(other);
        check_hidden(&mut c, "and to another one hides it", window, &[at_edge], own_screen);
        // SAFETY: the window exists
        unsafe { ShowWindow(window, SW_SHOWMINNOACTIVE) };
        wait(500);
        c.check("a minimized window has no strip", strips().is_empty(), format!(": {:?}", strips()));
        // SAFETY: the window exists
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        focus(other);
        check_hidden(&mut c, "it is there again afterwards", window, &[at_edge], own_screen);
        hold_and_press(d);
        c.is_at("the same key again shows it", window, shown);
        hold_and_press(d);
        check_hidden(&mut c, "and hides it", window, &[at_edge], own_screen);
        focus(window);
        wait(700);
        hold_and_press(w);
        c.is_at("a key brings it back to where it was", window, home);
        c.check("and nothing stays at the edge", strips().is_empty(), format!(": {:?}", strips()));

        // The same from the other screen
        // SAFETY: the window exists
        unsafe { SetWindowPos(other, HWND_TOP, width + 200, 150, 500, 400, 0) };
        focus(other);
        wait(200);
        let (there, screen) = (edges(other), closest_to(other));
        move_to(width + 900, 60);
        hold_and_press(a);
        let its_strip = [width, there[1], width + STRIP, there[3]];
        check_hidden(&mut c, "a window on the other screen stays on that one", other, &[its_strip], screen);
        hold_and_press(d);
        check_hidden(&mut c, "and one can hide on each side", window, &[at_edge, its_strip], own_screen);
        hold_shift_and_press(w);
        c.is_at("one key brings back the windows of all screens", window, home);
        c.is_at("each to its own", other, there);
        c.check("with no strip left", strips().is_empty(), format!(": {:?}", strips()));
        focus(other);
        wait(300);
        hold_and_press(a);
        focus(window);
        wait(300);
        hold_and_press(d);
        check_hidden(&mut c, "both can hide again", window, &[at_edge, its_strip], own_screen);
        let _ = child.kill();
        let _ = child.wait();
        c.is_at("a crash brings hidden windows back", window, home);
        c.is_at("all of them", other, there);

        child = start_with(program, settings);
        focus(window);
        hold_and_press(d);
        check_hidden(&mut c, "it hides again after a restart", window, &[at_edge], own_screen);
        c.check("LoopWin quits", quit(&mut child), String::new());
        c.is_at("and leaves nothing hidden", window, home);

        child = start_with(program, r#""hold_trigger": "Right Ctrl""#);
        focus(window);
        wait(300);
        hold_and_press(d);
        wait(600);
        focus(other);
        wait(300);
        hold_and_press(a);
        check_hidden(&mut c, "both hide without a change to the settings", other, &[at_edge, its_strip], screen);
        hold_shift_and_press(w);
        c.is_at("they come back at the edge between the screens", window, shown);
        c.is_at("each on its own", other, [width, there[1], width + there[2] - there[0], there[3]]);
        c.check("LoopWin quits then", quit(&mut child), String::new());
        put_home(window);
        // SAFETY: the window exists
        unsafe { SetWindowPos(other, HWND_TOP, width + 200, 150, 500, 400, 0) };

        child = start_with(program, &format!("{settings}, \"stash_outer_edge\": true"));
        focus(other);
        hold_and_press(a);
        let height = there[3] - there[1];
        let outer = [STRIP - (there[2] - there[0]), there[1], STRIP, there[1] + height];
        c.is_at("with the switch on, it goes to the outer edge of all screens", other, outer);
        let strip = [0, outer[1], STRIP, outer[3]];
        c.check("with its strip there", strips() == [strip], format!(": {:?}", strips()));
        focus(window);
        hold_and_press(d);
        c.is_at("on both sides", window, [all - STRIP, home[1], all - STRIP + own_width, home[3]]);
        c.check("LoopWin quits again", quit(&mut child), String::new());
        c.is_at("and they come back", window, home);
        c.is_at("both", other, there);
        c.finish()
    }

    /// Gives LoopWin a command. Returns the number it ends with and what it writes.
    fn command(program: &str, words: &str) -> (i32, String) {
        let folder = std::env::temp_dir().join("loopwin-e2e");
        let output = Command::new(program).args(words.split(' ')).env("APPDATA", folder).output().unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.code().unwrap_or(-1), String::from_utf8_lossy(&text).trim().to_owned())
    }

    fn commands(program: &str, window: HWND, [l, t, r, b]: Edges) -> ! {
        let mut c = Checks { failed: 0 };
        let mx = l + (r - l) / 2;
        let (left_half, left_third) = ([l, t, mx, b], [l, t, l + (r - l + 1) / 3, b]);
        let mut says = |name: &str, words: &str, number: i32, part: &str| {
            let (got, text) = command(program, words);
            c.check(name, got == number && text.contains(part), format!(": {got}, {text}"));
        };
        says("a command needs a running LoopWin", "run left-half", 2, "isn't running");
        says("but the list doesn't", "list", 0, "left-half");
        says("and neither does the help", "help", 0, "loopwin run");
        let mut child = start(program, true);
        says("an unknown action gets a proposal", "run left-hafl", 1, "Did you mean left-half?");
        says("an unknown command is explained", "dance", 1, "\"dance\"");

        put_home(window);
        let home = edges(window);
        // SAFETY: the window exists
        unsafe { SetForegroundWindow(window) };
        wait(200);
        let started = Instant::now();
        let got = command(program, "run left-half");
        let took = started.elapsed();
        c.check("a command works", got == (0, String::new()), format!(": {got:?}"));
        c.is_at("and places the window in use", window, left_half);
        c.check("without a wait", took < Duration::from_millis(1500), format!(": {took:?}"));
        command(program, "run left-half left-third");
        c.is_at("several sizes start with the first one", window, left_third);
        command(program, "run left-half left-third");
        c.is_at("and go through the others", window, left_half);
        command(program, "run undo");
        c.is_at("undo works too", window, left_third);
        c.check("the window in use stays in use", front() == window, String::new());

        put_home(window);
        command(program, "pause");
        wait(200);
        move_to(600, 450);
        tap(F13);
        wait(200);
        c.check("paused, the trigger does nothing", overlays() == 0, format!(": {} overlays", overlays()));
        command(program, "run right-half");
        c.is_at("but commands still work", window, [mx, t, r, b]);
        put_home(window);
        command(program, "resume");
        wait(200);
        move_to(600, 450);
        tap(F13);
        move_to(520, 450);
        click();
        c.is_at("resumed, the trigger works again", window, left_half);

        put_home(window);
        command(program, "run stash-left");
        wait(500);
        c.check("a command stashes the window", edges(window)[2] < home[0], format!(": {:?}", edges(window)));
        let got = command(program, "quit");
        c.check("LoopWin quits when told to", got.0 == 0, format!(": {got:?}"));
        for _ in 0..50 {
            if child.try_wait().ok().flatten().is_some() {
                break;
            }
            wait(100);
        }
        c.check("it ends", child.try_wait().ok().flatten().is_some(), String::new());
        let _ = child.kill();
        c.check("and brings the window back first", edges(window)[0] >= l, format!(": {:?}", edges(window)));
        c.finish()
    }

    pub fn main() {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        // SAFETY: always safe to call
        unsafe { SetProcessDPIAware() };
        let other = open_window("Other window");
        let window = open_window("Test window");
        let mut work = RECT::default();
        // SAFETY: the pointer outlives the call
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) };
        let (l, t, r, b) = (work.left, work.top, work.right, work.bottom);
        let (mx, my) = (l + (r - l) / 2, t + (b - t) / 2);
        let left_half = [l, t, mx, b];
        if arguments.get(1).is_some_and(|a| a == "buttons") {
            buttons(&arguments[0], window, [l, t, r, b]);
        }
        if arguments.get(1).is_some_and(|a| a == "stash") {
            stash(&arguments[0], window, other, [l, t, r, b]);
        }
        if arguments.get(1).is_some_and(|a| a == "pin") {
            pin(&arguments[0], window, other, [l, t, r, b]);
        }
        if arguments.get(1).is_some_and(|a| a == "commands") {
            commands(&arguments[0], window, [l, t, r, b]);
        }
        if arguments.get(1).is_some_and(|a| a == "screens") {
            screens(&arguments[0], window, other);
        }
        let mut program = start(&arguments[0], true);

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

        put_home(window);
        move_to(600, 450);
        tap(F13);
        move_to(520, 450);
        let seen = watch(window, || {
            click();
            wait(600);
        });
        c.is_at("a gliding window arrives", window, left_half);
        // Wine sometimes reports an older place late, so their order isn't looked at
        let between = seen.iter().all(|s| s[0] <= home[0] && s[2] <= home[2] && s[3] >= home[3]);
        c.check("and passes the places in between", seen.len() > 5 && between, format!(": {seen:?}"));

        // It is off on the computers of GitHub
        let showed = shows_dragged_windows();
        println!("       Windows {} the contents of dragged windows", if showed { "shows" } else { "didn't show" });
        show_dragged_windows(true);

        // The drag starts in the left quarter of the title bar, so the old width still reaches the pointer
        drag(window, 500, 300);
        wait(400);
        c.check(
            "dragging it away gives it its old size back",
            size(edges(window)) == size(home),
            format!(": {:?}", edges(window)),
        );
        drop_at(500, 300);
        wait(300);
        let now = edges(window);
        c.check("and it keeps that", size(now) == size(home), format!(": {now:?}"));
        c.check(
            "under the pointer",
            now[0] < 500 && 500 < now[2] && (now[1] + 12 - 300).abs() <= 5,
            format!(": {now:?}"),
        );

        // Taken near its right end, where the old width doesn't reach, even on a small screen
        put_home(window);
        // SAFETY: the window exists for the whole test
        unsafe { SetWindowPos(window, std::ptr::null_mut(), 300, 200, 340, 400, SWP_NOZORDER) };
        wait(150);
        let narrow = edges(window);
        move_to(450, 450);
        tap(F13);
        move_to(370, 450);
        click();
        wait(600);
        let from = edges(window);
        // Left of the buttons of the title bar, which take up about 140 pixels
        let grip = (from[2] - 170, from[1] + 12);
        c.check("the old width doesn't reach there", grip.0 > size(narrow).0, format!(": {from:?}, {narrow:?}"));
        move_to(grip.0, grip.1);
        mouse(MOUSEEVENTF_LEFTDOWN, 0);
        let seen = watch(window, || {
            for i in 1..=30 {
                move_to(grip.0 + 8 * i, grip.1 + 4 * i);
                wait(8);
            }
        });
        // Neither its place nor its size may flip back,
        // except for the instant when LoopWin takes over the drag. Windows puts it back to its start then, and LoopWin
        // corrects that before the next picture.
        let back = seen.iter().skip(1).filter(|&&s| s == from).count();
        let mut seen = seen;
        let first = seen[0];
        seen.retain(|&s| s != from);
        seen.insert(0, first);
        let steady = back <= 1
            && seen
                .windows(2)
                .all(|s| s[1][0] >= s[0][0] - 1 && s[1][1] >= s[0][1] - 1 && size(s[1]).0 <= size(s[0]).0 + 1);
        c.check("it doesn't jump back and forth meanwhile", seen.len() > 5 && steady, format!(": {seen:?}"));
        c.check(
            "and has its old size while it is still dragged",
            size(edges(window)) == size(narrow),
            format!(": {:?}", edges(window)),
        );
        let (x, y) = (grip.0 + 240, grip.1 + 120);
        drop_at(x, y);
        wait(600);
        let now = edges(window);
        c.check(
            "taken at its right end, it keeps its old size once let go",
            size(now) == size(narrow) && now[0] < x && x < now[2] && now[1] < y && y < now[1] + 40,
            format!(": {now:?}"),
        );
        c.check("away from the edges there is no preview", overlays() == 0, format!(": {} overlays", overlays()));

        put_home(window);
        drag(window, 0, my);
        c.check("dragging to an edge shows a preview", overlays() == 1, format!(": {} overlays", overlays()));
        drop_at(0, my);
        c.is_at("letting go there snaps the window", window, left_half);
        wait(200);
        c.check("the preview goes away", overlays() == 0, format!(": {} overlays", overlays()));
        drag(window, r - 1, 5);
        drop_at(r - 1, 5);
        c.is_at("dragging it on to a corner works too", window, [mx, t, r, my]);
        key(VK_RCONTROL, true);
        tap(b'Z' as u16);
        key(VK_RCONTROL, false);
        c.is_at("undo goes back to the edge it came from", window, left_half);
        drag(window, mx, 0);
        drop_at(mx, 0);
        wait(600);
        // SAFETY: the window exists
        c.check("the top maximizes", unsafe { IsZoomed(window) } != 0, String::new());

        put_home(window);
        drag(window, 0, my);
        move_to(400, 400);
        wait(300);
        c.check("moving away from the edge hides the preview", overlays() == 0, format!(": {} overlays", overlays()));
        drop_at(400, 400);
        wait(300);
        c.check("and doesn't snap", size(edges(window)) == size(home), format!(": {:?}", edges(window)));

        put_home(window);
        drag(window, 0, my);
        tap(VK_ESCAPE);
        wait(150);
        drop_at(0, my);
        c.is_at("Esc while dragging changes nothing", window, home);

        put_home(window);
        move_to(home[2] - 1, 400);
        mouse(MOUSEEVENTF_LEFTDOWN, 0);
        move_to(r - 1, 400);
        wait(150);
        c.check("resizing to an edge shows no preview", overlays() == 0, format!(": {} overlays", overlays()));
        drop_at(r - 1, 400);
        wait(300);
        let now = edges(window);
        c.check("and only resizes", now[0] == home[0] && now[2] > home[2], format!(": {now:?}"));
        show_dragged_windows(showed);

        if !is_wine() {
            let title = wide("LoopWinMain");
            c.check("the snapping of Windows is paused meanwhile", !windows_snaps(), String::new());
            // SAFETY: the string outlives the calls
            unsafe { PostMessageW(FindWindowW(title.as_ptr(), std::ptr::null()), WM_CLOSE, 0, 0) };
            wait(1500);
            c.check("and is back once LoopWin quits", windows_snaps(), String::new());
        }
        let _ = program.kill();
        let _ = program.wait();
        program = start(&arguments[0], false);
        put_home(window);
        move_to(600, 450);
        tap(F13);
        move_to(520, 450);
        let seen = watch(window, || {
            click();
            wait(400);
        });
        c.is_at("with gliding off the window arrives too", window, left_half);
        c.check("in one jump", seen.len() <= 3, format!(": {seen:?}"));
        let _ = program.kill();
        c.finish();
    }
}
