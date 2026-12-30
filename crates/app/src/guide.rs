//! The small moving pictures in the guide. Each one shows what the hand does and what the window does.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use loopwin_core::text;

use crate::demo::{self, PAUSE};
use crate::paint::Paint;
use crate::shared::is_busy;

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
    /// A window stays in front of one that gets as large as the screen.
    Pin,
}

/// The part of the mouse that is in use.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    /// A button that Windows doesn't see, or any button.
    Other,
    /// The wheel, being turned.
    Wheel,
}

/// One way to open the ring: keys, a mouse button, or both together.
#[derive(Clone, PartialEq)]
pub struct Trigger {
    pub keys: Vec<String>,
    pub button: Option<Part>,
}

/// What the pictures show of the settings.
pub struct PictureKeys {
    /// One or two.
    pub triggers: Vec<Trigger>,
    /// Stashes at the left edge.
    pub stash: String,
    pub pin: String,
}

/// One moment of a picture. Places are fractions of the screen.
struct Moment {
    window: Rect,
    /// A second one, which the first one covers.
    behind: Option<Rect>,
    /// How clearly the border of a pinned window shows.
    pinned: f32,
    /// Where the window will go, and how clearly that shows.
    preview: Option<(Rect, f32)>,
    /// The middle of the ring, the side that is lit in degrees clockwise from up, and how clearly it shows.
    ring: Option<(Pos2, Option<f32>, f32)>,
    pointer: Option<Pos2>,
    /// The triggers, and whether one of them is held.
    triggers: Option<bool>,
    /// The mouse in the corner, with what is pressed.
    mouse: Option<Option<Part>>,
    /// Whether the wheel is being turned.
    turns: bool,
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
            Topic::Pin => 5.4,
        }
    }

    fn at(self, t: f32, keys: &PictureKeys) -> Moment {
        let end = self.length();
        let pressed = |start: f32, stop: f32| t >= start && t < stop;
        let click = |at: Pos2, when: f32| (t >= when && t < when + 0.6).then_some((at, t - when));
        let mut m = Moment {
            window: HOME,
            behind: None,
            pinned: 0.0,
            preview: None,
            ring: None,
            pointer: None,
            triggers: None,
            mouse: None,
            turns: false,
            held: false,
            keys: Vec::new(),
            clicks: Vec::new(),
        };
        let middle = pos2(0.52, 0.45);
        match self {
            Topic::Open => {
                let held = pressed(1.3, end - 0.3);
                m.pointer = Some(pos2(0.16, 0.86).lerp(middle, during(t, 0.2, 1.1)));
                m.triggers = Some(held);
                m.held = held;
                m.clicks.extend(click(middle, 1.3));
                m.ring = Some((middle, None, during(t, 1.4, 1.6) - during(t, end - 0.3, end)));
            }
            Topic::Choose => {
                let side = pos2(0.36, 0.45);
                let held = pressed(0.3, 2.2);
                m.pointer = Some(middle.lerp(side, during(t, 0.9, 1.2)));
                m.triggers = Some(held);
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
                m.triggers = Some(held);
                m.turns = pressed(0.8, 1.2) || pressed(1.8, 2.2);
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
                m.mouse = Some(m.held.then_some(Part::Left));
                m.clicks.extend(click(grip, 0.5));
                m.preview = Some((LEFT_HALF, during(t, 1.6, 1.8) - during(t, 2.5, 2.7)));
                let dragged = HOME.translate(at - grip);
                m.window = through(t, dragged, &[(2.55, LEFT_HALF), (end - 0.4, HOME)]);
            }
            Topic::Tuck => {
                m.ring = Some((REST, (t > 0.95).then_some(270.0), during(t, 0.4, 0.6) - during(t, 1.4, 1.6)));
                m.pointer = Some(REST);
                m.triggers = Some(pressed(0.4, 1.4));
                m.keys = vec![(keys.stash.clone(), pressed(0.9, 1.3))];
                m.window = through(t, HOME, &[(1.4, HIDDEN), (end - 0.4, HOME)]);
            }
            Topic::Peek => {
                m.pointer = Some(REST.lerp(EDGE, during(t, 0.5, 1.2) - during(t, 2.8, 3.4)));
                m.mouse = Some(None);
                m.window = through(t, HIDDEN, &[(1.3, OUT), (3.5, HIDDEN)]);
            }
            Topic::Stash => {
                let side = (t > 0.75).then_some(270.0);
                m.ring = Some((REST, side, during(t, 0.4, 0.6) - during(t, 1.1, 1.3)));
                m.pointer = Some(REST.lerp(EDGE, during(t, 1.6, 2.3) - during(t, 3.8, 4.4)));
                if t < 1.5 {
                    m.triggers = Some(pressed(0.4, 1.1));
                    m.keys = vec![(keys.stash.clone(), pressed(0.7, 1.0))];
                } else {
                    m.mouse = Some(None);
                }
                m.window = through(t, HOME, &[(1.1, HIDDEN), (2.4, OUT), (4.5, HIDDEN), (end - 0.4, HOME)]);
            }
            Topic::Pin => {
                let (small, other) = (frame(0.52, 0.14, 0.40, 0.44), frame(0.10, 0.28, 0.54, 0.46));
                let (on_small, on_other) = (pos2(0.72, 0.36), pos2(0.28, 0.33));
                m.window = small;
                m.ring = Some((on_small, None, during(t, 0.4, 0.6) - during(t, 1.4, 1.6)));
                m.pointer = Some(on_small.lerp(on_other, during(t, 1.9, 2.6) - during(t, end - 0.5, end)));
                if t < 1.8 {
                    m.triggers = Some(pressed(0.4, 1.4));
                    m.keys = vec![(keys.pin.clone(), pressed(0.9, 1.3))];
                } else {
                    m.held = pressed(2.8, 2.95);
                    m.mouse = Some(m.held.then_some(Part::Left));
                }
                m.clicks.extend(click(on_other, 2.8));
                m.pinned = during(t, 1.4, 1.6) - during(t, end - 0.4, end - 0.1);
                m.behind = Some(through(t, other, &[(3.0, frame(0.0, 0.0, 1.0, 1.0)), (end - 0.4, other)]));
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
    let length = f64::from(topic.length());
    let t = (time % length) as f32;
    // The triggers take turns
    let active = (time / length) as usize % keys.triggers.len();
    let dark = ui.visuals().dark_mode;
    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint(&painter, area, &topic.at(t, keys), (&keys.triggers, active), accent, dark);
}

fn paint(
    painter: &Painter,
    area: Rect,
    m: &Moment,
    (triggers, active): (&[Trigger], usize),
    accent: Paint,
    dark: bool,
) {
    let s = area.width() / 240.0;
    let at = |p: Pos2| area.min + p.to_vec2() * area.size();
    let place = |r: Rect| Rect { min: at(r.min), max: at(r.max) };
    let color = |t: f64| {
        let [r, g, b] = accent.at(t).map(|c| c as u8);
        Color32::from_rgb(r, g, b)
    };
    demo::desktop(painter, area, accent, dark);
    if let Some(r) = m.behind {
        window(painter, place(r).shrink(1.0), s, color(0.0), dark);
    }
    let r = place(m.window).shrink(1.0);
    window(painter, r, s, color(0.0), dark);
    if m.pinned > 0.0 {
        painter.rect_stroke(r, 4.0, Stroke::new(2.5 * s, color(0.0).gamma_multiply(m.pinned)), StrokeKind::Outside);
    }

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

    // The pointer shows a press only if it is one of the mouse
    let by_mouse = m.triggers.is_none() || triggers[active].button.is_some();
    for &(p, age) in m.clicks.iter().filter(|_| by_mouse) {
        let gone = age / 0.6;
        let ring = Stroke::new(2.5 * s, color(0.5).gamma_multiply(1.0 - gone));
        painter.circle_stroke(at(p), (4.0 + 14.0 * gone) * s, ring);
    }
    if let Some(p) = m.pointer {
        if m.held && by_mouse {
            painter.circle(at(p), 7.0 * s, color(0.5).gamma_multiply(0.25), Stroke::new(2.0 * s, color(0.5)));
        }
        pointer(painter, at(p), s);
    }

    let bottom = area.bottom() - 8.0 * s;
    let color = color(0.3);
    let has_mouse = m.triggers.is_some() && triggers.iter().any(|t| t.button.is_some());
    if m.mouse.is_some() || (m.turns && !has_mouse) {
        let used = m.mouse.flatten().or(m.turns.then_some(Part::Wheel));
        mouse(painter, pos2(area.right() - 21.0 * s, bottom - 17.0 * s), s, used, m.turns, color);
    }
    let mut row = Vec::new();
    if let Some(held) = m.triggers {
        for (i, trigger) in triggers.iter().enumerate() {
            if i > 0 {
                row.push((Piece::Word(text::t("guide.or")), 1.0));
            }
            // While one is held, the other one steps back
            let shows = if held && i != active { 0.55 } else { 1.0 };
            let down = held && i == active;
            row.extend(trigger.keys.iter().map(|k| (Piece::Key(k, down), shows)));
            if let Some(button) = trigger.button {
                let shows = if m.turns { 1.0 } else { shows };
                row.push((Piece::Mouse(down.then_some(button), m.turns), shows));
            }
        }
        if !m.keys.is_empty() {
            row.push((Piece::Word("+"), 1.0));
        }
    }
    row.extend(m.keys.iter().map(|(name, down)| (Piece::Key(name, *down), 1.0)));
    if !row.is_empty() {
        let middle = bottom - if has_mouse { 17.0 } else { 9.0 } * s;
        pieces(painter, pos2(area.center().x, middle), area.width() - 12.0 * s, s, &row, color);
    }
}

/// Part of the row at the bottom of a picture.
enum Piece<'a> {
    /// A key, and whether it is down.
    Key(&'a str, bool),
    /// The mouse with the button that is down, and whether the wheel turns.
    Mouse(Option<Part>, bool),
    Word(&'a str),
}

/// Keys, the mouse and words in one row, each with how clearly it shows. Gets smaller if there isn't enough space.
fn pieces(painter: &Painter, center: Pos2, space: f32, s: f32, row: &[(Piece, f32)], accent: Color32) {
    let size = |piece: &Piece, s: f32| match piece {
        Piece::Mouse(..) => 23.0 * s,
        Piece::Key(name, _) => width_of(painter, name, 10.5 * s) + 12.0 * s,
        Piece::Word(word) => width_of(painter, word, 9.5 * s) + 8.0 * s,
    };
    let whole = |s: f32| row.iter().map(|p| size(&p.0, s)).sum::<f32>() + 4.0 * s * (row.len() as f32 - 1.0);
    let s = s * (space / whole(s)).min(1.0);
    let mut x = center.x - whole(s) / 2.0;
    for (piece, shows) in row {
        let width = size(piece, s);
        let mut painter = painter.clone();
        painter.set_opacity(*shows);
        let r = Rect::from_min_size(pos2(x, center.y - 9.0 * s), vec2(width, 18.0 * s));
        match *piece {
            Piece::Mouse(button, turns) => mouse(&painter, r.center(), s, button, turns, accent),
            Piece::Key(name, down) => key(&painter, r, s, name, down, accent),
            Piece::Word(word) => {
                painter.rect_filled(r.shrink2(vec2(0.0, 2.5 * s)), 4.0 * s, Color32::from_black_alpha(120));
                let font = FontId::proportional(9.5 * s);
                painter.text(r.center(), Align2::CENTER_CENTER, word, font, Color32::WHITE);
            }
        }
        x += width + 4.0 * s;
    }
}

fn width_of(painter: &Painter, text: &str, size: f32) -> f32 {
    painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::BLACK).size().x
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

/// A mouse seen from above, with the button in use filled, and an arrow beside it while the wheel turns.
fn mouse(painter: &Painter, center: Pos2, s: f32, used: Option<Part>, turns: bool, accent: Color32) {
    let pen = Stroke::new(1.0 * s, Color32::from_gray(70));
    let r = Rect::from_center_size(center, vec2(23.0, 34.0) * s);
    let round = 11.0 * s;
    painter.rect_filled(r.expand(1.5 * s), round + 1.5 * s, Color32::from_black_alpha(45));
    // Behind the mouse, so that only a part of them stands out
    for (part, y) in [(Part::Forward, 15.5), (Part::Back, 21.5)] {
        if matches!(used, Some(Part::Forward | Part::Back)) {
            let b = Rect::from_center_size(pos2(r.left(), r.top() + y * s), vec2(5.0, 5.0) * s);
            let fill = if used == Some(part) { accent } else { Color32::from_gray(225) };
            painter.rect(b, 1.5 * s, fill, pen, StrokeKind::Middle);
        }
    }
    painter.rect_filled(r, round, Color32::WHITE);
    let split = r.top() + 14.0 * s;
    let corner = round as u8;
    let none = egui::CornerRadius::ZERO;
    match used {
        Some(Part::Left) => {
            let half = Rect::from_min_max(r.min, pos2(center.x, split));
            painter.rect_filled(half, egui::CornerRadius { nw: corner, ..none }, accent);
        }
        Some(Part::Right) => {
            let half = Rect::from_min_max(pos2(center.x, r.top()), pos2(r.right(), split));
            painter.rect_filled(half, egui::CornerRadius { ne: corner, ..none }, accent);
        }
        _ => {}
    }
    painter.line_segment([pos2(r.left(), split), pos2(r.right(), split)], pen);
    painter.line_segment([pos2(center.x, r.top()), pos2(center.x, split)], pen);
    painter.rect_stroke(r, round, pen, StrokeKind::Middle);
    let button = |y: f32, size: Vec2, lit: bool| {
        let b = Rect::from_center_size(pos2(center.x, r.top() + y * s), size * s);
        let fill = if lit { accent } else { Color32::from_gray(225) };
        painter.rect(b, 2.0 * s, fill, pen, StrokeKind::Middle);
    };
    button(7.5, vec2(4.5, 8.0), turns || matches!(used, Some(Part::Middle | Part::Wheel)));
    button(18.0, vec2(6.0, 4.5), used == Some(Part::Other));
    if turns {
        let tip = pos2(center.x, r.top() - 3.0 * s);
        let arrow = |color: Color32, width: f32| {
            let pen = Stroke::new(width * s, color);
            painter.line_segment([tip - vec2(0.0, 11.0 * s), tip], pen);
            painter.line_segment([tip + vec2(-3.5, -3.5) * s, tip], pen);
            painter.line_segment([tip + vec2(3.5, -3.5) * s, tip], pen);
        };
        arrow(Color32::from_black_alpha(110), 4.0);
        arrow(Color32::WHITE, 2.0);
    }
}

/// A key, filled while it is down.
fn key(painter: &Painter, r: Rect, s: f32, name: &str, down: bool, accent: Color32) {
    painter.rect_filled(r.expand(1.0 * s), 5.0 * s, Color32::from_black_alpha(45));
    painter.rect_filled(r, 4.0 * s, if down { accent } else { Color32::WHITE });
    let ink = if down { Color32::WHITE } else { Color32::from_gray(50) };
    painter.text(r.center(), Align2::CENTER_CENTER, name, FontId::proportional(10.5 * s), ink);
}
