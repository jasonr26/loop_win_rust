//! What is chosen while the menu is open, and what was done to each window before.

use std::collections::HashMap;

use crate::action::{Action, Direction, Direction::*};
use crate::frame;
use crate::geometry::{Rect, Screen};
use crate::settings::Settings;
use crate::stash::{Again, Edge, Stash};

/// Identifies a window. Holds a Windows `HWND`.
pub type WindowId = isize;

/// Where a window is. A maximized window keeps the frame it would restore to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub frame: Rect,
    pub maximized: bool,
}

#[derive(Clone, Debug)]
pub struct Window {
    pub id: WindowId,
    pub placement: Placement,
    pub fixed_size: bool,
    pub others: Vec<Rect>,
    /// Where it was before it was stashed, if it is.
    pub stashed_from: Option<Placement>,
}

impl Window {
    /// Where it was put last, not counting the stash.
    pub fn before(&self) -> Placement {
        self.stashed_from.unwrap_or(self.placement)
    }
}

#[derive(Debug)]
struct Record {
    initial: Placement,
    actions: Vec<(Action, Placement)>,
}

/// Remembers what was done to each window, for undo, original position and continuing cycles.
#[derive(Debug, Default)]
pub struct History(HashMap<WindowId, Record>);

const MAX_ACTIONS: usize = 50;

impl History {
    /// Forgets a window that was moved some other way since, as Loop does after a drag.
    pub fn sync(&mut self, id: WindowId, now: &Placement) {
        let Some(r) = self.0.get(&id) else { return };
        let last = r.actions.last().map_or(&r.initial, |(_, p)| p);
        let unchanged = last.maximized == now.maximized && (now.maximized || last.frame.is_close_to(&now.frame, 2.0));
        if !unchanged {
            self.0.remove(&id);
        }
    }

    /// `after` is where the window really ended up, which can differ from where it was asked to go.
    pub fn add(&mut self, id: WindowId, before: Placement, action: &Action, after: Placement) {
        match action.direction {
            InitialFrame => {
                self.0.remove(&id);
            }
            // That is a place to wait, and the window then goes on from where it was
            StashLeft | StashRight | StashBottom | UnstashAll => {}
            Unstash if after.maximized == before.maximized && after.frame.is_close_to(&before.frame, 2.0) => {}
            Undo => {
                let Some(r) = self.0.get_mut(&id) else { return };
                r.actions.pop();
                match r.actions.last_mut() {
                    Some((_, p)) => *p = after,
                    None => {
                        self.0.remove(&id);
                    }
                }
            }
            _ => {
                let r = self.0.entry(id).or_insert(Record { initial: before, actions: Vec::new() });
                r.actions.push((action.clone(), after));
                if r.actions.len() > MAX_ACTIONS {
                    r.actions.remove(0);
                }
            }
        }
    }

    /// The frame that a snapped window had before, now that it is dragged away. `None` when it should stay as it is.
    pub fn before_snap(&mut self, id: WindowId, now: &Placement) -> Option<Rect> {
        let r = self.0.get(&id)?;
        // Only the size counts, since the drag has already begun
        let same_size = |a: &Rect, b: &Rect| (a.w - b.w).abs() <= 2.0 && (a.h - b.h).abs() <= 2.0;
        let (_, last) = r.actions.last()?;
        if last.maximized != now.maximized || !same_size(&last.frame, &now.frame) {
            self.0.remove(&id);
            return None;
        }
        // Someone who changed the size step by step wants to keep it
        let (action, _) = r.actions.iter().rev().find(|(a, _)| !a.direction.is_move() && a.direction != Unstash)?;
        let snapped = action.direction.snaps() && !now.maximized && !same_size(&r.initial.frame, &now.frame);
        snapped.then_some(r.initial.frame)
    }

    pub fn initial(&self, id: WindowId) -> Option<Placement> {
        self.0.get(&id).map(|r| r.initial)
    }

    pub fn last_action(&self, id: WindowId) -> Option<&Action> {
        self.0.get(&id)?.actions.last().map(|(a, _)| a)
    }

    pub fn previous(&self, id: WindowId) -> Option<Placement> {
        let r = self.0.get(&id)?;
        match r.actions.as_slice() {
            [] => None,
            [_] => Some(r.initial),
            [.., (_, p), _] => Some(*p),
        }
    }

