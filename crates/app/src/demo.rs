//! A small desktop in the settings window that shows the menu at work, drawn by the same code as the real one.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, TextureHandle, TextureOptions, Ui};
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{History, Placement, Session, Window};
use loopwin_core::settings::Settings;

use crate::accent;
use crate::controller::look;
use crate::motion::Motion;
use crate::paint::{self, Backdrop, Canvas, Frosted, Paint, Panel, RING_CANVAS, Ring};

/// The order in which the demo goes through the slots.
const ORDER: [usize; 9] = [6, 2, 0, 8, 1, 3, 4, 5, 7];
const WINDOW: isize = 1;
/// One pixel in the blurred picture stands for this many.
const STEP: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Resting,
    Open,
    Chosen,
}

/// What the desktop picture was made for.
#[derive(Clone, PartialEq)]
struct Key {
    size: (usize, usize),
    accent: Paint,
    dark: bool,
}

pub struct Demo {
    stage: Stage,
    since: Instant,
    turn: usize,
    /// The slot a person points at, shown over and over.
    focus: Option<usize>,
    motion: Motion,
    history: History,
    session: Option<Session>,
    window: Rect,
    key: Option<Key>,
    desktop: Vec<u32>,
    desktop_texture: Option<TextureHandle>,
    overlay_texture: Option<TextureHandle>,
    backdrop: Option<Backdrop>,
    frosted: Option<Frosted>,
}

impl Demo {
    pub fn new() -> Self {
        Self {
            stage: Stage::Resting,
            since: Instant::now(),
            turn: 0,
            focus: None,
            motion: Motion::new(),
            history: History::default(),
            session: None,
            window: Rect::default(),
            key: None,
            desktop: Vec::new(),
            desktop_texture: None,
            overlay_texture: None,
            backdrop: None,
            frosted: None,
        }
    }

    /// Shows one slot from the start.
    pub fn focus(&mut self, slot: Option<usize>) {
        if slot.is_some() && self.focus != slot {
            self.stage = Stage::Resting;
            self.since = Instant::now() - Duration::from_secs(1);
            self.motion.hide();
        }
        self.focus = slot;
    }

    pub fn show(&mut self, ui: &mut Ui, settings: &Settings) {
        let area = ui.available_rect_before_wrap();
        let scale = ui.ctx().pixels_per_point();
        let size = ((area.width() * scale) as usize, (area.height() * scale) as usize);
        if size.0 < 50 || size.1 < 50 {
            return;
        }
        let key = Key { size, accent: accent::paint(settings), dark: ui.visuals().dark_mode };
        if self.key.as_ref() != Some(&key) {
            self.rebuild(ui, key.clone());
        }
        self.advance(settings, &key, scale as f64);
        self.paint(ui, area, settings, &key);
    }

    fn home((w, h): (usize, usize)) -> Rect {
        let (w, h) = (w as f64, h as f64);
        Rect::new(w * 0.17, h * 0.30, w * 0.66, h * 0.40)
    }

    fn rebuild(&mut self, ui: &Ui, key: Key) {
        if self.key.as_ref().map(|k| k.size) != Some(key.size) {
            self.window = Self::home(key.size);
            self.session = None;
            self.stage = Stage::Resting;
            self.history = History::default();
        }
        self.desktop = wallpaper(key.size, key.accent, key.dark);
        let image = to_image(&self.desktop, key.size);
        self.desktop_texture = Some(ui.ctx().load_texture("desktop", image, TextureOptions::LINEAR));
        self.frosted = None;
        self.key = Some(key);
    }

    fn advance(&mut self, settings: &Settings, key: &Key, scale: f64) {
        let wait = match self.stage {
            Stage::Resting => 750,
            Stage::Open => 380,
            Stage::Chosen => 1150,
        };
        if self.since.elapsed() < Duration::from_millis(wait) {
            return;
        }
        self.since = Instant::now();
        let (w, h) = key.size;
        let bounds = Rect::new(0.0, 0.0, w as f64, h as f64);
        let origin = (w as i32 / 2, h as i32 / 2);
        match self.stage {
            Stage::Resting => {
                let screen = Screen { id: 1, bounds, work_area: bounds, scale };
                let placement = Placement { frame: self.window, maximized: false };
                let window = Window { id: WINDOW, placement, fixed_size: false, others: Vec::new() };
                let session = Session::new(Some(window), screen.clone(), vec![screen], &mut self.history);
                self.backdrop = settings.glass.then(|| self.blur(key, scale)).flatten();
                self.frosted = None;
                self.motion.begin(settings.animation);
                self.motion.show(look(&session, origin, scale, settings));
                self.session = Some(session);
                self.stage = Stage::Open;
            }
            Stage::Open => {
                let slot = self.focus.unwrap_or(ORDER[self.turn % ORDER.len()]);
                self.turn += 1;
                if let Some(session) = &mut self.session {
                    session.select_slot(Some(slot), settings, &self.history);
                    self.motion.show(look(session, origin, scale, settings));
                }
                self.stage = Stage::Chosen;
            }
            Stage::Chosen => {
                self.motion.hide();
                if let Some(session) = self.session.take()
                    && let (Some(frame), Some(action)) = (session.frame, &session.action)
                {
                    let placed = |frame| Placement { frame, maximized: false };
                    self.history.add(WINDOW, placed(self.window), action, placed(frame));
                    self.window = frame;
                }
                self.stage = Stage::Resting;
            }
        }
    }

