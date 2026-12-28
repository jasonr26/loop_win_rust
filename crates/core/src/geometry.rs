/// A rectangle in physical screen pixels, with `y` growing downwards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub const fn from_edges(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self { x: left, y: top, w: right - left, h: bottom - top }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn area(&self) -> f64 {
        self.w * self.h
    }

    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }

    /// The shared part, or an empty rectangle.
    pub fn intersection(&self, o: &Rect) -> Rect {
        if !self.intersects(o) {
            return Rect::default();
        }
        Rect::from_edges(self.x.max(o.x), self.y.max(o.y), self.right().min(o.right()), self.bottom().min(o.bottom()))
    }

    pub fn inset(&self, left: f64, top: f64, right: f64, bottom: f64) -> Rect {
        Rect::from_edges(self.x + left, self.y + top, self.right() - right, self.bottom() - bottom)
    }

    /// Moves the rectangle to fit inside `bounds`. If it is too big, its top left corner stays visible.
    pub fn push_inside(&self, bounds: &Rect) -> Rect {
        Rect {
            x: self.x.min(bounds.right() - self.w).max(bounds.x),
            y: self.y.min(bounds.bottom() - self.h).max(bounds.y),
            ..*self
        }
    }

    pub fn centered_in(&self, o: &Rect) -> Rect {
        let (cx, cy) = o.center();
        Rect { x: cx - self.w / 2.0, y: cy - self.h / 2.0, ..*self }
    }

    /// The same relative place in another area.
    pub fn map_to(&self, from: &Rect, to: &Rect) -> Rect {
        Rect {
            x: to.x + (self.x - from.x) / from.w * to.w,
            y: to.y + (self.y - from.y) / from.h * to.h,
            w: self.w / from.w * to.w,
            h: self.h / from.h * to.h,
        }
    }

    pub fn is_close_to(&self, o: &Rect, tolerance: f64) -> bool {
        (self.x - o.x).abs() <= tolerance
            && (self.y - o.y).abs() <= tolerance
            && (self.right() - o.right()).abs() <= tolerance
            && (self.bottom() - o.bottom()).abs() <= tolerance
    }
}

/// A display.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: isize,
    pub bounds: Rect,
    /// The part not covered by the taskbar.
    pub work_area: Rect,
    /// 1.0 at 96 DPI.
    pub scale: f64,
}
