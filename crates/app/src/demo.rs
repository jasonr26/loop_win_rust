//! A small desktop in the settings window that shows the menu at work, drawn by the same code as the real one.

use std::time::{Duration, Instant};

use eframe::egui::emath::GuiRounding;
use eframe::egui::{self, Color32, TextureHandle, TextureOptions, Ui, pos2, vec2};
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{History, Placement, Session, Window};
use loopwin_core::settings::Settings;
use loopwin_core::stash::Edge;

use crate::accent;
use crate::controller::look;
use crate::motion::Motion;
use crate::paint::{self, Backdrop, Canvas, Frosted, Paint, Panel, RING_CANVAS, Ring};
use crate::shared;

/// The order in which the demo goes through the slots.
const ORDER: [usize; 9] = [6, 2, 0, 8, 1, 3, 4, 5, 7];
const WINDOW: isize = 1;
/// One pixel in the blurred picture stands for this many points.
const STEP: f64 = 4.0;
const CORNER: f32 = 8.0;
/// How often to look whether whatever is in the way of the pictures is over.
pub const PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Resting,
    Open,
    Chosen,
}

/// What the desktop looks like.
#[derive(Clone, PartialEq)]
struct Key {
    size: (usize, usize),
    accent: Paint,
    dark: bool,
}

