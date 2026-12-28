//! Reads extra buttons straight from Logitech mice.
//!
//! Buttons such as the MX Master's mode shift are handled inside the mouse, so Windows never hears about them.
//! Logitech's HID++ 2.0 protocol can list a mouse's buttons (feature 0x1B04) and "divert" them, which makes the mouse
//! report presses to software instead. This works for any mouse with that feature, not a fixed list of models.
//!
//! Several apps can talk to one mouse at once. Every message carries the sender's id, and button reports reach
//! everyone, so this never undoes a divert that another app made.

use std::collections::BTreeSet;
use std::io;
use std::time::{Duration, Instant};

use crate::keys::Key;

pub const LOGITECH_VENDOR: u16 = 0x046D;

const SHORT: u8 = 0x10;
const LONG: u8 = 0x11;
const LONG_LEN: usize = 20;
/// Tells our requests apart from those of other apps. Mouser uses 0x0A.
const SOFTWARE_ID: u8 = 0x0B;

const ROOT: u8 = 0x00;
const FEATURE_NAME_AND_TYPE: u16 = 0x0005;
const FEATURE_CONTROLS: u16 = 0x1B04;
const FEATURE_WIRELESS_STATUS: u16 = 0x1D4B;

const FN_COUNT: u8 = 0;
const FN_INFO: u8 = 1;
const FN_GET_REPORTING: u8 = 2;
const FN_SET_REPORTING: u8 = 3;

const FLAG_DIVERTABLE: u8 = 0x20;
const FLAG_VIRTUAL: u8 = 0x80;
const REPORTING_DIVERTED: u8 = 0x01;
/// Bit 0 is the new value and bit 1 says to change it. Nothing is stored in the mouse, so turning it off undoes this.
const DIVERT: u8 = 0x03;
const UNDIVERT: u8 = 0x02;

/// Left, right, middle, back, forward and wheel tilt, which Windows already reports.
const SEEN_BY_WINDOWS: [u16; 7] = [0x50, 0x51, 0x52, 0x53, 0x56, 0x5B, 0x5D];

const REPLY_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_CONTROLS: u8 = 48;
const MAX_NAME: u8 = 64;

/// An open HID interface that carries HID++ messages.
pub trait Link {
    fn write(&mut self, message: &[u8]) -> io::Result<()>;
    /// Waits for one message. Returns 0 when none came in time.
    fn read(&mut self, buffer: &mut [u8], timeout: Duration) -> io::Result<usize>;
}

#[derive(Clone, Copy, Debug)]
struct Control {
    id: u16,
    flags: u8,
}

impl Control {
    /// Whether this is a real button that only shows up here.
    fn is_hidden(self) -> bool {
        self.flags & FLAG_DIVERTABLE != 0 && self.flags & FLAG_VIRTUAL == 0 && !SEEN_BY_WINDOWS.contains(&self.id)
    }
}

/// What a mouse says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mouse {
    /// The model, such as "MX Master 3". A name that the owner gave the mouse is stored elsewhere, and never read.
    pub name: String,
    /// Connected by Bluetooth or a cable, rather than through a receiver.
    pub direct: bool,
    /// Buttons that Windows doesn't see, but that can be the trigger.
    pub hidden: Vec<u16>,
    /// All other buttons.
    pub others: Vec<u16>,
}

struct Device {
    about: Mouse,
    index: u8,
    controls_feature: u8,
    wireless_feature: Option<u8>,
    controls: Vec<Control>,
    /// Controls this app diverted, and so has to give back.
    ours: BTreeSet<u16>,
    /// Controls that another app diverted.
    others: BTreeSet<u16>,
    held: BTreeSet<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonEvent {
    pub key: Key,
    pub down: bool,
}

struct Message {
    index: u8,
    feature: u8,
    function: u8,
    software: u8,
    params: [u8; 16],
}

impl Message {
    fn parse(raw: &[u8]) -> Option<Message> {
        // Some HID backends leave out the leading report id
        let body = match raw.first()? {
            &SHORT | &LONG => &raw[1..],
            _ if raw.len() == LONG_LEN - 1 => raw,
            _ => return None,
        };
        let [index, feature, function, rest @ ..] = body else { return None };
        let mut params = [0; 16];
        let n = rest.len().min(16);
        params[..n].copy_from_slice(&rest[..n]);
        Some(Message { index: *index, feature: *feature, function: function >> 4, software: function & 0x0F, params })
    }

