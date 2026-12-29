use loopwin_core::action::{Action, CustomSize, Direction, Direction::*, GROUPS};
use loopwin_core::frame::{Input, finish, raw};
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{History, Placement, Session, Window, slot_at};
use loopwin_core::settings::{AccentSource, Settings};

const AREA: Rect = Rect::new(0.0, 0.0, 1200.0, 900.0);
const START: Placement = Placement { frame: Rect::new(100.0, 100.0, 400.0, 300.0), maximized: false };

fn screen(id: isize, x: f64, w: f64, h: f64) -> Screen {
    let bounds = Rect::new(x, 0.0, w, h);
    Screen { id, bounds, work_area: bounds, scale: 1.0 }
}

fn window(placement: Placement) -> Window {
    Window { id: 7, placement, fixed_size: false, others: vec![], stashed_from: None }
}

fn open(placement: Placement, history: &mut History) -> Session {
    let screens = vec![screen(1, 0.0, 1200.0, 900.0), screen(2, 1200.0, 2400.0, 1800.0)];
    Session::new(Some(window(placement)), screens[0].clone(), screens, history)
}

fn chosen(s: &Session) -> Direction {
    s.action.as_ref().unwrap().direction
}

/// Runs the chosen action and returns where the window is after it.
fn commit(s: &Session, before: Placement, h: &mut History) -> Placement {
    let after = s.returns_to(h).unwrap_or(Placement { frame: s.frame.unwrap(), maximized: false });
    h.add(7, before, s.action.as_ref().unwrap(), after);
    after
}

#[test]
fn the_pointer_picks_eight_directions_and_the_middle() {
    let slots = [
        (0.0, -60.0),
        (60.0, -60.0),
        (60.0, 0.0),
        (60.0, 60.0),
        (0.0, 60.0),
        (-60.0, 60.0),
        (-60.0, 0.0),
        (-60.0, -60.0),
    ];
    for (i, (x, y)) in slots.into_iter().enumerate() {
        assert_eq!(slot_at(x, y, 22.0, 1.0), Some(i));
        assert_eq!(slot_at(x * 2.0, y * 2.0, 22.0, 2.0), Some(i));
    }
    assert_eq!(slot_at(15.0, 0.0, 22.0, 1.0), Some(8));
    assert_eq!(slot_at(9.0, 0.0, 22.0, 1.0), None);
    assert_eq!(slot_at(15.0, 0.0, 22.0, 2.0), None);
}

#[test]
fn moving_back_to_the_start_clears_the_choice() {
    let (s, mut h) = (Settings::default(), History::default());
    let mut o = open(START, &mut h);
    assert!(o.select_slot(Some(2), &s, &h));
    assert_eq!((chosen(&o), o.frame), (RightHalf, Some(Rect::new(600.0, 0.0, 600.0, 900.0))));
    assert!(!o.select_slot(Some(2), &s, &h));
    assert!(o.select_slot(None, &s, &h));
    assert!(o.action.is_none() && o.frame.is_none());
}

#[test]
fn cycles_step_wrap_and_go_back() {
    let (s, mut h) = (Settings::default(), History::default());
    let mut o = open(START, &mut h);
    o.select_slot(Some(6), &s, &h);
    let mut seen = vec![chosen(&o)];
    for by in [1, 1, 1, -1] {
        o.step(by, &s, &h);
        seen.push(chosen(&o));
    }
    assert_eq!(seen, [LeftHalf, LeftThird, LeftTwoThirds, LeftHalf, LeftTwoThirds]);
}

