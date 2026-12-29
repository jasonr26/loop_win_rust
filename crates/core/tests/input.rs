use loopwin_core::input::{Event, Machine, QUICK_CLICK_MS, RecordWhat, Trigger, TriggerKind, TriggerKind::*};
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
        Self::with(Trigger { kind: Click, chord: Chord::parse(click), twice: false, keeps_job: false })
    }
    fn with(trigger: Trigger) -> Self {
        let mut m = Machine::default();
        m.choose_distance = 10.0;
        m.side_distance = 28.0;
        m.wait_ms = 150;
        m.twice_ms = 500;
        m.configure(
            [trigger, Trigger { kind: Hold, chord: Chord::parse("Right Ctrl"), twice: false, keeps_job: true }],
            ["Left", "Up", "Up + Left"].map(Chord::parse),
            ["Ctrl + Alt + Left", "A", "Win + Up"].map(Chord::parse),
            true,
        );
        Rig { m, now: 10_000 }
    }
    /// The middle button that keeps its normal job.
    fn middle(kind: TriggerKind, twice: bool) -> Self {
        Self::with(Trigger { kind, chord: Chord::parse("Middle mouse button"), twice, keeps_job: true })
    }
    fn wait_and_tick(&mut self, ms: u64) {
        self.now += ms;
        self.m.tick(self.now);
    }
    fn moved(&mut self, dx: f64, dy: f64) {
        self.m.pointer_moved(dx, dy, self.now);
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
        let mut events = std::mem::take(&mut self.m.events);
        events.retain(|e| *e != Event::Follow);
        events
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
        r.moved(80.0, 0.0);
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
    r.moved(30.0, 0.0);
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
    let alt = Trigger { kind: Hold, chord: Chord::parse("Left Alt"), twice: false, keeps_job: true };
    r.m.configure([alt], [], [], true);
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

const MIDDLE: Key = Key::MIDDLE_BUTTON;

#[test]
fn a_quick_press_of_a_mouse_button_keeps_its_normal_job() {
    for kind in [Click, Hold] {
        let mut r = Rig::middle(kind, false);
        assert!(r.down(MIDDLE));
        r.moved(12.0, 0.0);
        assert_eq!(r.events(), [], "a hand is never quite still");
        r.wait(100);
        assert!(r.up(MIDDLE));
        assert_eq!(r.events(), [Event::Click(MIDDLE)]);
        r.wait_and_tick(1000);
        assert_eq!(r.events(), []);
        assert!(!r.m.is_open() && r.m.deadline().is_none());
    }
}

#[test]
fn holding_that_button_opens_the_menu() {
    let mut r = Rig::middle(Click, false);
    r.down(MIDDLE);
    let due = r.m.deadline().unwrap();
    assert_eq!(due, r.now + 150);
    r.wait_and_tick(149);
    assert_eq!(r.events(), []);
    r.wait_and_tick(1);
    let still = Event::Pointer { dx: 0.0, dy: 0.0 };
    assert_eq!(r.events(), [Event::Open(Click), still.clone()]);
    assert!(r.up(MIDDLE), "the app never saw it go down");
    assert_eq!(r.events(), [], "stays open for a click");
    r.moved(80.0, 0.0);
    assert!(r.down(Key::LEFT_BUTTON) && r.up(Key::LEFT_BUTTON));
    assert_eq!(r.events().last(), Some(&Event::Commit));

    // The release can come before the timer does
    let mut r = Rig::middle(Hold, false);
    r.down(MIDDLE);
    r.wait(200);
    r.up(MIDDLE);
    assert_eq!(r.events(), [Event::Open(Hold), still, Event::Commit]);
}

#[test]
fn moving_that_button_toward_a_side_opens_the_menu_at_once() {
    for kind in [Click, Hold] {
        let mut r = Rig::middle(kind, false);
        r.down(MIDDLE);
        assert!(r.m.follows_pointer());
        r.moved(20.0, 0.0);
        r.moved(20.0, 0.0);
        assert_eq!(r.events(), [Event::Open(kind), Event::Pointer { dx: 40.0, dy: 0.0 }]);
        r.up(MIDDLE);
        assert_eq!(r.events(), [Event::Commit]);
    }
}

#[test]
fn keys_and_clicks_during_the_wait_belong_to_the_menu() {
    let mut r = Rig::middle(Hold, false);
    r.down(MIDDLE);
    assert!(r.down(Key::LEFT));
    r.up(Key::LEFT);
    r.up(MIDDLE);
    let events = r.events();
    assert_eq!(events[0], Event::Open(Hold));
    assert_eq!(events[2..], [Event::Keybind { index: 0, repeat: false, reverse: false }, Event::Commit]);
    r.down(MIDDLE);
    assert!(r.down(Key::RIGHT_BUTTON) && r.up(Key::RIGHT_BUTTON) && r.up(MIDDLE));
    assert_eq!(r.events().last(), Some(&Event::Cancel));
}

#[test]
fn an_app_that_is_left_alone_gets_the_button_back() {
    let mut r = Rig::middle(Click, false);
    r.down(MIDDLE);
    r.wait_and_tick(150);
    r.events();
    r.m.abort();
    assert_eq!(r.events(), [Event::Press(MIDDLE)]);
    assert!(!r.up(MIDDLE), "its release has to reach the app too");

    r.down(MIDDLE);
    r.wait_and_tick(150);
    r.up(MIDDLE);
    r.events();
    r.m.abort();
    assert_eq!(r.events(), [Event::Click(MIDDLE)]);
}

#[test]
fn hidden_buttons_and_keys_never_wait() {
    for name in ["Logitech mode shift button", "F13"] {
        let mut r = Rig::with(Trigger { kind: Click, chord: Chord::parse(name), twice: false, keeps_job: true });
        let key = Key::parse(name).unwrap();
        r.down(key);
        assert_eq!(r.events(), [Event::Open(Click)]);
    }
}

#[test]
fn two_presses_open_the_menu() {
    for name in ["Logitech mode shift button", "F13", "Middle mouse button", "Right Alt"] {
        let key = Key::parse(name).unwrap();
        let mut r = Rig::with(Trigger { kind: Click, chord: Chord::parse(name), twice: true, keeps_job: true });
        r.down(key);
        r.up(key);
        assert_eq!(r.events(), [], "{name}");
        r.wait(100);
        assert_eq!(r.down(key), !key.is_modifier());
        r.up(key);
        assert_eq!(r.events()[0], Event::Open(Click), "{name}");
        assert!(r.m.is_open(), "{name}");
        r.m.reset();
        r.events();

        // Too slow
        for _ in 0..3 {
            r.down(key);
            r.up(key);
            r.wait_and_tick(600);
        }
        assert!(!r.m.is_open(), "{name}");
        assert!(!r.events().iter().any(|e| matches!(e, Event::Open(_))), "{name}");
    }
}

#[test]
fn a_single_press_of_a_double_click_button_keeps_its_job() {
    let mut r = Rig::middle(Click, true);
    r.down(MIDDLE);
    r.up(MIDDLE);
    r.wait_and_tick(500);
    assert_eq!(r.events(), [Event::Click(MIDDLE)]);

    // Before the pointer leaves, or the click would land somewhere else
    r.down(MIDDLE);
    r.up(MIDDLE);
    r.moved(6.0, 0.0);
    assert_eq!(r.events(), [Event::Click(MIDDLE)]);

    // Held or dragged, as for scrolling
    r.down(MIDDLE);
    r.moved(40.0, 0.0);
    assert_eq!(r.events(), [Event::Press(MIDDLE)]);
    assert!(!r.up(MIDDLE));

    r.down(MIDDLE);
    r.up(MIDDLE);
    assert!(!r.down(Key::LEFT_BUTTON));
    assert_eq!(r.events(), [Event::Click(MIDDLE)]);
}

#[test]
fn a_key_between_two_presses_is_not_a_double_press() {
    let mut r = Rig::with(Trigger { kind: Click, chord: Chord::parse("Left Ctrl"), twice: true, keeps_job: true });
    r.down(Key::LEFT_CTRL);
    assert!(!r.down(C));
    r.up(C);
    r.up(Key::LEFT_CTRL);
    r.down(Key::LEFT_CTRL);
    assert_eq!(r.events(), []);

    let mut r = Rig::with(Trigger { kind: Click, chord: Chord::parse("Ctrl + Alt"), twice: true, keeps_job: true });
    for _ in 0..2 {
        r.down(Key::LEFT_CTRL);
        r.down(Key::LEFT_ALT);
        r.up(Key::LEFT_ALT);
        r.up(Key::LEFT_CTRL);
    }
    assert_eq!(r.events()[0], Event::Open(Click));
}

#[test]
fn shortcuts_work_without_the_menu() {
    let shortcut = |index, repeat| Event::Shortcut { index, repeat };
    let mut r = Rig::new("F13");
    r.down(Key::LEFT_CTRL);
    r.down(Key::LEFT_ALT);
    assert!(r.down(Key::LEFT) && r.down(Key::LEFT));
    assert!(r.up(Key::LEFT));
    assert_eq!(r.events(), [Event::SuppressMenuKeySoon, shortcut(0, false), shortcut(0, true)]);
    r.down(Key::LEFT_SHIFT);
    assert!(!r.down(Key::LEFT), "not with other modifiers");
    r.m.reset();
    assert!(!r.down(Key(b'A' as u32)), "typing always works");
    assert_eq!(r.events(), []);

    // The hold trigger can be part of one
    r.m.reset();
    r.down(Key::RIGHT_CTRL);
    r.down(Key::LEFT_ALT);
    assert!(r.down(Key::LEFT));
    assert_eq!(r.events()[2..], [Event::SuppressMenuKeySoon, shortcut(0, false)]);

    r.m.reset();
    r.m.paused = true;
    r.down(Key::WIN);
    assert!(!r.down(Key::UP));
}
