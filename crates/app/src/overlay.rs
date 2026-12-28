//! The menu and the preview: two transparent windows that clicks go straight through.

use std::time::Instant;

use loopwin_core::geometry::Rect;
use loopwin_core::settings::Settings;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::paint::{self, Canvas, Icon, Paint, Panel, RING_CANVAS, Ring};
use crate::win::{self, wide};

/// What the overlays should show. They move there smoothly.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub menu: bool,
    /// Where the menu opened.
    pub origin: (i32, i32),
    pub scale: f64,
    /// Degrees clockwise from up, or `None` to light the whole ring.
    pub angle: Option<f64>,
    pub lit: bool,
    pub icon: Icon,
    pub preview: Option<Rect>,
}

const FADE_IN_MS: f64 = 90.0;
const FADE_OUT_MS: f64 = 120.0;

pub struct Overlay {
    ring: Layer,
    preview: Layer,
    look: Look,
    style: Style,
    last_tick: Instant,
    ring_alpha: f64,
    ring_scale: f64,
    angle: f64,
    half_width: f64,
    preview_alpha: f64,
    moving: Option<Move>,
    shown_at: Rect,
}

struct Style {
    settings: Settings,
    accent: Paint,
    dark: bool,
}

struct Move {
    from: Rect,
    to: Rect,
    started: Instant,
}

impl Overlay {
    pub fn new() -> Self {
        register_class();
        let settings = Settings::default();
        Self {
            preview: Layer::new(),
            ring: Layer::new(),
            look: Look {
                menu: false,
                origin: (0, 0),
                scale: 1.0,
                angle: None,
                lit: false,
                icon: Icon::None,
                preview: None,
            },
            style: Style { accent: Paint::solid(settings.accent), settings, dark: false },
            last_tick: Instant::now(),
            ring_alpha: 0.0,
            ring_scale: 1.0,
            angle: 0.0,
            half_width: 0.0,
            preview_alpha: 0.0,
            moving: None,
            shown_at: Rect::default(),
        }
    }

    /// Reads colors and sizes again. Called each time the menu opens, since Windows' own colors can change too.
    pub fn begin(&mut self, settings: &Settings) {
        let accent = settings.use_system_accent.then(win::system_accent).flatten().unwrap_or(settings.accent);
        let end = if settings.use_gradient { settings.gradient } else { accent };
        self.style =
            Style { settings: settings.clone(), accent: Paint { start: accent, end }, dark: win::uses_dark_theme() };
        self.ring_alpha = 0.0;
        self.preview_alpha = 0.0;
        self.half_width = 0.0;
        self.ring_scale = 0.8;
        self.moving = None;
        self.last_tick = Instant::now();
    }

    pub fn show(&mut self, look: Look) {
        if !self.is_animating() {
            self.last_tick = Instant::now();
        }
        if let Some(to) = look.preview
            && self.moving.as_ref().map(|m| m.to) != Some(to)
        {
            // Grows out of its own middle at first, and later moves over from the last place
            let from = if self.preview_alpha > 0.0 { self.shown_at } else { shrunk(&to, 0.8) };
            self.moving = Some(Move { from, to, started: Instant::now() });
        }
        if let (true, Some(angle)) = (self.half_width == 0.0, look.angle) {
            self.angle = angle;
        }
        self.look = look;
    }

    pub fn hide(&mut self) {
        let look = Look { menu: false, preview: None, ..self.look.clone() };
        self.show(look);
    }

    fn target_half_width(&self) -> f64 {
        match (self.look.lit, self.look.angle) {
            (false, _) => 0.0,
            (true, Some(_)) => 22.5,
            (true, None) => 180.0,
        }
    }

    pub fn is_animating(&self) -> bool {
        let settled = self.ring_alpha == f64::from(u8::from(self.look.menu))
            && self.preview_alpha == f64::from(u8::from(self.look.preview.is_some()))
            && self.half_width == self.target_half_width()
            && self.look.angle.is_none_or(|a| a == self.angle)
            && self.ring_scale == self.target_scale()
            && self.look.preview.is_none_or(|p| p == self.shown_at)
            && self.ring.icon == Some(self.look.icon);
        !settled
    }

    fn target_scale(&self) -> f64 {
        if self.look.menu && self.look.lit && self.look.angle.is_none() { 0.9 } else { 1.0 }
    }

