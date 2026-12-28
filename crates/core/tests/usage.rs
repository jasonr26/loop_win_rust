use loopwin_core::action::Direction::*;
use loopwin_core::usage::Usage;

#[test]
fn favorites_come_first() {
    let mut u = Usage::default();
    for d in [LeftHalf, Maximize, Maximize, Custom, RightHalf, RightHalf, RightHalf] {
        u.add(d);
    }
    assert_eq!(u.total, 7);
    assert_eq!(u.favorites(2), [(RightHalf, 3), (Maximize, 2)]);
    assert!(u.favorites(9).contains(&(Custom, 1)));
}

#[test]
fn counts_survive_a_restart_and_bad_files() {
    let dir = std::env::temp_dir().join(format!("loopwin-usage-{}", std::process::id()));
    let path = dir.join("usage.json");
    assert_eq!(Usage::load(&path), Usage::default());
    let mut u = Usage::default();
    u.add(TopHalf);
    u.actions.insert("FromTheFuture".into(), 4);
    u.save(&path).unwrap();
    assert_eq!(Usage::load(&path), u);
    assert_eq!(u.favorites(5), [(TopHalf, 1)]);

    std::fs::write(&path, "{ broken").unwrap();
    assert_eq!(Usage::load(&path), Usage::default());
    assert!(dir.join("usage.broken.json").exists());
    std::fs::remove_dir_all(dir).unwrap();
}
