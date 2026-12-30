//! Small drawings for the settings window, so it needs no icon font.

use std::f32::consts::TAU;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use loopwin_core::action::{Action, Direction::*};
use loopwin_core::frame::{self, Input};
use loopwin_core::geometry;

use crate::ui::Page;

/// A small line drawing for each page.
pub fn page(painter: &egui::Painter, area: Rect, page: Page, ink: Color32) {
    let s = area.width() / 24.0;
    let at = |x: f32, y: f32| area.min + vec2(x, y) * s;
    let pen = Stroke::new(1.4 * s, ink);
    let c = area.center();
    let block = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), vec2(w, h) * s);
    match page {
        Page::Appearance => {
            for i in 0..3 {
                let turn = TAU * (i as f32 / 3.0 - 0.25);
                painter.circle_stroke(c + vec2(turn.cos(), turn.sin()) * 3.6 * s, 4.4 * s, pen);
            }
        }
        Page::Snap => {
            painter.circle_stroke(c, 7.6 * s, pen);
            painter.circle_stroke(c, 3.6 * s, pen);
            let arc = (0..=8).map(|i| (i as f32 / 8.0 - 0.5) * 1.25);
            let points = arc.map(|a| c + vec2(a.cos(), a.sin()) * 5.6 * s).collect();
            painter.add(egui::Shape::line(points, Stroke::new(4.0 * s, ink)));
        }
        Page::Stash => {
            // A window that is half behind the edge of the screen
            painter.line_segment([at(20.0, 5.0), at(20.0, 19.0)], pen);
            painter.rect_filled(block(16.0, 7.0, 7.5, 10.0), 2.0 * s, ink.gamma_multiply(0.25));
            painter.rect_stroke(block(4.0, 7.0, 12.0, 10.0), 2.0 * s, pen, StrokeKind::Middle);
        }
        Page::Pin => {
            // A pin that leans to the right
            let (sin, cos) = 40f32.to_radians().sin_cos();
            let p = |x: f32, y: f32| c + vec2(x * cos - y * sin, x * sin + y * cos) * s;
            painter.line_segment([p(-3.8, -8.6), p(3.8, -8.6)], pen);
            painter.add(egui::Shape::line(vec![p(-2.4, -8.6), p(-2.4, -2.6), p(-5.0, 0.6)], pen));
            painter.add(egui::Shape::line(vec![p(2.4, -8.6), p(2.4, -2.6), p(5.0, 0.6)], pen));
            painter.line_segment([p(-5.0, 0.6), p(5.0, 0.6)], pen);
            painter.line_segment([p(0.0, 0.6), p(0.0, 8.4)], pen);
        }
        Page::Drag => {
            // A window that goes to one side
            painter.rect_stroke(block(4.0, 5.0, 16.0, 14.0), 2.0 * s, pen, StrokeKind::Middle);
            painter.line_segment([at(15.5, 5.0), at(15.5, 19.0)], pen);
            painter.line_segment([at(12.0, 12.0), at(7.2, 12.0)], pen);
            painter.add(egui::Shape::line(vec![at(9.5, 9.7), at(7.2, 12.0), at(9.5, 14.3)], pen));
        }
        Page::Keyboard => {
            painter.rect_stroke(block(3.8, 7.0, 16.4, 10.0), 2.2 * s, pen, StrokeKind::Middle);
            for x in [7.0, 10.3, 13.7, 17.0] {
                painter.circle_filled(at(x, 10.4), 0.95 * s, ink);
            }
            painter.line_segment([at(8.5, 13.8), at(15.5, 13.8)], pen);
        }
        Page::General => {
            for (y, x) in [(7.5, 14.5), (12.0, 8.5), (16.5, 13.0)] {
                painter.line_segment([at(5.0, y), at(19.0, y)], pen);
                painter.circle_filled(at(x, y), 2.1 * s, ink);
            }
        }
        Page::Guide => {
            // An open book
            for side in [-1.0, 1.0] {
                let p = |x: f32, y: f32| c + vec2(side * x, y) * s;
                let page = vec![p(0.0, -4.6), p(3.4, -6.0), p(7.8, -6.0), p(7.8, 5.0), p(3.4, 5.0), p(0.0, 6.4)];
                painter.add(egui::Shape::line(page, pen));
            }
            painter.line_segment([at(12.0, 7.4), at(12.0, 18.4)], pen);
        }
        Page::About => {
            painter.circle_stroke(c, 7.8 * s, pen);
            painter.circle_filled(at(12.0, 8.4), 1.0 * s, ink);
            painter.line_segment([at(12.0, 11.0), at(12.0, 16.0)], pen);
        }
    }
}

