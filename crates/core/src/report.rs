//! The details that "Report a problem" shows, and fills into a form on GitHub.
//!
//! Reports are public, so this holds nothing personal: no names, serial numbers, file paths, or lists of apps.

use std::fmt;

use crate::geometry::Screen;
use crate::hidpp::Mouse;
use crate::keys::Key;

pub const REPOSITORY: &str = "https://github.com/jasonr26/loop_win_rust";

/// Windows refuses to open anything longer.
const MAX_URL: usize = 2000;

#[derive(Clone, Debug, Default)]
pub struct Windows {
    pub build: u32,
    pub revision: u32,
    /// Such as "24H2".
    pub release: String,
}

/// Something that Windows sees as a mouse. Only its maker and model are known, as numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pointer {
    pub vendor: u16,
    pub product: u16,
    pub buttons: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub version: String,
    pub windows: Windows,
    pub screens: Vec<Screen>,
    pub click_trigger: String,
    pub hold_trigger: String,
    /// `None` while still looking.
    pub logitech: Option<Vec<Mouse>>,
    pub pointers: Vec<Pointer>,
}

impl fmt::Display for Windows {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        // Windows 11 still calls itself version 10
        let name = if self.build >= 22000 { "11" } else { "10" };
        write!(f, "{name} ")?;
        if !self.release.is_empty() {
            write!(f, "{} ", self.release)?;
        }
        write!(f, "(build {}.{})", self.build, self.revision)
    }
}

fn or_none(list: Vec<String>) -> String {
    if list.is_empty() { "none".into() } else { list.join(", ") }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let trigger = |keys: &str| if keys.is_empty() { "not set".into() } else { keys.to_owned() };
        let screen = |s: &Screen| format!("{} x {} at {:.0}%", s.bounds.w, s.bounds.h, s.scale * 100.0);
        writeln!(f, "LoopWin: {}", self.version)?;
        writeln!(f, "Windows: {}", self.windows)?;
        writeln!(f, "Screens: {}", or_none(self.screens.iter().map(screen).collect()))?;
        writeln!(f, "Click trigger: {}", trigger(&self.click_trigger))?;
        writeln!(f, "Hold trigger: {}", trigger(&self.hold_trigger))?;
        self.write_mice(f)
    }
}

impl Report {
    /// The part that is about the mouse.
    pub fn mouse_details(&self) -> String {
        struct Mice<'a>(&'a Report);
        impl fmt::Display for Mice<'_> {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.0.write_mice(f)
            }
        }
        format!("LoopWin: {}\nWindows: {}\n{}", self.version, self.windows, Mice(self))
    }

    fn write_mice(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.logitech {
            None => writeln!(f, "Logitech mouse: still looking")?,
            Some(mice) if mice.is_empty() => writeln!(f, "Logitech mouse: none with extra buttons found")?,
            Some(mice) => {
                for m in mice {
                    let name = if m.name.is_empty() { "unknown model" } else { &m.name };
                    let way = if m.direct { "Bluetooth or cable" } else { "receiver" };
                    let button = |&id: &u16| match Key::logitech(id).to_string() {
                        name if name.ends_with(&format!("{id:04X}")) => name,
                        name => format!("{name} ({id:04X})"),
                    };
                    writeln!(f, "Logitech mouse: {name}, {way}")?;
                    writeln!(f, "- hidden buttons: {}", or_none(m.hidden.iter().map(button).collect()))?;
                    writeln!(f, "- others: {}", or_none(m.others.iter().map(|id| format!("{id:04X}")).collect()))?;
                }
            }
        }
        let pointer = |p: &Pointer| format!("{:04X}:{:04X} with {} buttons", p.vendor, p.product, p.buttons);
        write!(f, "Mice that Windows sees: {}", or_none(self.pointers.iter().map(pointer).collect()))
    }
}

/// The form to report a problem, with the details filled in.
pub fn form(details: &str) -> String {
    fill_in("problem", "", details)
}

/// The form to report a mouse. Its model is only known for some.
pub fn mouse_form(model: Option<&str>, details: &str) -> String {
    let name = model.map(|m| encode(&format!("Logitech {m}")));
    let known = name.map_or(String::new(), |n| format!("&title=Mouse%3A%20{n}&mouse={n}"));
    fill_in("mouse", &known, details)
}

fn fill_in(template: &str, more: &str, details: &str) -> String {
    let mut lines: Vec<&str> = details.lines().collect();
    loop {
        let details = encode(&lines.join("\n"));
        let url = format!("{REPOSITORY}/issues/new?template={template}.yml{more}&details={details}");
        // What comes last matters least
        if url.len() <= MAX_URL || lines.pop().is_none() {
            return url;
        }
    }
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Finds the numbers of the maker and the model in the path of a device, and leaves out the rest.
///
/// Paths have `VID_046D&PID_C52B` for USB, and `VID&0002046d_PID&b023` for Bluetooth.
pub fn device_ids(path: &str) -> Option<(u16, u16)> {
    let path = path.to_ascii_uppercase();
    let number = |name: &str| {
        let rest = path.split_once(name)?.1.strip_prefix(['_', '&'])?;
        let digits = &rest[..rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len())];
        u16::from_str_radix(digits.get(digits.len().checked_sub(4)?..)?, 16).ok()
    };
    Some((number("VID")?, number("PID")?))
}