/// A picture and where it goes, in pixels from the top left corner of the desktop.
struct Layer {
    texture: TextureHandle,
    at: (i64, i64),
    size: (usize, usize),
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
    panel: Option<Layer>,
    ring: Option<Layer>,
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
            panel: None,
            ring: None,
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
        let scale = ui.ctx().pixels_per_point();
        let area = ui.available_rect_before_wrap().round_to_pixels(scale);
        let size = ((area.width() * scale).round() as usize, (area.height() * scale).round() as usize);
        if size.0 < 50 || size.1 < 50 {
            return;
        }
        let key = Key { size, accent: accent::paint(settings), dark: ui.visuals().dark_mode };
        self.adapt(&key);
        self.advance(settings, &key, scale as f64);
        self.paint(ui, area, settings, &key);
        self.key = Some(key);
    }

    fn home((w, h): (usize, usize)) -> Rect {
        let (w, h) = (w as f64, h as f64);
        Rect::new(w * 0.17, h * 0.30, w * 0.66, h * 0.40)
    }

    /// Makes room for a desktop of another size. The settings window calls this many times a second while it is being
    /// resized, so nothing is drawn pixel by pixel here, and the menu stays closed until the size settles.
    fn adapt(&mut self, key: &Key) {
        let before = self.key.as_ref().map(|k| k.size);
        if before == Some(key.size) {
            return;
        }
        self.window = match before {
            Some((w, h)) => {
                let (x, y) = (key.size.0 as f64 / w as f64, key.size.1 as f64 / h as f64);
                let r = self.window;
                Rect::new(r.x * x, r.y * y, r.w * x, r.h * y)
            }
            None => Self::home(key.size),
        };
        self.session = None;
        self.history = History::default();
        self.motion = Motion::new();
        self.stage = Stage::Resting;
        self.since = Instant::now();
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
                let window =
                    Window { id: WINDOW, placement, fixed_size: false, others: Vec::new(), stashed_from: None };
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
                    self.window = match Edge::of(action.direction) {
                        Some(edge) => edge.hidden(&frame, &session.screen.work_area, settings.stash_strip * scale),
                        None => frame,
                    };
                }
                self.stage = Stage::Resting;
            }
        }
    }

    /// The desktop with its window, as seen through frosted glass.
    fn blur(&self, key: &Key, scale: f64) -> Option<Backdrop> {
        let step = STEP * scale;
        let (w, h) = (key.size.0 as f64, key.size.1 as f64);
        let (columns, rows) = ((w / step).ceil() as usize, (h / step).ceil() as usize);
        let window = if key.dark { 0x2B2B30 } else { 0xFAFAFC };
        let r = &self.window;
        let pixels: Vec<u32> = (0..columns * rows)
            .map(|i| {
                let (x, y) = ((i % columns) as f64 * step, (i / columns) as f64 * step);
                let inside = x >= r.x && x < r.right() && y >= r.y && y < r.bottom();
                if inside { window } else { wallpaper(x / w, y / h, key) }
            })
            .collect();
        Backdrop::new(&pixels, columns, (0.0, 0.0), step, 9.0 * scale)
    }

    fn paint(&mut self, ui: &mut Ui, area: egui::Rect, settings: &Settings, key: &Key) {
        let moving = self.motion.is_active();
        if moving {
            self.motion.tick();
            self.draw_panel(ui.ctx(), settings, key);
            self.draw_ring(ui.ctx(), settings, key);
        }

        let painter = ui.painter().with_clip_rect(area);
        let scale = ui.ctx().pixels_per_point();
        paint_wallpaper(&painter, area, key);
        let r = self.window;
        let window = egui::Rect::from_min_size(
            area.min + vec2(r.x as f32, r.y as f32) / scale,
            vec2(r.w as f32, r.h as f32) / scale,
        );
        draw_window(&painter, window.shrink(1.0), key);
        for (layer, alpha) in [(&self.panel, self.motion.preview_alpha), (&self.ring, self.motion.ring_alpha)] {
            if let Some(l) = layer
                && alpha > 0.0
            {
                let min = area.min + vec2(l.at.0 as f32, l.at.1 as f32) / scale;
                let place = egui::Rect::from_min_size(min, vec2(l.size.0 as f32, l.size.1 as f32) / scale);
                let whole = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(l.texture.id(), place, whole, Color32::from_white_alpha((alpha * 255.0) as u8));
            }
        }

        // Only as often as needed, and not at all behind other windows
        if ui.input(|i| i.viewport().focused != Some(false)) {
            let wait = if shared::is_busy() { PAUSE } else { Duration::from_millis(if moving { 16 } else { 60 }) };
            ui.ctx().request_repaint_after(wait);
        }
    }

    fn draw_panel(&mut self, ctx: &egui::Context, settings: &Settings, key: &Key) {
        let m = &self.motion;
        if m.preview_alpha == 0.0 {
            return;
        }
        let scale = m.look.scale;
        if self.frosted.is_none()
            && let Some(backdrop) = &self.backdrop
        {
            let all = Rect::new(0.0, 0.0, key.size.0 as f64, key.size.1 as f64);
            self.frosted = Some(Frosted::new(backdrop, all, key.accent, settings.preview_fill, key.dark));
        }
        let margin = (14.0 * scale).round();
        let grow = margin - settings.preview_padding * scale;
        let r = m.preview.inset(-grow, -grow, -grow, -grow);
        let at = (r.x.round() as i64, r.y.round() as i64);
        let size = ((r.right().round() as i64 - at.0) as usize, (r.bottom().round() as i64 - at.1) as usize);
        let panel = Panel {
            margin: margin as usize,
            radius: settings.preview_corner_radius * scale,
            border: settings.preview_border * scale,
            fill: settings.preview_fill,
            accent: key.accent,
            glass: self.frosted.as_ref().map(|f| (f, at)),
        };
        update(&mut self.panel, ctx, at, size, |c| paint::panel(c, &panel));
    }

    fn draw_ring(&mut self, ctx: &egui::Context, settings: &Settings, key: &Key) {
        let m = &self.motion;
        if m.ring_alpha == 0.0 {
            return;
        }
        let size = (RING_CANVAS * m.look.scale).round() as usize;
        let start = |whole: usize| ((whole as f64 - size as f64) / 2.0).round() as i64;
        let at = (start(key.size.0), start(key.size.1));
        let ring = Ring {
            scale: m.look.scale * m.ring_scale,
            corner_radius: settings.menu_corner_radius,
            thickness: settings.menu_thickness,
            angle: m.angle,
            half_width: m.half_width,
            dark: key.dark,
            accent: key.accent,
            icon: m.icon,
            backdrop: self.backdrop.as_ref().map(|b| (b, (at.0 as f64, at.1 as f64))),
        };
        update(&mut self.ring, ctx, at, (size, size), |c| paint::ring(c, &ring));
    }
}