    fn control(&self) -> u16 {
        u16::from_be_bytes([self.params[0], self.params[1]])
    }
}

/// The mice behind one HID interface: one for Bluetooth or a cable, up to six for a receiver.
pub struct Hub<L: Link> {
    link: L,
    devices: Vec<Device>,
    wanted: BTreeSet<u16>,
    listen_to_all: bool,
    needs_sync: bool,
    events: Vec<ButtonEvent>,
}

impl<L: Link> Hub<L> {
    /// Looks for mice with buttons that can be diverted.
    pub fn open(link: L) -> io::Result<Self> {
        let mut hub = Hub {
            link,
            devices: Vec::new(),
            wanted: BTreeSet::new(),
            listen_to_all: false,
            needs_sync: true,
            events: Vec::new(),
        };
        // 0xFF is a mouse connected directly, 1 to 6 are the slots of a receiver
        for index in [0xFF, 1, 2, 3, 4, 5, 6] {
            if let Some(device) = hub.find_device(index)? {
                hub.devices.push(device);
                if index == 0xFF {
                    break;
                }
            }
        }
        Ok(hub)
    }

    pub fn has_devices(&self) -> bool {
        !self.devices.is_empty()
    }

    pub fn mice(&self) -> Vec<Mouse> {
        self.devices.iter().map(|d| d.about.clone()).collect()
    }

    /// Chooses which buttons to report. `listen_to_all` reports every button Windows doesn't see, for picking one.
    pub fn listen(&mut self, wanted: BTreeSet<u16>, listen_to_all: bool) {
        if self.wanted != wanted || self.listen_to_all != listen_to_all {
            self.wanted = wanted;
            self.listen_to_all = listen_to_all;
            self.needs_sync = true;
        }
    }

    /// Buttons in use here that another app also asked the mouse to report.
    pub fn shared(&self) -> BTreeSet<u16> {
        self.devices.iter().flat_map(|d| d.others.intersection(&self.wanted)).copied().collect()
    }

    /// Makes the mouse match what is wanted, checking first because it may have restarted or been changed by others.
    pub fn sync(&mut self) -> io::Result<()> {
        self.needs_sync = false;
        for i in 0..self.devices.len() {
            for control in self.devices[i].controls.clone() {
                let id = control.id;
                let wanted = self.wanted.contains(&id) || (self.listen_to_all && control.is_hidden());
                let ours = self.devices[i].ours.contains(&id);
                if !wanted && !ours {
                    continue;
                }
                let (index, feature) = (self.devices[i].index, self.devices[i].controls_feature);
                let [hi, lo] = id.to_be_bytes();
                let Some(now) = self.request(index, feature, FN_GET_REPORTING, &[hi, lo])? else {
                    self.needs_sync = true;
                    continue;
                };
                let diverted = now.params[2] & REPORTING_DIVERTED != 0;
                if wanted && !diverted {
                    if self.request(index, feature, FN_SET_REPORTING, &[hi, lo, DIVERT])?.is_some() {
                        self.devices[i].ours.insert(id);
                        self.devices[i].others.remove(&id);
                    }
                } else if wanted && !ours {
                    self.devices[i].others.insert(id);
                } else if !wanted {
                    if diverted && !self.devices[i].others.contains(&id) {
                        self.request(index, feature, FN_SET_REPORTING, &[hi, lo, UNDIVERT])?;
                    }
                    self.devices[i].ours.remove(&id);
                }
            }
        }
        Ok(())
    }

    /// Waits for button presses for up to `timeout`.
    pub fn poll(&mut self, timeout: Duration) -> io::Result<Vec<ButtonEvent>> {
        if self.needs_sync {
            self.sync()?;
        }
        if self.events.is_empty()
            && let Some(message) = self.read(timeout)?
        {
            self.handle(&message);
        }
        Ok(std::mem::take(&mut self.events))
    }

    /// Gives every button back to the mouse. Errors don't matter, since the mouse may be gone.
    pub fn close(mut self) -> Vec<ButtonEvent> {
        self.wanted.clear();
        self.listen_to_all = false;
        let _ = self.sync();
        self.release_all()
    }

    /// Lets go of held buttons, for when the mouse disappears while one is down.
    pub fn release_all(&mut self) -> Vec<ButtonEvent> {
        self.devices
            .iter_mut()
            .flat_map(|d| std::mem::take(&mut d.held))
            .map(|id| ButtonEvent { key: Key::logitech(id), down: false })
            .collect()
    }

    fn find_device(&mut self, index: u8) -> io::Result<Option<Device>> {
        let Some(controls_feature) = self.feature(index, FEATURE_CONTROLS)? else { return Ok(None) };
        let name_feature = self.feature(index, FEATURE_NAME_AND_TYPE)?;
        if let Some(feature) = name_feature
            && self.is_keyboard(index, feature)?
        {
            return Ok(None);
        }
        let wireless_feature = self.feature(index, FEATURE_WIRELESS_STATUS)?;
        let Some(count) = self.request(index, controls_feature, FN_COUNT, &[])? else { return Ok(None) };
        let mut controls = Vec::new();
        for n in 0..count.params[0].min(MAX_CONTROLS) {
            if let Some(info) = self.request(index, controls_feature, FN_INFO, &[n])? {
                controls.push(Control { id: info.control(), flags: info.params[4] });
            }
        }
        let ids = |hidden| controls.iter().filter(|c| c.is_hidden() == hidden).map(|c| c.id).collect();
        let (hidden, others) = (ids(true), ids(false));
        controls.retain(|c| c.flags & FLAG_DIVERTABLE != 0);
        let name = match name_feature {
            Some(feature) => self.name(index, feature)?,
            None => String::new(),
        };
        Ok(Some(Device {
            about: Mouse { name, direct: index == 0xFF, hidden, others },
            index,
            controls_feature,
            wireless_feature,
            controls,
            ours: BTreeSet::new(),
            others: BTreeSet::new(),
            held: BTreeSet::new(),
        }))
    }

