//! Stands in for stashed windows at an edge that two screens share.
//!
//! Behind such an edge, a hidden window would show on the next screen. So it waits where no screen can show it, and a
//! window of LoopWin takes its place at the edge. It shows a live picture of the real one, which Windows keeps up to
//! date, and only as much of it as is on the right side of the edge.

use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::sync::{LazyLock, Mutex};

use loopwin_core::geometry::Rect;
use loopwin_core::session::WindowId;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::overlay::create_bitmap;
use crate::shared::lock;
use crate::win::{self, wide};
use crate::{accent, glass, mark, shared};

const CLASS: &str = "LoopWinCover";
/// Windows that clicks go through have nothing to do themselves. Their classes only tell them apart.
const PASSIVE: [&str; 3] = ["LoopWinMark", "LoopWinLabel", "LoopWinGlass"];
/// Asks the maker for a new window. With its extra styles, and which one of `PASSIVE` it is, from 1.
const MAKE: u32 = WM_APP;
const COMPOSE: u32 = WM_APP + 1;
const FROST: u32 = WM_APP + 2;

#[derive(Clone, Copy)]
struct Cover {
    window: isize,
    /// The picture of the real window. Zero if Windows gives none, and then the strip is a plain bar.
    picture: isize,
    /// Around the real window, where nothing can be seen.
    border: [i32; 4],
    /// What it stands for now, and the part of the screen where it may show.
    frame: Rect,
    within: Rect,
}

static COVERS: LazyLock<Mutex<HashMap<WindowId, Cover>>> = LazyLock::new(Mutex::default);

/// A window that makes the others on its own thread. That one does nothing else, so they always answer Windows.
static MAKER: LazyLock<isize> = LazyLock::new(|| {
    let (sender, receiver) = channel();
    let run = move || {
        let class = wide(CLASS);
        // SAFETY: plain creation calls and a usual message loop. The strings and `message` outlive the calls.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(std::ptr::null()),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            for name in PASSIVE {
                let name = wide(name);
                let run = Some(if name == wide("LoopWinGlass") { glass_procedure } else { DefWindowProcW });
                RegisterClassW(&WNDCLASSW { lpfnWndProc: run, lpszClassName: name.as_ptr(), ..class });
            }
            let _ = sender.send(make(HWND_MESSAGE, 0, CLASS) as isize);
            let mut message = MSG::default();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    };
    match std::thread::Builder::new().name("covers".into()).spawn(run) {
        Ok(_) => receiver.recv().unwrap_or(0),
        Err(_) => 0,
    }
});

fn make(parent: HWND, more: WINDOW_EX_STYLE, class: &str) -> HWND {
    // SAFETY: a plain creation call. The strings outlive it.
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | more,
            wide(class).as_ptr(),
            wide("LoopWin").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            parent,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    }
}

fn make_passive(kind: LPARAM, style: WINDOW_EX_STYLE) -> HWND {
    // SAFETY: the maker lives as long as the program
    unsafe { SendMessageW(*MAKER as HWND, MAKE, (style | WS_EX_TRANSPARENT) as WPARAM, kind) as HWND }
}

/// A window for a border, which can be drawn with transparent parts. Clicks go straight through it.
pub fn make_mark() -> HWND {
    make_passive(1, WS_EX_LAYERED)
}

/// The same for a few words.
pub fn make_label() -> HWND {
    make_passive(2, WS_EX_LAYERED)
}

/// A window that blurs what is behind it. The compositor draws it if that works, or else it is one that Windows has to
/// be asked to blur, and is filled as [`tint`] says.
pub fn make_glass(composed: bool) -> HWND {
    make_passive(3, if composed { WS_EX_NOREDIRECTIONBITMAP } else { 0 })
}

/// Lets the compositor draw a window. Returns whether it can.
pub fn compose(glass: HWND) -> bool {
    // SAFETY: a stale handle only makes this fail
    unsafe { SendMessageW(glass, COMPOSE, 0, 0) != 0 }
}

/// Changes what the compositor draws: a blur in pixels, and a filling with an opacity from 0 to 1.
pub fn frost(glass: HWND, blur: f64, [r, g, b]: [u8; 3], density: f64) {
    let color = u32::from_be_bytes([(density * 255.0).round() as u8, r, g, b]);
    // SAFETY: a stale handle only makes this fail
    unsafe { SendMessageW(glass, FROST, color as WPARAM, (blur * 100.0).round() as LPARAM) };
}