#[test]
fn a_cycle_goes_on_from_where_the_window_is() {
    let (mut s, mut h) = (Settings::default(), History::default());
    let mut o = open(START, &mut h);
    o.select_slot(Some(6), &s, &h);
    let half = commit(&o, START, &mut h);

    let mut o = open(half, &mut h);
    o.select_slot(Some(6), &s, &h);
    assert_eq!(chosen(&o), LeftThird);
    s.restart_cycles = true;
    let mut o = open(half, &mut h);
    o.select_slot(Some(6), &s, &h);
    assert_eq!(chosen(&o), LeftHalf);

    // Dragged somewhere else since
    s.restart_cycles = false;
    let mut o = open(START, &mut h);
    o.select_slot(Some(6), &s, &h);
    assert_eq!(chosen(&o), LeftHalf);
}

#[test]
fn pressing_the_same_keys_again_advances_and_a_nudge_changes_nothing() {
    let (s, mut h) = (Settings::default(), History::default());
    let left = s.keybinds.iter().position(|k| k.keys == "Left").unwrap();
    let mut o = open(START, &mut h);
    o.press_keybind(left, false, false, &s, &h);
    assert!(!o.press_keybind(left, true, false, &s, &h), "holding the key doesn't race through sizes");
    o.press_keybind(left, false, false, &s, &h);
    assert_eq!(chosen(&o), LeftThird);
    assert!(!o.select_slot(None, &s, &h));
    assert_eq!(chosen(&o), LeftThird);
    o.press_keybind(left, false, true, &s, &h);
    assert_eq!(chosen(&o), LeftHalf);
}

#[test]
fn undo_walks_back_and_original_position_restores_maximized() {
    let (mut s, mut h) = (Settings::default(), History::default());
    s.menu_actions[0] = Undo.into();
    s.menu_actions[1] = InitialFrame.into();
    let first = Placement { maximized: true, ..START };
    let mut at = first;
    for slot in [6, 2] {
        let mut o = open(at, &mut h);
        o.select_slot(Some(slot), &s, &h);
        at = commit(&o, at, &mut h);
    }
    let mut o = open(at, &mut h);
    o.select_slot(Some(1), &s, &h);
    assert_eq!(o.returns_to(&h), Some(first));

    let mut o = open(at, &mut h);
    o.select_slot(Some(0), &s, &h);
    at = commit(&o, at, &mut h);
    assert_eq!(at.frame, Rect::new(0.0, 0.0, 600.0, 900.0));
    let mut o = open(at, &mut h);
    o.select_slot(Some(0), &s, &h);
    assert_eq!(commit(&o, at, &mut h), first);
}

#[test]
fn growing_repeats_and_steps_back() {
    let (mut s, mut h) = (Settings::default(), History::default());
    s.menu_actions[0] = GrowRight.into();
    let mut o = open(START, &mut h);
    o.select_slot(Some(0), &s, &h);
    o.step(1, &s, &h);
    assert_eq!(o.frame.unwrap().w, 440.0);
    o.step(-1, &s, &h);
    assert_eq!(o.frame.unwrap().w, 420.0);
    o.step(1, &s, &h);
    assert_eq!(o.frame.unwrap().w, 440.0);
}

#[test]
fn switching_screens_keeps_the_choice_or_the_relative_place() {
    let (mut s, mut h) = (Settings::default(), History::default());
    s.menu_actions[0] = NextScreen.into();
    let mut o = open(START, &mut h);
    o.select_slot(Some(0), &s, &h);
    assert_eq!(o.screen.id, 2);
    assert_eq!(o.frame, Some(Rect::new(1400.0, 200.0, 800.0, 600.0)));

    s.menu_actions[1] = Action::cycle(&[RightHalf, NextScreen]);
    let mut o = open(START, &mut h);
    o.select_slot(Some(1), &s, &h);
    o.step(1, &s, &h);
    assert_eq!((o.screen.id, o.frame), (2, Some(Rect::new(2400.0, 0.0, 1200.0, 1800.0))));
}

