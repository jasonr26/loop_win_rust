use loopwin_core::action::Direction::*;
use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::session::{History, Placement, Session, Window};
use loopwin_core::settings::{Settings, default_keybinds};
use loopwin_core::stash::{Around, Drift, Edge, File, Saved, Stash, Stashed, Step, is_stranded, reachable};

const HOME: Rect = Rect::new(300.0, 200.0, 600.0, 400.0);

fn screen(id: isize, x: f64) -> Screen {
    let bounds = Rect::new(x, 0.0, 1600.0, 900.0);
    Screen { id, bounds, work_area: Rect { h: 860.0, ..bounds }, scale: 1.0 }
}

fn at(frame: Rect) -> Placement {
    Placement { frame, maximized: false }
}

fn stashed(id: isize, edge: Edge, from: Rect) -> Stashed {
    Stashed::new(id, (1, "chat.exe".into()), edge, at(from), &from, screen(1, 0.0), 20.0)
}

fn one(edge: Edge) -> Stash {
    let mut s = Stash::default();
    assert!(s.add(stashed(7, edge, HOME)).is_empty());
    s
}

fn point(now: u64, pointer: (f64, f64)) -> Around {
    Around { now, pointer, ..Around::default() }
}

const OUT: Step = Step { id: 7, out: true };
const BACK: Step = Step { id: 7, out: false };

#[test]
fn only_a_strip_stays_on_the_screen() {
    let places = |edge| {
        let w = stashed(7, edge, HOME);
        (w.shown, w.hidden)
    };
    assert_eq!(places(Edge::Left), (Rect { x: 0.0, ..HOME }, Rect { x: -580.0, ..HOME }));
    assert_eq!(places(Edge::Right), (Rect { x: 1000.0, ..HOME }, Rect { x: 1580.0, ..HOME }));
    assert_eq!(places(Edge::Bottom), (Rect { y: 460.0, ..HOME }, Rect { y: 840.0, ..HOME }));
    // Never more than a fifth of a small window
    assert_eq!(stashed(7, Edge::Left, Rect { w: 60.0, ..HOME }).hidden.right(), 12.0);
    // One that is larger than the screen gets smaller, so that all of it can slide out
    assert_eq!(stashed(7, Edge::Left, Rect::new(-50.0, -50.0, 3000.0, 2000.0)).shown, screen(1, 0.0).work_area);
}

#[test]
fn the_pointer_brings_it_out_and_leaving_hides_it() {
    let mut s = one(Edge::Left);
    assert_eq!(s.decide(&point(0, (10.0, 300.0))), []);
    assert_eq!(s.decide(&point(40, (900.0, 300.0))), [], "passing by isn't enough");
    assert_eq!(s.decide(&point(100, (10.0, 300.0))), []);
    assert_eq!(s.decide(&point(200, (0.0, 310.0))), [OUT]);
    assert_eq!(s.decide(&point(240, (500.0, 300.0))), []);
    assert_eq!(s.decide(&point(1240, (610.0, 300.0))), [], "a little outside is still fine");
    assert_eq!(s.decide(&point(1300, (700.0, 300.0))), []);
    assert_eq!(s.decide(&point(1340, (500.0, 300.0))), [], "coming back in time keeps it");
    assert_eq!(s.decide(&point(1400, (700.0, 300.0))), []);
    assert_eq!(s.decide(&point(1600, (700.0, 300.0))), [BACK]);
    assert_eq!(s.decide(&point(1700, (10.0, 100.0))), []);
    assert_eq!(s.decide(&point(1900, (10.0, 100.0))), [], "that is above the strip");
}

#[test]
fn it_stays_while_something_goes_on() {
    let mut s = one(Edge::Right);
    s.focused(7);
    let away = (100.0, 100.0);
    let summoned = |now| Around { focused: Some(7), ..point(now, away) };
    assert_eq!(s.decide(&summoned(0)), []);
    assert_eq!(s.decide(&summoned(5000)), [], "switched to with the keyboard");
    let menu = |now| Around { pointed: Some(7), ..point(now, away) };
    assert_eq!(s.decide(&menu(6000)), [], "its menu reaches further than the window");
    let busy = |now| Around { busy: true, ..point(now, away) };
    assert_eq!(s.decide(&busy(7000)), []);
    assert_eq!(s.decide(&busy(9000)), []);
    // The pointer has been there meanwhile, so now it counts
    assert_eq!(s.decide(&summoned(10000)), []);
    assert_eq!(s.decide(&summoned(10200)), [BACK]);
}

#[test]
fn nothing_comes_out_over_a_game_or_from_another_desktop() {
    let mut s = one(Edge::Left);
    for now in [0, 200] {
        assert_eq!(s.decide(&Around { quiet: true, ..point(now, (1.0, 300.0)) }), []);
        assert_eq!(s.decide(&Around { away: vec![7], ..point(now + 1000, (1.0, 300.0)) }), []);
    }
}

