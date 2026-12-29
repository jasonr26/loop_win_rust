//! How the menu and the preview move. The settings window plays the same motion in its demo.

use std::time::Instant;

use loopwin_core::geometry::Rect;
use loopwin_core::settings::Animation;

use crate::paint::Icon;

/// What should be shown. Everything moves there smoothly.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub menu: bool,
    /// Where the menu opened.
    pub origin: (i32, i32),
    pub scale: f64,
    /// Degrees clockwise from up, or `None` to light the whole ring.
    pub angle: Option<f64>,
    pub lit: bool,
    pub icon: Icon,
    pub preview: Option<Rect>,
}

const FADE_IN_MS: f64 = 110.0;
const FADE_OUT_MS: f64 = 130.0;
/// The ring settles into place from a little larger.
const OPENING_SCALE: f64 = 1.22;

pub struct Motion {
    pub look: Look,
    pub ring_alpha: f64,
    pub ring_scale: f64,
    pub angle: f64,
    pub half_width: f64,
    pub icon: Icon,
    pub preview_alpha: f64,
    pub preview: Rect,
    animation: Animation,
    moving: Option<Move>,
    last_tick: Instant,
}

struct Move {
    from: Rect,
    to: Rect,
    started: Instant,
}

impl Motion {
    pub fn new() -> Self {
        Self {
            look: Look {
                menu: false,
                origin: (0, 0),
                scale: 1.0,
                angle: None,
                lit: false,
                icon: Icon::None,
                preview: None,
            },
            ring_alpha: 0.0,
            ring_scale: 1.0,
            angle: 0.0,
            half_width: 0.0,
            icon: Icon::None,
            preview_alpha: 0.0,
            preview: Rect::default(),
            animation: Animation::Snappy,
            moving: None,
            last_tick: Instant::now(),
        }
    }

    /// Starts over for a newly opened menu.
    pub fn begin(&mut self, animation: Animation) {
        *self = Self { animation, ring_scale: OPENING_SCALE, ..Self::new() };
    }

    pub fn show(&mut self, look: Look) {
        if !self.is_active() {
            self.last_tick = Instant::now();
        }
        if let Some(to) = look.preview
            && self.moving.as_ref().map(|m| m.to) != Some(to)
        {
            // Grows out of its own middle at first, and later moves over from the last place
            let from = if self.preview_alpha > 0.0 { self.preview } else { shrunk(&to, 0.8) };
            self.moving = Some(Move { from, to, started: Instant::now() });
        }
        if let (true, Some(angle)) = (self.half_width == 0.0, look.angle) {
            self.angle = angle;
        }
        self.look = look;
    }

    pub fn hide(&mut self) {
        let look = Look { menu: false, preview: None, ..self.look.clone() };
        self.show(look);
    }

    fn target_half_width(&self) -> f64 {
        match (self.look.lit, self.look.angle) {
            (false, _) => 0.0,
            (true, Some(_)) => 22.5,
            (true, None) => 180.0,
        }
    }

    fn target_scale(&self) -> f64 {
        if self.look.menu && self.look.lit && self.look.angle.is_none() { 0.87 } else { 1.0 }
    }

    pub fn is_active(&self) -> bool {
        let settled = self.ring_alpha == f64::from(u8::from(self.look.menu))
            && self.preview_alpha == f64::from(u8::from(self.look.preview.is_some()))
            && self.half_width == self.target_half_width()
            && self.look.angle.is_none_or(|a| a == self.angle)
            && self.ring_scale == self.target_scale()
            && self.look.preview.is_none_or(|p| p == self.preview)
            && self.icon == self.look.icon;
        !settled
    }

    /// Goes on by the time that passed since the last call.
    pub fn tick(&mut self) {
        let elapsed = self.last_tick.elapsed().as_secs_f64() * 1000.0;
        self.last_tick = Instant::now();
        let (duration, curve) = self.animation.preview();
        let instant = duration == 0.0;

        let fade = |alpha: f64, visible: bool| match (visible, instant) {
            (true, false) => (alpha + elapsed / FADE_IN_MS).min(1.0),
            (false, false) => (alpha - elapsed / FADE_OUT_MS).max(0.0),
            (_, true) => f64::from(u8::from(visible)),
        };
        // Covers a fixed share of what is left every millisecond, then snaps into place
        let share = if instant { 1.0 } else { 1.0 - (-elapsed * 6.0 / duration).exp() };
        let approach = |from: f64, to: f64, close: f64| {
            let next = from + (to - from) * share;
            if (to - next).abs() < close { to } else { next }
        };

        self.ring_alpha = fade(self.ring_alpha, self.look.menu);
        self.preview_alpha = fade(self.preview_alpha, self.look.preview.is_some());
        self.half_width = approach(self.half_width, self.target_half_width(), 0.3);
        self.ring_scale = approach(self.ring_scale, self.target_scale(), 0.003);
        if let Some(to) = self.look.angle {
            let turn = (to - self.angle + 540.0).rem_euclid(360.0) - 180.0;
            self.angle = approach(to - turn, to, 0.3);
        }
        self.icon = match (self.icon, self.look.icon) {
            // The little window inside the little screen changes shape too
            (Icon::Frame { x, y, w, h }, Icon::Frame { x: tx, y: ty, w: tw, h: th }) => Icon::Frame {
                x: approach(x, tx, 0.004),
                y: approach(y, ty, 0.004),
                w: approach(w, tw, 0.004),
                h: approach(h, th, 0.004),
            },
            (_, to) => to,
        };

        if let Some(m) = &self.moving {
            let t = if instant { 1.0 } else { m.started.elapsed().as_secs_f64() * 1000.0 / duration };
            self.preview = if t >= 1.0 { m.to } else { between(&m.from, &m.to, ease(t, curve)) };
        }
        if self.preview_alpha == 0.0 {
            self.moving = None;
        }
    }
}

fn shrunk(r: &Rect, by: f64) -> Rect {
    let (dx, dy) = (r.w * (1.0 - by) / 2.0, r.h * (1.0 - by) / 2.0);
    r.inset(dx, dy, dx, dy)
}

pub fn between(a: &Rect, b: &Rect, t: f64) -> Rect {
    let mix = |a: f64, b: f64| a + (b - a) * t;
    Rect::new(mix(a.x, b.x), mix(a.y, b.y), mix(a.w, b.w), mix(a.h, b.h))
}

/// A CSS-style cubic Bézier easing curve.
pub fn ease(x: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
    let curve = |a: f64, b: f64, t: f64| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let middle = (low + high) / 2.0;
        if curve(x1, x2, middle) < x { low = middle } else { high = middle }
    }
    curve(y1, y2, (low + high) / 2.0)
}
