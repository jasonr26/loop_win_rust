//! Keys and mouse buttons, and combinations of them.

use std::collections::BTreeSet;
use std::fmt;

/// A key or mouse button.
///
/// Codes below 0x100 are Windows virtual key codes, which cover the ordinary mouse buttons too.
/// Codes from [`Key::LOGITECH`] up are buttons that Windows never hears about, read from the mouse itself.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(pub u32);

impl Key {
    pub const LEFT_BUTTON: Key = Key(0x01);
    pub const RIGHT_BUTTON: Key = Key(0x02);
    pub const MIDDLE_BUTTON: Key = Key(0x04);
    pub const BACK_BUTTON: Key = Key(0x05);
    pub const FORWARD_BUTTON: Key = Key(0x06);
    pub const ENTER: Key = Key(0x0D);
    pub const SHIFT: Key = Key(0x10);
    pub const CTRL: Key = Key(0x11);
    pub const ALT: Key = Key(0x12);
    pub const ESCAPE: Key = Key(0x1B);
    pub const SPACE: Key = Key(0x20);
    pub const LEFT: Key = Key(0x25);
    pub const UP: Key = Key(0x26);
    pub const RIGHT: Key = Key(0x27);
    pub const DOWN: Key = Key(0x28);
    pub const WIN: Key = Key(0x5B);
    pub const RIGHT_WIN: Key = Key(0x5C);
    pub const F13: Key = Key(0x7C);
    pub const LEFT_SHIFT: Key = Key(0xA0);
    pub const RIGHT_SHIFT: Key = Key(0xA1);
    pub const LEFT_CTRL: Key = Key(0xA2);
    pub const RIGHT_CTRL: Key = Key(0xA3);
    pub const LEFT_ALT: Key = Key(0xA4);
    pub const RIGHT_ALT: Key = Key(0xA5);

    const LOGITECH: u32 = 0x1_0000;

    /// A button of a Logitech device, by its HID++ control id.
    pub const fn logitech(control: u16) -> Key {
        Key(Self::LOGITECH | control as u32)
    }

    pub fn logitech_control(self) -> Option<u16> {
        (self.0 & !0xFFFF == Self::LOGITECH).then_some(self.0 as u16)
    }

    pub fn is_mouse_button(self) -> bool {
        matches!(self.0, 0x01 | 0x02 | 0x04 | 0x05 | 0x06)
    }

    pub fn is_modifier(self) -> bool {
        matches!(self.0, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
    }

    /// Drops the side of a modifier, so left and right Ctrl are both Ctrl.
    pub fn without_side(self) -> Key {
        match self {
            Key::LEFT_SHIFT | Key::RIGHT_SHIFT => Key::SHIFT,
            Key::LEFT_CTRL | Key::RIGHT_CTRL => Key::CTRL,
            Key::LEFT_ALT | Key::RIGHT_ALT => Key::ALT,
            Key::RIGHT_WIN => Key::WIN,
            k => k,
        }
    }

    /// The same sign on the main part of the keyboard.
    pub fn off_the_number_pad(self) -> Key {
        match self.0 {
            0x6B => Key(0xBB),
            0x6D => Key(0xBD),
            _ => self,
        }
    }

    pub fn parse(name: &str) -> Option<Key> {
        let name = name.trim();
        if let Some((code, _)) = NAMES.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) {
            return Some(Key(*code));
        }
        if let Some((control, _)) = LOGITECH_NAMES.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) {
            return Some(Key::logitech(*control));
        }
        let lower = name.to_ascii_lowercase();
        if let Some(hex) = lower.strip_prefix("logitech button ") {
            return u16::from_str_radix(hex, 16).ok().map(Key::logitech);
        }
        if let Some(n) = lower.strip_prefix("num ").and_then(|n| n.parse::<u32>().ok()) {
            return (n <= 9).then_some(Key(0x60 + n));
        }
        if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
            return (1..=24).contains(&n).then_some(Key(0x6F + n));
        }
        if let Some(n) = lower.strip_prefix("key ").and_then(|n| n.parse::<u32>().ok()) {
            return (1..256).contains(&n).then_some(Key(n));
        }
        match lower.as_bytes() {
            [c] if c.is_ascii_alphanumeric() => Some(Key(c.to_ascii_uppercase() as u32)),
            _ => None,
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(control) = self.logitech_control() {
            return match LOGITECH_NAMES.iter().find(|(c, _)| *c == control) {
                Some((_, name)) => f.write_str(name),
                None => write!(f, "Logitech button {control:04X}"),
            };
        }
        if let Some((_, name)) = NAMES.iter().find(|(c, _)| *c == self.0) {
            return f.write_str(name);
        }
        match self.0 {
            c @ (0x30..=0x39 | 0x41..=0x5A) => write!(f, "{}", c as u8 as char),
            c @ 0x60..=0x69 => write!(f, "Num {}", c - 0x60),
            c @ 0x70..=0x87 => write!(f, "F{}", c - 0x6F),
            c => write!(f, "Key {c}"),
        }
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

const NAMES: &[(u32, &str)] = &[
    (0x01, "Left mouse button"),
    (0x02, "Right mouse button"),
    (0x04, "Middle mouse button"),
    (0x05, "Back mouse button"),
    (0x06, "Forward mouse button"),
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x10, "Shift"),
    (0x11, "Ctrl"),
    (0x12, "Alt"),
    (0x13, "Pause"),
    (0x14, "Caps Lock"),
    (0x1B, "Esc"),
    (0x20, "Space"),
    (0x21, "Page Up"),
    (0x22, "Page Down"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2C, "Print Screen"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x5B, "Win"),
    (0x5C, "Right Win"),
    (0x5D, "Menu"),
    (0x6A, "Num Times"),
    (0x6B, "Num Plus"),
    (0x6D, "Num Minus"),
    (0x6E, "Num Dot"),
    (0x6F, "Num Slash"),
    (0x90, "Num Lock"),
    (0x91, "Scroll Lock"),
    (0xA0, "Left Shift"),
    (0xA1, "Right Shift"),
    (0xA2, "Left Ctrl"),
    (0xA3, "Right Ctrl"),
    (0xA4, "Left Alt"),
    (0xA5, "Right Alt"),
    (0xA6, "Browser Back"),
    (0xA7, "Browser Forward"),
    (0xAD, "Mute"),
    (0xAE, "Volume Down"),
    (0xAF, "Volume Up"),
    (0xB0, "Next Track"),
    (0xB1, "Previous Track"),
    (0xB2, "Stop"),
    (0xB3, "Play"),
    (0xBA, ";"),
    (0xBB, "="),
    (0xBC, ","),
    (0xBD, "-"),
    (0xBE, "."),
    (0xBF, "/"),
    (0xC0, "`"),
    (0xDB, "["),
    (0xDC, "\\"),
    (0xDD, "]"),
    (0xDE, "'"),
];