#[test]
fn one_window_is_out_at_a_time() {
    let mut s = one(Edge::Left);
    s.add(stashed(8, Edge::Right, HOME));
    assert_eq!(s.focused(7), [OUT]);
    assert_eq!(s.focused(7), []);
    assert_eq!(s.decide(&point(0, (1599.0, 300.0))), []);
    assert_eq!(s.decide(&point(100, (1599.0, 300.0))), [BACK, Step { id: 8, out: true }]);
    assert_eq!(s.focused(7), [Step { id: 8, out: false }, OUT]);
}

#[test]
fn windows_at_the_same_edge_need_a_free_part() {
    let gone = |other: Rect| {
        let mut s = one(Edge::Left);
        let gone = s.add(stashed(8, Edge::Left, other));
        gone.iter().map(|w| w.id).collect::<Vec<_>>()
    };
    assert_eq!(gone(HOME), [7]);
    assert_eq!(gone(Rect { y: 250.0, ..HOME }), [7]);
    assert_eq!(gone(Rect { y: 300.0, ..HOME }), [0isize; 0]);
    assert_eq!(gone(Rect::new(0.0, 610.0, 300.0, 200.0)), [0isize; 0]);
    let mut s = one(Edge::Left);
    assert!(s.add(stashed(8, Edge::Bottom, HOME)).is_empty());

    // The shorter one in the middle of a long one can still be reached
    let mut s = one(Edge::Left);
    assert!(s.add(stashed(8, Edge::Left, Rect { y: 0.0, h: 860.0, ..HOME })).is_empty());
    s.decide(&point(0, (1.0, 300.0)));
    assert_eq!(s.decide(&point(100, (1.0, 300.0))), [OUT]);
}

#[test]
fn stashing_again_keeps_the_first_place() {
    let mut s = one(Edge::Left);
    assert!(s.add(stashed(7, Edge::Right, Rect { x: 0.0, ..HOME })).is_empty());
    assert_eq!((s.windows.len(), s.windows[0].before), (1, at(HOME)));
}

#[test]
fn it_goes_to_an_edge_with_no_screen_behind_it() {
    let screens = [screen(1, 0.0), screen(2, 1600.0), screen(3, -1600.0)];
    let id = |edge: Edge, from: usize| edge.screen(&HOME, &screens[from], &screens).id;
    assert_eq!([id(Edge::Left, 0), id(Edge::Right, 0), id(Edge::Bottom, 0)], [3, 2, 1]);
    // A lower screen that is only beside a part of the edge
    let mut beside = screen(2, 1600.0);
    beside.bounds.y = 700.0;
    let screens = [screen(1, 0.0), beside];
    assert_eq!(Edge::Right.screen(&HOME, &screens[0], &screens).id, 1);
    assert_eq!(Edge::Right.screen(&Rect { y: 400.0, ..HOME }, &screens[0], &screens).id, 2);
}

#[test]
fn it_notices_when_someone_else_moves_the_window() {
    let screens = [screen(1, 0.0)];
    let check = |out: bool, now: Placement| {
        let mut s = one(Edge::Left);
        if out {
            s.focused(7);
        }
        assert_eq!(s.check(7, &now, &screens, 20.0), Drift::None, "it may still be on its way");
        s.check(7, &now, &screens, 20.0);
        (s.check(7, &now, &screens, 20.0), s.windows[0].place())
    };
    let hidden = Rect { x: -580.0, ..HOME };
    assert_eq!(check(false, at(hidden)), (Drift::None, hidden));
    assert_eq!(check(false, at(HOME)).0, Drift::Gone);
    assert_eq!(check(true, at(HOME)).0, Drift::Gone);
    assert_eq!(check(true, Placement { frame: Rect { x: 0.0, ..HOME }, maximized: true }).0, Drift::Gone);
    let wider = Rect { x: 0.0, w: 700.0, ..HOME };
    assert_eq!(check(true, at(wider)), (Drift::None, wider));
    // An app that grows while it is hidden
    let grown = check(false, at(Rect { x: -580.0, w: 610.0, ..HOME }));
    assert_eq!(grown, (Drift::Correct, Rect { x: -590.0, w: 610.0, ..HOME }));
}

#[test]
fn an_app_that_insists_is_left_alone() {
    let screens = [screen(1, 0.0)];
    let mut s = one(Edge::Left);
    let wrong = at(Rect { x: -570.0, ..HOME });
    let results: Vec<_> = (0..12).map(|_| s.check(7, &wrong, &screens, 20.0)).filter(|d| *d != Drift::None).collect();
    assert_eq!(results, [Drift::Correct, Drift::Correct, Drift::Correct, Drift::Gone]);
}

