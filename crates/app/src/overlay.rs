//! The menu and the preview: two transparent windows that clicks go straight through.

use loopwin_core::geometry::Rect;
use loopwin_core::settings::Settings;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::accent;
use crate::motion::{Look, Motion};
use crate::paint::{self, Backdrop, Canvas, Frosted, Paint, Panel, RING_CANVAS, Ring};
use crate::win::{self, wide};

pub struct Overlay {
    ring: Layer,
    preview: Layer,
    motion: Motion,
    style: Style,
}

struct Style {
    settings: Settings,
    accent: Paint,
    dark: bool,
    backdrop: Option<Backdrop>,
    /// Glass for the preview, made for one screen when it is first needed.
    frosted: Option<Frosted>,
}

/// Room around the preview for its shadow, at 100% scale.
const SHADOW: f64 = 16.0;

impl Overlay {
    pub fn new() -> Self {
        register_class();
        let settings = Settings::default();
        let accent = Paint::solid(settings.accent);
        Self {
            // The ring is made last, so it starts in front
            preview: Layer::new(),
            ring: Layer::new(),
            motion: Motion::new(),
            style: Style { settings, accent, dark: false, backdrop: None, frosted: None },
        }
    }

    /// Reads colors and sizes again. Called each time the menu opens, since Windows' own colors can change too.
    pub fn begin(&mut self, settings: &Settings, scale: f64) {
        // Off the screen first, so they don't end up in the picture of what is behind them
        let was_visible = self.ring.visible || self.preview.visible;
        self.ring.hide();
        self.preview.hide();
        if was_visible {
            // SAFETY: always safe to call. Waits until they are really gone.
            unsafe { DwmFlush() };
        }
        let backdrop = settings.glass.then(|| take_backdrop(scale)).flatten();
        self.style = Style {
            accent: accent::paint(settings),
            settings: settings.clone(),
            dark: win::uses_dark_theme(),
            backdrop,
            frosted: None,
        };
        self.motion.begin(settings.animation);
    }

    pub fn show(&mut self, look: Look) {
        self.motion.show(look);
    }

    pub fn hide(&mut self) {
        self.motion.hide();
    }

    pub fn is_animating(&self) -> bool {
        self.motion.is_active()
    }

    /// Draws the next frame.
    pub fn tick(&mut self) {
        self.motion.tick();
        if self.motion.ring_alpha > 0.0 {
            self.draw_ring();
        } else {
            self.ring.hide();
        }
        if self.motion.preview_alpha > 0.0 {
            self.draw_preview();
        } else {
            self.preview.hide();
        }
        if !self.motion.is_active() && !self.motion.look.menu && !self.preview.visible {
            // Tens of megabytes on a large screen
            self.style.frosted = None;
            self.style.backdrop = None;
        }
    }

    fn draw_ring(&mut self) {
        let (s, m) = (&self.style, &self.motion);
        let size = (RING_CANVAS * m.look.scale).round();
        let (x, y) = m.look.origin;
        let area = Rect::new((x as f64 - size / 2.0).round(), (y as f64 - size / 2.0).round(), size, size);
        let ring = Ring {
            scale: m.look.scale * m.ring_scale,
            corner_radius: s.settings.menu_corner_radius,
            thickness: s.settings.menu_thickness,
            angle: m.angle,
            half_width: m.half_width,
            dark: s.dark,
            accent: s.accent,
            icon: m.icon,
            backdrop: s.backdrop.as_ref().map(|b| (b, (area.x, area.y))),
        };
        self.ring.draw(area, m.ring_alpha, |canvas| paint::ring(canvas, &ring));
    }

    fn draw_preview(&mut self) {
        let m = &self.motion;
        let scale = m.look.scale;
        let s = &mut self.style;
        if let (Some(backdrop), Some(target)) = (&s.backdrop, m.look.preview) {
            let (x, y) = target.center();
            if let Some(screen) = win::screen_at(x as i32, y as i32)
                && s.frosted.as_ref().map(Frosted::area) != Some(screen.bounds)
            {
                s.frosted = Some(Frosted::new(backdrop, screen.bounds, s.accent, s.settings.preview_fill, s.dark));
            }
        }

        // Never so much padding that a small preview disappears
        let pad = (s.settings.preview_padding * scale).min(m.preview.w / 4.0).min(m.preview.h / 4.0);
        let margin = (SHADOW * scale).round();
        let grow = margin - pad;
        let area = m.preview.inset(-grow, -grow, -grow, -grow);
        let area = Rect::from_edges(area.x.round(), area.y.round(), area.right().round(), area.bottom().round());
        let panel = Panel {
            margin: margin as usize,
            radius: s.settings.preview_corner_radius * scale,
            border: s.settings.preview_border * scale,
            fill: s.settings.preview_fill,
            accent: s.accent,
            glass: s.frosted.as_ref().map(|f| (f, (area.x as i64, area.y as i64))),
        };
        let new = !self.preview.visible;
        // While it only fades, the picture stays the same. Drawing it again takes long on a large screen.
        if self.preview.shows(area) && self.preview.fade(m.preview_alpha) {
            return;
        }
        self.preview.draw(area, m.preview_alpha, |canvas| paint::panel(canvas, &panel));
        if new && self.ring.visible {
            self.ring.raise();
        }
    }
}

