//! Decides what raw keyboard and mouse events mean.
//!
//! A click trigger that is let go quickly leaves the menu open until the next click. That is comfortable, and it also
//! works with buttons that can only send a tap, as mouse apps do when they turn a button into a key press.
//! Held for longer, the same trigger acts when it is let go.
//!
//! A mouse button that Windows sees can keep its normal job. Its press is then held back until it is clear what it is
//! for: let go quickly it is given back to the app, and held for longer or moved toward a side it opens the menu.
//! A trigger can also need two presses. The first one is given back once no second one can follow.

use std::collections::{BTreeSet, HashMap};

use crate::keys::{Chord, Key};

pub const QUICK_CLICK_MS: u64 = 250;
/// A held key repeats faster than this, so a longer pause means its release was missed.
const LOST_RELEASE_MS: u64 = 1500;
const WHEEL_NOTCH: i32 = 120;
const WHEEL_COOLDOWN_MS: u64 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    /// Click to open, then click to choose. Holding works too.
    Click,
    /// Hold while choosing, let go to act.
    Hold,
}

/// Something that opens the menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub kind: TriggerKind,
    pub chord: Chord,
    /// Opens with the second of two quick presses.
    pub twice: bool,
    /// Whether a mouse button still does what it does without LoopWin. Changes nothing for keys and hidden buttons.
    pub keeps_job: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Measure how far the pointer moves from here on.
    Follow,
    Open(TriggerKind),
    /// How far the pointer is from where the menu opened, in physical pixels.
    Pointer {
        dx: f64,
        dy: f64,
    },
    Keybind {
        index: usize,
        repeat: bool,
        reverse: bool,
    },
    Step(i32),
    /// Keys that place a window without the menu.
    Shortcut {
        index: usize,
        repeat: bool,
    },
    /// Give a click that was held back to the app under the pointer.
    Click(Key),
    /// The same for a button that is still held. Its release isn't kept from the app.
    Press(Key),
    Commit,
    Cancel,
    /// Keep Windows from opening a menu when an Alt or Win trigger is let go.
    SuppressMenuKey,
    /// The same for a shortcut, while its Alt or Win is still held.
    SuppressMenuKeySoon,
    /// The keys pressed while recording. `None` when recording was cancelled.
    Recorded(Option<Chord>),
}

#[derive(Clone, Copy, Debug)]
struct Session {
    trigger: usize,
    opened_at: u64,
    latched: bool,
    chose: bool,
    dx: f64,
    dy: f64,
    /// The button that was held back before this opened, in case the menu can't be shown.
    held_back: Option<Key>,
}

/// The first press of a trigger, while it isn't clear yet what it is for.
#[derive(Clone, Copy, Debug)]
struct Waiting {
    trigger: usize,
    key: Key,
    since: u64,
    released: bool,
    /// Whether the press was kept from the app, which gets it back if this isn't for LoopWin.
    held_back: bool,
    dx: f64,
    dy: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecordWhat {
    /// Anything that can open the menu, including mouse buttons and lone modifiers.
    Trigger,
    /// Keys to press while the menu is open, or without it.
    Keybind,
}

struct Recording {
    what: RecordWhat,
    /// The most keys held at once so far.
    best: BTreeSet<Key>,
}

/// Every method that takes an event returns whether to keep it from other apps.
/// What the app should do is added to `events`, in order.
#[derive(Default)]
pub struct Machine {
    triggers: Vec<Trigger>,
    keybinds: Vec<Chord>,
    shortcuts: Vec<Chord>,
    reverse_with_shift: bool,
    pressed: BTreeSet<Key>,
    swallowed: BTreeSet<Key>,
    last_down: HashMap<Key, u64>,
    session: Option<Session>,
    waiting: Option<Waiting>,
    recording: Option<Recording>,
    wheel: i32,
    last_wheel_step: u64,
    pub paused: bool,
    /// Movement that counts as choosing something, in physical pixels.
    pub choose_distance: f64,
    /// Movement that reaches a side of the menu, in physical pixels.
    pub side_distance: f64,
    /// How long a button that keeps its job is held before the menu opens, in milliseconds.
    pub wait_ms: u64,
    /// How soon the second of two presses has to follow the first, in milliseconds.
    pub twice_ms: u64,
    pub events: Vec<Event>,
}

impl Machine {
    pub fn configure(
        &mut self,
        triggers: impl IntoIterator<Item = Trigger>,
        keybinds: impl IntoIterator<Item = Chord>,
        shortcuts: impl IntoIterator<Item = Chord>,
        reverse_with_shift: bool,
    ) {
        if self.session.is_some() {
            self.end(Event::Cancel);
        }
        self.waiting = None;
        self.triggers = triggers.into_iter().filter(|t| !t.chord.is_empty()).collect();
        self.keybinds = keybinds.into_iter().collect();
        // Others are kept as empty ones, which never fire, so that the numbers stay the same
        self.shortcuts =
            shortcuts.into_iter().map(|c| if c.works_without_menu() { c } else { Chord::default() }).collect();
        self.reverse_with_shift = reverse_with_shift;
    }

