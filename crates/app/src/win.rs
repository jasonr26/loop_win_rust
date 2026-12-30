//! Questions about windows and screens.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::report::{Pointer, Windows, device_ids};
use loopwin_core::session::{Placement, Window};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND,
    DWMWCP_ROUNDSMALL, DwmFlush, DwmGetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::stash;

/// Text for Win32 functions: UTF-16, ending in a zero.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn from_rect(r: RECT) -> Rect {
    Rect::from_edges(r.left as f64, r.top as f64, r.right as f64, r.bottom as f64)
}

pub fn cursor_position() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: `p` outlives the call
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Whether the button that drags windows is down.
pub fn is_drag_button_held() -> bool {
    // SAFETY: always safe to call
    unsafe {
        // This asks about the real buttons, which people can swap
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(button as i32) < 0
    }
}

pub fn is_any_button_held() -> bool {
    // SAFETY: always safe to call
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(|b| unsafe { GetAsyncKeyState(b as i32) } < 0)
}

/// Whether Windows itself snaps windows that are dragged to a screen edge. `None` when all its snapping is off.
pub fn windows_snaps_at_edges() -> Option<bool> {
    let on = |what| {
        let mut on = 0i32;
        // SAFETY: the pointer outlives the call
        unsafe { SystemParametersInfoW(what, 0, (&raw mut on).cast(), 0) != 0 && on != 0 }
    };
    on(SPI_GETWINARRANGING).then(|| on(SPI_GETDOCKMOVING))
}

/// What the settings of Windows say about that, whatever goes on right now.
fn windows_should_snap_at_edges() -> bool {
    read_text(HKEY_CURRENT_USER, r"Control Panel\Desktop", "DockMoving").as_deref() != Some("0")
}

/// Changes it until the person signs out, or for good. Snapping with the Windows key stays as it is.
fn set_windows_snaps_at_edges(on: bool, for_good: bool) {
    let save = if for_good { SPIF_UPDATEINIFILE | SPIF_SENDCHANGE } else { 0 };
    // SAFETY: this takes the value itself in place of a pointer. Microsoft's documentation asks for it there, but
    // Windows looks at the number before it, so it goes in both places.
    unsafe { SystemParametersInfoW(SPI_SETDOCKMOVING, on.into(), on as usize as *mut _, save) };
}

/// Turns it on in the settings of Windows.
pub fn turn_on_windows_snapping() {
    set_windows_snaps_at_edges(true, true);
}

/// Pauses the snapping of Windows while LoopWin does the same, and gives it back later.
///
/// The settings of Windows stay as they are, so even after a crash it is back at the next sign-in.
pub fn pause_windows_snapping(pause: bool) {
    static PAUSED_BY_US: AtomicBool = AtomicBool::new(false);
    let was_paused = PAUSED_BY_US.swap(pause, Ordering::AcqRel);
    if (pause || was_paused) && windows_snaps_at_edges().is_some() {
        set_windows_snaps_at_edges(!pause && windows_should_snap_at_edges(), false);
    }
}

/// Waits for the screen to refresh.
pub fn wait_for_next_frame() {
    let before = Instant::now();
    // SAFETY: always safe to call
    unsafe { DwmFlush() };
    // Returns at once when there is nothing to wait for, for example over remote desktop
    if before.elapsed() < Duration::from_millis(1) {
        std::thread::sleep(Duration::from_millis(7));
    }
}

/// Collects what a Win32 "enum" function passes to its callback.
struct Collected<T>(Vec<T>);

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
        // SAFETY: `list` is the pointer given to EnumDisplayMonitors below, which is still running
        let list = unsafe { &mut *(list as *mut Collected<Screen>) };
        list.0.extend(screen_info(monitor));
        1
    }
    let mut list = Collected(Vec::new());
    // SAFETY: `list` outlives the call
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(add), &raw mut list as LPARAM) };
    list.0
}

fn screen_info(monitor: HMONITOR) -> Option<Screen> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: the out pointers outlive the calls
    unsafe {
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    }
    Some(Screen {
        id: monitor as isize,
        bounds: from_rect(info.rcMonitor),
        work_area: from_rect(info.rcWork),
        scale: dpi.max(96) as f64 / 96.0,
    })
}