    /// The desktop with its window, as seen through frosted glass.
    fn blur(&self, key: &Key, scale: f64) -> Option<Backdrop> {
        let (w, h) = key.size;
        let width = w / STEP;
        let window = if key.dark { 0x2B2B30 } else { 0xFAFAFC };
        let r = &self.window;
        let pixels: Vec<u32> = (0..h / STEP * width)
            .map(|i| {
                let (x, y) = (i % width * STEP, i / width * STEP);
                let (fx, fy) = (x as f64, y as f64);
                let inside = fx >= r.x && fx < r.right() && fy >= r.y && fy < r.bottom();
                if inside { window } else { self.desktop[y * w + x] }
            })
            .collect();
        Backdrop::new(&pixels, width, (0.0, 0.0), STEP as f64, 9.0 * scale)
    }

    fn paint(&mut self, ui: &mut Ui, area: egui::Rect, settings: &Settings, key: &Key) {
        let moving = self.motion.is_active();
        if moving || self.overlay_texture.is_none() {
            self.motion.tick();
            let image = to_image(&self.draw(settings, key), key.size);
            match &mut self.overlay_texture {
                Some(t) => t.set(image, TextureOptions::LINEAR),
                None => {
                    self.overlay_texture = Some(ui.ctx().load_texture("overlay", image, TextureOptions::LINEAR));
                }
            }
        }

        let painter = ui.painter().with_clip_rect(area);
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let layer = |texture: &Option<TextureHandle>| {
            if let Some(t) = texture {
                let shape = egui::epaint::RectShape::filled(area, 12, Color32::WHITE).with_texture(t.id(), whole);
                painter.add(shape);
            }
        };
        layer(&self.desktop_texture);
        let scale = ui.ctx().pixels_per_point();
        let r = self.window;
        let window = egui::Rect::from_min_size(
            area.min + egui::vec2(r.x as f32, r.y as f32) / scale,
            egui::vec2(r.w as f32, r.h as f32) / scale,
        );
        draw_window(&painter, window.shrink(1.0), key);
        layer(&self.overlay_texture);

        // Only as often as needed, and not at all behind other windows
        if ui.input(|i| i.viewport().focused != Some(false)) {
            ui.ctx().request_repaint_after(Duration::from_millis(if moving { 8 } else { 60 }));
        }
    }

    /// The preview and the ring on an otherwise transparent picture.
    fn draw(&mut self, settings: &Settings, key: &Key) -> Vec<u32> {
        let (w, h) = key.size;
        let m = &self.motion;
        let scale = m.look.scale;
        let mut out = vec![0; w * h];
        if m.preview_alpha > 0.0 {
            if self.frosted.is_none()
                && let Some(backdrop) = &self.backdrop
            {
                let all = Rect::new(0.0, 0.0, w as f64, h as f64);
                self.frosted = Some(Frosted::new(backdrop, all, key.accent, settings.preview_fill, key.dark));
            }
            let pad = settings.preview_padding * scale;
            let margin = (14.0 * scale).round();
            let grow = margin - pad;
            let r = m.preview.inset(-grow, -grow, -grow, -grow);
            let at = (r.x.round() as i64, r.y.round() as i64);
            let panel = Panel {
                margin: margin as usize,
                radius: settings.preview_corner_radius * scale,
                border: settings.preview_border * scale,
                fill: settings.preview_fill,
                accent: key.accent,
                glass: self.frosted.as_ref().map(|f| (f, at)),
            };
            let size = ((r.right().round() as i64 - at.0) as usize, (r.bottom().round() as i64 - at.1) as usize);
            place(&mut out, key.size, at, size, m.preview_alpha, |c| paint::panel(c, &panel));
        }
        if m.ring_alpha > 0.0 {
            let size = (RING_CANVAS * scale).round();
            let at = ((w as f64 - size) / 2.0, (h as f64 - size) / 2.0);
            let at = (at.0.round() as i64, at.1.round() as i64);
            let ring = Ring {
                scale: scale * m.ring_scale,
                corner_radius: settings.menu_corner_radius,
                thickness: settings.menu_thickness,
                angle: m.angle,
                half_width: m.half_width,
                dark: key.dark,
                accent: key.accent,
                icon: m.icon,
                backdrop: self.backdrop.as_ref().map(|b| (b, (at.0 as f64, at.1 as f64))),
            };
            place(&mut out, key.size, at, (size as usize, size as usize), m.ring_alpha, |c| paint::ring(c, &ring));
        }
        out
    }
}

