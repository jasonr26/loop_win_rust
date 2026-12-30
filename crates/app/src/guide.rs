//! The small moving pictures in the guide. Each one shows what the hand does and what the window does.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use loopwin_core::text;

use crate::demo::{self, PAUSE};
use crate::paint::Paint;
use crate::shared::is_busy;
use crate::ui::PictureKeys;

#[derive(Clone, Copy, PartialEq)]
pub enum Topic {
    Open,
    Choose,
    Sizes,
    Shortcuts,
    Drag,
    /// A window goes to the edge.
    Tuck,
    /// It slides out, and hides again.
    Peek,
    /// Both of these.
    Stash,
}

/// The part of the mouse that is in use.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Trigger,
    Left,
    Wheel,
}

/// One moment of a picture. Places are fractions of the screen.
struct Moment {
    window: Rect,
    /// Where the window will go, and how clearly that shows.
    preview: Option<(Rect, f32)>,
    /// The middle of the ring, the side that is lit in degrees clockwise from up, and how clearly it shows.
    ring: Option<(Pos2, Option<f32>, f32)>,
    pointer: Option<Pos2>,
    /// The mouse in the corner, with what is pressed.
    mouse: Option<Vec<Part>>,
    /// Whether a button is held down, which shows as a ring around the pointer.
    held: bool,
    /// Keys, and whether they are down.
    keys: Vec<(String, bool)>,
    /// Clicks, with how long ago each was.
    clicks: Vec<(Pos2, f32)>,
}

const HOME: Rect = frame(0.28, 0.17, 0.48, 0.50);
/// The window behind the left edge, and slid out from there.
const HIDDEN: Rect = frame(-0.44, 0.17, 0.48, 0.50);
const OUT: Rect = frame(0.0, 0.17, 0.48, 0.50);
/// Where the pointer is before it goes to the strip, and there.
const REST: Pos2 = pos2(0.70, 0.55);
const EDGE: Pos2 = pos2(0.01, 0.45);
const LEFT_HALF: Rect = frame(0.0, 0.0, 0.5, 1.0);

const fn frame(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { min: pos2(x, y), max: pos2(x + w, y + h) }
}

