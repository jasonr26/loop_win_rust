//! Draws the menu and the preview into plain memory, with smooth edges and transparency.
//!
//! Shapes are described by their signed distance: how far a point is outside (positive) or inside (negative).

use std::f64::consts::PI;

use loopwin_core::geometry::Rect;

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

    pub fn at(&self, t: f64) -> [f64; 3] {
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
    /// A pin, with a line through it if that takes it off.
    Pin {
        takes_off: bool,
    },
    /// How opaque a window is, from 0 to 1.
    Opacity(f64),
    /// Degrees clockwise from up.
    Arrow(f64),
    /// There is no window to move.
    Warning,
}

/// A blurred, shrunken picture of what is behind the menu, for the look of frosted glass.
pub struct Backdrop {
    /// Where the top left corner is, in screen pixels.
    origin: (f64, f64),
    /// Screen pixels per cell.
    step: f64,
    width: usize,
    height: usize,
    cells: Vec<[f32; 3]>,
}

impl Backdrop {
    /// `pixels` holds one BGRA value for every `step` screen pixels. The blur is given in screen pixels.
    pub fn new(pixels: &[u32], width: usize, origin: (f64, f64), step: f64, blur: f64) -> Option<Self> {
        let height = pixels.len().checked_div(width)?;
        // Windows gives plain black when it doesn't allow a picture
        if height == 0 || pixels.iter().all(|p| p & 0xFF_FFFF == 0) {
            return None;
        }
        let mut cells: Vec<[f32; 3]> =
            pixels[..width * height].iter().map(|p| [16, 8, 0].map(|shift| (p >> shift & 0xFF) as f32)).collect();
        // Three box blurs come close to a Gaussian one
        let radius = ((blur / step) as usize).max(1);
        for _ in 0..3 {
            for row in cells.chunks_exact_mut(width) {
                box_blur(row, 1, radius);
            }
            for column in 0..width {
                box_blur(&mut cells[column..], width, radius);
            }
        }
        Some(Self { origin, step, width, height, cells })
    }

    fn position(&self, along: f64, count: usize) -> (usize, usize, f32) {
        let p = (along / self.step - 0.5).clamp(0.0, (count - 1) as f64);
        let first = p as usize;
        (first, (first + 1).min(count - 1), (p - first as f64) as f32)
    }

    /// The colors of one screen row, blended between cells.
    fn row(&self, y: f64) -> Vec<[f32; 3]> {
        let (top, bottom, t) = self.position(y - self.origin.1, self.height);
        let line = |row: usize| &self.cells[row * self.width..(row + 1) * self.width];
        line(top).iter().zip(line(bottom)).map(|(a, b)| lerp(a, b, t)).collect()
    }

    fn in_row(&self, row: &[[f32; 3]], x: f64) -> [f32; 3] {
        let (left, right, t) = self.position(x - self.origin.0, self.width);
        lerp(&row[left], &row[right], t)
    }
}