/// Draws something on a canvas of its own and lays it over `out`.
fn place(
    out: &mut [u32],
    (w, h): (usize, usize),
    (left, top): (i64, i64),
    (width, height): (usize, usize),
    alpha: f64,
    draw: impl FnOnce(&mut Canvas),
) {
    let mut pixels = vec![0; width * height];
    draw(&mut Canvas { pixels: &mut pixels, width, height });
    let alpha = (alpha * 256.0) as u32;
    for (row, line) in pixels.chunks_exact(width).enumerate() {
        let y = top + row as i64;
        if y < 0 || y >= h as i64 {
            continue;
        }
        for (column, &over) in line.iter().enumerate() {
            let x = left + column as i64;
            if x < 0 || x >= w as i64 || over == 0 {
                continue;
            }
            let under = &mut out[y as usize * w + x as usize];
            let left_over = 255 - (((over >> 24) * alpha) >> 8);
            *under = [24, 16, 8, 0].iter().fold(0, |all, shift| {
                let sum = (((over >> shift & 0xFF) * alpha) >> 8) + (*under >> shift & 0xFF) * left_over / 255;
                all | sum.min(255) << shift
            });
        }
    }
}

fn to_image(pixels: &[u32], (w, h): (usize, usize)) -> egui::ColorImage {
    let color = |p: &u32| Color32::from_rgba_premultiplied((p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8);
    egui::ColorImage::new([w, h], pixels.iter().map(color).collect())
}

/// Soft waves in the accent colors.
fn wallpaper((w, h): (usize, usize), accent: Paint, dark: bool) -> Vec<u32> {
    let (base, strength) = if dark { ([22.0, 23.0, 30.0], 0.55) } else { ([226.0, 232.0, 242.0], 0.62) };
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f64 / w as f64, y as f64 / h as f64);
            let mut color = base;
            for i in 0..3 {
                let n = i as f64;
                let crest = 0.30 + 0.24 * n + 0.10 * (u * 4.2 + n * 1.7).sin() - 0.16 * (u - 0.5);
                // Each wave is brightest at its crest and fades out below it
                let depth = v - crest;
                let amount = if depth < 0.0 { 0.0 } else { strength * (-depth * 2.6).exp() };
                let edge = (depth * h as f64 + 0.5).clamp(0.0, 1.0);
                let tint = accent.at((0.15 + 0.35 * n + 0.3 * (u - 0.5)).clamp(0.0, 1.0));
                for (c, t) in color.iter_mut().zip(tint) {
                    *c += (t - *c) * amount * edge;
                }
            }
            let [r, g, b] = color.map(|c| c as u32);
            out.push(0xFF00_0000 | r << 16 | g << 8 | b);
        }
    }
    out
}

fn draw_window(painter: &egui::Painter, r: egui::Rect, key: &Key) {
    let (body, bar, line) = if key.dark {
        (Color32::from_rgb(43, 43, 48), Color32::from_rgb(54, 54, 60), Color32::from_white_alpha(28))
    } else {
        (Color32::from_rgb(250, 250, 252), Color32::from_rgb(236, 237, 242), Color32::from_black_alpha(26))
    };
    let shadow = egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(60) };
    painter.add(shadow.as_shape(r, 8));
    painter.rect_filled(r, 8, body);
    let title = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 20.0_f32.min(r.height())));
    painter.rect_filled(title, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, bar);
    for i in 0..3 {
        let center = egui::pos2(r.right() - 14.0 - 13.0 * i as f32, title.center().y);
        painter.circle_filled(center, 3.0, line.gamma_multiply(1.8));
    }
    // A heading and some text
    let [red, green, blue] = key.accent.start;
    let mut y = title.bottom() + 14.0;
    let mut row = 0;
    while y + 14.0 < r.bottom() {
        let share = if row == 0 { 0.38 } else { [0.86, 0.74, 0.92, 0.58][row % 4] };
        let color = if row == 0 { Color32::from_rgb(red, green, blue).gamma_multiply(0.75) } else { line };
        let height = if row == 0 { 8.0 } else { 5.0 };
        let bar = egui::vec2((r.width() - 28.0).max(0.0) * share, height);
        painter.rect_filled(egui::Rect::from_min_size(egui::pos2(r.left() + 14.0, y), bar), 3, color);
        y += height + 9.0;
        row += 1;
    }
}