/// How far something is that goes on from `start` to `end`, gently at both sides.
fn during(t: f32, start: f32, end: f32) -> f32 {
    let x = ((t - start) / (end - start)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn between(a: Rect, b: Rect, t: f32) -> Rect {
    Rect { min: a.min.lerp(b.min, t), max: a.max.lerp(b.max, t) }
}

/// Goes through places, each from its time on.
fn through(t: f32, first: Rect, then: &[(f32, Rect)]) -> Rect {
    then.iter().fold(first, |at, &(start, to)| between(at, to, during(t, start, start + 0.35)))
}

impl Topic {
    /// How long it takes until it starts over, in seconds.
    fn length(self) -> f32 {
        match self {
            Topic::Open => 3.4,
            Topic::Choose => 4.4,
            Topic::Sizes => 5.0,
            Topic::Shortcuts => 4.4,
            Topic::Drag => 4.6,
            Topic::Tuck => 3.6,
            Topic::Peek => 4.6,
            Topic::Stash => 6.4,
        }
    }

    fn at(self, t: f32, keys: &PictureKeys) -> Moment {
        let end = self.length();
        let pressed = |start: f32, stop: f32| t >= start && t < stop;
        let click = |at: Pos2, when: f32| (t >= when && t < when + 0.6).then_some((at, t - when));
        let mut m = Moment {
            window: HOME,
            preview: None,
            ring: None,
            pointer: None,
            mouse: None,
            held: false,
            keys: Vec::new(),
            clicks: Vec::new(),
        };
        let middle = pos2(0.52, 0.45);
        match self {
            Topic::Open => {
                let held = pressed(1.3, end - 0.3);
                m.pointer = Some(pos2(0.16, 0.86).lerp(middle, during(t, 0.2, 1.1)));
                m.mouse = Some(if held { vec![Part::Trigger] } else { vec![] });
                m.held = held;
                m.clicks.extend(click(middle, 1.3));
                m.ring = Some((middle, None, during(t, 1.4, 1.6) - during(t, end - 0.3, end)));
            }
            Topic::Choose => {
                let side = pos2(0.36, 0.45);
                let held = pressed(0.3, 2.2);
                m.pointer = Some(middle.lerp(side, during(t, 0.9, 1.2)));
                m.mouse = Some(if held { vec![Part::Trigger] } else { vec![] });
                m.held = held;
                m.clicks.extend(click(middle, 0.3).filter(|_| t < 0.9));
                let shows = during(t, 0.4, 0.6) - during(t, 2.2, 2.4);
                m.ring = Some((middle, (t > 1.0).then_some(270.0), shows));
                m.preview = Some((LEFT_HALF, during(t, 1.0, 1.2) - during(t, 2.2, 2.4)));
                m.window = through(t, HOME, &[(2.25, LEFT_HALF), (end - 0.4, HOME)]);
            }
            Topic::Sizes => {
                let side = pos2(0.36, 0.45);
                let (third, more) = (frame(0.0, 0.0, 1.0 / 3.0, 1.0), frame(0.0, 0.0, 2.0 / 3.0, 1.0));
                let held = pressed(0.0, 2.9);
                m.pointer = Some(side);
                m.held = held;
                let mut used = if held { vec![Part::Trigger] } else { vec![] };
                if pressed(0.8, 1.1) || pressed(1.8, 2.1) {
                    used.push(Part::Wheel);
                }
                m.mouse = Some(used);
                let shows = during(t, 0.0, 0.2) - during(t, 2.9, 3.1);
                m.ring = Some((middle, Some(270.0), shows));
                m.preview = Some((through(t, LEFT_HALF, &[(0.85, third), (1.85, more)]), shows));
                m.window = through(t, HOME, &[(2.95, more), (end - 0.4, HOME)]);
            }
            Topic::Shortcuts => {
                let right = frame(0.5, 0.0, 0.5, 1.0);
                let second = t >= 2.0;
                let down = pressed(0.6, 1.0) || pressed(2.2, 2.6);
                let arrow = if second { "Left" } else { "Right" };
                m.keys = ["Ctrl", "Alt", arrow].map(|k| (text::key(k).into(), down)).into();
                m.window = through(t, HOME, &[(0.65, right), (2.25, LEFT_HALF), (end - 0.4, HOME)]);
            }
            Topic::Drag => {
                let grip = pos2(0.5, 0.21);
                let edge = pos2(0.01, 0.5);
                let way = during(t, 0.7, 1.7);
                let at = grip.lerp(edge, way);
                m.pointer = Some(if t < end - 0.4 { at } else { edge.lerp(grip, during(t, end - 0.4, end)) });
                m.held = pressed(0.5, 2.5);
                m.mouse = Some(if m.held { vec![Part::Left] } else { vec![] });
                m.clicks.extend(click(grip, 0.5));
                m.preview = Some((LEFT_HALF, during(t, 1.6, 1.8) - during(t, 2.5, 2.7)));
                let dragged = HOME.translate(at - grip);
                m.window = through(t, dragged, &[(2.55, LEFT_HALF), (end - 0.4, HOME)]);
            }
            Topic::Tuck => {
                m.ring = Some((REST, (t > 0.95).then_some(270.0), during(t, 0.4, 0.6) - during(t, 1.4, 1.6)));
                m.pointer = Some(REST);
                m.keys = vec![(keys.hold.clone(), pressed(0.4, 1.4)), (keys.stash.clone(), pressed(0.9, 1.3))];
                m.window = through(t, HOME, &[(1.4, HIDDEN), (end - 0.4, HOME)]);
            }
            Topic::Peek => {
                m.pointer = Some(REST.lerp(EDGE, during(t, 0.5, 1.2) - during(t, 2.8, 3.4)));
                m.mouse = Some(vec![]);
                m.window = through(t, HIDDEN, &[(1.3, OUT), (3.5, HIDDEN)]);
            }
            Topic::Stash => {
                let side = (t > 0.75).then_some(270.0);
                m.ring = Some((REST, side, during(t, 0.4, 0.6) - during(t, 1.1, 1.3)));
                m.pointer = Some(REST.lerp(EDGE, during(t, 1.6, 2.3) - during(t, 3.8, 4.4)));
                if t < 1.5 {
                    m.keys = vec![(keys.hold.clone(), pressed(0.4, 1.1)), (keys.stash.clone(), pressed(0.7, 1.0))];
                } else {
                    m.mouse = Some(vec![]);
                }
                m.window = through(t, HOME, &[(1.1, HIDDEN), (2.4, OUT), (4.5, HIDDEN), (end - 0.4, HOME)]);
            }
        }
        m
    }
}

/// Counts the time of the pictures. They stand still behind other windows, and while a real window moves.
#[derive(Default)]
pub struct Time(f64);

impl Time {
    pub fn go_on(&mut self, ui: &Ui) -> f64 {
        if ui.input(|i| i.viewport().focused != Some(false)) {
            if is_busy() {
                ui.ctx().request_repaint_after(PAUSE);
            } else {
                self.0 += f64::from(ui.input(|i| i.unstable_dt).min(0.05));
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }
        self.0
    }
}

/// Shows the picture as it is at a time, as wide as asked for.
pub fn picture(ui: &mut Ui, topic: Topic, time: f64, width: f32, accent: Paint, keys: &PictureKeys) {
    let (area, _) = ui.allocate_exact_size(vec2(width, (width * 0.625).round()), egui::Sense::hover());
    if !ui.is_rect_visible(area) {
        return;
    }
    let t = (time % f64::from(topic.length())) as f32;
    let dark = ui.visuals().dark_mode;
    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint(&painter, area, &topic.at(t, keys), accent, dark);
}

fn paint(painter: &Painter, area: Rect, m: &Moment, accent: Paint, dark: bool) {
    let s = area.width() / 240.0;
    let at = |p: Pos2| area.min + p.to_vec2() * area.size();
    let place = |r: Rect| Rect { min: at(r.min), max: at(r.max) };
    let color = |t: f64| {
        let [r, g, b] = accent.at(t).map(|c| c as u8);
        Color32::from_rgb(r, g, b)
    };
    demo::desktop(painter, area, accent, dark);
    window(painter, place(m.window).shrink(1.0), s, color(0.0), dark);

    if let Some((r, shows)) = m.preview.filter(|p| p.1 > 0.0) {
        let r = place(r).shrink(4.0 * s);
        painter.rect_filled(r, 5.0 * s, color(0.5).gamma_multiply(0.30 * shows));
        painter.rect_stroke(r, 5.0 * s, Stroke::new(2.0 * s, color(0.3).gamma_multiply(shows)), StrokeKind::Inside);
    }
    if let Some((center, side, shows)) = m.ring.filter(|r| r.2 > 0.0) {
        let (c, radius) = (at(center), 15.0 * s);
        painter.circle_stroke(c, radius, Stroke::new(9.0 * s, Color32::from_black_alpha(50).gamma_multiply(shows)));
        let body = if dark { Color32::from_gray(66) } else { Color32::WHITE };
        painter.circle_stroke(c, radius, Stroke::new(7.5 * s, body.gamma_multiply(shows)));
        if let Some(side) = side {
            let point = |i: i32| c + radius * Vec2::angled((side - 90.0 + i as f32 * 2.5).to_radians());
            let arc = (-9..=9).map(point).collect();
            painter.add(egui::Shape::line(arc, Stroke::new(7.5 * s, color(0.2).gamma_multiply(shows))));
        }
    }

    for &(p, age) in &m.clicks {
        let gone = age / 0.6;
        let ring = Stroke::new(2.5 * s, color(0.5).gamma_multiply(1.0 - gone));
        painter.circle_stroke(at(p), (4.0 + 14.0 * gone) * s, ring);
    }
    if let Some(p) = m.pointer {
        if m.held {
            painter.circle(at(p), 7.0 * s, color(0.5).gamma_multiply(0.25), Stroke::new(2.0 * s, color(0.5)));
        }
        pointer(painter, at(p), s);
    }

    let bottom = area.bottom() - 8.0 * s;
    if let Some(used) = &m.mouse {
        mouse(painter, pos2(area.right() - 21.0 * s, bottom - 17.0 * s), s, used, color(0.3));
    }
    if !m.keys.is_empty() {
        keys(painter, pos2(area.center().x, bottom - 9.0 * s), s, &m.keys, color(0.3));
    }
}

fn window(painter: &Painter, r: Rect, s: f32, accent: Color32, dark: bool) {
    let (body, bar, line) = if dark {
        (Color32::from_rgb(43, 43, 48), Color32::from_rgb(58, 58, 64), Color32::from_white_alpha(28))
    } else {
        (Color32::from_rgb(250, 250, 252), Color32::from_rgb(230, 232, 238), Color32::from_black_alpha(26))
    };
    let shadow = egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(60) };
    painter.add(shadow.as_shape(r, 4));
    painter.rect_filled(r, 4, body);
    let title = r.with_max_y(r.top() + 10.0 * s);
    painter.rect_filled(title, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, bar);
    for i in 0..3 {
        painter.circle_filled(title.right_center() - vec2((6.0 + 6.0 * i as f32) * s, 0.0), 1.5 * s, line);
    }
    let mut y = title.bottom() + 7.0 * s;
    for (i, share) in [0.4, 0.8, 0.65, 0.85, 0.5, 0.75, 0.6, 0.8].into_iter().enumerate() {
        if y + 7.0 * s > r.bottom() {
            break;
        }
        let bar = Rect::from_min_size(pos2(r.left() + 8.0 * s, y), vec2((r.width() - 16.0 * s) * share, 3.5 * s));
        painter.rect_filled(bar, 1.5 * s, if i == 0 { accent.gamma_multiply(0.75) } else { line });
        y += 9.0 * s;
    }
}

fn pointer(painter: &Painter, tip: Pos2, s: f32) {
    let shape = [(0.0, 0.0), (0.0, 11.5), (2.7, 9.0), (4.6, 13.2), (6.6, 12.3), (4.8, 8.2), (8.4, 8.0)];
    let points: Vec<Pos2> = shape.iter().map(|&(x, y)| tip + 1.25 * s * vec2(x, y)).collect();
    // Only shapes without dents can be filled in one go
    for part in [[0, 1, 2], [0, 2, 5], [0, 5, 6]] {
        let part = part.map(|i| points[i]).to_vec();
        painter.add(egui::Shape::convex_polygon(part, Color32::WHITE, Stroke::NONE));
    }
    let foot = [2, 3, 4, 5].map(|i| points[i]).to_vec();
    painter.add(egui::Shape::convex_polygon(foot, Color32::WHITE, Stroke::NONE));
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.0 * s, Color32::from_gray(25))));
}

