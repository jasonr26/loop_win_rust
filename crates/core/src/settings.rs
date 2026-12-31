use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::action::{Action, Direction::*};
use crate::keys::Chord;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    UnderPointer,
    Focused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Animation {
    Fluid,
    Relaxed,
    Snappy,
    Brisk,
    Instant,
}

impl Animation {
    pub const ALL: [Animation; 5] =
        [Animation::Fluid, Animation::Relaxed, Animation::Snappy, Animation::Brisk, Animation::Instant];

    /// How long the preview takes, in milliseconds, and its easing curve as cubic Bézier control points.
    pub fn preview(self) -> (f64, [f64; 4]) {
        match self {
            Animation::Fluid => (325.0, [0.0, 0.26, 0.45, 1.0]),
            Animation::Relaxed => (300.0, [0.15, 0.8, 0.46, 1.0]),
            Animation::Snappy => (250.0, [0.22, 1.0, 0.47, 1.0]),
            Animation::Brisk => (150.0, [0.25, 1.0, 0.48, 1.0]),
            Animation::Instant => (0.0, [0.0, 0.0, 1.0, 1.0]),
        }
    }

    /// How long a window takes to glide into place, in milliseconds. Windows are larger, so a little longer.
    pub fn glide(self) -> f64 {
        self.preview().0 * 1.2
    }
}

/// Where the color of the ring and the preview comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentSource {
    System,
    Wallpaper,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keybind {
    pub keys: String,
    pub action: Action,
}

/// Everything a person can change, stored as readable JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub click_trigger: String,
    pub click_target: Target,
    pub hold_trigger: String,
    pub hold_target: Target,
    /// Whether the ring opens with the second of two quick presses.
    pub click_twice: bool,
    pub hold_twice: bool,
    /// Whether a mouse button still does its normal job when it is pressed quickly. Only for buttons that Windows sees.
    pub click_keeps_job: bool,
    pub hold_keeps_job: bool,
    /// How long such a button is held before the ring opens.
    pub button_hold_ms: u64,
    /// Keeps the ring from flashing when the hold trigger is used for something else.
    pub hold_menu_delay_ms: u64,

    pub move_to_pointer_screen: bool,
    pub focus_after_move: bool,
    pub ignore_fullscreen: bool,
    pub shift_reverses_cycles: bool,
    pub restart_cycles: bool,
    /// Moves windows smoothly instead of all at once, as fast as the preview.
    pub glide: bool,
    /// Snaps a window that is dragged to a screen edge. Off at first, since Windows does this too.
    pub drag_to_snap: bool,
    /// Leaves the snapping of Windows on while LoopWin does the same.
    pub windows_snaps_too: bool,
    /// Gives a snapped window its old size back when it is dragged away.
    pub restore_on_drag: bool,
    /// How much of a stashed window can be seen, at 100% scale.
    pub stash_strip: f64,
    /// How wide the border around the strip is. Without one, a shadow still shows where the strip is.
    pub stash_border: f64,
    /// Tells settings that were offered the keys for the stash from older ones.
    pub has_stash_keys: bool,
    /// Whether a stashed window that slides out is ready to type in.
    pub stash_focus: bool,
    /// Stashes at the outer edge of all screens instead of the edge of the screen a window is on.
    pub stash_outer_edge: bool,
    /// Brings stashed windows back to where they were, instead of to the place where they slide out.
    pub stash_returns_home: bool,
    /// How wide the border around a pinned window is, at 100% scale. 0 shows none.
    pub pin_border: f64,
    /// How transparent a pinned window can get, in percent. One that can't be seen at all would be lost.
    pub pin_transparency: f64,
    /// How much one press of a key changes that, in percent.
    pub transparency_step: f64,
    /// Blurs what is behind a transparent window.
    pub pin_frosted: bool,
    /// How much of a color that glass has, in percent. 0 only blurs.
    pub frost_density: f64,
    /// Shows a transparent window solid while it is in use or under the pointer.
    pub pin_solid_in_use: bool,
    /// The same as `has_stash_keys`, for the key that pins.
    pub has_pin_key: bool,
    /// And for those that change how much shows through a pinned window.
    pub has_opacity_keys: bool,
    pub step_size: f64,
    pub window_gap: f64,
    pub screen_gap: f64,
    /// File names such as `game.exe`.
    pub excluded_apps: Vec<String>,

    pub show_menu: bool,
    pub menu_corner_radius: f64,
    pub menu_thickness: f64,
    pub show_preview: bool,
    pub preview_padding: f64,
    pub preview_corner_radius: f64,
    pub preview_border: f64,
    pub preview_fill: f64,
    pub animation: Animation,
    /// Shows a blurred picture of what is behind the ring and the preview.
    pub glass: bool,
    pub accent_source: AccentSource,
    pub accent: [u8; 3],
    pub use_gradient: bool,
    pub gradient: [u8; 3],

    /// Eight directions clockwise from the top, then the middle.
    pub menu_actions: Vec<Action>,
    pub keybinds: Vec<Keybind>,
    /// Keys that place the window in use without opening the ring.
    pub shortcuts: Vec<Keybind>,

    /// Asks GitHub for a newer version now and then.
    pub check_updates: bool,
    /// Such as `zh-Hans`. Nothing means the language of Windows.
    pub language: String,
}

