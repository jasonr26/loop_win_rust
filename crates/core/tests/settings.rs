use loopwin_core::settings::{Part, Settings};
use serde_json::{Value, json};

/// Settings where every value differs from the default.
fn all_changed() -> Settings {
    let mut json: Value = serde_json::from_str(&Settings::default().to_json()).unwrap();
    for (name, value) in json.as_object_mut().unwrap() {
        *value = match (name.as_str(), &*value) {
            ("click_target", _) => json!("Focused"),
            ("hold_target", _) => json!("UnderPointer"),
            ("animation", _) => json!("Instant"),
            ("accent_source", _) => json!("Custom"),
            ("language", _) => json!("zh-Hant"),
            ("accent" | "gradient", _) => json!([1, 2, 3]),
            ("menu_actions", _) => json!([{ "direction": "Close" }]),
            ("keybinds" | "shortcuts", _) => json!([{ "keys": "Ctrl + B", "action": { "direction": "Close" } }]),
            ("excluded_apps", _) => json!(["game.exe"]),
            (_, Value::Bool(on)) => json!(!on),
            (_, Value::Number(n)) if n.is_u64() => json!(n.as_u64().unwrap() + 10),
            (_, Value::Number(n)) if n.as_f64().unwrap() >= 1.0 => json!(n.as_f64().unwrap() - 1.0),
            (_, Value::Number(n)) => json!(n.as_f64().unwrap() + 0.25),
            (_, Value::String(_)) => json!("F20"),
            other => panic!("no other value for {other:?}"),
        };
    }
    Settings::from_json(&json.to_string()).unwrap()
}

fn fields(s: &Settings) -> Vec<(String, Value)> {
    let json: Value = serde_json::from_str(&s.to_json()).unwrap();
    json.as_object().unwrap().clone().into_iter().collect()
}

#[test]
fn every_setting_is_restored_by_exactly_one_part() {
    let (default, changed) = (Settings::default(), all_changed());
    for (i, (name, value)) in fields(&changed).into_iter().enumerate() {
        assert_ne!(value, fields(&default)[i].1, "{name} should differ for this test");
        let restores = |part: &Part| {
            let mut s = changed.clone();
            s.copy(*part, &default);
            fields(&s)[i].1 != value
        };
        let count = Part::ALL.iter().filter(|p| restores(p)).count();
        // Looking for updates has its switch on the About page, which has nothing else to restore
        assert_eq!(count, usize::from(name != "check_updates"), "{name}");
    }
}

#[test]
fn restoring_can_be_undone() {
    let (default, before) = (Settings::default(), all_changed());
    for part in Part::ALL {
        let mut s = before.clone();
        assert!(!s.is_same(part, &default));
        s.copy(part, &default);
        assert!(s.is_same(part, &default) && !s.is_same(part, &before));
        s.copy(part, &before);
        assert_eq!(s, before);
    }
}

#[test]
fn only_the_old_default_for_holding_a_button_gets_longer() {
    let read = |json: &str| Settings::from_json(json).unwrap().button_hold_ms;
    assert_eq!(read("{}"), 250);
    assert_eq!(read(r#"{"button_wait_ms": 150}"#), 250);
    assert_eq!(read(r#"{"button_wait_ms": 300}"#), 300);
    // Chosen since then
    assert_eq!(read(r#"{"button_wait_ms": 300, "button_hold_ms": 150}"#), 150);
}
