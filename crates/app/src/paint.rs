//! Draws the menu and the preview into plain memory, with smooth edges and transparency.
//!
//! Shapes are described by their signed distance: how far a point is outside (positive) or inside (negative).

use std::f64::consts::PI;

/// Pixels as Windows wants them for transparent windows: BGRA with colors already multiplied by alpha.
pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub start: [u8; 3],
    /// The color at the bottom right.
    pub end: [u8; 3],
}

impl Paint {
    pub const fn solid(color: [u8; 3]) -> Self {
        Self { start: color, end: color }
    }

    fn at(&self, t: f64) -> [f64; 3] {
        std::array::from_fn(|i| self.start[i] as f64 + (self.end[i] as f64 - self.start[i] as f64) * t)
    }
}

/// What the middle of the menu shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    None,
    /// Where the window goes, as fractions of the screen.
    Frame {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Minimize,
    Close,
    /// Degrees clockwise from up.
    Arrow(f64),
    /// There is no window to move.
    Warning,
}

pub struct Ring {
    /// Pixels per unit. The ring is 100 units wide.
    pub scale: f64,
    pub corner_radius: f64,
    pub thickness: f64,
    /// Degrees clockwise from up.
    pub angle: f64,
    /// Half the width of the lit part in degrees. 180 lights the whole ring.
    pub half_width: f64,
    pub dark: bool,
    pub accent: Paint,
    pub icon: Icon,
}

/// The size of the ring's window in units, with room for the shadow.
pub const RING_CANVAS: f64 = 140.0;

fn coverage(distance: f64) -> f64 {
    (0.5 - distance).clamp(0.0, 1.0)
}

