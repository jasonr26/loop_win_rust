use loopwin_core::mice::{find, tested};

#[test]
fn reads_the_list() {
    let list = tested();
    assert!(!list.is_empty());
    for t in list {
        assert!(!t.name.is_empty() && !t.buttons.is_empty(), "{t:?}");
        assert!(!t.buttons.contains('|') && !t.name.contains("--"), "{t:?}");
    }
}

#[test]
fn finds_a_mouse_by_its_model() {
    assert_eq!(find("MX Master 3").unwrap().name, "Logitech MX Master 3");
    assert!(find("Wireless Mouse MX Master 3").is_some());
    for other in ["MX Master 3S", "MX Master", "", "XMX Master 3"] {
        assert_eq!(find(other), None, "{other}");
    }
}