#[test]
fn gaps_are_the_same_everywhere() {
    let input = Input {
        bounds: AREA.inset(10.0, 10.0, 10.0, 10.0),
        window: Some(START.frame),
        gap: 10.0,
        ..Default::default()
    };
    let at = |d: Direction| {
        let a = Action::from(d);
        finish(&a, raw(&a, &input).unwrap(), &input)
    };
    let (l, r) = (at(LeftHalf), at(RightHalf));
    assert_eq!((l.x, r.x - l.right(), r.right()), (10.0, 10.0, 1190.0));
    assert_eq!(at(BottomRightQuarter).y - at(TopRightQuarter).bottom(), 10.0);
    assert_eq!(at(Maximize), input.bounds);
}

#[test]
fn every_action_stays_on_screen_and_has_a_sane_size() {
    let input =
        Input { bounds: AREA, window: Some(START.frame), unstash: Some(START.frame), step: 20.0, ..Default::default() };
    for &d in GROUPS.iter().flat_map(|(_, g)| *g).chain(&[Custom]) {
        let action = Action::from(d);
        let r = raw(&action, &input).map(|r| finish(&action, r, &input));
        assert_eq!(r.is_some(), d.has_frame(), "{d:?}");
        if let Some(r) = r {
            assert!(r.w >= 1.0 && r.h >= 1.0 && r.intersection(&AREA).is_close_to(&r, 0.01), "{d:?} {r:?}");
        }
    }
}

#[test]
fn a_fixed_size_window_is_centered_in_its_place() {
    let input = Input { bounds: AREA, window: Some(START.frame), fixed_size: true, ..Default::default() };
    let a = Action::from(RightHalf);
    assert_eq!(finish(&a, raw(&a, &input).unwrap(), &input), Rect::new(700.0, 300.0, 400.0, 300.0));
}

#[test]
fn shrinking_stops_before_the_window_disappears() {
    let mut r = START.frame;
    for _ in 0..200 {
        let input = Input { bounds: AREA, window: Some(START.frame), base: Some(r), step: 20.0, ..Default::default() };
        r = raw(&Smaller.into(), &input).unwrap();
    }
    assert!(r.w >= 100.0 && r.h >= 100.0, "{r:?}");
}

#[test]
fn fill_stops_at_other_windows() {
    let others = [Rect::new(800.0, 0.0, 400.0, 900.0), Rect::new(0.0, 700.0, 800.0, 200.0)];
    let input = Input { bounds: AREA, window: Some(START.frame), others: &others, ..Default::default() };
    assert_eq!(raw(&FillAvailableSpace.into(), &input), Some(Rect::new(0.0, 0.0, 800.0, 700.0)));
}

#[test]
fn settings_survive_a_round_trip_and_bad_input() {
    let mut s = Settings::default();
    s.menu_actions[3] = Action { custom: Some(CustomSize { width: 60.0, ..Default::default() }), ..Custom.into() };
    s.click_trigger = "Logitech mode shift button".into();
    assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s);

    let odd = Settings::from_json(r#"{"menu_actions": [], "menu_thickness": 900, "unknown": 1}"#).unwrap();
    assert_eq!(odd.menu_actions.len(), 9);
    assert_eq!(odd.menu_thickness, 35.0);

    let dir = std::env::temp_dir().join(format!("loopwin-test-{}", std::process::id()));
    let path = dir.join("settings.json");
    s.save(&path).unwrap();
    assert_eq!(Settings::load(&path), s);
    std::fs::write(&path, "{ broken").unwrap();
    assert_eq!(Settings::load(&path), Settings::default());
    assert_eq!(std::fs::read_to_string(dir.join("settings.broken.json")).unwrap(), "{ broken");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn settings_from_version_0_1_keep_their_colors() {
    let system = Settings::from_json(r#"{"use_system_accent": true, "use_gradient": false}"#).unwrap();
    assert_eq!((system.accent_source, system.use_gradient), (AccentSource::System, true));
    let own =
        Settings::from_json(r#"{"use_system_accent": false, "accent": [1, 2, 3], "use_gradient": false}"#).unwrap();
    assert_eq!((own.accent_source, own.accent, own.use_gradient), (AccentSource::Custom, [1, 2, 3], false));
}