    /// Keyboards have divertable keys too, but taking those over would break them.
    fn is_keyboard(&mut self, index: u8, feature: u8) -> io::Result<bool> {
        let kind = self.request(index, feature, 2, &[])?.map(|m| m.params[0]);
        Ok(matches!(kind, Some(0..=2))) // Keyboard, remote control, number pad
    }

    /// The name of the model, which comes in pieces of up to 16 letters.
    fn name(&mut self, index: u8, feature: u8) -> io::Result<String> {
        let length = self.request(index, feature, 0, &[])?.map_or(0, |m| m.params[0].min(MAX_NAME)) as usize;
        let mut name = Vec::new();
        while name.len() < length {
            let Some(piece) = self.request(index, feature, 1, &[name.len() as u8])? else { break };
            name.extend(piece.params.iter().take(length - name.len()));
        }
        name.retain(|c| (b' '..=b'~').contains(c));
        Ok(String::from_utf8_lossy(&name).trim().to_owned())
    }

    fn feature(&mut self, index: u8, id: u16) -> io::Result<Option<u8>> {
        let [hi, lo] = id.to_be_bytes();
        Ok(self.request(index, ROOT, 0, &[hi, lo])?.map(|m| m.params[0]).filter(|&f| f != 0))
    }

    /// Sends a request and waits for its reply. `None` means the device refused or didn't answer.
    fn request(&mut self, index: u8, feature: u8, function: u8, params: &[u8]) -> io::Result<Option<Message>> {
        let mut out = [0; LONG_LEN];
        let call = function << 4 | SOFTWARE_ID;
        out[..4].copy_from_slice(&[LONG, index, feature, call]);
        out[4..4 + params.len()].copy_from_slice(params);
        self.link.write(&out)?;

        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let Some(m) = self.read(left)? else { continue };
            // A mouse connected directly may answer as 0 instead of 0xFF
            let same_device = m.index == index || (index == 0xFF && m.index == 0);
            if same_device && m.feature == feature && m.function == function && m.software == SOFTWARE_ID {
                return Ok(Some(m));
            }
            // Errors put 0xFF or 0x8F where the feature goes, and move the rest along by one
            let refused =
                matches!(m.feature, 0xFF | 0x8F) && (m.function << 4 | m.software) == feature && m.params[0] == call;
            if same_device && refused {
                return Ok(None);
            }
            self.handle(&m);
        }
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<Message>> {
        let mut buffer = [0; 64];
        let n = self.link.read(&mut buffer, timeout)?;
        Ok(Message::parse(&buffer[..n]))
    }

    /// Handles anything that isn't a reply to us.
    fn handle(&mut self, m: &Message) {
        if m.feature == 0x41 && m.software != SOFTWARE_ID && m.index != 0xFF {
            // A receiver says that a device connected or went away
            self.forget_diverts(m.index);
        }
        let Some(device) = self.devices.iter_mut().find(|d| d.index == m.index || (d.index == 0xFF && m.index == 0))
        else {
            return;
        };
        if Some(m.feature) == device.wireless_feature && m.software == 0 {
            let index = device.index;
            self.forget_diverts(index);
            return;
        }
        if m.feature != device.controls_feature {
            return;
        }
        match (m.function, m.software) {
            (0, 0) => {
                let now: BTreeSet<u16> = m.params[..8]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .take_while(|&id| id != 0)
                    .collect();
                for &id in device.held.difference(&now) {
                    self.events.push(ButtonEvent { key: Key::logitech(id), down: false });
                }
                for &id in now.difference(&device.held) {
                    self.events.push(ButtonEvent { key: Key::logitech(id), down: true });
                }
                device.held = now;
            }
            (FN_SET_REPORTING, software) if software != SOFTWARE_ID && software != 0 => {
                // Another app changed a button, maybe one that is in use here
                let id = m.control();
                if m.params[2] & DIVERT == DIVERT {
                    device.others.insert(id);
                } else if m.params[2] & UNDIVERT != 0 {
                    device.others.remove(&id);
                    device.ours.remove(&id);
                }
                self.needs_sync = true;
            }
            _ => {}
        }
    }

    /// A mouse forgets its diverts when it turns off.
    fn forget_diverts(&mut self, index: u8) {
        if let Some(d) = self.devices.iter_mut().find(|d| d.index == index) {
            d.ours.clear();
            d.others.clear();
            self.needs_sync = true;
        }
    }
}
