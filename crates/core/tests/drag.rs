use loopwin_core::action::Direction::{self, *};
use loopwin_core::drag::{Drag, edge_action, size_while_dragged, with_size};
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{History, Placement};
use loopwin_core::settings::Settings;

const START: Placement = Placement { frame: Rect::new(108.0, 100.0, 400.0, 300.0), maximized: false };
const WHOLE: Rect = Rect::new(100.0, 100.0, 416.0, 308.0);
const BORDER: [i32; 4] = [8, 0, 8, 8];
const HALF: Placement = Placement { frame: Rect::new(0.0, 0.0, 600.0, 900.0), maximized: false };

fn screen() -> Screen {
    let bounds = Rect::new(-1000.0, 0.0, 1000.0, 800.0);
    Screen { id: 1, bounds, work_area: Rect { h: 760.0, ..bounds }, scale: 1.0 }
}

fn snapped(action: Direction) -> History {
    let mut h = History::default();
    h.add(7, START, &action.into(), HALF);
    h
}

#[test]
fn moving_is_told_apart_from_resizing() {
    let mut d = Drag::new(START, WHOLE);
    assert!(!d.follow(WHOLE));
    // From the left edge, then from the right one
    assert!(!d.follow(Rect::new(90.0, 100.0, 426.0, 308.0)));
    assert!(!d.follow(Rect::new(90.0, 100.0, 500.0, 308.0)));

    let mut d = Drag::new(START, WHOLE);
    assert!(d.follow(Rect { x: 101.0, ..WHOLE }));
    assert!(d.follow(Rect { x: 101.0, w: 300.0, ..WHOLE }), "it stays a move once it is one");
}

#[test]
fn undo_goes_back_to_where_the_drag_began() {
    let mut d = Drag::new(START, WHOLE);
    d.follow(Rect { x: 300.0, ..WHOLE });
    assert_eq!(d.before(false, BORDER), START);

    // Windows gave a window that it had snapped its own size back
    let mut d = Drag::new(HALF, Rect::new(-8.0, 0.0, 616.0, 908.0));
    assert!(!d.follow(WHOLE));
    assert!(d.follow(Rect { x: 150.0, ..WHOLE }));
    assert_eq!(d.before(false, BORDER).frame, Rect::new(158.0, 100.0, 400.0, 300.0));
    assert_eq!(d.before(true, BORDER), HALF);

    let maximized = Placement { maximized: true, ..START };
    let mut d = Drag::new(maximized, Rect::new(-8.0, -8.0, 1216.0, 916.0));
    d.follow(WHOLE);
    assert_eq!(d.before(false, BORDER), maximized);
}

#[test]
fn every_edge_has_its_action() {
    let s = screen();
    for (x, y, action) in [
        (-1000.0, 400.0, Some(LeftHalf)),
        (-997.0, 400.0, Some(LeftHalf)),
        (-996.0, 400.0, None),
        (-1000.0, 99.0, Some(TopLeftQuarter)),
        (-1000.0, 701.0, Some(BottomLeftQuarter)),
        (-1.0, 400.0, Some(RightHalf)),
        (-1.0, 0.0, Some(TopRightQuarter)),
        (-1.0, 799.0, Some(BottomRightQuarter)),
        (-500.0, 0.0, Some(Maximize)),
        (-900.0, 0.0, Some(TopLeftQuarter)),
        (-100.0, 0.0, Some(TopRightQuarter)),
        (-900.0, 799.0, Some(LeftThird)),
        (-500.0, 799.0, Some(HorizontalCenterThird)),
        (-100.0, 799.0, Some(RightThird)),
        (-500.0, 765.0, None),
        (-500.0, 400.0, None),
    ] {
        assert_eq!(edge_action((x, y), &s), action, "at {x}, {y}");
    }
    let sharp = Screen { scale: 2.0, ..s };
    assert_eq!(edge_action((-993.0, 400.0), &sharp), Some(LeftHalf));
}

#[test]
fn the_old_size_comes_back_under_the_pointer() {
    let size = (400.0, 300.0);
    assert_eq!(with_size(HALF.frame, size, (200.0, 10.0)), Rect::new(0.0, 0.0, 400.0, 300.0));
    // Past the old width, so it keeps its relative place
    assert_eq!(with_size(HALF.frame, size, (450.0, 10.0)), Rect::new(150.0, 0.0, 400.0, 300.0));
}

#[test]
fn a_dragged_window_always_reaches_the_pointer() {
    let size = (400.0, 300.0);
    let at = |x| size_while_dragged(HALF.frame, size, (x, 10.0), 60.0);
    assert_eq!(at(200.0), size);
    assert_eq!(at(400.0), (460.0, 300.0));
    // Taken at its very end
    assert_eq!(at(HALF.frame.w - 5.0), (HALF.frame.w, 300.0));
    // A window that gets bigger has no such trouble
    assert_eq!(size_while_dragged(HALF.frame, (900.0, 700.0), (450.0, 10.0), 60.0), (900.0, 700.0));
}

#[test]
fn only_a_snapped_window_gets_its_old_size_back() {
    let dragged = Placement { frame: Rect { x: 30.0, ..HALF.frame }, maximized: false };
    assert_eq!(snapped(LeftHalf).before_snap(7, &dragged), Some(START.frame));
    assert_eq!(snapped(Larger).before_snap(7, &dragged), None);
    assert_eq!(History::default().before_snap(7, &dragged), None);

    // Nudged after it was snapped
    let mut h = snapped(LeftHalf);
    h.add(7, HALF, &MoveRight.into(), dragged);
    assert_eq!(h.before_snap(7, &dragged), Some(START.frame));

    // Resized by hand since then, so that size counts from now on
    let mut h = snapped(LeftHalf);
    let resized = Placement { frame: Rect { w: 500.0, ..HALF.frame }, maximized: false };
    assert_eq!(h.before_snap(7, &resized), None);
    assert_eq!(h.initial(7), None);

    // Windows does this itself for maximized windows
    let mut h = History::default();
    let maximized = Placement { maximized: true, ..START };
    h.add(7, START, &Maximize.into(), maximized);
    assert_eq!(h.before_snap(7, &maximized), None);
}

#[test]
fn settings_from_before_get_the_new_defaults() {
    let s = Settings::from_json(r#"{ "window_gap": 5 }"#).unwrap();
    assert!(s.glide && s.restore_on_drag && !s.drag_to_snap);
}