/// The sides of the ring, as the language files call them.
pub const SLOTS: [&str; 9] =
    ["up", "up-right", "right", "down-right", "down", "down-left", "left", "up-left", "middle"];

pub fn default_menu_actions() -> Vec<Action> {
    vec![
        Action::cycle(&[TopHalf, TopThird, TopTwoThirds]),
        TopRightQuarter.into(),
        Action::cycle(&[RightHalf, RightThird, RightTwoThirds]),
        BottomRightQuarter.into(),
        Action::cycle(&[BottomHalf, BottomThird, BottomTwoThirds]),
        BottomLeftQuarter.into(),
        Action::cycle(&[LeftHalf, LeftThird, LeftTwoThirds]),
        TopLeftQuarter.into(),
        Action::cycle(&[Maximize, RaisedCenter]),
    ]
}

pub fn default_keybinds() -> Vec<Keybind> {
    let bind = |keys: &str, action: Action| Keybind { keys: keys.into(), action };
    let slots = default_menu_actions();
    vec![
        bind("Space", Maximize.into()),
        bind("Enter", Center.into()),
        bind("Up", slots[0].clone()),
        bind("Right", slots[2].clone()),
        bind("Down", slots[4].clone()),
        bind("Left", slots[6].clone()),
        bind("Up + Right", TopRightQuarter.into()),
        bind("Down + Right", BottomRightQuarter.into()),
        bind("Down + Left", BottomLeftQuarter.into()),
        bind("Up + Left", TopLeftQuarter.into()),
        bind("Z", Undo.into()),
    ]
    .into_iter()
    .chain(stash_keybinds())
    .chain([pin_keybind()])
    .chain(opacity_keybinds())
    .collect()
}

/// Under the left hand, in the same shape as the arrow keys.
fn stash_keybinds() -> [Keybind; 5] {
    [("A", StashLeft), ("D", StashRight), ("S", StashBottom), ("W", Unstash), ("Shift + W", UnstashAll)]
        .map(|(keys, direction)| Keybind { keys: keys.into(), action: direction.into() })
}

fn pin_keybind() -> Keybind {
    Keybind { keys: "T".into(), action: Pin.into() }
}

fn opacity_keybinds() -> [Keybind; 2] {
    [("-", MoreTransparent), ("=", LessTransparent)]
        .map(|(keys, direction)| Keybind { keys: keys.into(), action: direction.into() })
}

/// Settings that go back to their defaults together. Each page has one, and the triggers, which are on several pages,
/// have their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Triggers,
    Snap,
    Stash,
    Pin,
    Drag,
    General,
    Appearance,
    Keyboard,
}

impl Part {
    pub const ALL: [Part; 8] = [
        Part::Triggers,
        Part::Snap,
        Part::Stash,
        Part::Pin,
        Part::Drag,
        Part::General,
        Part::Appearance,
        Part::Keyboard,
    ];
}

