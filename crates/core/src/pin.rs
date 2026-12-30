//! Windows that stay in front of all others.

use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::session::WindowId;
use crate::settings;

/// How often in a row a window is put on top again that something else takes down.
const PATIENCE: u32 = 5;
/// In milliseconds. After a longer time it starts over, for example when a video leaves the full screen now and then.
const IN_A_ROW: u64 = 1500;

/// A window that LoopWin keeps on top, as the file knows it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pinned {
    pub id: WindowId,
    /// Windows uses the numbers of closed windows again.
    pub process: u32,
    /// It was on top before, so it stays there afterwards.
    #[serde(default)]
    pub stays_on_top: bool,
    /// How it was before LoopWin let something show through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Own>,
}

/// What an app itself set about how much shows through its window, in the words of Windows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
    /// Without this, Windows ignores the others.
    pub layered: bool,
    pub alpha: u8,
    pub color_key: u32,
    pub flags: u32,
}

/// In percent. A window that is even harder to see would only get lost.
pub const LEAST_OPACITY: u8 = 20;
const OPACITY_STEP: u8 = 10;

/// The opacity one step further.
pub fn next_opacity(now: u8, more_transparent: bool) -> u8 {
    let next = if more_transparent { now.saturating_sub(OPACITY_STEP) } else { now.saturating_add(OPACITY_STEP) };
    next.clamp(LEAST_OPACITY, 100)
}

/// What Windows has to use for an opacity in percent, for a window that may let something through by itself.
pub fn alpha(own: u8, opacity: u8) -> u8 {
    ((u32::from(own) * u32::from(opacity) + 50) / 100) as u8
}

/// The windows to take down again if LoopWin crashes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub windows: Vec<Pinned>,
}

impl File {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        settings::write_file(path, &serde_json::to_string_pretty(self)?)
    }
}

/// Counts how often a window doesn't stay on top. Some apps turn that off themselves, and then it is their choice.
#[derive(Clone, Copy, Debug, Default)]
pub struct Losses {
    count: u32,
    last: u64,
}

impl Losses {
    /// Returns whether to put the window on top again. Times are in milliseconds.
    pub fn again(&mut self, now: u64) -> bool {
        self.count = if now.saturating_sub(self.last) > IN_A_ROW { 1 } else { self.count + 1 };
        self.last = now;
        self.count <= PATIENCE
    }
}

/// What a border goes around. It is right outside the window, but along an edge of the screen nobody would see it there,
/// so on that side it moves in.
pub fn inside_border(window: &Rect, area: &Rect, border: f64) -> Rect {
    // One that reaches far past the edge has no side there
    let missing = |room: f64| if room > -2.0 { (border - room).max(0.0) } else { 0.0 };
    window.inset(
        missing(window.x - area.x),
        missing(window.y - area.y),
        missing(area.right() - window.right()),
        missing(area.bottom() - window.bottom()),
    )
}