pub fn screen_at(x: i32, y: i32) -> Option<Screen> {
    // SAFETY: always safe to call
    screen_info(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

/// The same point when it is on a screen, or else the closest one on the pointer's screen.
pub fn nearest_on_screen((x, y): (f64, f64)) -> (f64, f64) {
    // SAFETY: always safe to call
    let on_screen = unsafe { !MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONULL).is_null() };
    let (cx, cy) = cursor_position();
    match screen_at(cx, cy) {
        Some(s) if !on_screen => {
            (x.clamp(s.bounds.x, s.bounds.right() - 1.0), y.clamp(s.bounds.y, s.bounds.bottom() - 1.0))
        }
        _ => (x, y),
    }
}

pub fn screen_of(window: HWND) -> Option<Screen> {
    // SAFETY: a stale handle gives the nearest screen or none
    screen_info(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

/// The screen that shows most of a frame.
pub fn screen_showing(frame: &Rect) -> Option<Screen> {
    let r =
        RECT { left: frame.x as i32, top: frame.y as i32, right: frame.right() as i32, bottom: frame.bottom() as i32 };
    // SAFETY: `r` outlives the call
    screen_info(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) })
}

pub fn window_rect(window: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: `r` outlives the call, and a stale handle leaves it empty
    unsafe { GetWindowRect(window, &mut r) };
    r
}

/// The part of a window that can be seen. Windows 10 and 11 add an invisible border around it for resizing.
pub fn visible_rect(window: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: the pointer and size describe `r`
    let failed = unsafe {
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut r).cast(), size_of::<RECT>() as u32)
    };
    if failed != 0 || r.right <= r.left { window_rect(window) } else { r }
}

/// How far the window reaches past what can be seen, on the left, top, right and bottom.
pub fn invisible_border(window: HWND) -> [i32; 4] {
    let (outer, inner) = (window_rect(window), visible_rect(window));
    [inner.left - outer.left, inner.top - outer.top, outer.right - inner.right, outer.bottom - inner.bottom]
}

pub fn is_maximized(window: HWND) -> bool {
    // SAFETY: a stale handle gives false
    unsafe { IsZoomed(window) != 0 }
}

/// Whether a window stays in front of the ordinary ones.
pub fn is_on_top(window: HWND) -> bool {
    // SAFETY: a stale handle gives zero
    unsafe { GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
}

pub fn placement(window: HWND) -> Placement {
    let maximized = is_maximized(window);
    if maximized {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        // SAFETY: `p` outlives the call
        if unsafe { GetWindowPlacement(window, &mut p) } != 0
            && let Some(screen) = screen_of(window)
        {
            // This is relative to the usable area, unlike everything else
            let r = from_rect(p.rcNormalPosition);
            let (dx, dy) = (screen.work_area.x - screen.bounds.x, screen.work_area.y - screen.bounds.y);
            return Placement { frame: Rect { x: r.x + dx, y: r.y + dy, ..r }, maximized };
        }
    }
    Placement { frame: from_rect(visible_rect(window)), maximized }
}

/// Where a window is, or where it would be if it weren't minimized or maximized.
pub fn usual_frame(window: HWND) -> Rect {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `p` outlives the call, and a stale handle only makes these fail
    let minimized = unsafe { IsIconic(window) != 0 && GetWindowPlacement(window, &mut p) != 0 };
    if minimized { from_rect(p.rcNormalPosition) } else { placement(window).frame }
}

fn class_name(window: HWND) -> String {
    let mut buffer = [0u16; 128];
    // SAFETY: the pointer and length describe `buffer`
    let n = unsafe { GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
}

/// Whether this is a window that a person would move, and not part of Windows itself.
pub fn is_ordinary(window: HWND) -> bool {
    // SAFETY: a stale handle makes these return zero
    unsafe {
        if window.is_null() || IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
            return false;
        }
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        let extended = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if style & WS_CHILD != 0 || extended & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
            return false;
        }
        // Windows on other virtual desktops, and suspended Store apps, are "cloaked"
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        if cloaked != 0 {
            return false;
        }
    }
    let r = window_rect(window);
    r.right > r.left
        && r.bottom > r.top
        && !matches!(
            class_name(window).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
        )
}

pub fn window_at(x: i32, y: i32) -> Option<HWND> {
    // SAFETY: always safe to call
    let window = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    is_ordinary(window).then_some(window)
}

/// Whether a window is under the pointer or in use, or belongs to one that is, such as a menu or a dialog.
pub fn is_used(window: HWND) -> bool {
    let (x, y) = cursor_position();
    // SAFETY: safe with any value
    unsafe {
        let owner = |w: HWND| GetAncestor(w, GA_ROOTOWNER);
        owner(WindowFromPoint(POINT { x, y })) == window || owner(GetForegroundWindow()) == window
    }
}

pub fn focused_window() -> Option<HWND> {
    // SAFETY: always safe to call
    let window = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
    is_ordinary(window).then_some(window)
}

/// The window in use, whatever it is.
pub fn front_window() -> HWND {
    // SAFETY: always safe to call
    unsafe { GetForegroundWindow() }
}