    pub fn retain(&mut self, exists: impl Fn(WindowId) -> bool) {
        self.0.retain(|&id, _| exists(id));
    }
}

/// The last of the nine slots.
pub const MIDDLE_SLOT: usize = 8;

/// How far the menu reaches from its middle, at 100% scale.
pub const MENU_RADIUS: f64 = 50.0;

/// Which slot the pointer is over, or `None` while it is still too close to where the menu opened.
pub fn slot_at(dx: f64, dy: f64, thickness: f64, scale: f64) -> Option<usize> {
    let distance = dx.hypot(dy) / scale;
    if distance > MENU_RADIUS - thickness {
        let degrees = dx.atan2(-dy).to_degrees().rem_euclid(360.0); // 0 is up, clockwise
        return Some(((degrees + 22.5) / 45.0) as usize % 8);
    }
    (distance > 10.0).then_some(MIDDLE_SLOT)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Slot(usize),
    Keybind(usize),
}

/// One opening of the menu, from the first press until the window moves.
pub struct Session {
    pub window: Option<Window>,
    pub screen: Screen,
    /// The action that would run now. Never a cycle, but one of its steps.
    pub action: Option<Action>,
    /// Where the window would go. `None` when the action doesn't move it.
    pub frame: Option<Rect>,
    screens: Vec<Screen>,
    /// The screen that other actions go on with, while the chosen one stashes the window.
    before_stash: Option<Screen>,
    /// Where the window goes if it is brought back, in case it is stashed.
    unstash_to: Option<Placement>,
    /// What is stashed already and can be shown now.
    pub stash: Stash,
    /// Set if the chosen action shows or hides a stashed window, instead of doing something with `window`.
    pub again: Option<Again>,
    /// Whether to stash the window even if there is one at that edge.
    adds: bool,
    source: Option<Source>,
    slot: Option<usize>,
    cycle: Vec<Action>,
    step: usize,
    base: Option<Rect>,
}

impl Session {
    pub fn new(window: Option<Window>, screen: Screen, screens: Vec<Screen>, history: &mut History) -> Self {
        if let Some(w) = &window {
            history.sync(w.id, &w.before());
        }
        Self {
            window,
            screen,
            action: None,
            frame: None,
            screens,
            before_stash: None,
            unstash_to: None,
            stash: Stash::default(),
            again: None,
            adds: false,
            source: None,
            slot: None,
            cycle: Vec::new(),
            step: 0,
            base: None,
        }
    }

    /// The slot to light up, when the choice came from the pointer.
    pub fn slot(&self) -> Option<usize> {
        match self.source {
            Some(Source::Slot(s)) => Some(s),
            _ => None,
        }
    }

    /// The usable area with the gap at the screen edges taken off.
    pub fn bounds(&self, settings: &Settings) -> Rect {
        let gap = settings.screen_gap * self.screen.scale;
        self.screen.work_area.inset(gap, gap, gap, gap)
    }

    /// Chooses an action that came from neither the menu nor a key.
    pub fn choose(&mut self, action: &Action, settings: &Settings, history: &History) {
        self.enter(action, false, settings, history);
    }

    /// Follows the pointer. Returns whether the choice changed.
    pub fn select_slot(&mut self, slot: Option<usize>, settings: &Settings, history: &History) -> bool {
        // Compared with the last slot rather than the last choice, so a small nudge doesn't undo a key press
        if slot == self.slot {
            return false;
        }
        self.slot = slot;
        self.source = slot.map(Source::Slot);
        match slot {
            Some(s) => self.enter(&settings.menu_actions[s], false, settings, history),
            None => {
                self.cycle.clear();
                self.action = None;
                self.frame = None;
                self.again = None;
                self.base = None;
            }
        }
        true
    }

    pub fn press_keybind(
        &mut self,
        index: usize,
        repeat: bool,
        reverse: bool,
        settings: &Settings,
        history: &History,
    ) -> bool {
        let Some(keybind) = settings.keybinds.get(index) else { return false };
        if repeat && !keybind.action.direction.is_incremental() {
            return false;
        }
        let again = self.source == Some(Source::Keybind(index));
        self.source = Some(Source::Keybind(index));
        if again && !self.cycle.is_empty() {
            return self.advance(if reverse { -1 } else { 1 }, settings, history);
        }
        self.enter(&keybind.action, reverse, settings, history);
        true
    }