/// Fills glass with a color: alpha, red, green and blue, already multiplied by the alpha.
pub fn tint(glass: HWND, color: u32) {
    // SAFETY: a stale handle only makes these calls fail
    unsafe {
        SetWindowLongPtrW(glass, GWLP_USERDATA, color as isize);
        InvalidateRect(glass, std::ptr::null(), 1);
    }
}

unsafe extern "system" fn glass_procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    /// The usual ways to fill an area lose the alpha, but copying a picture keeps it.
    const ROWS: i32 = 64;
    // SAFETY: called by Windows with valid arguments. The bitmap has as many pixels as are filled, and is released.
    unsafe {
        match message {
            COMPOSE => return glass::start(window as isize).into(),
            FROST => {
                let [density, r, g, b] = (w as u32).to_be_bytes();
                glass::set(window as isize, l as f32 / 100.0, [r, g, b], f32::from(density) / 255.0);
                return 0;
            }
            WM_ERASEBKGND => {}
            _ => {
                if message == WM_DESTROY {
                    glass::stop(window as isize);
                }
                return DefWindowProcW(window, message, w, l);
            }
        }
        let mut area = RECT::default();
        GetClientRect(window, &mut area);
        let dc = CreateCompatibleDC(w as HDC);
        if let Some((bitmap, pixels)) = create_bitmap(dc, area.right.max(1), ROWS) {
            let previous = SelectObject(dc, bitmap);
            let count = area.right.max(1) * ROWS;
            std::slice::from_raw_parts_mut(pixels, count as usize)
                .fill(GetWindowLongPtrW(window, GWLP_USERDATA) as u32);
            GdiFlush();
            for y in (0..area.bottom).step_by(ROWS as usize) {
                BitBlt(w as HDC, 0, y, area.right, ROWS, dc, 0, 0, SRCCOPY);
            }
            SelectObject(dc, previous);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        1
    }
}