#[test]
fn it_follows_changes_to_the_screens() {
    let mut s = one(Edge::Left);
    s.add(stashed(8, Edge::Right, HOME));
    assert_eq!(s.rearrange(&[screen(1, 0.0)], 20.0), (vec![], vec![]));
    assert_eq!(s.rearrange(&[screen(1, 0.0)], 40.0).0, [7, 8], "a wider strip");
    // Another screen on the right takes that edge away
    let (moved, gone) = s.rearrange(&[screen(1, 0.0), screen(2, 1600.0)], 40.0);
    assert!(moved.is_empty() && gone.len() == 1 && gone[0].id == 8);
    // And an unplugged one takes all of them
    let (_, gone) = s.rearrange(&[screen(2, 1600.0)], 40.0);
    assert!(gone.len() == 1 && s.windows.is_empty());
}

#[test]
fn windows_come_back_within_reach() {
    let screens = [screen(1, 0.0)];
    assert_eq!(reachable(&HOME, &screens), HOME);
    assert!(is_stranded(&stashed(7, Edge::Left, HOME).hidden, &screens));
    assert!(is_stranded(&stashed(7, Edge::Bottom, HOME).hidden, &screens));
    let unplugged = Rect { x: 2000.0, ..HOME };
    assert_eq!(reachable(&unplugged, &screens), Rect { x: 1000.0, ..HOME });
}

#[test]
fn a_window_that_was_closed_while_hidden_opens_in_reach() {
    let screens = [screen(1, 0.0)];
    let w = stashed(7, Edge::Left, HOME);
    let mut f = File::default();
    f.add_closed(Saved::from(&w));
    f.add_closed(Saved::from(&w));
    assert_eq!(f.closed.len(), 1);
    assert_eq!(f.take_closed("other.exe", &w.hidden, &screens), None);
    assert_eq!(f.take_closed("chat.exe", &HOME, &screens), None, "it opened somewhere else");
    assert_eq!(f.take_closed("Chat.exe", &w.hidden, &screens), Some(at(HOME)));
    assert!(f.closed.is_empty());
    for i in 0..50 {
        f.add_closed(Saved { program: format!("{i}.exe"), ..Saved::from(&w) });
    }
    assert_eq!((f.closed.len(), f.closed[19].program.as_str()), (20, "49.exe"));
}

fn session(place: Placement, stashed_from: Option<Placement>, h: &mut History) -> Session {
    let window = Window { id: 7, placement: place, fixed_size: false, others: vec![], stashed_from };
    let screens = vec![screen(1, 0.0), screen(2, 1600.0)];
    Session::new(Some(window), screens[0].clone(), screens, h)
}

#[test]
fn stashing_and_undo_keep_the_history() {
    let (s, mut h) = (Settings { screen_gap: 10.0, ..Settings::default() }, History::default());
    let half = at(Rect::new(0.0, 0.0, 800.0, 860.0));
    h.add(7, at(HOME), &LeftHalf.into(), half);

    let mut o = session(half, None, &mut h);
    o.choose(&StashRight.into(), &s, &h);
    // Right of the first screen is the second one, and there is no gap behind an edge
    assert_eq!((o.screen.id, o.frame), (2, Some(Rect::new(2400.0, 0.0, 800.0, 860.0))));
    h.add(7, half, &StashRight.into(), at(o.frame.unwrap()));

    let mut o = session(at(Rect::new(3180.0, 0.0, 800.0, 860.0)), Some(half), &mut h);
    o.choose(&Undo.into(), &s, &h);
    assert_eq!(o.action.as_ref().unwrap().direction, Unstash);
    assert_eq!(o.returns_to(&h), Some(half));
    h.add(7, half, &Unstash.into(), half);

    let mut o = session(half, None, &mut h);
    o.choose(&Unstash.into(), &s, &h);
    assert_eq!(o.frame, None, "there is nothing to bring back");
    o.choose(&Undo.into(), &s, &h);
    assert_eq!(o.returns_to(&h), Some(at(HOME)), "undo goes on with what came before");
}

#[test]
fn older_settings_get_the_new_keys_once() {
    let old = r#"{ "keybinds": [{ "keys": "A", "action": { "direction": "Close" } }] }"#;
    let s = Settings::from_json(old).unwrap();
    let keys: Vec<&str> = s.keybinds.iter().map(|k| k.keys.as_str()).collect();
    assert_eq!(keys, ["A", "D", "S", "W"]);
    assert_eq!(s.keybinds[0].action.direction, Close);
    let mut fewer = s.clone();
    fewer.keybinds.truncate(1);
    assert_eq!(Settings::from_json(&fewer.to_json()).unwrap(), fewer, "removed ones stay away");
    assert_eq!(Settings::from_json("{}").unwrap().keybinds, default_keybinds());
}