    pub fn is_pressed(&self, key: Key) -> bool {
        self.pressed.contains(&key)
    }

    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }

    /// Whether [`Self::pointer_moved`] needs to know about movement.
    pub fn follows_pointer(&self) -> bool {
        self.session.is_some() || self.waiting.is_some_and(|w| w.held_back)
    }

    /// When to call [`Self::tick`], if nothing else happens before.
    pub fn deadline(&self) -> Option<u64> {
        let w = self.waiting.filter(|w| w.held_back)?;
        Some(w.since + if self.triggers[w.trigger].twice { self.twice_ms } else { self.wait_ms })
    }

    /// Decides about a press that was held back for long enough.
    pub fn tick(&mut self, now: u64) {
        if self.deadline().is_some_and(|d| now >= d) {
            self.stop_waiting(now);
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The mouse hook is only installed while this is true, so it can't slow the pointer the rest of the time.
    pub fn needs_mouse(&self) -> bool {
        self.session.is_some()
            || self.recording.is_some()
            || self.swallowed.iter().any(|k| k.is_mouse_button())
            || self.triggers.iter().any(|t| t.chord.has_mouse_button())
    }

    /// Forgets which keys are held, for example after the PC was locked and their release never arrived.
    pub fn reset(&mut self) {
        if self.session.is_some() {
            self.end(Event::Cancel);
        }
        self.waiting = None;
        self.pressed.clear();
        self.swallowed.clear();
        self.last_down.clear();
    }

    /// Closes the menu without an event, for when the app couldn't show it.
    pub fn abort(&mut self) {
        if let Some(Session { held_back: Some(button), .. }) = self.session.take() {
            self.give_back(button, !self.pressed.contains(&button));
        }
    }

    fn give_back(&mut self, button: Key, released: bool) {
        if released {
            self.events.push(Event::Click(button));
        } else {
            self.swallowed.remove(&button);
            self.events.push(Event::Press(button));
        }
    }

    fn open(&mut self, trigger: usize, now: u64) {
        self.session =
            Some(Session { trigger, opened_at: now, latched: false, chose: false, dx: 0.0, dy: 0.0, held_back: None });
        self.wheel = 0;
        self.events.push(Event::Open(self.triggers[trigger].kind));
    }

    /// Opens the menu for a press that was held back, or gives it back if that was only the first of two.
    fn stop_waiting(&mut self, now: u64) {
        let Some(w) = self.waiting.take() else { return };
        if self.triggers[w.trigger].twice {
            if w.held_back {
                self.give_back(w.key, w.released);
            }
            return;
        }
        self.open(w.trigger, now);
        if let Some(s) = &mut self.session {
            s.held_back = Some(w.key);
        }
        self.pointer_moved(w.dx, w.dy, now);
    }

    pub fn start_recording(&mut self, what: RecordWhat) {
        self.reset();
        self.recording = Some(Recording { what, best: BTreeSet::new() });
    }

    pub fn stop_recording(&mut self) {
        self.recording = None;
    }

    /// `is_held` tells whether Windows sees a key as held right now.
    pub fn key_down(&mut self, key: Key, now: u64, is_held: impl Fn(Key) -> bool) -> bool {
        let repeat = self.pressed.contains(&key)
            && self.last_down.get(&key).is_some_and(|&t| now.saturating_sub(t) < LOST_RELEASE_MS);
        self.last_down.insert(key, now);
        // A release can be missed while a window that runs as administrator has the keyboard.
        // Swallowed keys never look held to Windows, so they can't be checked this way.
        let swallowed = &self.swallowed;
        self.pressed.retain(|&k| k == key || swallowed.contains(&k) || k.logitech_control().is_some() || is_held(k));
        self.pressed.insert(key);

        let swallow = if self.recording.is_some() {
            self.record_down(key)
        } else if self.session.is_some() {
            self.down_while_open(key, repeat)
        } else {
            self.down_while_closed(key, repeat, now)
        };
        if swallow {
            self.swallowed.insert(key);
        } else if !repeat {
            self.swallowed.remove(&key);
        }
        swallow
    }

    fn down_while_closed(&mut self, key: Key, repeat: bool, now: u64) -> bool {
        if repeat {
            let swallowed = self.swallowed.contains(&key);
            if swallowed && !self.paused {
                self.shortcut(key, true);
            }
            return swallowed;
        }
        if self.paused {
            return false;
        }
        if let Some(w) = self.waiting {
            let t = &self.triggers[w.trigger];
            if t.twice && t.chord.includes(key) {
                let second = w.released && now.saturating_sub(w.since) <= self.twice_ms;
                if second && self.fires(&t.chord, key) {
                    self.waiting = None;
                    self.events.push(Event::Follow);
                    self.open(w.trigger, now);
                    return !key.is_modifier();
                }
                if second {
                    // One of several keys, such as Ctrl of Ctrl + F13
                    return false;
                }
            }
            self.stop_waiting(now);
            if self.session.is_some() {
                return self.down_while_open(key, false);
            }
        }
        if let Some(trigger) = self.triggers.iter().position(|t| self.fires(&t.chord, key)) {
            let t = &self.triggers[trigger];
            let held_back = t.keeps_job && key.is_mouse_button();
            let twice = t.twice;
            self.events.push(Event::Follow);
            if held_back || twice {
                self.waiting = Some(Waiting { trigger, key, since: now, released: false, held_back, dx: 0.0, dy: 0.0 });
                // The first press of a key still reaches apps, so that it keeps working
                return key.is_mouse_button();
            }
            self.open(trigger, now);
            return !key.is_modifier();
        }
        self.shortcut(key, false)
    }

    /// Whether this key completes a shortcut that works without the menu.
    fn shortcut(&mut self, key: Key, repeat: bool) -> bool {
        let Some(index) = self.shortcuts.iter().position(|c| self.fires(c, key)) else { return false };
        if !repeat && self.shortcuts[index].keys().any(|k| matches!(k.without_side(), Key::ALT | Key::WIN)) {
            self.events.push(Event::SuppressMenuKeySoon);
        }
        self.events.push(Event::Shortcut { index, repeat });
        true
    }

    fn fires(&self, chord: &Chord, key: Key) -> bool {
        if !chord.includes(key) {
            return false;
        }
        if chord.is_modifiers_only() {
            return chord.matches(&self.pressed);
        }
        // Other keys may be held, such as W in a game, but the modifiers must be the ones asked for
        !key.is_modifier()
            && chord.is_held_in(&self.pressed)
            && self.pressed.iter().filter(|k| k.is_modifier()).all(|&k| chord.includes(k))
    }

    fn down_while_open(&mut self, key: Key, repeat: bool) -> bool {
        let Some(session) = self.session else { return false };
        if key == Key::ESCAPE {
            self.end(Event::Cancel);
            return true;
        }

        let chord = &self.triggers[session.trigger].chord;
        if chord.includes(key) {
            if repeat {
                return self.swallowed.contains(&key);
            }
            if session.latched && self.fires(chord, key) {
                self.end(Event::Commit);
            }
            return !key.is_modifier();
        }
        if key.is_modifier() {
            return false;
        }

        let mut held: BTreeSet<Key> =
            self.pressed.iter().filter(|&&k| !chord.includes(k)).map(|k| k.without_side()).collect();
        let mut index = self.keybind_for(&held);
        let mut reverse = false;
        if index.is_none() && self.reverse_with_shift && held.remove(&Key::SHIFT) {
            index = self.keybind_for(&held);
            reverse = index.is_some();
        }
        if let Some(index) = index {
            self.mark_chosen();
            self.events.push(Event::Keybind { index, repeat, reverse });
            return true;
        }
        if repeat && self.swallowed.contains(&key) {
            return true;
        }

        // Something else, such as Right Ctrl + C, so get out of the way
        self.end(Event::Cancel);
        self.shortcut(key, repeat)
    }

    fn keybind_for(&self, held: &BTreeSet<Key>) -> Option<usize> {
        let find = |held: &BTreeSet<Key>| self.keybinds.iter().position(|k| k.matches(held));
        // Plus and minus are also on the number pad, and some keyboards have a minus of their own only there
        find(held).or_else(|| find(&held.iter().map(|k| k.off_the_number_pad()).collect()))
    }

    pub fn key_up(&mut self, key: Key, now: u64) -> bool {
        let was_pressed = self.pressed.remove(&key);
        self.last_down.remove(&key);
        let swallowed = self.swallowed.remove(&key);

        if self.recording.is_some() {
            if was_pressed {
                self.record_up();
            }
            return swallowed;
        }
        if let Some(w) = &mut self.waiting
            && was_pressed
        {
            let t = &self.triggers[w.trigger];
            if t.twice {
                w.released |= t.chord.includes(key);
            } else if w.key == key {
                if now.saturating_sub(w.since) < self.wait_ms {
                    self.waiting = None;
                    self.events.push(Event::Click(key));
                } else {
                    self.stop_waiting(now);
                }
            }
        }
        if let Some(session) = self.session.filter(|s| was_pressed && !s.latched) {
            let Trigger { kind, chord, .. } = &self.triggers[session.trigger];
            if chord.includes(key) {
                let quick = now.saturating_sub(session.opened_at) < QUICK_CLICK_MS;
                let latch = *kind == TriggerKind::Click && !session.chose && quick;
                if matches!(key.without_side(), Key::ALT | Key::WIN) {
                    self.events.push(Event::SuppressMenuKey);
                }
                if latch {
                    self.session = Some(Session { latched: true, ..session });
                } else {
                    self.end(Event::Commit);
                }
            }
        }
        swallowed
    }

    pub fn mouse_down(&mut self, button: Key, now: u64, is_held: impl Fn(Key) -> bool) -> bool {
        // The left button has to keep working in the settings window, even while recording
        if !matches!(button, Key::LEFT_BUTTON | Key::RIGHT_BUTTON) {
            return self.key_down(button, now, is_held);
        }
        if !self.paused {
            self.stop_waiting(now);
        }
        let Some(session) = self.session else { return false };
        match button {
            Key::RIGHT_BUTTON => self.end(Event::Cancel),
            _ if session.latched => self.end(Event::Commit),
            _ => {
                self.mark_chosen();
                self.events.push(Event::Step(1));
            }
        }
        self.swallowed.insert(button);
        true
    }

    pub fn mouse_up(&mut self, button: Key, now: u64) -> bool {
        match button {
            Key::LEFT_BUTTON | Key::RIGHT_BUTTON => self.swallowed.remove(&button),
            _ => self.key_up(button, now),
        }
    }

    pub fn wheel(&mut self, delta: i32, now: u64) -> bool {
        if self.session.is_none() {
            return false;
        }
        if delta.signum() != self.wheel.signum() {
            self.wheel = 0;
        }
        self.wheel += delta;
        // A free-spinning wheel sends far more notches than anyone can follow
        if self.wheel.abs() >= WHEEL_NOTCH {
            let direction = -self.wheel.signum();
            self.wheel = 0;
            if now.saturating_sub(self.last_wheel_step) >= WHEEL_COOLDOWN_MS {
                self.last_wheel_step = now;
                self.mark_chosen();
                self.events.push(Event::Step(direction));
            }
        }
        true
    }

    /// Takes the movement since the last event, including any past the edge of the screen.
    pub fn pointer_moved(&mut self, dx: f64, dy: f64, now: u64) {
        if let Some(w) = self.waiting.as_mut().filter(|w| w.held_back) {
            w.dx += dx;
            w.dy += dy;
            // A click that is over has to be given back before the pointer is somewhere else
            let most = if w.released { self.side_distance.min(self.choose_distance) / 2.0 } else { self.side_distance };
            if w.dx.hypot(w.dy) > most {
                self.stop_waiting(now);
            }
            return;
        }
        let Some(s) = &mut self.session else { return };
        s.dx += dx;
        s.dy += dy;
        s.chose |= s.dx.hypot(s.dy) > self.choose_distance;
        self.events.push(Event::Pointer { dx: s.dx, dy: s.dy });
    }

    fn mark_chosen(&mut self) {
        if let Some(s) = &mut self.session {
            s.chose = true;
        }
    }

    fn end(&mut self, event: Event) {
        self.session = None;
        self.events.push(event);
    }

    fn record_down(&mut self, key: Key) -> bool {
        let Some(r) = &mut self.recording else { return false };
        if key == Key::ESCAPE && self.pressed.len() == 1 {
            self.recording = None;
            self.events.push(Event::Recorded(None));
            return true;
        }
        if r.what == RecordWhat::Keybind && (key.is_mouse_button() || key.logitech_control().is_some()) {
            return false;
        }
        if self.pressed.len() >= r.best.len() {
            r.best = self.pressed.clone();
        }
        true
    }

    /// Recording ends when the first key is let go.
    fn record_up(&mut self) {
        let Some(r) = &self.recording else { return };
        if r.best.is_empty() {
            return;
        }
        let only_modifiers = r.best.iter().all(|k| k.is_modifier());
        if only_modifiers && r.what == RecordWhat::Keybind {
            // Needs an ordinary key as well, so keep waiting
            self.recording = Some(Recording { what: RecordWhat::Keybind, best: BTreeSet::new() });
            return;
        }
        // Next to another key it doesn't matter which Ctrl it was, but alone it does
        let chord = Chord::new(r.best.iter().map(|k| if only_modifiers { *k } else { k.without_side() }));
        self.recording = None;
        self.events.push(Event::Recorded(Some(chord)));
    }
}
