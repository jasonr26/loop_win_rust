//! Small drawings for the settings window, so it needs no icon font.

use std::f32::consts::TAU;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use loopwin_core::action::{Action, Direction::*};
use loopwin_core::frame::{self, Input};
use loopwin_core::geometry;

use crate::ui::Page;

fn color(page: Page) -> Color32 {
    let (r, g, b) = match page {
        Page::Colors => (226, 92, 120),
        Page::Menu => (20, 170, 154),
        Page::Preview => (64, 132, 240),
        Page::Trigger => (238, 146, 48),
        Page::Keys => (140, 104, 226),
        Page::Behavior => (92, 172, 84),
        Page::About => (120, 128, 142),
    };
    Color32::from_rgb(r, g, b)
}

/// A rounded square with a white picture in it.
pub fn page(painter: &egui::Painter, area: Rect, page: Page) {
    let s = area.width() / 24.0;
    let base = color(page);
    painter.rect_filled(area, 6.5 * s, base);
    // Lighter toward the top
    let light = area.shrink2(vec2(1.5 * s, 1.0 * s)).with_max_y(area.top() + 11.0 * s);
    painter.rect_filled(light, 5.5 * s, Color32::from_white_alpha(26));

    let at = |x: f32, y: f32| area.min + vec2(x, y) * s;
    let white = Color32::WHITE;
    let pen = Stroke::new(1.7 * s, white);
    let c = area.center();
    let block = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), vec2(w, h) * s);
    match page {
        Page::Colors => {
            for (i, alpha) in [255, 190, 130].into_iter().enumerate() {
                let turn = TAU * (i as f32 / 3.0 - 0.25);
                let tint = Color32::from_white_alpha(alpha);
                painter.circle_filled(c + vec2(turn.cos(), turn.sin()) * 3.6 * s, 4.0 * s, tint);
            }
        }
        Page::Menu => {
            painter.circle_stroke(c, 6.2 * s, Stroke::new(3.0 * s, Color32::from_white_alpha(120)));
            let arc = (0..=8).map(|i| (i as f32 / 8.0 - 0.5) * 1.25);
            let points = arc.map(|a| c + vec2(a.cos(), a.sin()) * 6.2 * s).collect();
            painter.add(egui::Shape::line(points, Stroke::new(3.0 * s, white)));
        }
        Page::Preview => {
            painter.rect_stroke(block(4.5, 6.0, 15.0, 12.0), 2.5 * s, pen, StrokeKind::Middle);
            painter.rect_filled(block(12.0, 8.2, 5.4, 7.6), 1.0 * s, white);
        }
        Page::Trigger => {
            painter.rect_stroke(block(7.5, 4.5, 9.0, 15.0), 4.5 * s, pen, StrokeKind::Middle);
            painter.line_segment([at(12.0, 7.8), at(12.0, 10.8)], Stroke::new(2.0 * s, white));
        }
        Page::Keys => {
            painter.rect_stroke(block(3.8, 7.0, 16.4, 10.0), 2.2 * s, pen, StrokeKind::Middle);
            for x in [7.0, 10.3, 13.7, 17.0] {
                painter.circle_filled(at(x, 10.4), 0.95 * s, white);
            }
            painter.line_segment([at(8.5, 13.8), at(15.5, 13.8)], pen);
        }
        Page::Behavior => {
            for (y, x) in [(7.5, 14.5), (12.0, 8.5), (16.5, 13.0)] {
                painter.line_segment([at(5.0, y), at(19.0, y)], Stroke::new(1.5 * s, Color32::from_white_alpha(150)));
                painter.circle_filled(at(x, y), 2.1 * s, white);
            }
        }
        Page::About => {
            painter.circle_filled(at(12.0, 7.3), 1.4 * s, white);
            painter.line_segment([at(12.0, 11.0), at(12.0, 17.0)], Stroke::new(2.3 * s, white));
        }
    }
}

