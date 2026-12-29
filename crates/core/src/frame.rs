//! Works out where an action puts a window. Follows the behaviour of Loop's `WindowFrameResolver`.

use crate::action::{Action, Anchor, Direction, Direction::*};
use crate::geometry::Rect;
use crate::stash::Edge;

const MINIMUM_SIZE: f64 = 110.0;

#[derive(Clone, Debug, Default)]
pub struct Input<'a> {
    /// The usable area, with the gap at the screen edges already taken off.
    pub bounds: Rect,
    pub window: Option<Rect>,
    pub fixed_size: bool,
    /// The frame that growing, shrinking and moving start from.
    pub base: Option<Rect>,
    pub undo: Option<Rect>,
    pub initial: Option<Rect>,
    /// Where a stashed window was before.
    pub unstash: Option<Rect>,
    pub others: &'a [Rect],
    pub step: f64,
    pub gap: f64,
}

/// The frame before the gap between windows is applied, or `None` when the action has none.
pub fn raw(action: &Action, input: &Input) -> Option<Rect> {
    let d = action.direction;
    let b = input.bounds;
    if !d.has_frame() || b.w <= 0.0 || b.h <= 0.0 {
        return None;
    }
    if let Some(f) = d.fractions() {
        return Some(Rect::new(b.x + b.w * f.x, b.y + b.h * f.y, b.w * f.w, b.h * f.h));
    }

    // Without a window there is still something to show in previews
    let or_half = || input.window.unwrap_or(Rect::new(0.0, 0.0, b.w / 2.0, b.h / 2.0));
    match d {
        Custom => return Some(custom(action, &b)),
        Center => return Some(or_half().centered_in(&b)),
        RaisedCenter => {
            let c = or_half().centered_in(&b);
            return Some(Rect { y: c.y + (0.5 * c.h / b.h - 0.5) * (b.h / 2.0), ..c });
        }
        _ => {}
    }

    if d == Unstash {
        return input.unstash;
    }
    let w = input.window?;
    if let Some(edge) = Edge::of(d) {
        return Some(edge.shown(&w, &b));
    }
    Some(match d {
        d if d.is_move() => shift(d, input.base.unwrap_or(w), input.step),
        d if d.is_incremental() && input.fixed_size => w,
        d if d.is_incremental() => resize(d, input.base.unwrap_or(w), &b, input.step),
        Undo => input.undo.unwrap_or(w),
        InitialFrame => input.initial.unwrap_or(w),
        MaximizeHeight => Rect::new(w.x - input.gap / 2.0, b.y, w.w + input.gap, b.h),
        MaximizeWidth => Rect::new(b.x, w.y - input.gap / 2.0, b.w, w.h + input.gap),
        FillAvailableSpace => fill_available(&w, &b, input.others),
        _ => return None,
    })
}

/// Applies the gap between windows, and keeps windows that can't be resized at their own size.
pub fn finish(action: &Action, raw: Rect, input: &Input) -> Rect {
    let d = action.direction;
    if matches!(d, Undo | InitialFrame | Unstash) || d.stashes() {
        return raw;
    }
    if let (true, Some(w)) = (input.fixed_size, input.window) {
        return if d.is_move() { raw } else { w.centered_in(&raw).push_inside(&input.bounds) };
    }
    if d.is_incremental() || matches!(d, Center | RaisedCenter) {
        return raw;
    }

    let b = input.bounds;
    let r = raw.intersection(&b);
    if r.area() <= 0.0 {
        return raw;
    }
    let side = |a: f64, b: f64| if (a - b).abs() > 1.0 { input.gap / 2.0 } else { 0.0 };
    r.inset(side(r.x, b.x), side(r.y, b.y), side(r.right(), b.right()), side(r.bottom(), b.bottom()))
}

