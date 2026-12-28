//! The look of the settings window: panels and controls of clear glass over soft colored light.
//!
//! The light behind everything is a formula, not a picture. So the glass can work out what it bends into its edges
//! without reading back or blurring pixels, and drawing takes the same small effort at any window size.

use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Ui, Vec2, vec2};

use crate::accent;
use crate::paint::Paint;

type Rgb = [f32; 3];

/// The light behind the glass.
#[derive(Clone, Copy)]
pub struct Scene {
    area: Rect,
    dark: bool,
    glows: [Glow; 5],
}

#[derive(Clone, Copy, Default)]
struct Glow {
    /// As fractions of the window.
    center: (f32, f32),
    radius: f32,
    color: Rgb,
    strength: f32,
}

impl Scene {
    pub fn new(area: Rect, colors: Paint, dark: bool) -> Self {
        let tint = |t: f64| colors.at(t).map(|c| c as f32);
        // A neighbor on the other side, so the light isn't all of one color
        let third = accent::turn(colors.start, -34.0).map(f32::from);
        let most = if dark { 0.26 } else { 0.27 };
        let glow =
            |x, y, radius, color, strength: f32| Glow { center: (x, y), radius, color, strength: strength * most };
        Self {
            area,
            dark,
            glows: [
                glow(0.02, 0.10, 0.34, tint(0.0), 1.0),
                glow(0.12, 0.92, 0.40, tint(1.0), 0.9),
                glow(0.52, 0.38, 0.30, third, 0.6),
                glow(0.60, 1.00, 0.34, tint(0.0), 0.8),
                glow(0.98, 0.10, 0.45, tint(1.0), 0.8),
            ],
        }
    }

    fn at(&self, p: Pos2) -> Rgb {
        let u = (p.x - self.area.left()) / self.area.width();
        let v = (p.y - self.area.top()) / self.area.height();
        let mut color: Rgb = if self.dark { [20.0, 21.0, 27.0] } else { [240.0, 242.0, 247.0] };
        for g in &self.glows {
            let (x, y) = ((u - g.center.0) / g.radius, (v - g.center.1) / g.radius);
            let amount = g.strength * (-(x * x + y * y)).exp();
            for (c, tint) in color.iter_mut().zip(g.color) {
                *c += (tint - *c) * amount;
            }
        }
        color
    }

    /// Draws the light over the whole window, and keeps the scene for the glass on top of it.
    pub fn paint(self, ui: &Ui) {
        const COLUMNS: u32 = 36;
        const ROWS: u32 = 24;
        let mut mesh = Mesh::default();
        for row in 0..=ROWS {
            for column in 0..=COLUMNS {
                let part = vec2(column as f32 / COLUMNS as f32, row as f32 / ROWS as f32);
                let at = self.area.min + part * self.area.size();
                mesh.colored_vertex(at, color(self.at(at), 1.0));
            }
        }
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let a = row * (COLUMNS + 1) + column;
                let below = a + COLUMNS + 1;
                mesh.add_triangle(a, a + 1, below);
                mesh.add_triangle(a + 1, below, below + 1);
            }
        }
        ui.painter().add(mesh);
        ui.data_mut(|d| d.insert_temp(egui::Id::NULL, self));
    }
}

fn color([r, g, b]: Rgb, alpha: f32) -> Color32 {
    let [r, g, b, a] = [r, g, b, 255.0].map(|c| (c * alpha).round().clamp(0.0, 255.0) as u8);
    Color32::from_rgba_premultiplied(r, g, b, a)
}

/// What a piece of glass is for, from the largest to the smallest.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The sidebar and the cards, which text has to be easy to read on.
    Panel,
    /// Buttons, fields and keys.
    Control,
    /// What slides in toggles and sliders.
    Knob,
    /// The same while it is held, when the glass clears up and shows what is under it.
    Lens,
}

/// A distance from the edge, and the color there for every point and direction.
type Ring<'a> = (f32, &'a dyn Fn(Pos2, Vec2) -> Color32);

/// A rounded rectangle as rings of points, which all have the same number of points.
struct Outline {
    /// Corner centers with the directions around them, and how far along a straight edge the point is.
    points: Vec<(Pos2, Vec2)>,
    radius: f32,
}