/// Offered on the page for keyboard shortcuts. Not there from the start, since other apps may use the same keys.
pub fn suggested_shortcuts() -> Vec<Keybind> {
    let same_with_more_keys = |k: &Keybind| Keybind { keys: format!("Ctrl + Alt + {}", k.keys), ..k.clone() };
    default_keybinds()
        .iter()
        .filter(|k| !k.keys.contains('+') && !stash_keybinds().contains(k))
        .filter(|k| **k != pin_keybind() && !opacity_keybinds().contains(k))
        .map(same_with_more_keys)
        .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            click_trigger: String::new(),
            click_target: Target::UnderPointer,
            hold_trigger: "Right Ctrl".into(),
            hold_target: Target::Focused,
            click_twice: false,
            hold_twice: false,
            click_keeps_job: true,
            hold_keeps_job: true,
            button_hold_ms: 250,
            hold_menu_delay_ms: 150,
            move_to_pointer_screen: true,
            focus_after_move: true,
            ignore_fullscreen: true,
            shift_reverses_cycles: true,
            restart_cycles: false,
            glide: true,
            drag_to_snap: false,
            windows_snaps_too: false,
            restore_on_drag: true,
            stash_strip: 20.0,
            stash_border: 3.0,
            has_stash_keys: true,
            stash_focus: true,
            stash_outer_edge: false,
            stash_returns_home: false,
            pin_border: 3.0,
            pin_transparency: 80.0,
            transparency_step: 5.0,
            pin_frosted: true,
            frost_density: 0.0,
            pin_solid_in_use: false,
            has_pin_key: true,
            has_opacity_keys: true,
            step_size: 20.0,
            window_gap: 0.0,
            screen_gap: 0.0,
            excluded_apps: Vec::new(),
            show_menu: true,
            menu_corner_radius: 50.0,
            menu_thickness: 22.0,
            show_preview: true,
            preview_padding: 10.0,
            preview_corner_radius: 10.0,
            preview_border: 4.0,
            preview_fill: 0.15,
            animation: Animation::Snappy,
            glass: true,
            accent_source: AccentSource::System,
            accent: [0x14, 0xB8, 0xA6],
            use_gradient: true,
            gradient: [0x3B, 0x82, 0xF6],
            menu_actions: default_menu_actions(),
            keybinds: default_keybinds(),
            shortcuts: Vec::new(),
            check_updates: true,
            language: String::new(),
        }
    }
}

impl Settings {
    /// Repairs values from a file that was edited by hand, so nothing later has to check them.
    fn normalize(&mut self) {
        let defaults = default_menu_actions();
        self.menu_actions.truncate(defaults.len());
        self.menu_actions.extend_from_slice(&defaults[self.menu_actions.len()..]);
        self.excluded_apps.retain(|a| !a.trim().is_empty());
        self.hold_menu_delay_ms = self.hold_menu_delay_ms.min(2000);
        self.button_hold_ms = self.button_hold_ms.clamp(50, 1000);
        self.step_size = self.step_size.clamp(1.0, 500.0);
        self.stash_strip = self.stash_strip.clamp(1.0, 60.0);
        self.stash_border = self.stash_border.clamp(0.0, 10.0);
        self.pin_border = self.pin_border.clamp(0.0, 10.0);
        self.pin_transparency = self.pin_transparency.clamp(10.0, 90.0);
        self.frost_density = self.frost_density.clamp(0.0, 90.0);
        self.transparency_step = self.transparency_step.clamp(1.0, 50.0);
        self.window_gap = self.window_gap.clamp(0.0, 200.0);
        self.screen_gap = self.screen_gap.clamp(0.0, 200.0);
        self.menu_thickness = self.menu_thickness.clamp(5.0, 35.0);
        self.menu_corner_radius = self.menu_corner_radius.clamp(0.0, 50.0);
        self.preview_padding = self.preview_padding.clamp(0.0, 50.0);
        self.preview_corner_radius = self.preview_corner_radius.clamp(0.0, 50.0);
        self.preview_border = self.preview_border.clamp(0.0, 20.0);
        self.preview_fill = self.preview_fill.clamp(0.0, 1.0);
    }

