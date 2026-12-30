use loopwin_core::action::{Action, Direction};
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::pin::{File, Losses, Pinned, inside_border};
use loopwin_core::session::{History, Placement, Session, Window};
use loopwin_core::settings::{Keybind, Settings, default_keybinds};

const AREA: Rect = Rect::new(0.0, 0.0, 1600.0, 860.0);

#[test]
fn the_border_moves_in_only_along_the_edges_of_the_screen() {
    let around = |x, y, w, h| inside_border(&Rect::new(x, y, w, h), &AREA, 3.0);
    // In the middle there is room for it outside
    assert_eq!(around(300.0, 200.0, 600.0, 400.0), Rect::new(300.0, 200.0, 600.0, 400.0));
    // The left half, and the whole screen
    assert_eq!(around(0.0, 0.0, 800.0, 860.0), Rect::new(3.0, 3.0, 797.0, 854.0));
    assert_eq!(around(0.0, 0.0, 1600.0, 860.0), Rect::new(3.0, 3.0, 1594.0, 854.0));
    // Almost at the edge
    assert_eq!(around(1.0, 200.0, 600.0, 400.0), Rect::new(3.0, 200.0, 598.0, 400.0));
    // Partly outside, where that side of the window can't be seen either
    assert_eq!(around(-200.0, 200.0, 600.0, 400.0), Rect::new(-200.0, 200.0, 600.0, 400.0));
}

#[test]
fn an_app_that_insists_gets_its_way() {
    let mut losses = Losses::default();
    assert!((0..5).all(|i| losses.again(10_000 + i * 40)));
    assert!(!losses.again(10_240));
    // Now and then is fine
    let mut losses = Losses::default();
    assert!((0..50).all(|i| losses.again(10_000 + i * 3000)));
}

#[test]
fn the_file_survives_a_round_trip() {
    let folder = std::env::temp_dir().join("loopwin-pin-test");
    let path = folder.join("pins.json");
    let file = File { windows: vec![Pinned { id: 4711, process: 12 }] };
    file.save(&path).unwrap();
    assert_eq!(File::load(&path), file);
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(File::load(&path), File::default());
    std::fs::remove_dir_all(folder).unwrap();
    assert_eq!(File::load(&path), File::default());
}

#[test]
fn the_key_pins_the_window_where_it_is() {
    let settings = Settings::default();
    let screen = Screen { id: 1, bounds: AREA, work_area: AREA, scale: 1.0 };
    let placement = Placement { frame: Rect::new(300.0, 200.0, 600.0, 400.0), maximized: false };
    let window = Window { id: 7, placement, fixed_size: false, others: Vec::new(), stashed_from: None };
    let mut history = History::default();
    let mut session = Session::new(Some(window), screen.clone(), vec![screen], &mut history);
    let key = settings.keybinds.iter().position(|k| k.keys == "T").unwrap();
    assert!(session.press_keybind(key, false, false, &settings, &history));
    assert_eq!(session.action, Some(Action::from(Direction::Pin)));
    assert_eq!(session.frame, None);
    // Holding it down doesn't take it back
    assert!(!session.press_keybind(key, true, false, &settings, &history));
}

#[test]
fn older_settings_get_the_key_once_unless_it_is_taken() {
    let old = |keybinds: Vec<Keybind>| {
        let mut json: serde_json::Value =
            serde_json::from_str(&Settings { keybinds, ..Settings::default() }.to_json()).unwrap();
        json.as_object_mut().unwrap().remove("has_pin_key");
        Settings::from_json(&json.to_string()).unwrap().keybinds
    };
    let without =
        || default_keybinds().into_iter().filter(|k| k.action.direction != Direction::Pin).collect::<Vec<_>>();
    assert_eq!(old(without()), default_keybinds());
    let mut taken = without();
    taken.push(Keybind { keys: "T".into(), action: Direction::Close.into() });
    assert_eq!(old(taken.clone()), taken);
    // Removed on purpose since then
    let removed = Settings { keybinds: without(), ..Settings::default() };
    assert_eq!(Settings::from_json(&removed.to_json()).unwrap(), removed);
}