impl Outline {
    fn new(area: Rect, radius: f32) -> Self {
        const TURN: usize = 8;
        const EDGE: usize = 5;
        let radius = radius.min(area.width() / 2.0).min(area.height() / 2.0);
        let inner = area.shrink(radius);
        let corners = [inner.right_top(), inner.right_bottom(), inner.left_bottom(), inner.left_top()];
        let mut points = Vec::with_capacity(4 * (TURN + EDGE));
        for (i, &corner) in corners.iter().enumerate() {
            for step in 0..=TURN {
                let angle = (i as f32 - 1.0 + step as f32 / TURN as f32) * std::f32::consts::FRAC_PI_2;
                points.push((corner, Vec2::angled(angle)));
            }
            // Points along the edge, so colors can change on the way
            let outward = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_2);
            for step in 1..EDGE {
                points.push((corner.lerp(corners[(i + 1) % 4], step as f32 / EDGE as f32), outward));
            }
        }
        Self { points, radius }
    }

    /// Paints rings from the outside in. The last one is filled if `fill` is set.
    fn paint(&self, mesh: &mut Mesh, fill: bool, rings: &[Ring]) {
        let first = mesh.vertices.len() as u32;
        let n = self.points.len() as u32;
        for (inset, color) in rings {
            for &(center, direction) in &self.points {
                // Past the middle of the corner there is nothing left to go in by
                let at = center + direction * (self.radius - inset).max(0.0);
                mesh.colored_vertex(at, color(at, direction));
            }
        }
        for ring in 0..rings.len() as u32 - 1 {
            for i in 0..n {
                let start = first + ring * n;
                let (a, b) = (start + i, start + (i + 1) % n);
                mesh.add_triangle(a, b, a + n);
                mesh.add_triangle(b, a + n, b + n);
            }
        }
        if fill {
            let last = first + (rings.len() as u32 - 1) * n;
            for i in 1..n - 1 {
                mesh.add_triangle(last, last + i, last + i + 1);
            }
        }
    }
}

/// A piece of glass. `tint` colors it, and `presence` goes from 0 to 1 for glass that fades in.
pub fn pane(ui: &Ui, area: Rect, radius: f32, kind: Kind, tint: Option<Color32>, presence: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let Some(scene) = ui.data(|d| d.get_temp::<Scene>(egui::Id::NULL)) else { return mesh };
    if presence <= 0.0 || !area.is_positive() {
        return mesh;
    }
    let dark = scene.dark;
    let outline = Outline::new(area, radius);
    let half = 0.5 / ui.pixels_per_point();
    let nothing = |_: Pos2, _: Vec2| Color32::TRANSPARENT;

    // How white the glass is, how strong its shadow is, and how wide the edge that bends light
    let (white, shadow, blur, bend) = match (kind, dark) {
        (Kind::Panel, false) => (0.52, 0.09, 14.0, 9.0),
        (Kind::Panel, true) => (0.055, 0.34, 14.0, 9.0),
        (Kind::Control, false) => (0.50, 0.10, 4.0, 5.0),
        (Kind::Control, true) => (0.10, 0.28, 4.0, 5.0),
        (Kind::Knob, false) => (1.0, 0.24, 6.0, 0.0),
        (Kind::Knob, true) => (1.0, 0.45, 6.0, 0.0),
        (Kind::Lens, false) => (0.22, 0.26, 9.0, 6.0),
        (Kind::Lens, true) => (0.12, 0.50, 9.0, 6.0),
    };

    // The shadow stays outside, or it would make the glass look dirty. It is stronger at the bottom.
    let shade = |share: f32| {
        move |_: Pos2, d: Vec2| Color32::from_black_alpha((255.0 * shadow * share * (0.6 + 0.4 * d.y) * presence) as u8)
    };
    outline.paint(
        &mut mesh,
        false,
        &[(-blur, &nothing), (-blur * 0.6, &shade(0.12)), (-blur * 0.25, &shade(0.45)), (half, &shade(1.0))],
    );

    let body = match tint {
        Some(t) => t.gamma_multiply(presence),
        None => Color32::from_white_alpha((255.0 * white * presence) as u8),
    };
    let solid = |_: Pos2, _: Vec2| body;
    outline.paint(&mut mesh, true, &[(-half, &nothing), (half, &solid)]);

    // Thick glass pulls in light from outside its edge
    if bend > 0.0 && tint.is_none() {
        let bent = |strength: f32| {
            move |at: Pos2, d: Vec2| {
                let there = scene.at(at + d * bend * 9.0);
                let here = scene.at(at);
                // Livelier than the light itself, so the edge can be seen
                let lively = std::array::from_fn(|i| (there[i] + (there[i] - here[i]) * 1.5).clamp(0.0, 255.0));
                color(lively, strength * presence)
            }
        };
        let bend = bend.min(outline.radius);
        outline.paint(
            &mut mesh,
            false,
            &[(-half, &nothing), (half, &bent(0.55)), (bend * 0.45, &bent(0.20)), (bend, &bent(0.0))],
        );
    }

    // Light catches the rim at the top left, and again on the other side
    let rim = |share: f32| {
        move |_: Pos2, d: Vec2| {
            let facing = (d.x * 0.6 + d.y * 0.8).abs().powi(2);
            let (least, most) = if dark { (0.10, 0.50) } else { (0.45, 1.0) };
            Color32::from_white_alpha((255.0 * share * presence * (least + (most - least) * facing)) as u8)
        }
    };
    outline.paint(
        &mut mesh,
        false,
        &[(-half, &nothing), (half, &rim(1.0)), (1.0, &rim(0.9)), (1.0 + 2.0 * half, &rim(0.0))],
    );
    // A thin line keeps light glass apart from light surroundings
    if !dark {
        let edge = |_: Pos2, d: Vec2| Color32::from_black_alpha((255.0 * presence * (0.09 + 0.05 * d.y)) as u8);
        outline.paint(&mut mesh, false, &[(-1.0 - half, &nothing), (-half, &edge), (half, &nothing)]);
    }
    mesh
}