/// A little screen that shows where an action puts the window.
pub fn action(painter: &egui::Painter, area: Rect, action: &Action, ink: Color32, accent: Color32) {
    let action = match action.steps.first() {
        Some(first) if action.direction == Cycle => first,
        _ => action,
    };
    painter.rect_stroke(area.shrink(0.75), 3.5, Stroke::new(1.5, ink), StrokeKind::Middle);
    let inside = area.shrink(3.0);
    let pen = Stroke::new(1.8, accent);
    let c = area.center();
    let arrow = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let turn = |x: f32, y: f32| c + vec2(x * cos - y * sin, x * sin + y * cos);
        let points: [[Pos2; 2]; 3] = [
            [turn(0.0, 4.0), turn(0.0, -4.0)],
            [turn(0.0, -4.0), turn(-2.7, -1.3)],
            [turn(0.0, -4.0), turn(2.7, -1.3)],
        ];
        for line in points {
            painter.line_segment(line, pen);
        }
    };
    match action.direction {
        Minimize | MinimizeOthers => _ = painter.line_segment([c + vec2(-4.0, 2.5), c + vec2(4.0, 2.5)], pen),
        Close => {
            painter.line_segment([c + vec2(-3.0, -3.0), c + vec2(3.0, 3.0)], pen);
            painter.line_segment([c + vec2(3.0, -3.0), c + vec2(-3.0, 3.0)], pen);
        }
        FocusUp | TopScreen | MoveUp | GrowTop | ShrinkBottom => arrow(0.0),
        FocusRight | RightScreen | NextScreen | MoveRight | GrowRight | ShrinkLeft => arrow(90.0),
        FocusDown | BottomScreen | MoveDown | GrowBottom | ShrinkTop => arrow(180.0),
        FocusLeft | LeftScreen | PreviousScreen | MoveLeft | GrowLeft | ShrinkRight | Undo | InitialFrame => {
            arrow(270.0);
        }
        Larger | Smaller => {
            painter.line_segment([c - vec2(3.5, 0.0), c + vec2(3.5, 0.0)], pen);
            if action.direction == Larger {
                painter.line_segment([c - vec2(0.0, 3.5), c + vec2(0.0, 3.5)], pen);
            }
        }
        NoAction | Cycle => {}
        _ => {
            // A middling window on a screen of 1 by 1
            let input = Input {
                bounds: geometry::Rect::new(0.0, 0.0, 1.0, 1.0),
                window: Some(geometry::Rect::new(0.3, 0.3, 0.4, 0.4)),
                fixed_size: false,
                base: None,
                undo: None,
                initial: None,
                others: &[],
                step: 0.0,
                gap: 0.0,
            };
            if let Some(f) = frame::raw(action, &input) {
                let at = |x: f64, y: f64| {
                    pos2(inside.left() + inside.width() * x as f32, inside.top() + inside.height() * y as f32)
                };
                painter.rect_filled(Rect::from_min_max(at(f.x, f.y), at(f.right(), f.bottom())), 1.5, accent);
            }
        }
    }
}

/// Room in a row for one of the drawings above.
pub fn action_in(ui: &mut Ui, what: &Action) {
    let (area, _) = ui.allocate_exact_size(vec2(26.0, 19.0), egui::Sense::hover());
    let accent = ui.visuals().selection.bg_fill;
    action(ui.painter(), area, what, ui.visuals().weak_text_color(), accent);
}

/// The app's own icon: a ring with its right side lit.
pub fn app(painter: &egui::Painter, c: Pos2, radius: f32, accent: Color32, ink: Color32) {
    let thickness = radius * 0.44;
    let middle = radius - thickness / 2.0;
    painter.circle_stroke(c, middle, Stroke::new(thickness, ink));
    let points = (0..=20).map(|i| (i as f32 / 20.0 - 0.5) * TAU / 4.0).map(|a| c + vec2(a.cos(), a.sin()) * middle);
    painter.add(egui::Shape::line(points.collect(), Stroke::new(thickness, accent)));
}
