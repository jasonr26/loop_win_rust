//! Runs the HID++ code against a simulated MX Master 3, with another app talking to it at the same time.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::rc::Rc;
use std::time::Duration;

use loopwin_core::hidpp::{ButtonEvent, Hub, Link};
use loopwin_core::keys::Key;

const MODE_SHIFT: u16 = 0xC4;
const GESTURE: u16 = 0xC3;
const CONTROLS: u8 = 9;
const NAME: u8 = 3;
const WIRELESS: u8 = 4;
/// Too long for one message.
const MODEL: &str = "Wireless Mouse MX Master 3";
const TICK: Duration = Duration::from_millis(1);

struct Mouse {
    index: u8,
    kind: u8,
    diverted: BTreeMap<u16, bool>,
    /// Requests that change something, as (sender, control, flags).
    changes: Vec<(u8, u16, u8)>,
    queue: VecDeque<Vec<u8>>,
    gone: bool,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Mouse>>);

impl Fake {
    fn new(index: u8, kind: u8) -> Self {
        // Left click, back, gesture, mode shift, and a virtual button
        let diverted = [0x50, 0x53, GESTURE, MODE_SHIFT, 0xD7].map(|c| (c, false)).into();
        Fake(Rc::new(RefCell::new(Mouse { index, kind, diverted, changes: vec![], queue: [].into(), gone: false })))
    }

    fn send(&self, feature: u8, call: u8, params: &[u8]) {
        let mut m = self.0.borrow_mut();
        let mut out = vec![0x11, m.index, feature, call];
        out.extend(params);
        out.resize(20, 0);
        m.queue.push_back(out);
    }

    /// The mouse only reports a button that is diverted.
    fn hold(&self, controls: &[u16]) {
        let on: Vec<u8> =
            controls.iter().filter(|c| self.0.borrow().diverted[c]).flat_map(|c| c.to_be_bytes()).collect();
        self.send(CONTROLS, 0, &on);
    }

    fn receive(&self, message: &[u8]) {
        let (index, feature, call, p) = (message[1], message[2], message[3], &message[4..]);
        let (function, sender) = (call >> 4, call & 0x0F);
        let (own_index, kind, count) = {
            let m = self.0.borrow();
            (m.index, m.kind, m.diverted.len() as u8)
        };
        if index != own_index {
            // How a receiver answers for an empty slot
            self.0.borrow_mut().queue.push_back(vec![0x10, index, 0x8F, feature, call, 0x08, 0]);
            return;
        }
        let control = u16::from_be_bytes([p[0], p[1]]);
        match (feature, function) {
            (0, 0) => {
                let found = match control {
                    0x1B04 => CONTROLS,
                    0x0005 => NAME,
                    0x1D4B => WIRELESS,
                    _ => 0,
                };
                self.send(0, call, &[found]);
            }
            (NAME, 0) => self.send(NAME, call, &[MODEL.len() as u8]),
            (NAME, 1) => {
                let rest = &MODEL.as_bytes()[p[0] as usize..];
                self.send(NAME, call, &rest[..rest.len().min(16)]);
            }
            (NAME, 2) => self.send(NAME, call, &[kind]),
            (CONTROLS, 0) => self.send(CONTROLS, call, &[count]),
            (CONTROLS, 1) => {
                let id = *self.0.borrow().diverted.keys().nth(p[0] as usize).unwrap();
                let flags = match id {
                    0x50 => 0x01,
                    0xD7 => 0xA0,
                    _ => 0x31,
                };
                self.send(CONTROLS, call, &[(id >> 8) as u8, id as u8, 0, 0, flags]);
            }
            (CONTROLS, 2) => {
                let on = self.0.borrow().diverted[&control] as u8;
                self.send(CONTROLS, call, &[p[0], p[1], on]);
            }
            (CONTROLS, 3) => {
                if p[2] & 2 != 0 {
                    self.0.borrow_mut().diverted.insert(control, p[2] & 1 != 0);
                }
                self.0.borrow_mut().changes.push((sender, control, p[2]));
                self.send(CONTROLS, call, &p[..5]);
            }
            _ => panic!("unexpected request {message:02X?}"),
        }
    }

    fn other_app(&self, control: u16, flags: u8) {
        let index = self.0.borrow().index;
        self.receive(&[0x11, index, CONTROLS, 0x3A, (control >> 8) as u8, control as u8, flags, 0, 0]);
    }

    fn is_diverted(&self, control: u16) -> bool {
        self.0.borrow().diverted[&control]
    }
}

impl Link for Fake {
    fn write(&mut self, message: &[u8]) -> io::Result<()> {
        assert_eq!(message.len(), 20);
        if self.0.borrow().gone {
            return Err(io::ErrorKind::NotConnected.into());
        }
        self.receive(message);
        Ok(())
    }