/// Fills a rounded rectangle with two colors blended from corner to corner, under a clear shine.
pub fn blend(painter: &Painter, area: Rect, radius: f32, colors: Paint) {
    let half = 0.5 / painter.pixels_per_point();
    let at = |p: Pos2, _: Vec2| {
        let part = (p - area.min) / area.size();
        color(colors.at(((part.x + part.y) / 2.0).clamp(0.0, 1.0) as f64).map(|c| c as f32), 1.0)
    };
    let nothing = |_: Pos2, _: Vec2| Color32::TRANSPARENT;
    let outline = Outline::new(area, radius);
    let mut mesh = Mesh::default();
    outline.paint(&mut mesh, true, &[(-half, &nothing), (half, &at)]);
    let shine = |share: f32| {
        move |_: Pos2, d: Vec2| {
            let facing = (d.x * 0.6 + d.y * 0.8).abs().powi(2);
            Color32::from_white_alpha((255.0 * share * (0.12 + 0.58 * facing)) as u8)
        }
    };
    outline.paint(
        &mut mesh,
        false,
        &[(half, &shine(0.0)), (3.0 * half, &shine(1.0)), (2.5, &shine(0.25)), (5.0, &shine(0.0))],
    );
    painter.add(mesh);
}

/// Puts a widget on glass of its own, in place of the flat box it would have.
pub fn on_glass(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> egui::Response) -> egui::Response {
    let behind = ui.painter().add(egui::Shape::Noop);
    let lit = ui.painter().add(egui::Shape::Noop);
    let response = ui
        .scope(|ui| {
            let v = ui.visuals_mut();
            v.text_edit_bg_color = Some(Color32::TRANSPARENT);
            let w = &mut v.widgets;
            for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                state.bg_fill = Color32::TRANSPARENT;
                state.weak_bg_fill = Color32::TRANSPARENT;
                state.bg_stroke = egui::Stroke::NONE;
                state.expansion = 0.0;
            }
            add(ui)
        })
        .inner;
    let hover = ui.ctx().animate_bool(response.id.with("glass"), response.hovered() || response.has_focus());
    let area = response.rect;
    let radius = area.height() / 2.0;
    let painter = ui.painter();
    painter.set(behind, pane(ui, area, radius, Kind::Control, None, 1.0));
    // Lights up under the pointer, and gives a little when pressed
    let pressed = response.is_pointer_button_down_on();
    let light = if pressed { 0.0 } else { hover * if ui.visuals().dark_mode { 0.09 } else { 0.40 } };
    painter.set(lit, egui::Shape::rect_filled(area, radius, Color32::from_white_alpha((255.0 * light) as u8)));
    response
}