    /// Draws the next frame.
    pub fn tick(&mut self) {
        let elapsed = self.last_tick.elapsed().as_secs_f64() * 1000.0;
        self.last_tick = Instant::now();
        let (duration, curve) = self.style.settings.animation.preview();
        let instant = duration == 0.0;

        let fade = |alpha: f64, visible: bool| match (visible, instant) {
            (true, false) => (alpha + elapsed / FADE_IN_MS).min(1.0),
            (false, false) => (alpha - elapsed / FADE_OUT_MS).max(0.0),
            (_, true) => f64::from(u8::from(visible)),
        };
        // Covers a fixed share of what is left every millisecond, then snaps into place
        let share = if instant { 1.0 } else { 1.0 - (-elapsed * 6.0 / duration).exp() };
        let approach = |from: f64, to: f64, close: f64| {
            let next = from + (to - from) * share;
            if (to - next).abs() < close { to } else { next }
        };

        self.ring_alpha = fade(self.ring_alpha, self.look.menu);
        self.preview_alpha = fade(self.preview_alpha, self.look.preview.is_some());
        self.half_width = approach(self.half_width, self.target_half_width(), 0.3);
        self.ring_scale = approach(self.ring_scale, self.target_scale(), 0.003);
        if let Some(to) = self.look.angle {
            let turn = (to - self.angle + 540.0).rem_euclid(360.0) - 180.0;
            self.angle = approach(to - turn, to, 0.3);
        }

        if self.ring_alpha > 0.0 {
            self.draw_ring();
        } else {
            self.ring.hide();
        }
        self.ring.icon = Some(self.look.icon);

        if let Some(m) = &self.moving {
            let t = if instant { 1.0 } else { m.started.elapsed().as_secs_f64() * 1000.0 / duration };
            self.shown_at = if t >= 1.0 { m.to } else { between(&m.from, &m.to, ease(t, curve)) };
        }
        if self.preview_alpha > 0.0 {
            self.draw_preview();
        } else {
            self.preview.hide();
            self.moving = None;
        }
    }

    fn draw_ring(&mut self) {
        let s = &self.style;
        let size = (RING_CANVAS * self.look.scale).round();
        let (x, y) = self.look.origin;
        let ring = Ring {
            scale: self.look.scale * self.ring_scale,
            corner_radius: s.settings.menu_corner_radius,
            thickness: s.settings.menu_thickness,
            angle: self.angle,
            half_width: self.half_width,
            dark: s.dark,
            accent: s.accent,
            icon: self.look.icon,
        };
        let area = Rect::new((x as f64 - size / 2.0).round(), (y as f64 - size / 2.0).round(), size, size);
        self.ring.draw(area, self.ring_alpha, |canvas| paint::ring(canvas, &ring));
    }

    fn draw_preview(&mut self) {
        let s = &self.style.settings;
        let scale = self.look.scale;
        // Never so much padding that a small preview disappears
        let pad = (s.preview_padding * scale).min(self.shown_at.w / 4.0).min(self.shown_at.h / 4.0);
        let panel = Panel {
            radius: s.preview_corner_radius * scale,
            border: s.preview_border * scale,
            fill: s.preview_fill,
            accent: self.style.accent,
        };
        let area = self.shown_at.inset(pad, pad, pad, pad);
        let new = !self.preview.visible;
        self.preview.draw(area, self.preview_alpha, |canvas| paint::panel(canvas, &panel));
        if new && self.ring.visible {
            self.ring.raise();
        }
    }
}

fn shrunk(r: &Rect, by: f64) -> Rect {
    let (dx, dy) = (r.w * (1.0 - by) / 2.0, r.h * (1.0 - by) / 2.0);
    r.inset(dx, dy, dx, dy)
}

fn between(a: &Rect, b: &Rect, t: f64) -> Rect {
    let mix = |a: f64, b: f64| a + (b - a) * t;
    Rect::new(mix(a.x, b.x), mix(a.y, b.y), mix(a.w, b.w), mix(a.h, b.h))
}

/// A CSS-style cubic Bézier easing curve.
fn ease(x: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
    let curve = |a: f64, b: f64, t: f64| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let middle = (low + high) / 2.0;
        if curve(x1, x2, middle) < x { low = middle } else { high = middle }
    }
    curve(y1, y2, (low + high) / 2.0)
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

/// A transparent window and the memory it is drawn in.
struct Layer {
    window: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    pixels: *mut u32,
    size: (usize, usize),
    visible: bool,
    /// The icon drawn last.
    icon: Option<Icon>,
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
            visible: false,
            icon: None,
        }
    }

    /// Makes the bitmap exactly this wide and high.
    fn resize(&mut self, w: usize, h: usize) -> bool {
        if self.size == (w, h) && !self.bitmap.is_null() {
            return true;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // Top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `info` describes the bitmap, and the old one is deselected before it is deleted
        unsafe {
            let mut pixels = std::ptr::null_mut();
            let bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut pixels, std::ptr::null_mut(), 0);
            if bitmap.is_null() {
                return false;
            }
            SelectObject(self.dc, bitmap);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            self.bitmap = bitmap;
            self.pixels = pixels.cast();
        }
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

        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (alpha * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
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