/// A mouse seen from above, with the part in use filled.
fn mouse(painter: &Painter, center: Pos2, s: f32, used: &[Part], accent: Color32) {
    let ink = Color32::from_gray(70);
    let r = Rect::from_center_size(center, vec2(23.0, 34.0) * s);
    let round = 11.0 * s;
    painter.rect_filled(r.expand(1.5 * s), round + 1.5 * s, Color32::from_black_alpha(45));
    painter.rect_filled(r, round, Color32::WHITE);
    let split = r.top() + 14.0 * s;
    if used.contains(&Part::Left) {
        let corner = egui::CornerRadius { nw: round as u8, ne: 0, sw: 0, se: 0 };
        painter.rect_filled(Rect::from_min_max(r.min, pos2(center.x, split)), corner, accent);
    }
    let pen = Stroke::new(1.0 * s, ink);
    painter.line_segment([pos2(r.left(), split), pos2(r.right(), split)], pen);
    painter.line_segment([pos2(center.x, r.top()), pos2(center.x, split)], pen);
    painter.rect_stroke(r, round, pen, StrokeKind::Middle);
    let button = |y: f32, size: Vec2, part: Part| {
        let b = Rect::from_center_size(pos2(center.x, r.top() + y * s), size * s);
        let fill = if used.contains(&part) { accent } else { Color32::from_gray(225) };
        painter.rect(b, 2.0 * s, fill, pen, StrokeKind::Middle);
    };
    button(7.5, vec2(4.5, 8.0), Part::Wheel);
    button(18.0, vec2(6.0, 4.5), Part::Trigger);
}

/// Keys next to each other. The ones that are down are filled.
fn keys(painter: &Painter, center: Pos2, s: f32, keys: &[(String, bool)], accent: Color32) {
    let font = FontId::proportional(10.5 * s);
    let sizes: Vec<f32> = keys
        .iter()
        .map(|(name, _)| painter.layout_no_wrap(name.clone(), font.clone(), Color32::BLACK).size().x + 12.0 * s)
        .collect();
    let gap = 4.0 * s;
    let whole = sizes.iter().sum::<f32>() + gap * (keys.len() as f32 - 1.0);
    let mut x = center.x - whole / 2.0;
    for ((name, down), width) in keys.iter().zip(sizes) {
        let r = Rect::from_min_size(pos2(x, center.y - 9.0 * s), vec2(width, 18.0 * s));
        painter.rect_filled(r.expand(1.0 * s), 5.0 * s, Color32::from_black_alpha(45));
        painter.rect_filled(r, 4.0 * s, if *down { accent } else { Color32::WHITE });
        let ink = if *down { Color32::WHITE } else { Color32::from_gray(50) };
        painter.text(r.center(), Align2::CENTER_CENTER, name, font.clone(), ink);
        x += width + gap;
    }
}