    /// Takes over one part of other settings.
    pub fn copy(&mut self, part: Part, from: &Settings) {
        macro_rules! copy {
            ($($field:ident)*) => {{ $(self.$field = from.$field.clone();)* }};
        }
        match part {
            Part::Triggers => copy!(
                click_trigger click_target click_twice click_keeps_job
                hold_trigger hold_target hold_twice hold_keeps_job hold_menu_delay_ms button_hold_ms
            ),
            Part::Snap => copy!(
                menu_actions move_to_pointer_screen focus_after_move restart_cycles
                show_menu menu_thickness menu_corner_radius
            ),
            Part::Stash => copy!(stash_strip stash_border stash_focus stash_outer_edge stash_returns_home),
            Part::Pin => {
                copy!(pin_border pin_transparency transparency_step pin_frosted frost_density pin_solid_in_use)
            }
            Part::Drag => copy!(drag_to_snap windows_snaps_too restore_on_drag),
            Part::General => copy!(language ignore_fullscreen excluded_apps),
            Part::Appearance => copy!(
                accent_source accent use_gradient gradient glass
                show_preview preview_padding preview_corner_radius preview_border preview_fill
                window_gap screen_gap animation glide
            ),
            Part::Keyboard => {
                copy!(shift_reverses_cycles step_size keybinds shortcuts has_stash_keys has_pin_key has_opacity_keys)
            }
        }
    }

    pub fn is_same(&self, part: Part, other: &Settings) -> bool {
        let mut copy = self.clone();
        copy.copy(part, other);
        copy == *self
    }

    /// Whether the hold trigger is a mouse button that is held back for a while, to see if it is meant for the ring.
    pub fn hold_waits(&self) -> bool {
        self.hold_keeps_job && !self.hold_twice && Chord::parse(&self.hold_trigger).has_mouse_button()
    }

    pub fn from_json(json: &str) -> serde_json::Result<Self> {
        let mut json: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}'))?;
        // Version 0.1 had a switch instead of three sources, and no blend unless asked for
        if let Some(uses_system) = json.get("use_system_accent").and_then(|v| v.as_bool())
            && json.get("accent_source").is_none()
        {
            json["accent_source"] = if uses_system { "System" } else { "Custom" }.into();
            if uses_system {
                json["use_gradient"] = true.into();
            }
        }
        // Version 0.7 had it under another name, with 150 as the default, which turned out to be too short
        if let Some(ms) = json.get("button_wait_ms").and_then(|v| v.as_u64())
            && ms != 150
            && json.get("button_hold_ms").is_none()
        {
            json["button_hold_ms"] = ms.into();
        }
        let is_older_than = |mark: &str| json.get("keybinds").is_some() && json.get(mark).is_none();
        let mut new_keys = Vec::new();
        if is_older_than("has_stash_keys") {
            new_keys.extend(stash_keybinds());
        }
        if is_older_than("has_pin_key") {
            new_keys.push(pin_keybind());
        }
        if is_older_than("has_opacity_keys") {
            new_keys.extend(opacity_keybinds());
        }
        let mut s: Settings = serde_json::from_value(json)?;
        s.normalize();
        // The keys that came with a newer version, unless they do something else already
        new_keys.retain(|new| !s.keybinds.iter().any(|k| k.keys == new.keys || k.action == new.action));
        s.keybinds.extend(new_keys);
        Ok(s)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("settings are always valid JSON")
    }

    /// Loads settings. A file that can't be read is kept under another name instead of being lost.
    pub fn load(path: &Path) -> Self {
        let Ok(json) = fs::read_to_string(path) else { return Self::default() };
        Self::from_json(&json).unwrap_or_else(|_| {
            let _ = fs::copy(path, path.with_extension("broken.json"));
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_file(path, &self.to_json())
    }
}

/// Writes on the side first, so a crash can't leave half a file.
pub(crate) fn write_file(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text)?;
    fs::rename(temporary, path)
}