/// Closes a window that was made here, on its own thread.
pub fn close(window: HWND) {
    // SAFETY: a stale handle only makes this fail
    unsafe { SendMessageW(window, WM_CLOSE, 0, 0) };
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: called by Windows with valid arguments
    unsafe {
        match message {
            MAKE => {
                let class = (l as usize).checked_sub(1).map_or(CLASS, |n| PASSIVE[n]);
                make(std::ptr::null_mut(), w as u32, class) as LRESULT
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => {
                let mut area = RECT::default();
                GetClientRect(window, &mut area);
                let brush = CreateSolidBrush(GetWindowLongPtrW(window, GWLP_USERDATA) as u32);
                FillRect(w as HDC, &area, brush);
                DeleteObject(brush);
                1
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

impl Cover {
    fn new(real: HWND) -> Option<Self> {
        // SAFETY: the maker lives as long as the program, and the pointers outlive the calls
        unsafe {
            let window = SendMessageW(*MAKER as HWND, MAKE, 0, 0) as HWND;
            if window.is_null() {
                return None;
            }
            let mut picture = 0;
            if DwmRegisterThumbnail(window, real, &mut picture) < 0 {
                picture = 0;
            }
            if picture == 0 {
                let [r, g, b] = accent::paint(&shared::settings()).start;
                let color = u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16;
                SetWindowLongPtrW(window, GWLP_USERDATA, color as isize);
            } else {
                // Lets the black that is painted show what is behind, for example at round corners
                let nothing = CreateRectRgn(0, 0, -1, -1);
                let blur = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                    fEnable: 1,
                    hRgnBlur: nothing,
                    fTransitionOnMaximized: 0,
                };
                DwmEnableBlurBehindWindow(window, &blur);
                DeleteObject(nothing);
            }
            let border = win::invisible_border(real);
            let nowhere = Rect::default();
            Some(Self { window: window as isize, picture, border, frame: nowhere, within: nowhere })
        }
    }

    /// Shows what could be seen of a window that is there, right behind another one.
    fn show(&self, behind: HWND) {
        let (window, frame) = (self.window as HWND, self.frame);
        let seen = frame.intersection(&self.within);
        let (x, y) = (seen.x.round(), seen.y.round());
        let (w, h) = (seen.right().round() - x, seen.bottom().round() - y);
        if w < 1.0 || h < 1.0 {
            self.hide();
            return;
        }
        // SAFETY: a stale handle only makes these calls fail, and the pointers outlive them
        unsafe {
            if self.picture != 0 {
                let mut size = SIZE::default();
                DwmQueryThumbnailSourceSize(self.picture, &mut size);
                let [left, top, right, bottom] = self.border.map(f64::from);
                let (pw, ph) = (f64::from(size.cx), f64::from(size.cy));
                // Some versions of Windows count the invisible border too
                let with_border = (pw - frame.w - left - right).abs() < (pw - frame.w).abs();
                let [left, top, right, bottom] = if with_border { [left, top, right, bottom] } else { [0.0; 4] };
                let across = (pw - left - right) / frame.w;
                let down = (ph - top - bottom) / frame.h;
                let (sx, sy) = (left + (x - frame.x) * across, top + (y - frame.y) * down);
                let look = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
                    rcDestination: RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 },
                    rcSource: RECT {
                        left: sx.round() as i32,
                        top: sy.round() as i32,
                        right: (sx + w * across).round() as i32,
                        bottom: (sy + h * down).round() as i32,
                    },
                    opacity: 255,
                    fVisible: 1,
                    fSourceClientAreaOnly: 0,
                };
                DwmUpdateThumbnailProperties(self.picture, &look);
            }
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
            SetWindowPos(window, behind, x as i32, y as i32, w as i32, h as i32, flags);
        }
    }

    fn hide(&self) {
        // SAFETY: a stale handle only makes this fail
        unsafe { ShowWindow(self.window as HWND, SW_HIDE) };
    }

    fn close(self) {
        if self.picture != 0 {
            // SAFETY: nobody else uses the picture
            unsafe { DwmUnregisterThumbnail(self.picture) };
        }
        close(self.window as HWND);
    }
}

/// Puts the picture of a window at `frame`, right behind that window in the order of all windows. Only the part
/// `within` shows.
pub fn show(real: WindowId, frame: Rect, within: Rect) {
    place(real, frame, within, real as HWND);
}

/// The same, but it stays there, in front of all windows. Otherwise a maximized one would hide it.
pub fn rest(real: WindowId, frame: Rect, within: Rect) {
    place(real, frame, within, HWND_TOPMOST);
}

fn place(real: WindowId, frame: Rect, within: Rect, behind: HWND) {
    let known = lock(&COVERS).get(&real).copied();
    let Some(mut cover) = known.or_else(|| Cover::new(real as HWND)) else { return };
    (cover.frame, cover.within) = (frame, within);
    cover.show(behind);
    lock(&COVERS).insert(real, cover);
}

/// What the picture of a window covers, if there is one.
pub fn frame(real: WindowId) -> Option<Rect> {
    lock(&COVERS).get(&real).map(|c| c.frame)
}

/// Hides the strips of windows that can't be seen themselves now, such as those on another virtual desktop.
pub fn hide_only(away: &[WindowId]) {
    // Copied, since showing one can take a moment
    let covers: Vec<(WindowId, Cover)> = lock(&COVERS).iter().map(|(id, cover)| (*id, *cover)).collect();
    for (id, cover) in covers {
        // SAFETY: safe with any value
        let visible = unsafe { IsWindowVisible(cover.window as HWND) } != 0;
        match away.contains(&id) {
            true if visible => cover.hide(),
            false if !visible => cover.show(HWND_TOPMOST),
            _ => {}
        }
    }
}

/// Puts strips in front of pinned windows again. One that is clicked goes in front of everything else.
pub fn keep_in_front_of(pinned: &[WindowId]) {
    if pinned.is_empty() {
        return;
    }
    let covers: Vec<(WindowId, HWND)> = lock(&COVERS).iter().map(|(id, c)| (*id, c.window as HWND)).collect();
    for (id, window) in covers {
        let is_behind = |other: HWND| !other.is_null() && pinned.contains(&(other as WindowId));
        let mut other = window;
        // SAFETY: a stale handle only makes these calls fail
        unsafe {
            while !other.is_null() && !is_behind(other) {
                other = GetWindow(other, GW_HWNDPREV);
            }
            if !other.is_null() && IsWindowVisible(window) != 0 {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, flags);
                mark::to_front(id);
            }
        }
    }
}

pub fn remove(real: WindowId) {
    let cover = lock(&COVERS).remove(&real);
    if let Some(cover) = cover {
        cover.close();
    }
}

/// Removes those of windows that aren't stashed any more.
pub fn keep_only(stashed: &[WindowId]) {
    let gone: Vec<WindowId> = lock(&COVERS).keys().filter(|id| !stashed.contains(id)).copied().collect();
    gone.into_iter().for_each(remove);
}