    /// Goes to the next or previous size, or repeats an action such as Larger.
    pub fn step(&mut self, by: i32, settings: &Settings, history: &History) -> bool {
        if !self.cycle.is_empty() {
            return self.advance(by, settings, history);
        }
        let Some(action) = self.action.clone().filter(|a| a.direction.is_incremental()) else { return false };
        let direction = if by < 0 { action.direction.opposite() } else { None };
        // Stepping back is a passing change, so stepping forward again still does the chosen action
        self.apply(&direction.map_or(action.clone(), Action::from), settings, history);
        self.action = Some(action);
        true
    }

    fn enter(&mut self, action: &Action, reverse: bool, settings: &Settings, history: &History) {
        self.cycle.clear();
        self.adds = reverse;
        if action.direction != Cycle {
            let direction = if reverse { action.direction.opposite() } else { None };
            self.apply(&direction.map_or_else(|| action.clone(), Action::from), settings, history);
            return;
        }

        // Cycles don't nest
        let steps: Vec<Action> = action.steps.iter().filter(|s| s.direction != Cycle).cloned().collect();
        if steps.is_empty() {
            self.apply(&NoAction.into(), settings, history);
            return;
        }
        // A window that is already at one of the sizes goes on to the next one
        let last = match &self.window {
            Some(w) if !settings.restart_cycles => history.last_action(w.id),
            _ => None,
        };
        let by = if reverse { -1 } else { 1 };
        let at = steps.iter().position(|s| Some(s) == last);
        self.step = at.map_or(0, |at| wrap(at, by, steps.len()));
        self.cycle = steps;
        self.apply(&self.cycle[self.step].clone(), settings, history);
    }

    fn advance(&mut self, by: i32, settings: &Settings, history: &History) -> bool {
        if self.cycle.len() < 2 {
            return false;
        }
        self.step = wrap(self.step, by, self.cycle.len());
        self.apply(&self.cycle[self.step].clone(), settings, history);
        true
    }

    fn apply(&mut self, action: &Action, settings: &Settings, history: &History) {
        self.again = None;
        if action.direction.switches_screen() {
            self.switch_screen(action, settings, history);
            return;
        }
        // For a stashed window, that was the last thing done to it
        let is_stashed = self.window.as_ref().is_some_and(|w| w.stashed_from.is_some());
        self.unstash_to = self.window.as_ref().and_then(|w| w.stashed_from);
        let comes_back = action.direction == Unstash && !settings.stash_returns_home;
        let action = if action.direction == Undo && is_stashed { &Unstash.into() } else { action };
        if let Some(screen) = self.before_stash.take() {
            self.screen = screen;
        }
        let stashed = self.window.as_ref().and_then(|w| self.stash.get(w.id));
        if let Some(w) = stashed.filter(|_| comes_back) {
            self.unstash_to = Some(Placement { frame: w.at_edge(&self.screens), maximized: false });
            self.before_stash = Some(std::mem::replace(&mut self.screen, w.screen.clone()));
        }
        if let Some(edge) = Edge::of(action.direction) {
            // Stays on its own screen, wherever the pointer is
            let window = self.window.as_ref().map(|w| w.placement.frame);
            let shown = |s: &Screen| window.map_or(0.0, |w| s.bounds.intersection(&w).area());
            let own = self.screens.iter().filter(|s| shown(s) > 0.0).max_by(|a, b| shown(a).total_cmp(&shown(b)));
            let own = own.unwrap_or(&self.screen);
            let screen = match settings.stash_outer_edge {
                true => edge.outer_screen(&window.unwrap_or(own.work_area), own, &self.screens),
                false => own.clone(),
            };
            let there = self.stash.again(edge, &screen).filter(|_| !self.adds);
            self.before_stash = Some(std::mem::replace(&mut self.screen, screen));
            if let Some((again, shown)) = there {
                self.again = Some(again);
                self.frame = Some(shown);
                self.action = Some(action.clone());
                return;
            }
        }
        self.resolve(action, settings, history);
        self.action = Some(action.clone());
    }