/// Draws the picture of a layer anew.
fn update(
    layer: &mut Option<Layer>,
    ctx: &egui::Context,
    at: (i64, i64),
    size: (usize, usize),
    draw: impl FnOnce(&mut Canvas),
) {
    let (width, height) = size;
    if width == 0 || height == 0 {
        *layer = None;
        return;
    }
    let mut pixels = vec![0; width * height];
    draw(&mut Canvas { pixels: &mut pixels, width, height });
    let color = |p: &u32| Color32::from_rgba_premultiplied((p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8);
    let image = egui::ColorImage::new([width, height], pixels.iter().map(color).collect());
    match layer {
        Some(l) => {
            l.texture.set(image, TextureOptions::LINEAR);
            (l.at, l.size) = (at, size);
        }
        None => *layer = Some(Layer { texture: ctx.load_texture("demo", image, TextureOptions::LINEAR), at, size }),
    }
}

/// The desktop has soft waves in the accent colors. This is one of them at `u`, from 0 at the left to 1 at the right.
struct Wave {
    crest: f64,
    tint: [f64; 3],
}

impl Wave {
    fn all(u: f64, key: &Key) -> [Self; 3] {
        [0.0, 1.0, 2.0].map(|n| Self {
            crest: 0.30 + 0.24 * n + 0.10 * (u * 4.2 + n * 1.7).sin() - 0.16 * (u - 0.5),
            tint: key.accent.at((0.15 + 0.35 * n + 0.3 * (u - 0.5)).clamp(0.0, 1.0)),
        })
    }

    /// How strong the wave is this far below its crest, where it is brightest.
    fn strength(depth: f64, dark: bool) -> f64 {
        let most = if dark { 0.55 } else { 0.62 };
        if depth < 0.0 { 0.0 } else { most * (-depth * 2.6).exp() }
    }
}

fn sky(dark: bool) -> [u8; 3] {
    if dark { [22, 23, 30] } else { [226, 232, 242] }
}

/// The color of the desktop at one place, for the blurred picture.
fn wallpaper(u: f64, v: f64, key: &Key) -> u32 {
    let mut color = sky(key.dark).map(f64::from);
    for wave in Wave::all(u, key) {
        let amount = Wave::strength(v - wave.crest, key.dark);
        for (c, t) in color.iter_mut().zip(wave.tint) {
            *c += (t - *c) * amount;
        }
    }
    let [r, g, b] = color.map(|c| c as u32);
    0xFF00_0000 | r << 16 | g << 8 | b
}

/// The empty desktop, for other pictures.
pub fn desktop(painter: &egui::Painter, area: egui::Rect, accent: Paint, dark: bool) {
    paint_wallpaper(painter, area, &Key { size: (0, 0), accent, dark });
}

/// Draws the desktop as shapes instead of a picture, so it costs the same at any size.
fn paint_wallpaper(painter: &egui::Painter, area: egui::Rect, key: &Key) {
    /// Depths below the crest. The first two are a soft edge of one point.
    const ROWS: [f32; 11] = [-0.5, 0.5, 0.03, 0.07, 0.12, 0.19, 0.28, 0.4, 0.55, 0.75, 1.1];
    const COLUMNS: usize = 48;
    let [r, g, b] = sky(key.dark);
    painter.rect_filled(area, CORNER, Color32::from_rgb(r, g, b));

    let near = [0.0, 0.5, 1.5, 3.0, 5.0, 8.0];
    let middle = (0..=COLUMNS).map(|i| CORNER + (area.width() - 2.0 * CORNER) * i as f32 / COLUMNS as f32);
    let far = near.iter().rev().map(|x| area.width() - x);
    let columns: Vec<f32> = near.iter().copied().chain(middle).chain(far).collect();

    let mut meshes = [const { Vec::new() }; 3];
    for &x in &columns {
        // Keeps to the rounded corners
        let from_side = (CORNER - x.min(area.width() - x)).max(0.0);
        let inset = CORNER - (CORNER * CORNER - from_side * from_side).max(0.0).sqrt();
        for (vertices, wave) in meshes.iter_mut().zip(Wave::all((x / area.width()) as f64, key)) {
            let crest = area.top() + area.height() * wave.crest as f32;
            for (i, row) in ROWS.into_iter().enumerate() {
                let y = crest + if i < 2 { row } else { 0.5 + row * area.height() };
                let y = y.clamp(area.top() + inset, area.bottom() - inset);
                let depth = ((y - crest) / area.height()) as f64;
                let alpha = Wave::strength(depth, key.dark) as f32;
                let [r, g, b] = wave.tint.map(|c| c as u8);
                let color = Color32::from_rgba_unmultiplied(r, g, b, (alpha * 255.0).round() as u8);
                vertices.push((pos2(area.left() + x, y), color));
            }
        }
    }
    let rows = ROWS.len() as u32;
    for vertices in meshes {
        let mut mesh = egui::Mesh::default();
        for (at, color) in vertices {
            mesh.colored_vertex(at, color);
        }
        for column in 0..columns.len() as u32 - 1 {
            for row in 0..rows - 1 {
                let a = column * rows + row;
                mesh.add_triangle(a, a + 1, a + rows);
                mesh.add_triangle(a + 1, a + rows, a + rows + 1);
            }
        }
        painter.add(mesh);
    }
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