fn lerp(a: &[f32; 3], b: &[f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Averages every value with its neighbors, along a line whose values are `stride` apart.
fn box_blur(line: &mut [[f32; 3]], stride: usize, radius: usize) {
    let source: Vec<[f32; 3]> = line.iter().step_by(stride).copied().collect();
    let at = |i: isize| source[i.clamp(0, source.len() as isize - 1) as usize];
    let r = radius as isize;
    let mut sum = [0.0; 3];
    for i in -r..=r {
        sum = std::array::from_fn(|c| sum[c] + at(i)[c]);
    }
    for (i, out) in line.iter_mut().step_by(stride).enumerate() {
        *out = sum.map(|s| s / (2 * radius + 1) as f32);
        let i = i as isize;
        sum = std::array::from_fn(|c| sum[c] + at(i + r + 1)[c] - at(i - r)[c]);
    }
}

/// Strengthens colors a little and blends in a base tone, as light through frosted glass does.
fn glass(color: [f32; 3], tone: f32, amount: f32) -> [f32; 3] {
    let gray = color[0] * 0.3 + color[1] * 0.59 + color[2] * 0.11;
    color.map(|c| ((gray + (c - gray) * 1.5) * (1.0 - amount) + tone * amount).clamp(0.0, 255.0))
}

pub struct Ring<'a> {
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
    /// What is behind the ring, and where the canvas is on the screen.
    pub backdrop: Option<(&'a Backdrop, (f64, f64))>,
}

/// The size of the ring's window in units, with room for the shadow and for the ring to shrink into place.
pub const RING_CANVAS: f64 = 160.0;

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
    let plain = if ring.dark { [38.0, 38.0, 42.0] } else { [246.0, 246.0, 248.0] };
    // Dark glass has to stay dark on top of a white window
    let (tone, amount) = if ring.dark { (30.0, 0.76) } else { (252.0, 0.55) };

    for (row, line) in canvas.pixels.chunks_exact_mut(canvas.width).enumerate() {
        let behind = ring.backdrop.map(|(b, (left, top))| (b, left, b.row(top + row as f64 + 0.5)));
        for (column, out) in line.iter_mut().enumerate() {
            // In units, from the middle. Distances go back to pixels for `coverage`.
            let x = (column as f64 + 0.5 - middle.0) / s;
            let y = (row as f64 + 0.5 - middle.1) / s;
            let outer = rounded_rect(x, y, 50.0, 50.0, ring.corner_radius);
            let shape = outer.max(-rounded_rect(x, y, inner_half, inner_half, inner_radius));
            // Skips the empty corners of the canvas
            if outer > 26.0 {
                *out = 0;
                continue;
            }
            let (base, solid) = match &behind {
                Some((b, left, colors)) => {
                    (glass(b.in_row(colors, left + column as f64 + 0.5), tone, amount).map(f64::from), 1.0)
                }
                None => (plain, 0.94),
            };

            let mut p = Pixel::default();
            if shape > -1.0 {
                p.over([0.0; 3], 0.26 * (-(shape.max(0.0) / 8.0).powi(2)).exp());
            }
            let cover = coverage(shape * s);
            if cover > 0.0 {
                p.over(base, solid * cover);
                let lit = if ring.half_width >= 179.5 {
                    1.0
                } else {
                    let off = (x.atan2(-y).to_degrees() - ring.angle + 540.0).rem_euclid(360.0) - 180.0;
                    let past_edge = (off.abs() - ring.half_width) * PI / 180.0 * x.hypot(y);
                    coverage(past_edge * s) * (ring.half_width * 2.0).min(1.0)
                };
                p.over(ring.accent.at(((x + y + 70.0) / 140.0).clamp(0.0, 1.0)), cover * lit);
                // Light falls in from the top, and catches the edges at two opposite corners
                p.over([255.0; 3], cover * 0.10 * ((20.0 - y) / 70.0).clamp(0.0, 1.0));
                let corner = ((x + y) / 80.0).clamp(-1.0, 1.0).powi(2);
                let shine = if ring.dark { 0.10 + 0.40 * corner } else { 0.35 + 0.60 * corner };
                p.over([255.0; 3], cover * shine * coverage((shape + 0.5).abs() * s - 0.6 * s));
            }
            icon(&mut p, x, y, ring, base, solid);
            *out = p.pack();
        }
    }
}

fn icon(p: &mut Pixel, x: f64, y: f64, ring: &Ring, base: [f64; 3], solid: f64) {
    // Small enough to leave a little space inside the ring, however thick that is
    let size = ((50.0 - ring.thickness - 4.0) / 24.0).min(1.0);
    let ink = if ring.dark { [235.0; 3] } else { [70.0, 70.0, 76.0] };
    if ring.icon == Icon::None || x.abs() > 25.0 || y.abs() > 25.0 {
        return;
    }
    let (x, y) = (x / size, y / size);
    let s = ring.scale * size;
    let mut fill = |distance: f64, color: [f64; 3], a: f64| p.over(color, a * coverage(distance * s));
    let accent = ring.accent.at(0.0);

    fill(rounded_rect(x, y, 19.0, 15.0, 5.5), base, solid);
    fill((rounded_rect(x, y, 19.0, 15.0, 5.5) + 0.4).abs() - 0.4, [255.0; 3], if ring.dark { 0.18 } else { 0.7 });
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
        Icon::Pin { takes_off } => {
            // Leans to the right, with its needle at the bottom left
            let (sin, cos) = 40f64.to_radians().sin_cos();
            let (u, v) = (x * cos + y * sin, y * cos - x * sin);
            let color = if takes_off { ink } else { accent };
            fill(rounded_rect(u, v + 8.0, 4.6, 1.5, 1.2), color, 1.0);
            fill(rounded_rect(u, v + 3.5, 2.9, 4.5, 0.6), color, 1.0);
            fill(rounded_rect(u, v - 1.2, 5.8, 1.5, 1.2), color, 1.0);
            fill(segment(u, v, (0.0, 2.0), (0.0, 9.0)) - 0.8, color, 1.0);
            if takes_off {
                let line = segment(x, y, (-8.0, -8.0), (8.0, 8.0));
                fill(line - 2.6, base, 1.0);
                fill(stroke(line), ink, 1.0);
            }
        }
        Icon::Opacity(part) => {
            // A drop that is as full as the window is opaque
            let round = x.hypot(y - 2.0) - 7.5;
            let (px, py) = (x.abs(), y);
            let tip = (px * 0.8 - (py + 10.5) * 0.6).max(py - 2.0 + 1.0);
            let drop = if py < -2.5 { tip } else { round };
            fill(drop.max(9.5 - 19.0 * part - y), accent, 1.0);
            fill((drop - 0.6).abs() - 0.7, ink, 1.0);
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

/// A piece of frosted glass as large as a screen, ready to be copied from while the preview moves over it.
pub struct Frosted {
    area: Rect,
    width: usize,
    pixels: Vec<u32>,
}

impl Frosted {
    pub fn new(backdrop: &Backdrop, area: Rect, accent: Paint, tint: f64, dark: bool) -> Self {
        let (width, height) = (area.w as usize, area.h as usize);
        let mut pixels = vec![0u32; width * height];
        let tone = if dark { 40.0 } else { 245.0 };
        let accents: Vec<[f32; 3]> = (0..=256).map(|i| accent.at(i as f64 / 256.0).map(|c| c as f32)).collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let rows = height.div_ceil(threads).next_multiple_of(2);
        std::thread::scope(|scope| {
            for (part, chunk) in pixels.chunks_mut(rows * width.max(1)).enumerate() {
                let accents = &accents;
                scope.spawn(move || {
                    // Blurred colors hardly change from one pixel to the next, so each is used for four
                    for (i, pair) in chunk.chunks_mut(2 * width).enumerate() {
                        let y = part * rows + 2 * i;
                        let colors = backdrop.row(area.y + y as f64 + 1.0);
                        let down = 128.0 * y as f64 / height as f64;
                        let (line, next) = pair.split_at_mut(width);
                        for (i, out) in line.chunks_mut(2).enumerate() {
                            let x = 2 * i;
                            let behind = glass(backdrop.in_row(&colors, area.x + x as f64 + 1.0), tone, 0.18);
                            let accent = &accents[(down + 128.0 * x as f64 / width as f64) as usize];
                            let [r, g, b] = lerp(&behind, accent, tint as f32).map(|c| c as u32);
                            out.fill(0xFF00_0000 | r << 16 | g << 8 | b);
                        }
                        next.copy_from_slice(&line[..next.len()]);
                    }
                });
            }
        });
        Self { area, width, pixels }
    }

    pub fn area(&self) -> Rect {
        self.area
    }

    /// The pixels of a screen row from `x` on, or nothing outside the glass.
    fn row(&self, x: i64, y: i64) -> &[u32] {
        let (column, row) = (x - self.area.x as i64, y - self.area.y as i64);
        if column < 0 || row < 0 || column >= self.width as i64 {
            return &[];
        }
        let start = row as usize * self.width;
        self.pixels.get(start + column as usize..start + self.width).unwrap_or(&[])
    }
}

pub struct Panel<'a> {
    /// Empty space around the panel for its shadow.
    pub margin: usize,
    pub radius: f64,
    pub border: f64,
    /// How opaque the inside is when there is no glass.
    pub fill: f64,
    pub accent: Paint,
    /// Glass, and where the canvas is on the screen.
    pub glass: Option<(&'a Frosted, (i64, i64))>,
}

/// How much of each layer covers a pixel.
struct Cover {
    outer: f64,
    inner: f64,
    shadow: f64,
    shine: f64,
}

/// Draws a rounded rectangle. It can cover a 4K screen many times a second, so only its edges are drawn with care.
pub fn panel(canvas: &mut Canvas, panel: &Panel) {
    let (w, h) = (canvas.width, canvas.height);
    let margin = panel.margin as f64;
    let (half_w, half_h) = (w as f64 / 2.0 - margin, h as f64 / 2.0 - margin);
    if half_w < 1.0 || half_h < 1.0 {
        canvas.pixels.fill(0);
        return;
    }
    let radius = panel.radius.min(half_w).min(half_h);
    let border = panel.border.min(half_w).min(half_h);
    let inner_radius = (radius - border).max(0.0);
    let spread = margin / 2.0;

    // The gradient runs diagonally, in 256 steps
    let accents: Vec<[f64; 3]> = (0..=256).map(|i| panel.accent.at(i as f64 / 256.0)).collect();
    let plain: Vec<u32> = accents
        .iter()
        .map(|&c| {
            let mut p = Pixel::default();
            p.over(c, panel.fill);
            p.pack()
        })
        .collect();
    let across = 128.0 / w as f64;
    let edge = panel.margin + radius.max(border + 1.0).ceil() as usize + 1;
    let (edge_x, edge_y) = (edge.min(w.div_ceil(2)), edge.min(h.div_ceil(2)));

    // The left and right edges, which are the same on every row between the corners
    let mut sides: Vec<(usize, Cover, Option<u32>)> = Vec::new();
    for (row, line) in canvas.pixels.chunks_exact_mut(w).enumerate() {
        let down = 128.0 * row as f64 / h as f64;
        let y = row as f64 + 0.5 - h as f64 / 2.0;
        let cover = |column: usize| {
            let x = column as f64 + 0.5 - w as f64 / 2.0;
            let distance = rounded_rect(x, y, half_w, half_h, radius);
            let inside = rounded_rect(x, y, half_w - border, half_h - border, inner_radius);
            // Fades to nothing exactly at the end of the canvas
            let far = (distance.max(0.0) / margin.max(1.0)).min(1.0);
            Cover {
                outer: coverage(distance),
                inner: coverage(inside),
                shadow: 0.24 * (-(distance.max(0.0) / spread.max(0.1)).powi(2)).exp() * (1.0 - far),
                shine: 0.35 * coverage((inside + 0.5).abs() - 0.5),
            }
        };
        let glass = panel.glass.map(|(g, (x, y))| (g, x, y + row as i64));
        let behind = |column: usize| glass.and_then(|(g, x, y)| g.row(x + column as i64, y).first());
        let compose = |column: usize, c: &Cover| {
            let shade = (down + across * column as f64) as usize;
            let mut p = Pixel::default();
            // Without glass a shadow would shine through, so it stays outside
            p.over([0.0; 3], c.shadow * (1.0 - c.outer));
            match behind(column) {
                Some(g) => p.over([16, 8, 0].map(|shift| (g >> shift & 0xFF) as f64), c.outer),
                None => p.over(accents[shade], c.outer.min(c.inner) * panel.fill),
            }
            p.over([255.0; 3], c.shine);
            p.over(accents[shade], (c.outer - c.inner).max(0.0));
            p.pack()
        };

        let straight_row = row >= edge_y && row < h - edge_y;
        if straight_row && sides.is_empty() {
            sides.extend((0..edge_x).chain(w - edge_x..w).map(|column| {
                let c = cover(column);
                let shadow = (c.outer == 0.0).then(|| compose(column, &c));
                (column, c, shadow)
            }));
        }
        if straight_row {
            for (column, c, shadow) in &sides {
                line[*column] = shadow.unwrap_or_else(|| compose(*column, c));
            }
        } else {
            for column in (0..edge_x).chain(w - edge_x..w) {
                line[column] = compose(column, &cover(column));
            }
        }
        if edge_x >= w - edge_x {
            continue;
        }
        if row < edge_y || row >= h - edge_y {
            // Between the corners, the shape is the same along the whole row
            let straight = cover(edge_x);
            if straight.outer == 0.0 {
                let shadow = compose(edge_x, &straight);
                line[edge_x..w - edge_x].fill(shadow);
                continue;
            }
            if straight.inner < 1.0 || straight.shine > 0.0 {
                for (i, out) in line[edge_x..w - edge_x].iter_mut().enumerate() {
                    *out = compose(edge_x + i, &straight);
                }
                continue;
            }
        }
        let middle = &mut line[edge_x..w - edge_x];
        let ready = glass.map_or(&[][..], |(g, x, y)| g.row(x + edge_x as i64, y));
        let count = ready.len().min(middle.len());
        middle[..count].copy_from_slice(&ready[..count]);
        // Without glass, only the gradient is left, which has the same color for a stretch of pixels
        let mut at = count;
        while at < middle.len() {
            let shade = (down + across * (edge_x + at) as f64) as usize;
            let next = (((shade + 1) as f64 - down) / across).ceil() as usize;
            let end = next.saturating_sub(edge_x).clamp(at + 1, middle.len());
            middle[at..end].fill(plain[shade.min(256)]);
            at = end;
        }
    }
}

/// What goes around a stashed window.
pub struct Outline {
    /// Where the window is on the canvas. It may reach past it.
    pub rect: Rect,
    /// Of the corners of the window.
    pub radius: f64,
    pub border: f64,
    /// How far the shadow reaches.
    pub margin: f64,
    pub color: [u8; 3],
}

/// A border right outside the edges of a window, and a soft shadow around that.
pub fn outline(canvas: &mut Canvas, o: &Outline) {
    let (half_w, half_h) = (o.rect.w / 2.0, o.rect.h / 2.0);
    let (center_x, center_y) = o.rect.center();
    let radius = o.radius.min(half_w).min(half_h);
    let color = o.color.map(f64::from);
    // Most of it is the inside, where there is nothing to draw
    let deep = radius + 1.0;
    let clamp = |v: f64, most: usize| v.clamp(0.0, most as f64) as usize;
    let (left, right) = (clamp(o.rect.x + deep, canvas.width), clamp(o.rect.right() - deep, canvas.width));
    let (top, bottom) = (clamp(o.rect.y + deep, canvas.height), clamp(o.rect.bottom() - deep, canvas.height));
    for (row, pixels) in canvas.pixels.chunks_exact_mut(canvas.width).enumerate() {
        let empty = if (top..bottom).contains(&row) { left..right.max(left) } else { 0..0 };
        let y = row as f64 + 0.5 - center_y;
        for column in (0..empty.start).chain(empty.end..canvas.width) {
            let x = column as f64 + 0.5 - center_x;
            let distance = rounded_rect(x, y, half_w, half_h, radius);
            // Windows blends the pixels at a round corner with what is behind them, so there it reaches a bit further in
            let is_corner = x.abs() > half_w - radius && y.abs() > half_h - radius;
            let inner = if is_corner { distance + 0.7 } else { distance };
            let far = ((distance - o.border).max(0.0) / o.margin).min(1.0);
            let mut p = Pixel::default();
            p.over([0.0; 3], 0.38 * (1.0 - far).powi(2) * (1.0 - coverage(distance)));
            p.over(color, coverage(distance - o.border) * (1.0 - coverage(inner)));
            pixels[column] = p.pack();
        }
    }
}

/// A plate for a text that is on the canvas already, in white on black.
pub fn label(canvas: &mut Canvas, dark: bool) {
    let (plate, letters) = if dark { ([44.0; 3], [255.0; 3]) } else { ([249.0; 3], [26.0; 3]) };
    let edge = if dark { [255.0; 3] } else { [0.0; 3] };
    let (half_w, half_h) = (canvas.width as f64 / 2.0, canvas.height as f64 / 2.0);
    for (row, pixels) in canvas.pixels.chunks_exact_mut(canvas.width).enumerate() {
        for (column, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (column as f64 + 0.5 - half_w, row as f64 + 0.5 - half_h);
            let distance = rounded_rect(x, y, half_w - 0.5, half_h - 0.5, half_h.min(half_w) - 0.5);
            let letter = f64::from(*pixel >> 8 & 0xFF) / 255.0;
            let mut p = Pixel::default();
            p.over(plate, 0.96 * coverage(distance));
            p.over(edge, 0.16 * coverage(distance) * (1.0 - coverage(distance + 1.0)));
            p.over(letters, letter);
            *pixel = p.pack();
        }
    }
}