    fn resolve(&mut self, action: &Action, settings: &Settings, history: &History) {
        let id = self.window.as_ref().map(|w| w.id);
        let input = frame::Input {
            // Behind the edge there is no gap
            bounds: if action.direction.stashes() { self.screen.work_area } else { self.bounds(settings) },
            window: self.window.as_ref().map(|w| w.placement.frame),
            fixed_size: self.window.as_ref().is_some_and(|w| w.fixed_size),
            base: self.base,
            undo: id.and_then(|id| history.previous(id)).map(|p| p.frame),
            initial: id.and_then(|id| history.initial(id)).map(|p| p.frame),
            unstash: self.unstash_to.map(|p| p.frame),
            others: self.window.as_ref().map_or(&[], |w| &w.others),
            step: settings.step_size * self.screen.scale,
            gap: settings.window_gap * self.screen.scale,
        };
        self.frame = frame::raw(action, &input).map(|raw| frame::finish(action, raw, &input));
        self.base = self.frame.or(self.base);
    }

    fn switch_screen(&mut self, action: &Action, settings: &Settings, history: &History) {
        let Some(target) = find_screen(action.direction, &self.screen, &self.screens) else { return };
        let from = self.bounds(settings);
        let current = self.base.or(self.window.as_ref().map(|w| w.placement.frame));
        self.screen = target.clone();
        if let Some(chosen) = self.action.clone().filter(|a| a.direction.is_stateless()) {
            self.resolve(&chosen, settings, history);
            return;
        }

        // Keep the same relative place on the new screen
        self.action = Some(action.clone());
        let to = self.bounds(settings);
        self.frame = current.map(|c| {
            let mapped = c.map_to(&from, &to);
            match &self.window {
                Some(w) if w.fixed_size => w.placement.frame.centered_in(&mapped),
                _ => mapped,
            }
            .push_inside(&to)
        });
        self.base = self.frame.or(self.base);
    }

    /// Where undo and original position go back to, which may be a maximized window.
    pub fn returns_to(&self, history: &History) -> Option<Placement> {
        let id = self.window.as_ref()?.id;
        match self.action.as_ref()?.direction {
            Undo => history.previous(id),
            InitialFrame => history.initial(id),
            Unstash => self.unstash_to,
            _ => None,
        }
    }
}

fn wrap(at: usize, by: i32, len: usize) -> usize {
    (at as i32 + by).rem_euclid(len as i32) as usize
}

pub fn find_screen<'a>(direction: Direction, current: &Screen, screens: &'a [Screen]) -> Option<&'a Screen> {
    if screens.len() < 2 {
        return None;
    }
    let by = match direction {
        NextScreen => 1,
        PreviousScreen => -1,
        _ => {
            let side = match direction {
                LeftScreen => FocusLeft,
                RightScreen => FocusRight,
                TopScreen => FocusUp,
                _ => FocusDown,
            };
            return nearest(side, &current.bounds, screens.iter().filter(|s| s.id != current.id), |s| s.bounds);
        }
    };
    let mut ordered: Vec<&Screen> = screens.iter().collect();
    ordered.sort_by(|a, b| (a.bounds.x, a.bounds.y).partial_cmp(&(b.bounds.x, b.bounds.y)).unwrap());
    let at = ordered.iter().position(|s| s.id == current.id)?;
    Some(ordered[wrap(at, by, ordered.len())])
}

/// The closest item on one side, preferring those straight ahead over those off to the side.
pub fn nearest<T>(
    side: Direction,
    from: &Rect,
    items: impl IntoIterator<Item = T>,
    frame: impl Fn(&T) -> Rect,
) -> Option<T> {
    let (x, y) = from.center();
    items
        .into_iter()
        .filter_map(|item| {
            let (ix, iy) = frame(&item).center();
            let (dx, dy) = (ix - x, iy - y);
            let (ahead, across) = match side {
                FocusLeft => (-dx, dy),
                FocusRight => (dx, dy),
                FocusUp => (-dy, dx),
                _ => (dy, dx),
            };
            (ahead > 1.0).then_some((ahead + 2.0 * across.abs(), item))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, item)| item)
}
