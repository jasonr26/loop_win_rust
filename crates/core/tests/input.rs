use loopwin_core::input::{Event, Machine, QUICK_CLICK_MS, RecordWhat, TriggerKind::*};
use loopwin_core::keys::{Chord, Key};

const C: Key = Key(b'C' as u32);
const MODE_SHIFT: Key = Key::logitech(0x00C4);

/// Drives the machine with a clock that moves on by itself.
struct Rig {
    m: Machine,
    now: u64,
}

impl Rig {
    fn new(click: &str) -> Self {
        let mut m = Machine::default();
        m.choose_distance = 10.0;
        m.configure(
            [(Click, Chord::parse(click)), (Hold, Chord::parse("Right Ctrl"))],
            ["Left", "Up", "Up + Left"].map(Chord::parse),
            true,
        );
        Rig { m, now: 10_000 }
    }
    fn down(&mut self, k: Key) -> bool {
        self.now += 10;
        self.m.mouse_down(k, self.now, |_| true)
    }
    fn up(&mut self, k: Key) -> bool {
        self.now += 10;
        self.m.mouse_up(k, self.now)
    }
    fn wait(&mut self, ms: u64) {
        self.now += ms;
    }
    fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.m.events)
    }
}

#[test]
fn a_quick_click_stays_open_until_the_next_click() {
    // The first is how Mouser sends a remapped button, the second a button read from the mouse
    for (name, key) in [("F13", Key::F13), ("Logitech mode shift button", MODE_SHIFT)] {
        let mut r = Rig::new(name);
        assert!(r.down(key));
        assert!(r.up(key));
        assert_eq!(r.events(), [Event::Open(Click)]);
        r.wait(5_000);
        r.m.pointer_moved(80.0, 0.0);
        assert!(r.down(Key::LEFT_BUTTON));
        assert_eq!(r.events(), [Event::Pointer { dx: 80.0, dy: 0.0 }, Event::Commit]);
        assert!(r.m.needs_mouse(), "the release has to be kept from the app under the pointer too");
        assert!(r.up(Key::LEFT_BUTTON));
        assert!(!r.m.needs_mouse());
        assert!(!r.down(Key::LEFT_BUTTON), "ordinary clicks pass once the menu is closed");
    }
}

#[test]
fn a_second_trigger_click_commits_and_the_third_opens_again() {
    let mut r = Rig::new("F13");
    for _ in 0..3 {
        r.down(Key::F13);
        r.up(Key::F13);
    }
    assert_eq!(r.events(), [Event::Open(Click), Event::Commit, Event::Open(Click)]);
}

#[test]
fn holding_or_flicking_acts_on_release() {
    let mut r = Rig::new("Logitech mode shift button");
    r.down(MODE_SHIFT);
    r.wait(QUICK_CLICK_MS);
    r.up(MODE_SHIFT);
    assert_eq!(r.events(), [Event::Open(Click), Event::Commit]);

    r.down(MODE_SHIFT);
    r.m.pointer_moved(30.0, 0.0);
    r.up(MODE_SHIFT);
    assert_eq!(r.events().last(), Some(&Event::Commit));
}

#[test]
fn back_and_forward_are_left_alone() {
    let mut r = Rig::new("Logitech mode shift button");
    assert!(!r.m.needs_mouse());
    for k in [Key::BACK_BUTTON, Key::FORWARD_BUTTON, Key::MIDDLE_BUTTON] {
        assert!(!r.down(k) && !r.up(k));
    }
    assert_eq!(r.events(), []);
}

#[test]
fn an_ordinary_mouse_button_can_be_the_trigger() {
    let mut r = Rig::new("Middle mouse button");
    assert!(r.m.needs_mouse());
    assert!(r.down(Key::MIDDLE_BUTTON) && r.up(Key::MIDDLE_BUTTON));
    assert_eq!(r.events(), [Event::Open(Click)]);
}

#[test]
fn escape_and_right_click_cancel() {
    let mut r = Rig::new("F13");
    for k in [Key::ESCAPE, Key::RIGHT_BUTTON] {
        r.down(Key::F13);
        r.up(Key::F13);
        assert!(r.down(k) && r.up(k));
        assert_eq!(r.events(), [Event::Open(Click), Event::Cancel]);
    }
}

#[test]
fn hold_trigger_with_keys() {
    let mut r = Rig::new("");
    assert!(!r.down(Key::RIGHT_CTRL), "modifiers still reach apps");
    assert!(r.down(Key::UP));
    assert!(r.down(Key::LEFT));
    assert!(r.up(Key::LEFT) && r.up(Key::UP));
    assert!(!r.up(Key::RIGHT_CTRL));
    let press = |index| Event::Keybind { index, repeat: false, reverse: false };
    assert_eq!(r.events(), [Event::Open(Hold), press(1), press(2), Event::Commit]);
}