/// Takes a small picture of all screens and blurs it. It never leaves memory, and is dropped when the menu closes.
fn take_backdrop(scale: f64) -> Option<Backdrop> {
    const STEP: i32 = 6;
    // SAFETY: plain GDI calls. Everything made here is released, and `pixels` is only read while the bitmap exists.
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let (small_w, small_h) = (w / STEP, h / STEP);
        if small_w < 1 || small_h < 1 {
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut backdrop = None;
        if let Some((bitmap, pixels)) = create_bitmap(dc, small_w, small_h) {
            let previous = SelectObject(dc, bitmap);
            SetStretchBltMode(dc, COLORONCOLOR);
            if StretchBlt(dc, 0, 0, small_w, small_h, screen, x, y, small_w * STEP, small_h * STEP, SRCCOPY) != 0 {
                GdiFlush();
                let pixels = std::slice::from_raw_parts(pixels, (small_w * small_h) as usize);
                backdrop = Backdrop::new(pixels, small_w as usize, (x as f64, y as f64), STEP as f64, 14.0 * scale);
            }
            SelectObject(dc, previous);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        backdrop
    }
}

/// A bitmap whose pixels can be reached directly, top row first.
pub fn create_bitmap(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u32)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = std::ptr::null_mut();
    // SAFETY: `info` describes the bitmap and the pointers outlive the call
    let bitmap = unsafe { CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, std::ptr::null_mut(), 0) };
    (!bitmap.is_null()).then_some((bitmap, pixels.cast()))
}

const CLASS: &str = "LoopWinOverlay";

fn register_class() {
    let name = wide(CLASS);
    // SAFETY: the class name outlives the call, which copies it
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: GetModuleHandleW(std::ptr::null()),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
    }
}

pub fn blend(alpha: f64) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: (alpha * 255.0).round() as u8,
        AlphaFormat: AC_SRC_ALPHA as u8,
    }
}

/// A transparent window and the memory it is drawn in.
struct Layer {
    window: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    pixels: *mut u32,
    size: (usize, usize),
    /// Where the picture was drawn last.
    area: Rect,
    visible: bool,
}

impl Layer {
    fn new() -> Self {
        let extended = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        // SAFETY: plain creation calls. The strings outlive them.
        let (window, dc) = unsafe {
            let window = CreateWindowExW(
                extended,
                wide(CLASS).as_ptr(),
                wide("LoopWin").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            (window, CreateCompatibleDC(std::ptr::null_mut()))
        };
        Self {
            window,
            dc,
            bitmap: std::ptr::null_mut(),
            pixels: std::ptr::null_mut(),
            size: (0, 0),
            area: Rect::default(),
            visible: false,
        }
    }

    /// Makes the bitmap exactly this wide and high.
    fn resize(&mut self, w: usize, h: usize) -> bool {
        if self.size == (w, h) && !self.bitmap.is_null() {
            return true;
        }
        let Some((bitmap, pixels)) = create_bitmap(self.dc, w as i32, h as i32) else { return false };
        // SAFETY: the old bitmap is deselected before it is deleted
        unsafe {
            SelectObject(self.dc, bitmap);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
        self.bitmap = bitmap;
        self.pixels = pixels;
        self.size = (w, h);
        true
    }

    fn draw(&mut self, area: Rect, alpha: f64, paint: impl FnOnce(&mut Canvas)) {
        let (x, y) = (area.x.round(), area.y.round());
        let (w, h) = ((area.right().round() - x).max(1.0) as usize, (area.bottom().round() - y).max(1.0) as usize);
        if !self.resize(w, h) {
            return;
        }
        // SAFETY: the bitmap has w * h pixels and nothing else touches them until GDI reads them below
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.pixels, w * h) };
        paint(&mut Canvas { pixels, width: w, height: h });

        self.area = area;
        let blend = blend(alpha);
        // SAFETY: the pointers outlive the call
        unsafe {
            GdiFlush();
            UpdateLayeredWindow(
                self.window,
                std::ptr::null_mut(),
                &POINT { x: x as i32, y: y as i32 },
                &SIZE { cx: w as i32, cy: h as i32 },
                self.dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
        }
        if !self.visible {
            self.visible = true;
            self.raise();
        }
    }

    fn shows(&self, area: Rect) -> bool {
        self.visible && self.area == area
    }

    /// Changes only how much can be seen through it.
    fn fade(&self, alpha: f64) -> bool {
        let none = std::ptr::null_mut();
        let (same, picture) = (std::ptr::null(), std::ptr::null());
        // SAFETY: without a picture, Windows keeps the one it has
        unsafe {
            UpdateLayeredWindow(self.window, none, same, std::ptr::null(), none, picture, 0, &blend(alpha), ULW_ALPHA)
                != 0
        }
    }

    /// Shows the window above all others, without taking the focus.
    fn raise(&self) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        // SAFETY: the window belongs to this thread
        unsafe { SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, flags) };
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            // SAFETY: the window belongs to this thread
            unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }
}