/// The window or the part of one that is at a point. Can be null.
pub fn part_at(x: i32, y: i32) -> HWND {
    // SAFETY: always safe to call
    unsafe { WindowFromPoint(POINT { x, y }) }
}

pub fn desktop() -> HWND {
    // SAFETY: always safe to call
    unsafe { GetShellWindow() }
}

/// Whether a menu of this window is open.
pub fn is_in_menu(window: HWND) -> bool {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: `info` outlives the call, and a stale handle only makes it fail
    unsafe {
        let thread = GetWindowThreadProcessId(window, std::ptr::null_mut());
        GetGUIThreadInfo(thread, &mut info) != 0 && info.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE) != 0
    }
}

/// The number of the process a window belongs to.
pub fn process_of(window: HWND) -> u32 {
    let mut id = 0;
    // SAFETY: `id` outlives the call, and a stale handle leaves it zero
    unsafe { GetWindowThreadProcessId(window, &mut id) };
    id
}

/// Every ordinary window, front to back.
pub fn ordinary_windows() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> i32 {
        // SAFETY: `list` is the pointer given to EnumWindows below, which is still running
        let list = unsafe { &mut *(list as *mut Collected<HWND>) };
        if is_ordinary(window) {
            list.0.push(window);
        }
        1
    }
    let mut list = Collected(Vec::new());
    // SAFETY: `list` outlives the call
    unsafe { EnumWindows(Some(add), &raw mut list as LPARAM) };
    list.0
}

pub fn describe(window: HWND) -> Window {
    // SAFETY: a stale handle gives zero
    let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;
    Window {
        id: window as isize,
        placement: placement(window),
        fixed_size: style & WS_THICKFRAME == 0,
        others: ordinary_windows()
            .into_iter()
            .filter(|&w| w != window && !stash::contains(w))
            .map(|w| from_rect(visible_rect(w)))
            .collect(),
        stashed_from: stash::before(window),
    }
}

/// Games and videos that cover the whole screen, taskbar included.
pub fn is_fullscreen(window: HWND) -> bool {
    !is_maximized(window)
        && screen_of(window).is_some_and(|s| {
            let r = from_rect(visible_rect(window));
            r.intersection(&s.bounds) == s.bounds && s.bounds != s.work_area
        })
}

/// Whether a window covers a whole screen like a game or a video, also on a screen without a taskbar.
pub fn covers(window: HWND, screen: &Screen) -> bool {
    // SAFETY: a stale handle gives zero
    let has_title = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32 & WS_CAPTION == WS_CAPTION;
    let is_whole = from_rect(visible_rect(window)).intersection(&screen.bounds) == screen.bounds;
    !is_maximized(window) && is_whole && (!has_title || screen.bounds != screen.work_area)
}

/// The file name of the program a window belongs to, such as `notepad.exe`.
pub fn program_name(window: HWND) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the pointers outlive the calls, and the process handle is closed
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_of(window));
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
    }
    let path = std::path::PathBuf::from(OsString::from_wide(&buffer[..length as usize]));
    Some(path.file_name()?.to_string_lossy().into_owned())
}

fn read_number(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: the pointers outlive the call, and `size` is the size of `value`
    let status = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(value)
}

fn read_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: the pointers outlive the call, and `size` is the size of `buffer`
    let status = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = buffer.iter().position(|&c| c == 0)?;
    (status == 0).then(|| String::from_utf16_lossy(&buffer[..length]))
}

/// How round Windows makes the corners of a window, at 100% scale. Before Windows 11 they are square.
pub fn corner_radius(window: HWND) -> f64 {
    let mut look = DWMWCP_DEFAULT;
    let size = size_of_val(&look) as u32;
    // SAFETY: `look` is as large as `size` says and outlives the call
    let known = unsafe {
        DwmGetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw mut look).cast(), size) >= 0
    };
    match look {
        DWMWCP_DONOTROUND => 0.0,
        DWMWCP_ROUNDSMALL => 4.0,
        _ if known || version().build >= 22000 => 8.0,
        _ => 0.0,
    }
}