fn custom(action: &Action, b: &Rect) -> Rect {
    let c = action.custom.unwrap_or_default();
    let w = b.w * c.width.clamp(1.0, 100.0) / 100.0;
    let h = b.h * c.height.clamp(1.0, 100.0) / 100.0;
    let (cx, cy) = b.center();
    let x = match c.anchor {
        Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => b.x,
        Anchor::TopRight | Anchor::Right | Anchor::BottomRight => b.right() - w,
        _ => cx - w / 2.0,
    };
    let y = match c.anchor {
        Anchor::TopLeft | Anchor::Top | Anchor::TopRight => b.y,
        Anchor::BottomLeft | Anchor::Bottom | Anchor::BottomRight => b.bottom() - h,
        _ => cy - h / 2.0,
    };
    Rect::new(x, y, w, h)
}

fn shift(d: Direction, r: Rect, step: f64) -> Rect {
    match d {
        MoveUp => Rect { y: r.y - step, ..r },
        MoveDown => Rect { y: r.y + step, ..r },
        MoveLeft => Rect { x: r.x - step, ..r },
        _ => Rect { x: r.x + step, ..r },
    }
}

fn resize(d: Direction, r: Rect, b: &Rect, step: f64) -> Rect {
    let (left, top, right, bottom) = match d {
        // Edges that touch the screen stay there, so a snapped window stays snapped
        Larger | Smaller => {
            let free = (
                (r.x - b.x).abs() > 1.0,
                (r.y - b.y).abs() > 1.0,
                (r.right() - b.right()).abs() > 1.0,
                (r.bottom() - b.bottom()).abs() > 1.0,
            );
            if free == (false, false, false, false) { (true, true, true, true) } else { free }
        }
        _ => (
            matches!(d, GrowLeft | ShrinkLeft),
            matches!(d, GrowTop | ShrinkTop),
            matches!(d, GrowRight | ShrinkRight),
            matches!(d, GrowBottom | ShrinkBottom),
        ),
    };
    let grows = matches!(d, Larger | GrowTop | GrowBottom | GrowLeft | GrowRight);
    let by = |edge: bool| match (edge, grows) {
        (false, _) => 0.0,
        (true, true) => -step,
        (true, false) => step,
    };
    let mut result = r.inset(by(left), by(top), by(right), by(bottom));

    if grows {
        let inside = result.intersection(b);
        return if inside.area() > 0.0 { inside } else { r };
    }
    // Stop at the smallest size instead of turning inside out
    if result.w < MINIMUM_SIZE.min(r.w) {
        (result.x, result.w) = (r.x, r.w);
    }
    if result.h < MINIMUM_SIZE.min(r.h) {
        (result.y, result.h) = (r.y, r.h);
    }
    result
}

/// The biggest area around the window that doesn't cover any window it isn't already covering.
fn fill_available(w: &Rect, b: &Rect, others: &[Rect]) -> Rect {
    let blocks: Vec<Rect> =
        others.iter().filter(|o| !o.intersects(w)).map(|o| o.intersection(b)).filter(|o| o.area() > 0.0).collect();

    let (mut min_x, mut min_y, mut max_x, mut max_y) = (b.x, b.y, b.right(), b.bottom());
    for o in &blocks {
        if o.right() <= w.x {
            min_x = min_x.max(o.right());
        }
        if o.bottom() <= w.y {
            min_y = min_y.max(o.bottom());
        }
        if o.x >= w.right() {
            max_x = max_x.min(o.x);
        }
        if o.y >= w.bottom() {
            max_y = max_y.min(o.y);
        }
    }

    let spans = |near: f64, far: f64, start: f64, end: f64, edge0: f64, edge1: f64| {
        [(near, far), (start, far), (near, end), (start, edge1), (edge0, end), (edge0, edge1)]
    };
    let mut best = *w;
    let mut best_area = 0.0;
    for (x0, x1) in spans(min_x, max_x, w.x, w.right(), b.x, b.right()) {
        for (y0, y1) in spans(min_y, max_y, w.y, w.bottom(), b.y, b.bottom()) {
            let r = Rect::from_edges(x0, y0, x1, y1);
            if r.w > 0.0 && r.h > 0.0 && r.area() > best_area && !blocks.iter().any(|o| o.intersects(&r)) {
                (best, best_area) = (r, r.area());
            }
        }
    }
    best
}