/// Names for HID++ controls found on many Logitech mice. Others still work, and show their number.
const LOGITECH_NAMES: &[(u16, &str)] = &[
    (0x00C3, "Logitech gesture button"),
    (0x00C4, "Logitech mode shift button"),
    (0x00D0, "Logitech side gesture button"),
    (0x00ED, "Logitech precision mode button"),
    (0x00FD, "Logitech DPI button"),
    (0x01A0, "Logitech sense panel"),
];

/// Keys pressed together. A modifier without a side, such as Ctrl, matches either one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chord(BTreeSet<Key>);

impl Chord {
    pub fn new(keys: impl IntoIterator<Item = Key>) -> Self {
        Self(keys.into_iter().collect())
    }

    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.0.iter().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether it has a mouse button that Windows sees, and that has a normal job.
    pub fn has_mouse_button(&self) -> bool {
        self.keys().any(Key::is_mouse_button)
    }

    /// Whether these keys can be taken at any time without getting in the way of typing.
    pub fn works_without_menu(&self) -> bool {
        let strong = |k: Key| matches!(k.without_side(), Key::CTRL | Key::ALT | Key::WIN);
        let function = |k: Key| (0x70..=0x87).contains(&k.0);
        !self.is_modifiers_only() && self.keys().any(|k| strong(k) || function(k))
    }

    pub fn is_modifiers_only(&self) -> bool {
        self.keys().all(Key::is_modifier)
    }

    /// Whether a key that was really pressed is one of this chord's keys.
    pub fn includes(&self, pressed: Key) -> bool {
        self.0.contains(&pressed) || self.0.contains(&pressed.without_side())
    }

    /// Whether all of the chord's keys are held, whatever else is.
    pub fn is_held_in(&self, pressed: &BTreeSet<Key>) -> bool {
        !self.is_empty() && self.keys().all(|k| pressed.iter().any(|&p| p == k || p.without_side() == k))
    }

    pub fn matches(&self, pressed: &BTreeSet<Key>) -> bool {
        self.is_held_in(pressed) && pressed.iter().all(|&p| self.includes(p))
    }

    /// Reads text such as `Ctrl + Alt + F13`. Text that isn't a chord gives an empty one, which never fires.
    pub fn parse(text: &str) -> Self {
        text.split(" + ").map(Key::parse).collect::<Option<_>>().map(Self).unwrap_or_default()
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut keys: Vec<Key> = self.keys().collect();
        keys.sort_by_key(|k| match k.without_side() {
            Key::CTRL => 0,
            Key::WIN => 1,
            Key::ALT => 2,
            Key::SHIFT => 3,
            _ => 4,
        });
        for (i, k) in keys.iter().enumerate() {
            write!(f, "{}{k}", if i > 0 { " + " } else { "" })?;
        }
        Ok(())
    }
}