/// A little screen that shows where an action puts the window.
pub fn action(painter: &egui::Painter, area: Rect, action: &Action, ink: Color32, accent: Color32) {
    let action = match action.steps.first() {
        Some(first) if action.direction == Cycle => first,
        _ => action,
    };
    painter.rect_stroke(area.shrink(0.5), 3, Stroke::new(1.0, ink), StrokeKind::Middle);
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
        Pin => {
            let (sin, cos) = 40f32.to_radians().sin_cos();
            let p = |x: f32, y: f32| c + vec2(x * cos - y * sin, x * sin + y * cos);
            painter.line_segment([p(-2.4, -5.2), p(2.4, -5.2)], pen);
            painter.line_segment([p(0.0, -5.2), p(0.0, 0.0)], Stroke::new(3.2, accent));
            painter.line_segment([p(-3.4, 0.0), p(3.4, 0.0)], pen);
            painter.line_segment([p(0.0, 0.0), p(0.0, 5.0)], Stroke::new(1.3, accent));
        }
        MoreTransparent | LessTransparent => {
            // A drop, empty or full
            let drop: Vec<_> = (0..=20)
                .map(|i| {
                    let (sin, cos) = (-0.65 + (std::f32::consts::PI + 1.3) * i as f32 / 20.0).sin_cos();
                    c + vec2(cos * 3.6, 1.4 + sin * 3.6)
                })
                .chain([c + vec2(0.0, -5.6)])
                .collect();
            let fill = if action.direction == LessTransparent { accent } else { Color32::TRANSPARENT };
            painter.add(egui::Shape::convex_polygon(drop, fill, Stroke::new(1.3, accent)));
        }
        Close => {
            painter.line_segment([c + vec2(-3.0, -3.0), c + vec2(3.0, 3.0)], pen);
            painter.line_segment([c + vec2(3.0, -3.0), c + vec2(-3.0, 3.0)], pen);
        }
        FocusUp | TopScreen | MoveUp | GrowTop | ShrinkBottom => arrow(0.0),
        FocusRight | RightScreen | NextScreen | MoveRight | GrowRight | ShrinkLeft => arrow(90.0),
        FocusDown | BottomScreen | MoveDown | GrowBottom | ShrinkTop => arrow(180.0),
        FocusLeft | LeftScreen | PreviousScreen | MoveLeft | GrowLeft | ShrinkRight => {
            arrow(270.0);
        }
        Larger | Smaller => {
            painter.line_segment([c - vec2(3.5, 0.0), c + vec2(3.5, 0.0)], pen);
            if action.direction == Larger {
                painter.line_segment([c - vec2(0.0, 3.5), c + vec2(0.0, 3.5)], pen);
            }
        }
        StashLeft | StashRight | StashBottom => {
            let (from, to, degrees) = match action.direction {
                StashLeft => (inside.left_top(), inside.left_bottom(), 270.0),
                StashRight => (inside.right_top(), inside.right_bottom(), 90.0),
                _ => (inside.left_bottom(), inside.right_bottom(), 180.0),
            };
            arrow(degrees);
            painter.line_segment([from, to], pen);
        }
        Unstash => {
            // Away from the edge where it was hidden
            painter.line_segment([inside.left_top(), inside.left_bottom()], pen);
            arrow(90.0);
        }
        UnstashAll => {
            // From both edges to the middle
            for side in [-1.0, 1.0] {
                let at = |x: f32, y: f32| c + vec2(side * x, y);
                let edge = inside.width() / 2.0;
                painter.line_segment([at(edge, -inside.height() / 2.0), at(edge, inside.height() / 2.0)], pen);
                painter.line_segment([at(7.0, 0.0), at(1.6, 0.0)], pen);
                painter.line_segment([at(1.6, 0.0), at(4.0, -2.4)], pen);
                painter.line_segment([at(1.6, 0.0), at(4.0, 2.4)], pen);
            }
        }
        Undo | InitialFrame => {
            // Turns back to the left
            let turn = |i: i32| c + vec2(1.4, 0.3) + 3.3 * egui::Vec2::angled((-90.0 + 18.0 * i as f32).to_radians());
            let mut line = vec![c + vec2(-4.2, -3.0)];
            line.extend((0..=10).map(turn));
            line.push(c + vec2(-1.6, 3.6));
            painter.add(egui::Shape::line(line, pen));
            painter.line_segment([c + vec2(-4.6, -3.0), c + vec2(-2.0, -5.4)], pen);
            painter.line_segment([c + vec2(-4.6, -3.0), c + vec2(-2.0, -0.6)], pen);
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
                unstash: None,
                others: &[],
                step: 0.0,
                gap: 0.0,
            };
            if let Some(f) = frame::raw(action, &input) {
                let at = |x: f64, y: f64| {
                    pos2(inside.left() + inside.width() * x as f32, inside.top() + inside.height() * y as f32)
                };
                painter.rect_filled(Rect::from_min_max(at(f.x, f.y), at(f.right(), f.bottom())), 1, accent);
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