#[test]
fn shift_goes_backwards() {
    let mut r = Rig::new("");
    r.down(Key::RIGHT_CTRL);
    r.down(Key::LEFT_SHIFT);
    r.down(Key::LEFT);
    assert_eq!(r.events()[1], Event::Keybind { index: 0, repeat: false, reverse: true });
}

#[test]
fn other_shortcuts_with_the_hold_trigger_still_work() {
    let mut r = Rig::new("");
    r.down(Key::RIGHT_CTRL);
    assert!(!r.down(C), "Right Ctrl + C must still copy");
    assert_eq!(r.events(), [Event::Open(Hold), Event::Cancel]);
    assert!(!r.up(C) && !r.up(Key::RIGHT_CTRL));

    // The left one isn't the trigger
    r.down(Key::LEFT_CTRL);
    assert!(!r.down(Key::LEFT));
    assert_eq!(r.events(), []);
}

#[test]
fn a_missed_release_does_not_block_the_trigger() {
    let mut r = Rig::new("F13");
    r.down(Key::F13);
    r.down(Key::ESCAPE);
    r.events();
    r.wait(5_000);
    r.down(Key::F13);
    assert_eq!(r.events(), [Event::Open(Click)]);

    // Same for another key that Windows says is no longer held
    let mut r = Rig::new("");
    r.down(C);
    r.now += 10;
    r.m.key_down(Key::RIGHT_CTRL, r.now, |_| false);
    assert_eq!(r.events(), [Event::Open(Hold)]);
}

#[test]
fn key_repeat_does_not_reopen() {
    let mut r = Rig::new("F13");
    for _ in 0..50 {
        assert!(r.down(Key::F13));
    }
    assert_eq!(r.events(), [Event::Open(Click)]);
}

#[test]
fn the_wheel_steps_and_a_free_spinning_one_is_slowed() {
    let mut r = Rig::new("F13");
    assert!(!r.m.wheel(120, r.now));
    r.down(Key::F13);
    r.up(Key::F13);
    r.events();
    for i in 0..100 {
        assert!(r.m.wheel(-120, r.now + i));
    }
    let steps = r.events();
    assert!((1..=3).contains(&steps.len()), "{steps:?}");
    assert_eq!(steps[0], Event::Step(1));
}

#[test]
fn alt_and_win_triggers_do_not_open_menus() {
    let mut r = Rig::new("");
    r.m.configure([(Hold, Chord::parse("Left Alt"))], [], true);
    r.down(Key::LEFT_ALT);
    r.up(Key::LEFT_ALT);
    assert_eq!(r.events(), [Event::Open(Hold), Event::SuppressMenuKey, Event::Commit]);
}

#[test]
fn recording() {
    let mut r = Rig::new("F13");
    let mut record = |what, keys: &[Key]| {
        r.m.start_recording(what);
        for &k in keys {
            r.down(k);
        }
        for &k in keys {
            r.up(k);
        }
        let e = r.events();
        r.m.stop_recording();
        match e.as_slice() {
            [Event::Recorded(Some(c))] => c.to_string(),
            other => format!("{other:?}"),
        }
    };
    assert_eq!(record(RecordWhat::Trigger, &[MODE_SHIFT]), "Logitech mode shift button");
    assert_eq!(record(RecordWhat::Trigger, &[Key::F13]), "F13");
    assert_eq!(record(RecordWhat::Trigger, &[Key::RIGHT_CTRL]), "Right Ctrl");
    assert_eq!(record(RecordWhat::Trigger, &[Key::LEFT_CTRL, Key::BACK_BUTTON]), "Ctrl + Back mouse button");
    assert_eq!(record(RecordWhat::Trigger, &[Key::ESCAPE]), "[Recorded(None)]");
    assert_eq!(record(RecordWhat::Keybind, &[Key::UP, Key::LEFT]), "Left + Up");
    assert_eq!(record(RecordWhat::Keybind, &[Key::LEFT_SHIFT]), "[]", "waits for an ordinary key");
}

#[test]
fn every_key_name_reads_back() {
    for code in 1..256 {
        assert_eq!(Key::parse(&Key(code).to_string()), Some(Key(code)));
    }
    for control in [0x00C3, 0x00C4, 0x00D0, 0x01A0, 0x0123] {
        assert_eq!(Key::parse(&Key::logitech(control).to_string()), Some(Key::logitech(control)));
    }
    assert!(Chord::parse("Nonsense + F13").is_empty());
    assert!(Chord::parse("").is_empty());
}