fn rounded_rect(x: f64, y: f64, half_w: f64, half_h: f64, radius: f64) -> f64 {
    let (qx, qy) = (x.abs() - half_w + radius, y.abs() - half_h + radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

fn segment(x: f64, y: f64, (ax, ay): (f64, f64), (bx, by): (f64, f64)) -> f64 {
    let (px, py, dx, dy) = (x - ax, y - ay, bx - ax, by - ay);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (px - dx * t).hypot(py - dy * t)
}

/// One pixel being built up from back to front, with premultiplied colors.
#[derive(Clone, Copy, Default)]
struct Pixel {
    rgb: [f64; 3],
    a: f64,
}

impl Pixel {
    fn over(&mut self, rgb: [f64; 3], a: f64) {
        for (mine, c) in self.rgb.iter_mut().zip(rgb) {
            *mine = c * a + *mine * (1.0 - a);
        }
        self.a = a + self.a * (1.0 - a);
    }

    fn pack(self) -> u32 {
        let [r, g, b] = self.rgb.map(|c| (c + 0.5) as u32);
        ((self.a * 255.0 + 0.5) as u32) << 24 | r << 16 | g << 8 | b
    }
}

pub fn ring(canvas: &mut Canvas, ring: &Ring) {
    let s = ring.scale;
    let middle = (canvas.width as f64 / 2.0, canvas.height as f64 / 2.0);
    let inner_half = 50.0 - ring.thickness;
    let inner_radius = (ring.corner_radius - ring.thickness).max(0.0);
    let base = if ring.dark { [38.0, 38.0, 42.0] } else { [246.0, 246.0, 248.0] };
    let ink = if ring.dark { [235.0; 3] } else { [70.0, 70.0, 76.0] };

    for (row, line) in canvas.pixels.chunks_exact_mut(canvas.width).enumerate() {
        for (column, out) in line.iter_mut().enumerate() {
            // In units, from the middle. Distances go back to pixels for `coverage`.
            let x = (column as f64 + 0.5 - middle.0) / s;
            let y = (row as f64 + 0.5 - middle.1) / s;
            let shape = rounded_rect(x, y, 50.0, 50.0, ring.corner_radius).max(-rounded_rect(
                x,
                y,
                inner_half,
                inner_half,
                inner_radius,
            ));
            let mut p = Pixel::default();
            if shape > -1.0 {
                p.over([0.0; 3], 0.28 * (-(shape.max(0.0) / 6.0).powi(2)).exp());
            }
            let cover = coverage(shape * s);
            if cover > 0.0 {
                p.over(base, 0.94 * cover);
                let lit = if ring.half_width >= 179.5 {
                    1.0
                } else {
                    let off = (x.atan2(-y).to_degrees() - ring.angle + 540.0).rem_euclid(360.0) - 180.0;
                    let past_edge = (off.abs() - ring.half_width) * PI / 180.0 * x.hypot(y);
                    coverage(past_edge * s) * (ring.half_width * 2.0).min(1.0)
                };
                p.over(ring.accent.at((x + y + 100.0) / 200.0), cover * lit);
            }
            icon(&mut p, x, y, ring, base, ink);
            *out = p.pack();
        }
    }
}

fn icon(p: &mut Pixel, x: f64, y: f64, ring: &Ring, base: [f64; 3], ink: [f64; 3]) {
    // Small enough to leave a little space inside the ring, however thick that is
    let size = ((50.0 - ring.thickness - 4.0) / 24.0).min(1.0);
    if ring.icon == Icon::None || x.abs() > 25.0 || y.abs() > 25.0 {
        return;
    }
    let (x, y) = (x / size, y / size);
    let s = ring.scale * size;
    let mut fill = |distance: f64, color: [f64; 3], a: f64| p.over(color, a * coverage(distance * s));
    let accent = ring.accent.at(0.5);

    fill(rounded_rect(x, y, 19.0, 15.0, 5.0), base, 0.94);
    let stroke = |d: f64| d - 1.25;
    match ring.icon {
        Icon::None => {}
        Icon::Frame { x: fx, y: fy, w, h } => {
            let (half_w, half_h) = (14.0, 9.5);
            let outline = rounded_rect(x, y, half_w, half_h, 2.5);
            fill((outline + 0.6).abs() - 0.6, ink, 0.9);
            // The area inside the outline, less a small gap
            let (area_w, area_h) = (2.0 * half_w - 4.4, 2.0 * half_h - 4.4);
            let (w, h) = ((w * area_w).max(1.5), (h * area_h).max(1.5));
            let (cx, cy) = (fx * area_w - area_w / 2.0 + w / 2.0, fy * area_h - area_h / 2.0 + h / 2.0);
            fill(rounded_rect(x - cx, y - cy, w / 2.0, h / 2.0, 1.0_f64.min(w / 2.0).min(h / 2.0)), accent, 1.0);
        }
        Icon::Minimize => fill(stroke(segment(x, y, (-7.0, 4.0), (7.0, 4.0))), ink, 1.0),
        Icon::Close => {
            let d = segment(x, y, (-6.0, -6.0), (6.0, 6.0)).min(segment(x, y, (6.0, -6.0), (-6.0, 6.0)));
            fill(stroke(d), ink, 1.0);
        }
        Icon::Arrow(degrees) => {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let (x, y) = (x * cos + y * sin, y * cos - x * sin);
            let d = segment(x, y, (0.0, 8.0), (0.0, -8.0)).min(segment(x, y, (0.0, -8.0), (-5.0, -3.0))).min(segment(
                x,
                y,
                (0.0, -8.0),
                (5.0, -3.0),
            ));
            fill(stroke(d), ink, 1.0);
        }
        Icon::Warning => {
            fill(stroke(segment(x, y, (0.0, -8.0), (0.0, 2.0))), [232.0, 145.0, 20.0], 1.0);
            fill(x.hypot(y - 7.0) - 1.6, [232.0, 145.0, 20.0], 1.0);
        }
    }
}

pub struct Panel {
    pub radius: f64,
    pub border: f64,
    /// How opaque the inside is.
    pub fill: f64,
    pub accent: Paint,
}

/// Fills the whole canvas with a rounded rectangle. Can cover a 4K screen, so only the corners are drawn with care.
pub fn panel(canvas: &mut Canvas, panel: &Panel) {
    let (w, h) = (canvas.width, canvas.height);
    if w == 0 || h == 0 {
        return;
    }
    let (half_w, half_h) = (w as f64 / 2.0, h as f64 / 2.0);
    let radius = panel.radius.min(half_w).min(half_h);
    let border = panel.border.min(half_w).min(half_h);
    let inner_radius = (radius - border).max(0.0);

    // The gradient runs diagonally, in 256 steps
    let shades = |a: f64| -> [u32; 257] {
        std::array::from_fn(|i| {
            let mut p = Pixel::default();
            p.over(panel.accent.at(i as f64 / 256.0), a);
            p.pack()
        })
    };
    let inside = shades(panel.fill);
    let across = 128.0 / w as f64;
    let edge = (radius.max(border).ceil() as usize + 1).min(w.div_ceil(2));
    let edge_rows = (radius.max(border).ceil() as usize + 1).min(h.div_ceil(2));

    for (row, line) in canvas.pixels.chunks_exact_mut(w).take(h).enumerate() {
        let down = 128.0 * row as f64 / h as f64;
        let careful = |column: usize| {
            let (x, y) = (column as f64 + 0.5 - half_w, row as f64 + 0.5 - half_h);
            let outer = coverage(rounded_rect(x, y, half_w, half_h, radius) + 0.5);
            let inner = coverage(rounded_rect(x, y, half_w - border, half_h - border, inner_radius) + 0.5);
            let a = outer.min(inner * panel.fill + (outer - inner).max(0.0));
            let mut p = Pixel::default();
            p.over(panel.accent.at((down + across * column as f64) / 256.0), a);
            p.pack()
        };
        if row < edge_rows || row >= h - edge_rows {
            for (column, out) in line.iter_mut().enumerate() {
                *out = careful(column);
            }
            continue;
        }
        for column in (0..edge).chain(w - edge..w) {
            line[column] = careful(column);
        }
        let middle = &mut line[edge..w - edge];
        if panel.accent.start == panel.accent.end {
            middle.fill(inside[0]);
        } else {
            for (i, out) in middle.iter_mut().enumerate() {
                *out = inside[(down + across * (edge + i) as f64) as usize];
            }
        }
    }
}
