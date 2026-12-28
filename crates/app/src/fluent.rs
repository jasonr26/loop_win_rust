//! The look of the settings window, after the settings of Windows 11: flat cards, thin edges and quiet controls.

use eframe::egui::{self, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, vec2};

use crate::paint::Paint;

/// Corners of cards and controls.
pub const ROUND: u8 = 4;

pub struct Colors {
    pub page: Color32,
    pub card: Color32,
    /// A card or a line of a list under the pointer.
    pub hover: Color32,
    pub card_edge: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_pressed: Color32,
    pub edge: Color32,
    /// The lower edge of controls, which is a little stronger.
    pub edge_below: Color32,
    /// Edges that have to be seen, such as those of a switch that is off.
    pub edge_strong: Color32,
    pub text: Color32,
    pub quiet_text: Color32,
    pub menu: Color32,
}

pub fn colors(dark: bool) -> Colors {
    let (black, white) = (Color32::from_black_alpha, Color32::from_white_alpha);
    let gray = Color32::from_gray;
    if dark {
        Colors {
            page: gray(32),
            card: gray(43),
            hover: white(16),
            card_edge: gray(29),
            control: white(15),
            control_hover: white(22),
            control_pressed: white(8),
            edge: white(18),
            edge_below: white(8),
            edge_strong: white(139),
            text: gray(255),
            quiet_text: gray(200),
            menu: gray(44),
        }
    } else {
        Colors {
            page: gray(243),
            card: gray(251),
            hover: black(9),
            card_edge: gray(229),
            control: gray(254),
            control_hover: gray(248),
            control_pressed: gray(244),
            edge: black(20),
            edge_below: black(38),
            edge_strong: black(114),
            text: gray(27),
            quiet_text: gray(95),
            menu: gray(249),
        }
    }
}

/// The accent color as Windows uses it on controls: deeper on a light page, and lighter on a dark one.
pub fn accent_on(page_is_dark: bool, accent: [u8; 3]) -> Color32 {
    let [r, g, b] = accent;
    let accent = Color32::from_rgb(r, g, b);
    if page_is_dark { accent.lerp_to_gamma(Color32::WHITE, 0.42) } else { accent.lerp_to_gamma(Color32::BLACK, 0.14) }
}

/// A flat box with a thin edge, for cards.
pub fn card(ui: &Ui, area: Rect) -> egui::Shape {
    let c = colors(ui.visuals().dark_mode);
    egui::epaint::RectShape::new(area, ROUND, c.card, Stroke::new(1.0, c.card_edge), StrokeKind::Inside).into()
}

/// What a box on a card is for.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Button,
    /// Something to type in. It has a line below, which takes on the accent color while typing.
    Field,
    /// Only shows something.
    Key,
}

/// The box of a control. `press` and `hover` go from 0 to 1.
pub fn control(ui: &Ui, area: Rect, kind: Kind, hover: f32, press: f32, typing: bool) -> egui::Shape {
    let dark = ui.visuals().dark_mode;
    let c = colors(dark);
    let fill = c.control.lerp_to_gamma(c.control_hover, hover).lerp_to_gamma(c.control_pressed, press);
    let fill = if typing { if dark { Color32::from_gray(31) } else { Color32::WHITE } } else { fill };
    let body = egui::epaint::RectShape::new(area, ROUND, fill, Stroke::new(1.0, c.edge), StrokeKind::Inside);
    if kind == Kind::Key {
        return body.into();
    }
    let (height, color) = match kind {
        Kind::Field if typing => (2.0, ui.visuals().selection.bg_fill),
        Kind::Field => (1.0, c.edge_strong),
        _ => (1.0, c.edge_below),
    };
    // Follows the round corners a little way up
    let below = area.with_min_y(area.bottom() - height).shrink2(vec2(if typing { 1.0 } else { 2.0 }, 0.0));
    let round = CornerRadius { nw: 0, ne: 0, sw: 2, se: 2 };
    egui::Shape::Vec(vec![body.into(), egui::Shape::rect_filled(below, round, color)])
}

/// Gives a widget a box in this style, in place of its own.
pub fn boxed(ui: &mut Ui, kind: Kind, add: impl FnOnce(&mut Ui) -> egui::Response) -> egui::Response {
    let behind = ui.painter().add(egui::Shape::Noop);
    let response = ui
        .scope(|ui| {
            let v = ui.visuals_mut();
            v.text_edit_bg_color = Some(Color32::TRANSPARENT);
            v.selection.stroke = Stroke::NONE;
            let text = v.text_color();
            let w = &mut v.widgets;
            for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                state.bg_fill = Color32::TRANSPARENT;
                state.weak_bg_fill = Color32::TRANSPARENT;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke.color = text;
                state.expansion = 0.0;
            }
            add(ui)
        })
        .inner;
    let id = response.id.with("box");
    let hover = ui.ctx().animate_bool(id, response.hovered());
    let press = ui.ctx().animate_bool(id.with("press"), response.is_pointer_button_down_on());
    let typing = kind == Kind::Field && response.has_focus();
    ui.painter().set(behind, control(ui, response.rect, kind, hover, press, typing));
    if response.has_focus() && !typing {
        focus_ring(ui, response.rect.expand(2.0));
    }
    response
}

/// Shows where the keyboard is.
pub fn focus_ring(ui: &Ui, area: Rect) {
    ui.painter().rect_stroke(area, ROUND + 2, Stroke::new(2.0, ui.visuals().strong_text_color()), StrokeKind::Inside);
}

/// Fills a slightly rounded box with two colors blended from corner to corner.
pub fn blend(painter: &Painter, area: Rect, radius: f32, colors: Paint) {
    const TURN: usize = 6;
    let feather = 0.5 / painter.pixels_per_point();
    let color = |p: Pos2, opacity: f32| {
        let part = (p - area.min) / area.size();
        let [r, g, b] = colors.at(((part.x + part.y) / 2.0).clamp(0.0, 1.0) as f64).map(|c| c as u8);
        Color32::from_rgb(r, g, b).gamma_multiply(opacity)
    };
    let inner = area.shrink(radius);
    let corners = [inner.right_top(), inner.right_bottom(), inner.left_bottom(), inner.left_top()];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(area.center(), color(area.center(), 1.0));
    for (i, corner) in corners.into_iter().enumerate() {
        for step in 0..=TURN {
            let turn = (i as f32 - 1.0 + step as f32 / TURN as f32) * std::f32::consts::FRAC_PI_2;
            let out = egui::Vec2::angled(turn);
            let (inside, outside) = (corner + out * (radius - feather), corner + out * (radius + feather));
            mesh.colored_vertex(inside, color(inside, 1.0));
            mesh.colored_vertex(outside, color(outside, 0.0));
        }
    }
    let n = 4 * (TURN as u32 + 1);
    for i in 0..n {
        let (a, b) = (1 + 2 * i, 1 + 2 * ((i + 1) % n));
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(a + 1, b, b + 1);
    }
    painter.add(mesh);
}

/// A small arrow. `turn` is 1 for down and -1 for up.
pub fn chevron(painter: &Painter, center: Pos2, turn: f32, color: Color32) {
    let points = [vec2(-4.0, -2.0 * turn), vec2(0.0, 2.0 * turn), vec2(4.0, -2.0 * turn)].map(|v| center + v);
    painter.add(egui::Shape::line(points.to_vec(), Stroke::new(1.2, color)));
}