    fn read(&mut self, buffer: &mut [u8], _: Duration) -> io::Result<usize> {
        if self.0.borrow().gone {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let Some(m) = self.0.borrow_mut().queue.pop_front() else { return Ok(0) };
        buffer[..m.len()].copy_from_slice(&m);
        Ok(m.len())
    }
}

fn only(control: u16) -> BTreeSet<u16> {
    [control].into()
}

fn drain(hub: &mut Hub<Fake>) -> Vec<ButtonEvent> {
    (0..6).flat_map(|_| hub.poll(TICK).unwrap()).collect()
}

fn event(control: u16, down: bool) -> ButtonEvent {
    ButtonEvent { key: Key::logitech(control), down }
}

#[test]
fn reads_mode_shift_over_bluetooth_and_receivers() {
    for index in [0xFF, 2] {
        let mouse = Fake::new(index, 3);
        let mut hub = Hub::open(mouse.clone()).unwrap();
        assert!(hub.has_devices());
        hub.listen(only(MODE_SHIFT), false);
        drain(&mut hub);

        mouse.hold(&[MODE_SHIFT]);
        mouse.hold(&[]);
        assert_eq!(drain(&mut hub), [event(MODE_SHIFT, true), event(MODE_SHIFT, false)]);
        assert!(!mouse.is_diverted(GESTURE), "other buttons keep doing what they did");
        assert!(hub.shared().is_empty());

        hub.close();
        assert!(!mouse.is_diverted(MODE_SHIFT), "the button works as before once the app closes");
    }
}

#[test]
fn keyboards_are_left_alone() {
    let keyboard = Fake::new(1, 0);
    assert!(!Hub::open(keyboard.clone()).unwrap().has_devices());
    assert!(keyboard.0.borrow().changes.is_empty());
}

#[test]
fn picking_a_button_listens_to_all_hidden_ones() {
    let mouse = Fake::new(0xFF, 3);
    let mut hub = Hub::open(mouse.clone()).unwrap();
    hub.listen(BTreeSet::new(), true);
    drain(&mut hub);
    assert!(mouse.is_diverted(GESTURE) && mouse.is_diverted(MODE_SHIFT));
    assert!(!mouse.is_diverted(0x53), "Windows already sees the back button");
    assert!(!mouse.is_diverted(0xD7), "virtual buttons can't be pressed");

    hub.listen(only(MODE_SHIFT), false);
    drain(&mut hub);
    assert!(!mouse.is_diverted(GESTURE) && mouse.is_diverted(MODE_SHIFT));
}

#[test]
fn shares_a_button_that_another_app_uses() {
    let mouse = Fake::new(2, 3);
    mouse.other_app(MODE_SHIFT, 0x03);
    let mut hub = Hub::open(mouse.clone()).unwrap();
    hub.listen(only(MODE_SHIFT), false);
    drain(&mut hub);
    assert_eq!(hub.shared(), only(MODE_SHIFT), "so the settings can say so");
    mouse.hold(&[MODE_SHIFT]);
    assert_eq!(drain(&mut hub), [event(MODE_SHIFT, true)]);

    // Setting the button to "Do Nothing" in the other app makes it let go
    mouse.other_app(MODE_SHIFT, 0x02);
    drain(&mut hub);
    assert!(mouse.is_diverted(MODE_SHIFT), "taken over at once");
    assert!(hub.shared().is_empty());
}

#[test]
fn never_takes_a_button_from_another_app_on_exit() {
    let mouse = Fake::new(2, 3);
    mouse.other_app(MODE_SHIFT, 0x03);
    let mut hub = Hub::open(mouse.clone()).unwrap();
    hub.listen(only(MODE_SHIFT), false);
    drain(&mut hub);
    hub.close();
    assert!(mouse.is_diverted(MODE_SHIFT));

    // Same when the other app came second
    let mouse = Fake::new(2, 3);
    let mut hub = Hub::open(mouse.clone()).unwrap();
    hub.listen(only(MODE_SHIFT), false);
    drain(&mut hub);
    mouse.other_app(MODE_SHIFT, 0x03);
    drain(&mut hub);
    hub.close();
    assert!(mouse.is_diverted(MODE_SHIFT));
}

#[test]
fn takes_the_button_back_after_the_mouse_sleeps() {
    let mouse = Fake::new(0xFF, 3);
    let mut hub = Hub::open(mouse.clone()).unwrap();
    hub.listen(only(MODE_SHIFT), false);
    drain(&mut hub);
    mouse.0.borrow_mut().diverted.insert(MODE_SHIFT, false);
    mouse.send(WIRELESS, 0, &[1, 1, 1]);
    drain(&mut hub);
    assert!(mouse.is_diverted(MODE_SHIFT));
}

#[test]
fn a_lost_mouse_is_an_error_and_lets_go_of_buttons() {
    let mouse = Fake::new(0xFF, 3);
    let mut hub = Hub::open(mouse.clone()).unwrap();
    hub.listen(only(MODE_SHIFT), false);
    drain(&mut hub);
    mouse.hold(&[MODE_SHIFT]);
    drain(&mut hub);
    mouse.0.borrow_mut().gone = true;
    assert!(hub.poll(TICK).is_err());
    assert_eq!(hub.release_all(), [event(MODE_SHIFT, false)]);
}

#[test]
fn says_which_mouse_it_is() {
    let hub = Hub::open(Fake::new(2, 3)).unwrap();
    let mice = hub.mice();
    assert_eq!(mice.len(), 1);
    assert_eq!(mice[0].name, MODEL);
    assert!(!mice[0].direct);
    assert_eq!(mice[0].hidden, [GESTURE, MODE_SHIFT]);
    assert_eq!(mice[0].others, [0x50, 0x53, 0xD7]);
}