pub fn system_accent() -> Option<[u8; 3]> {
    let abgr = read_number(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\DWM", "AccentColor")?;
    Some([abgr as u8, (abgr >> 8) as u8, (abgr >> 16) as u8])
}

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

pub fn uses_dark_theme() -> bool {
    read_number(HKEY_CURRENT_USER, PERSONALIZE, "AppsUseLightTheme") == Some(0)
}

/// Whether "Transparency effects" are on in the settings of Windows.
pub fn allows_transparency() -> bool {
    read_number(HKEY_CURRENT_USER, PERSONALIZE, "EnableTransparency") != Some(0)
}

/// Where the setup put LoopWin, if it was used.
pub fn install_folder() -> Option<String> {
    read_text(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LoopWin", "InstallLocation")
}

/// Waits until a program ends, but not forever.
pub fn wait_for_process(id: u32, most: Duration) {
    // SAFETY: the handle is closed at the end
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        if !process.is_null() {
            WaitForSingleObject(process, most.as_millis() as u32);
            CloseHandle(process);
        }
    }
}

pub fn version() -> Windows {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name| read_text(HKEY_LOCAL_MACHINE, key, name).unwrap_or_default();
    Windows {
        build: text("CurrentBuildNumber").parse().unwrap_or(0),
        revision: read_number(HKEY_LOCAL_MACHINE, key, "UBR").unwrap_or(0),
        release: text("DisplayVersion"),
    }
}

/// Everything that Windows sees as a mouse.
pub fn pointers() -> Vec<Pointer> {
    const FAILED: u32 = u32::MAX;
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut devices = [RAWINPUTDEVICELIST::default(); 64];
    let mut count = devices.len() as u32;
    // SAFETY: the pointer, count and size describe `devices`
    let found = unsafe { GetRawInputDeviceList(devices.as_mut_ptr(), &mut count, size) };
    if found == FAILED {
        return Vec::new();
    }
    let mice = devices[..found as usize].iter().filter(|d| d.dwType == RIM_TYPEMOUSE);
    let mut pointers: Vec<Pointer> = mice.filter_map(|d| pointer(d.hDevice)).collect();
    pointers.sort();
    pointers.dedup();
    pointers
}

/// Leaves out virtual mice, such as those of remote desktops, which have no maker.
fn pointer(device: HANDLE) -> Option<Pointer> {
    let mut path = [0u16; 512];
    let mut length = path.len() as u32;
    let mut info = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
    let mut size = info.cbSize;
    // SAFETY: the pointers and sizes describe `path` and `info`
    let (written, buttons) = unsafe {
        let written = GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, path.as_mut_ptr().cast(), &mut length);
        let known = GetRawInputDeviceInfoW(device, RIDI_DEVICEINFO, (&raw mut info).cast(), &mut size);
        (written, if known as i32 > 0 { info.Anonymous.mouse.dwNumberOfButtons } else { 0 })
    };
    let path = path.get(..written as usize)?;
    let (vendor, product) = device_ids(&String::from_utf16_lossy(path))?;
    Some(Pointer { vendor, product, buttons })
}

/// Opens a page in the browser.
pub fn open_link(url: &str) {
    let (verb, url, none) = (wide("open"), wide(url), std::ptr::null());
    // SAFETY: the strings outlive the call
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), url.as_ptr(), none, none, SW_SHOWNORMAL) };
}

/// The languages a person set in Windows, best first, such as `zh-CN`.
pub fn languages() -> Vec<String> {
    let mut names = [0u16; 512];
    let (mut count, mut size) = (0, names.len() as u32);
    // SAFETY: the pointers outlive the call, and `size` is the size of `names`
    let ok = unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, names.as_mut_ptr(), &mut size) };
    if ok == 0 {
        return Vec::new();
    }
    // They end with zeros
    names.split(|&c| c == 0).take(count as usize).map(String::from_utf16_lossy).collect()
}

/// Lets the person choose a program in the dialog of Windows, and passes on the name of its file. The dialog has a thread
/// of its own, so that everything else goes on. `done` is called when it closes.
pub fn pick_program(title: &str, done: impl FnOnce() + Send + 'static) -> Receiver<String> {
    let (sender, receiver) = channel();
    let title = wide(title);
    // SAFETY: always safe to call
    let owner = unsafe { GetForegroundWindow() } as isize;
    std::thread::spawn(move || {
        // A shortcut, such as one from the desktop, gives the program that it opens
        let filter = wide("*.exe, *.lnk\0*.exe;*.lnk\0");
        let folder = wide(&std::env::var("ProgramFiles").unwrap_or_default());
        let mut path = [0u16; 4096];
        let mut dialog = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner as HWND,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: path.as_mut_ptr(),
            nMaxFile: path.len() as u32,
            lpstrInitialDir: folder.as_ptr(),
            lpstrTitle: title.as_ptr(),
            Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        // SAFETY: the texts and the space for the path outlive the call
        if unsafe { GetOpenFileNameW(&mut dialog) } != 0 {
            let length = path.iter().position(|&c| c == 0).unwrap_or(path.len());
            let path = String::from_utf16_lossy(&path[..length]);
            let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
            if name.to_lowercase().ends_with(".exe") {
                let _ = sender.send(name.to_owned());
            }
        }
        drop(sender);
        done();
    });
    receiver
}
