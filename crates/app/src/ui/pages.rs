//! The pages for the functions of LoopWin and for how it works. Snap, Stash and Pin are built alike, and the guide
//! follows the same order.

use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};
use loopwin_core::action::Direction;
use loopwin_core::command;
use loopwin_core::keys::{Chord, Key};
use loopwin_core::settings::{
    AccentSource, Animation, Keybind, Part, SLOTS, Settings, Target, default_keybinds, default_menu_actions,
    suggested_shortcuts,
};
use loopwin_core::text::{self, LANGUAGES, t, tf};

use super::widgets::*;
use super::{App, DEFAULTS, Page, Slot};
use crate::fluent::{Kind, boxed};
use crate::guide::{self, PictureKeys, Topic};
use crate::paint::Paint;
use crate::{accent, shared, startup, stash, win};

/// Colors to pick from, each with the color it blends into.
const PRESETS: [(&str, [u8; 3], [u8; 3]); 12] = [
    ("Lagoon", [20, 184, 166], [59, 130, 246]),
    ("Ocean", [14, 165, 233], [37, 99, 235]),
    ("Dusk", [99, 102, 241], [168, 85, 247]),
    ("Candy", [236, 72, 153], [139, 92, 246]),
    ("Rose", [251, 113, 133], [219, 39, 119]),
    ("Cherry", [239, 68, 68], [190, 18, 60]),
    ("Sunset", [251, 146, 60], [225, 29, 72]),
    ("Honey", [251, 191, 36], [249, 115, 22]),
    ("Lime", [163, 206, 40], [34, 170, 94]),
    ("Forest", [34, 180, 94], [13, 128, 120]),
    ("Ice", [103, 220, 249], [96, 145, 250]),
    ("Graphite", [148, 163, 184], [71, 85, 105]),
];

const STASH_EDGES: [Direction; 3] = [Direction::StashLeft, Direction::StashRight, Direction::StashBottom];

/// The keys for an action while the ring is open.
fn keys_for(settings: &Settings, direction: Direction) -> Option<&str> {
    let found = settings.keybinds.iter().find(|k| k.action.direction == direction && !k.keys.is_empty());
    found.map(|k| k.keys.as_str())
}

/// A trigger as the pictures show it.
fn pictured(keys: &str) -> guide::Trigger {
    let chord = Chord::parse(keys);
    let is_button = |k: &Key| k.is_mouse_button() || k.logitech_control().is_some();
    let button = chord.keys().find(is_button).map(|k| match k.to_string().as_str() {
        "Left mouse button" => guide::Part::Left,
        "Right mouse button" => guide::Part::Right,
        "Middle mouse button" => guide::Part::Middle,
        "Back mouse button" => guide::Part::Back,
        "Forward mouse button" => guide::Part::Forward,
        _ => guide::Part::Other,
    });
    let keys = chord.keys().filter(|k| !is_button(k)).map(|k| text::key(&k.to_string()).to_owned()).collect();
    guide::Trigger { keys, button }
}

impl App {
    pub fn picture_keys(&self) -> PictureKeys {
        let s = &self.settings;
        let set = [&s.click_trigger, &s.hold_trigger].into_iter().filter(|k| !k.is_empty());
        let mut triggers: Vec<_> = set.map(|k| pictured(k)).collect();
        if triggers.is_empty() {
            triggers.push(guide::Trigger { keys: Vec::new(), button: Some(guide::Part::Other) });
        }
        PictureKeys {
            triggers,
            stash: keys_for(s, Direction::StashLeft).map_or_else(|| t("page.stash").into(), text::keys),
            pin: keys_for(s, Direction::Pin).map_or_else(|| t("page.pin").into(), text::keys),
        }
    }

    /// The first part of Snap, Stash and Pin. It is the same on all of them, and says so.
    fn triggers(&mut self, ui: &mut Ui) {
        ui.add_space(12.0);
        ui.label(bold(t("trigger.title")));
        ui.add_space(-4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(bold(t("trigger.shared")));
            ui.label(RichText::new(t("trigger.shared.more")).weak());
        });
        card(ui, |ui| {
            self.trigger(ui, Slot::Click);
            line(ui);
            self.trigger(ui, Slot::Hold);
        });
        self.show_problem(ui);
        if !self.settings.is_same(Part::Triggers, &DEFAULTS) {
            ui.add_space(4.0);
            if button(ui, t("restore.triggers")).clicked() {
                self.restore(Part::Triggers, |s| s.copy(Part::Triggers, &DEFAULTS));
            }
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new(t("trigger.help")).id_salt("trigger help").show(ui, |ui| {
            for name in ["trigger.help.1", "trigger.help.2", "trigger.help.3"] {
                ui.label(t(name));
            }
        });
    }

    fn trigger(&mut self, ui: &mut Ui, slot: Slot) {
        let is_mouse = slot == Slot::Click;
        let keys = if is_mouse { &self.settings.click_trigger } else { &self.settings.hold_trigger }.clone();
        let name = bold(t(if is_mouse { "trigger.mouse" } else { "trigger.keyboard" }));
        let recording = self.recording == Some(slot);
        let details = self.open_trigger == Some(slot) && !keys.is_empty() && !recording;
        let mut controls = |ui: &mut Ui| {
            // From right to left
            if recording {
                if button(ui, t("cancel")).clicked() {
                    self.stop_recording();
                }
                let hint = RichText::new(t("trigger.press-button")).strong().color(ui.visuals().hyperlink_color);
                ui.add(egui::Label::new(hint).truncate());
                return;
            }
            if !keys.is_empty() && button(ui, t(if details { "less" } else { "more" })).clicked() {
                self.open_trigger = if details { None } else { Some(slot) };
            }
            if button(ui, t(if keys.is_empty() { "record" } else { "change" })).clicked() {
                self.record(slot);
            }
            if keys.is_empty() {
                ui.weak(t("not-set"));
            } else {
                trigger_caps(ui, &keys);
            }
        };
        let right = egui::Layout::right_to_left(egui::Align::Center);
        let shown = if keys.is_empty() { t("not-set").into() } else { text::keys(&keys) };
        let words = [name.text(), &shown, t("change"), t("more")];
        // With the space inside and between the boxes
        let needed: f32 = words.map(|w| bold_width(ui, w)).iter().sum::<f32>() + 110.0;
        if recording || needed > ui.available_width() {
            // Long names of buttons need a line of their own
            ui.label(name);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 30.0), right, &mut controls);
        } else {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.with_layout(right, &mut controls);
            });
        }
        trigger_notes(ui, &keys, recording);
        if !details {
            return;
        }
        let s = &mut self.settings;
        inset(ui, |ui| {
            if is_mouse {
                press_options(ui, &keys, &mut s.click_twice, &mut s.click_keeps_job, &mut s.button_hold_ms);
                rule(ui);
                target_picker(ui, "click target", &mut s.click_target);
            } else {
                press_options(ui, &keys, &mut s.hold_twice, &mut s.hold_keeps_job, &mut s.button_hold_ms);
                if !s.hold_waits() {
                    rule(ui);
                    let (now, first) = (&mut s.hold_menu_delay_ms, DEFAULTS.hold_menu_delay_ms);
                    slider(ui, t("trigger.delay"), now, first, 0..=600, " ms");
                    note(ui, t("trigger.delay.note"));
                }
                rule(ui);
                target_picker(ui, "hold target", &mut s.hold_target);
            }
            rule(ui);
            if row(ui, t("trigger.remove"), |ui| button(ui, t("clear")).clicked()) {
                if is_mouse { &mut s.click_trigger } else { &mut s.hold_trigger }.clear();
            }
        });
    }

    pub fn snap_page(&mut self, ui: &mut Ui) {
        ui.label(t("snap.intro"));
        self.triggers(ui);

        section(ui, t("snap.flick"), t("snap.flick.note"));
        let mut pointed = None;
        card(ui, |ui| {
            for (i, side) in SLOTS.iter().enumerate() {
                let name = t(&format!("side.{side}"));
                let row = ui.push_id(("slot", i), |ui| {
                    let open = self.open_row == Some(i);
                    let action = &mut self.settings.menu_actions[i];
                    if action_row(ui, open, name, action, |ui| _ = ui.label(bold(name))) {
                        self.open_row = if open { None } else { Some(i) };
                    }
                    if open {
                        tray(ui, |ui| action_editor(ui, action));
                    }
                });
                if ui.rect_contains_pointer(row.response.rect) {
                    pointed = Some(i);
                }
                line(ui);
            }
            fact_row(ui, t("snap.wheel.does"), |ui| _ = ui.label(bold(t("snap.wheel"))));
            line(ui);
            fact_row(ui, t("snap.cancel.does"), |ui| _ = ui.label(bold(t("snap.cancel"))));
        });
        self.demo.focus(pointed);
        ui.add_space(8.0);
        if self.settings.menu_actions != DEFAULTS.menu_actions && button(ui, t("restore.actions")).clicked() {
            self.restore(Part::Snap, |s| s.menu_actions = default_menu_actions());
        }

        let s = &mut self.settings;
        section(ui, t("options"), "");
        card(ui, |ui| {
            toggle(ui, t("snap.pointer-screen"), &mut s.move_to_pointer_screen);
            note(ui, t("snap.pointer-screen.note"));
            line(ui);
            toggle(ui, t("snap.to-front"), &mut s.focus_after_move);
            note(ui, t("snap.to-front.note"));
            line(ui);
            toggle(ui, t("snap.first-size"), &mut s.restart_cycles);
            note(ui, t("snap.first-size.note"));
            line(ui);
            toggle(ui, t("snap.ring"), &mut s.show_menu);
            note(ui, t("snap.ring.note"));
            if s.show_menu {
                line(ui);
                let (now, first) = (&mut s.menu_thickness, DEFAULTS.menu_thickness);
                slider(ui, t("snap.ring.thickness"), now, first, 8.0..=35.0, "");
                line(ui);
                let (now, first) = (&mut s.menu_corner_radius, DEFAULTS.menu_corner_radius);
                slider(ui, t("snap.ring.roundness"), now, first, 5.0..=50.0, "");
                note(ui, t("snap.ring.roundness.note"));
            }
        });
    }

    pub fn stash_page(&mut self, ui: &mut Ui) {
        ui.label(t("stash.intro"));
        self.triggers(ui);

        section(ui, t("stash.press"), t("stash.press.note"));
        card(ui, |ui| {
            self.key_rows(ui, 0, &[&STASH_EDGES[..], &[Direction::Unstash, Direction::UnstashAll]].concat());
            let edges = STASH_EDGES.map(|d| keys_for(&self.settings, d).filter(|k| !k.contains('+')));
            if edges.iter().any(Option::is_some) {
                fact_row(ui, t("stash.one-more"), |ui| {
                    keycaps(ui, "Shift");
                    edges.into_iter().flatten().for_each(|k| keycaps(ui, k));
                });
                line(ui);
            }
            fact_row(ui, t("stash.same-key.does"), |ui| _ = ui.label(bold(t("stash.same-key"))));
            line(ui);
            fact_row(ui, t("stash.point.does"), |ui| _ = ui.label(bold(t("stash.point"))));
        });

        let s = &mut self.settings;
        section(ui, t("options"), "");
        card(ui, |ui| {
            slider(ui, t("stash.strip"), &mut s.stash_strip, DEFAULTS.stash_strip, 1.0..=60.0, " px");
            note(ui, t("stash.strip.note"));
            line(ui);
            slider(ui, t("stash.border"), &mut s.stash_border, DEFAULTS.stash_border, 0.0..=10.0, " px");
            note(ui, t("stash.border.note"));
            line(ui);
            toggle(ui, t("stash.focus"), &mut s.stash_focus);
            note(ui, t("stash.focus.note"));
            line(ui);
            toggle(ui, t("stash.outer-edge"), &mut s.stash_outer_edge);
            note(ui, t("stash.outer-edge.note"));
            line(ui);
            toggle(ui, t("stash.home"), &mut s.stash_returns_home);
            note(ui, t("stash.home.note"));
            let n = stash::count();
            if n > 0 {
                line(ui);
                let (label, name) = match n {
                    1 => (t("stash.now.one").into(), t("stash.back.one")),
                    _ => (tf("stash.now.many", &[("n", &n)]), t("stash.back.many")),
                };
                if row(ui, &label, |ui| button(ui, name).clicked()) {
                    stash::ask_for_all_back();
                }
            }
        });
    }

    /// What some keys do while the trigger is held. A click on a row changes its key. `first` counts the rows above.
    fn key_rows(&mut self, ui: &mut Ui, first: usize, directions: &[Direction]) {
        for (i, &direction) in (first..).zip(directions) {
            ui.push_id(("key for", i), |ui| {
                let keys = keys_for(&self.settings, direction).unwrap_or_default().to_owned();
                let open = self.open_row == Some(i);
                let left = |ui: &mut Ui| match keys.as_str() {
                    "" => _ = ui.weak(t("no-key")),
                    keys => keycaps(ui, keys),
                };
                if action_row(ui, open, &text::keys(&keys), &direction.into(), left) {
                    self.close_rows();
                    self.open_row = if open { None } else { Some(i) };
                }
                if open {
                    tray(ui, |ui| self.recorder(ui, Slot::KeyFor(direction), &keys));
                }
            });
            line(ui);
        }
    }

    pub fn pin_page(&mut self, ui: &mut Ui) {
        ui.label(t("pin.intro"));
        self.triggers(ui);

        section(ui, t("stash.press"), t("pin.press.note"));
        card(ui, |ui| {
            self.key_rows(ui, 0, &[Direction::Pin]);
            fact_row(ui, t("pin.same-key.does"), |ui| _ = ui.label(bold(t("stash.same-key"))));
            line(ui);
            self.key_rows(ui, 1, &[Direction::MoreTransparent, Direction::LessTransparent]);
            note(ui, t("pin.opacity.note"));
        });

        let s = &mut self.settings;
        section(ui, t("options"), "");
        card(ui, |ui| {
            slider(ui, t("stash.border"), &mut s.pin_border, DEFAULTS.pin_border, 0.0..=10.0, " px");
            note(ui, t("pin.border.note"));
            line(ui);
            slider(ui, t("pin.most"), &mut s.pin_transparency, DEFAULTS.pin_transparency, 10.0..=90.0, "%");
            line(ui);
            slider(ui, t("pin.step"), &mut s.transparency_step, DEFAULTS.transparency_step, 1.0..=50.0, "%");
            line(ui);
            toggle(ui, t("pin.frosted"), &mut s.pin_frosted);
            note(ui, t("pin.frosted.note"));
            if s.pin_frosted {
                slider(ui, t("pin.density"), &mut s.frost_density, DEFAULTS.frost_density, 0.0..=90.0, "%");
                note(ui, t("pin.density.note"));
            }
            line(ui);
            toggle(ui, t("pin.solid"), &mut s.pin_solid_in_use);
            note(ui, t("pin.solid.note"));
        });
    }

    pub fn drag_page(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, t("drag.title"), t("drag.title.note"));
        card(ui, |ui| {
            toggle(ui, t("drag.snap"), &mut s.drag_to_snap);
            note(ui, t("drag.snap.note"));
            let Some(mut on) = win::windows_snaps_at_edges() else { return };
            // Also shown while it is off for another reason, so that nobody has to look for it in Windows
            if !s.drag_to_snap && on {
                return;
            }
            line(ui);
            if toggle(ui, t(if s.drag_to_snap { "drag.windows-too" } else { "drag.windows" }), &mut on) {
                s.windows_snaps_too = on && s.drag_to_snap;
                if on {
                    win::turn_on_windows_snapping();
                }
            }
            if s.drag_to_snap {
                note(ui, t(if on { "drag.windows-too.on" } else { "drag.windows-too.off" }));
            }
        });
        section(ui, t("drag.snapped"), "");
        card(ui, |ui| {
            toggle(ui, t("drag.restore"), &mut s.restore_on_drag);
            note(ui, t("drag.restore.note"));
        });
    }

    pub fn general_page(&mut self, ui: &mut Ui) {
        section(ui, t("general.start"), "");
        card(ui, |ui| {
            if toggle(ui, t("general.start-with-windows"), &mut self.starts_with_windows)
                && !startup::set_enabled(self.starts_with_windows)
            {
                self.starts_with_windows = startup::is_enabled();
                shared::notify(t("notice.start-refused"));
            }
        });

        section(ui, t("general.language"), "");
        card(ui, |ui| {
            let now = &mut self.settings.language;
            let name = |code: &str| match code {
                "" => t("general.language.system"),
                code => text::name_of(code),
            };
            row(ui, t("general.language"), |ui| {
                boxed(ui, Kind::Button, |ui| {
                    egui::ComboBox::from_id_salt("language")
                        .icon(combo_arrow)
                        .width(180.0)
                        .selected_text(name(now))
                        .show_ui(ui, |ui| {
                            for code in std::iter::once("").chain(LANGUAGES.map(|l| l.0)) {
                                ui.selectable_value(now, code.to_owned(), name(code));
                            }
                        })
                        .response
                });
            });
        });

        self.excluded_apps(ui);
        self.commands(ui);

        section(ui, t("general.file"), "");
        card(ui, |ui| {
            ui.monospace(shared::settings_path().display().to_string());
        });
    }

    fn excluded_apps(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, t("general.apps"), t("general.apps.note"));
        card(ui, |ui| {
            toggle(ui, t("general.fullscreen"), &mut s.ignore_fullscreen);
            let mut remove = None;
            for (i, app) in s.excluded_apps.iter().enumerate() {
                line(ui);
                if row(ui, app, |ui| button(ui, t("remove")).clicked()) {
                    remove = Some(i);
                }
            }
            if let Some(i) = remove {
                s.excluded_apps.remove(i);
            }
            line(ui);
            let picked = self.app_picker.as_ref().map(|picker| picker.try_recv());
            if picked.as_ref().is_some_and(|p| *p != Err(TryRecvError::Empty)) {
                self.app_picker = None;
            }
            ui.horizontal(|ui| {
                boxed(ui, Kind::Field, |ui| {
                    let field =
                        egui::TextEdit::singleline(&mut self.new_app).hint_text("game.exe").desired_width(130.0);
                    ui.add(field.margin(egui::Margin::symmetric(12, 5)))
                });
                let mut add = |name: String| {
                    let name = name.trim().to_owned();
                    if !name.is_empty() && !s.excluded_apps.iter().any(|a| a.eq_ignore_ascii_case(&name)) {
                        s.excluded_apps.push(name);
                    }
                };
                if button(ui, t("add")).clicked() {
                    add(std::mem::take(&mut self.new_app));
                }
                if let Some(Ok(name)) = picked {
                    add(name);
                }
                if button(ui, t("general.browse")).clicked() && self.app_picker.is_none() {
                    let context = ui.ctx().clone();
                    self.app_picker =
                        Some(win::pick_program(t("general.browse.title"), move || context.request_repaint()));
                }
                boxed(ui, Kind::Button, |ui| {
                    ui.menu_button(t("general.pick-app"), |ui| {
                        let mut names: Vec<_> =
                            win::ordinary_windows().into_iter().filter_map(win::program_name).collect();
                        names.sort_by_key(|n| n.to_lowercase());
                        names.dedup();
                        for name in names {
                            if ui.button(&name).clicked() {
                                add(name);
                                ui.close();
                            }
                        }
                    })
                    .response
                });
            });
        });
    }

    fn commands(&mut self, ui: &mut Ui) {
        section(ui, t("general.commands"), t("general.commands.note"));
        card(ui, |ui| {
            ui.label(t("general.commands.example"));
            let program = if self.is_on_path { "loopwin".into() } else { startup::program() };
            let example = format!("{program} run left-half");
            let copied = self.copied_at.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
            ui.label(RichText::new(&example).monospace());
            if button(ui, t(if copied { "general.commands.copied" } else { "general.commands.copy" })).clicked() {
                ui.ctx().copy_text(example);
                ui.ctx().request_repaint_after(Duration::from_secs(2));
                self.copied_at = Some(Instant::now());
            }
            line(ui);
            if toggle(ui, t("general.commands.path"), &mut self.is_on_path) {
                if startup::set_on_path(self.is_on_path) {
                    std::thread::spawn(startup::announce_path);
                } else {
                    self.is_on_path = startup::is_on_path();
                    shared::notify(t("notice.path-refused"));
                }
            }
            note(ui, t("general.commands.path.note"));
            line(ui);
            egui::CollapsingHeader::new(t("general.commands.all")).id_salt("commands").show(ui, |ui| {
                for (command, text) in command::overview().into_iter().chain(command::actions()) {
                    ui.horizontal(|ui| {
                        cell(ui, RichText::new(command).monospace().size(12.0), 240.0);
                        ui.add(egui::Label::new(RichText::new(text).weak()).truncate());
                    });
                }
            });
        });
    }

    pub fn appearance_page(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, t("look.accent"), t("look.accent.note"));
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
            for (source, name) in [
                (AccentSource::System, "look.accent.windows"),
                (AccentSource::Wallpaper, "look.accent.wallpaper"),
                (AccentSource::Custom, "look.accent.custom"),
            ] {
                let colors = accent::paint(&Settings { accent_source: source, ..s.clone() });
                if color_tile(ui, width, t(name), colors, s.accent_source == source).clicked() {
                    s.accent_source = source;
                }
            }
        });
        section(ui, t("look.presets"), "");
        card(ui, |ui| {
            const PER_ROW: usize = 6;
            for presets in PRESETS.chunks(PER_ROW) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let width = ui.available_width() / PER_ROW as f32;
                    for &(name, accent, gradient) in presets {
                        let end = if s.use_gradient { gradient } else { accent };
                        let selected =
                            s.accent_source == AccentSource::Custom && (s.accent, s.gradient) == (accent, gradient);
                        let name = t(&format!("preset.{name}"));
                        if swatch(ui, width, name, Paint { start: accent, end }, selected).clicked() {
                            s.accent_source = AccentSource::Custom;
                            (s.accent, s.gradient) = (accent, gradient);
                        }
                    }
                });
            }
        });
        ui.add_space(4.0);
        card(ui, |ui| {
            toggle(ui, t("look.blend"), &mut s.use_gradient);
            note(ui, t("look.blend.note"));
            if s.accent_source == AccentSource::Custom {
                line(ui);
                row(ui, t("look.color"), |ui| ui.color_edit_button_srgb(&mut s.accent));
                if s.use_gradient {
                    line(ui);
                    row(ui, t("look.color.second"), |ui| ui.color_edit_button_srgb(&mut s.gradient));
                }
            }
            line(ui);
            toggle(ui, t("look.glass"), &mut s.glass);
            note(ui, t("look.glass.note"));
        });

        section(ui, t("look.preview"), "");
        card(ui, |ui| {
            toggle(ui, t("look.preview.show"), &mut s.show_preview);
            if s.show_preview {
                line(ui);
                let (now, first) = (&mut s.preview_padding, DEFAULTS.preview_padding);
                slider(ui, t("look.preview.padding"), now, first, 0.0..=30.0, " px");
                note(ui, t("look.preview.padding.note"));
                line(ui);
                let (now, first) = (&mut s.preview_corner_radius, DEFAULTS.preview_corner_radius);
                slider(ui, t("look.preview.corners"), now, first, 0.0..=30.0, " px");
                line(ui);
                let (now, first) = (&mut s.preview_border, DEFAULTS.preview_border);
                slider(ui, t("look.preview.border"), now, first, 0.0..=10.0, " px");
                line(ui);
                let percent = |part: f64| (part * 100.0).round();
                let mut now = percent(s.preview_fill);
                let first = percent(DEFAULTS.preview_fill);
                if slider(ui, t("look.preview.strength"), &mut now, first, 0.0..=100.0, "%") {
                    s.preview_fill = now / 100.0;
                }
            }
        });

        section(ui, t("look.spacing"), t("look.spacing.note"));
        card(ui, |ui| {
            slider(ui, t("look.spacing.windows"), &mut s.window_gap, DEFAULTS.window_gap, 0.0..=60.0, " px");
            line(ui);
            slider(ui, t("look.spacing.screen"), &mut s.screen_gap, DEFAULTS.screen_gap, 0.0..=60.0, " px");
        });

        section(ui, t("look.animation"), t("look.animation.note"));
        card(ui, |ui| {
            row(ui, t("look.speed"), |ui| {
                boxed(ui, Kind::Button, |ui| {
                    let name = |a: Animation| t(&format!("speed.{a:?}"));
                    egui::ComboBox::from_id_salt("speed")
                        .icon(combo_arrow)
                        .width(130.0)
                        .selected_text(name(s.animation))
                        .show_ui(ui, |ui| {
                            for a in Animation::ALL {
                                ui.selectable_value(&mut s.animation, a, name(a));
                            }
                        })
                        .response
                });
            });
            line(ui);
            toggle(ui, t("look.glide"), &mut s.glide);
            note(ui, t("look.glide.note"));
            if s.glide && s.animation == Animation::Instant {
                warn(ui, t("look.glide.instant"));
            }
        });
    }

    pub fn keyboard_page(&mut self, ui: &mut Ui) {
        section(ui, t("keys.any-time"), t("keys.any-time.note"));
        if !self.settings.shortcuts.is_empty() {
            self.key_list(ui, true);
        }
        if self.open_shortcut.is_some() {
            self.show_problem(ui);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            // Another one with the same name is below
            ui.push_id("any time", |ui| {
                if button(ui, t("keys.add")).clicked() {
                    self.add_keys(true);
                }
                if self.settings.shortcuts.is_empty() && button(ui, t("keys.add-arrows")).clicked() {
                    self.settings.shortcuts = suggested_shortcuts();
                }
            });
        });

        ui.add_space(12.0);
        ui.label(bold(t("keys.ring")));
        ui.add_space(-4.0);
        self.ring_note(ui);
        self.key_list(ui, false);
        if self.open_shortcut.is_none() {
            self.show_problem(ui);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, t("keys.add")).clicked() {
                self.add_keys(false);
            }
            let changed = self.settings.keybinds != DEFAULTS.keybinds;
            if changed && button(ui, t("restore.keys")).clicked() {
                self.restore(Part::Keyboard, |s| s.keybinds = default_keybinds());
            }
        });

        let s = &mut self.settings;
        section(ui, t("keys.options"), "");
        card(ui, |ui| {
            toggle(ui, t("keys.shift"), &mut s.shift_reverses_cycles);
            note(ui, t("keys.shift.note"));
            line(ui);
            slider(ui, t("keys.step"), &mut s.step_size, DEFAULTS.step_size, 5.0..=200.0, " px");
            note(ui, t("keys.step.note"));
        });
    }

    /// Says how to open the ring, with the triggers in bold.
    fn ring_note(&self, ui: &mut Ui) {
        let s = &self.settings;
        let triggers: Vec<String> =
            [&s.click_trigger, &s.hold_trigger].into_iter().filter(|k| !k.is_empty()).map(|k| text::keys(k)).collect();
        let names = match triggers.as_slice() {
            [] => {
                ui.weak(t("keys.ring.note.no-trigger"));
                return;
            }
            [one] => one.clone(),
            [one, two, ..] => tf("keys.or", &[("one", one), ("two", two)]),
        };
        let text = tf("keys.ring.note", &[("triggers", &names)]);
        let mut job = egui::text::LayoutJob::default();
        let mut add = |text: RichText| {
            text.append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
        };
        let mut rest = text.as_str();
        for trigger in &triggers {
            if let Some((before, after)) = rest.split_once(trigger.as_str()) {
                add(RichText::new(before).weak());
                add(bold(trigger.as_str()));
                rest = after;
            }
        }
        add(RichText::new(rest).weak());
        ui.label(job);
    }

    fn keys_of(&mut self, any_time: bool) -> (&mut Vec<Keybind>, &mut Option<usize>) {
        if any_time {
            (&mut self.settings.shortcuts, &mut self.open_shortcut)
        } else {
            (&mut self.settings.keybinds, &mut self.open_row)
        }
    }

    fn add_keys(&mut self, any_time: bool) {
        self.close_rows();
        let (list, open) = self.keys_of(any_time);
        list.push(Keybind { keys: String::new(), action: Direction::Maximize.into() });
        let last = list.len() - 1;
        *open = Some(last);
        self.record(Slot::row(any_time, last));
    }

    /// Keys with what they do, one per row.
    fn key_list(&mut self, ui: &mut Ui, any_time: bool) {
        let mut remove = None;
        card(ui, |ui| {
            for i in 0..self.keys_of(any_time).0.len() {
                if i > 0 {
                    line(ui);
                }
                ui.push_id(("key", any_time, i), |ui| {
                    let (list, open_row) = self.keys_of(any_time);
                    let open = *open_row == Some(i);
                    let Keybind { keys, action } = list[i].clone();
                    let shown_keys = |ui: &mut Ui| {
                        if keys.is_empty() {
                            ui.weak(t("not-set"));
                        } else {
                            keycaps(ui, &keys);
                        }
                    };
                    if action_row(ui, open, &text::keys(&keys), &action, shown_keys) {
                        self.close_rows();
                        *self.keys_of(any_time).1 = if open { None } else { Some(i) };
                    }
                    if open {
                        tray(ui, |ui| {
                            ui.horizontal(|ui| {
                                cell(ui, t("keys.keys"), 52.0);
                                self.recorder(ui, Slot::row(any_time, i), &keys);
                            });
                            action_editor(ui, &mut self.keys_of(any_time).0[i].action);
                            divider(ui);
                            if quiet_button(ui, t("keys.remove")).clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
            }
        });
        if let Some(i) = remove {
            self.close_rows();
            self.keys_of(any_time).0.remove(i);
        }
    }

    /// How to use everything, with a moving picture for each part. It has the same parts in the same order as the pages.
    pub fn guide_page(&mut self, ui: &mut Ui) {
        let s = self.settings.clone();
        let accent = accent::paint(&s);
        let time = self.guide.go_on(ui);
        let shown = self.picture_keys();
        let topic = |ui: &mut Ui, topic: Topic, title: &str, text: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal_top(|ui| {
                let width = (ui.available_width() * 0.44).clamp(150.0, 270.0).round();
                guide::picture(ui, topic, time, width, accent, &shown);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(heading(t(title), 15.0));
                    text(ui);
                });
            });
        };
        let mut go_to = None;
        let mut open = |ui: &mut Ui, page: Page, name: &str| {
            if button(ui, name).clicked() {
                go_to = Some(page);
            }
        };
        let open_name = |page: Page| tf("guide.open", &[("page", &page.name())]);
        let key_line = |ui: &mut Ui, direction: Direction, text: &str| {
            if let Some(keys) = keys_for(&s, direction) {
                ui.horizontal(|ui| {
                    keycaps(ui, keys);
                    ui.label(t(text));
                });
            }
        };

        section(ui, Page::Snap.name(), t("guide.snap.note"));
        card(ui, |ui| {
            topic(ui, Topic::Open, "guide.hold", &mut |ui| {
                if s.click_trigger.is_empty() {
                    ui.label(t("guide.choose-trigger"));
                } else {
                    ui.label(t(if s.click_twice { "guide.point-hold-twice" } else { "guide.point-hold" }));
                    ui.horizontal(|ui| trigger_caps(ui, &s.click_trigger));
                }
                if !s.hold_trigger.is_empty() {
                    ui.label(t(match s.hold_target {
                        Target::Focused => "guide.or-hold-focused",
                        Target::UnderPointer => "guide.or-hold",
                    }));
                    ui.horizontal(|ui| trigger_caps(ui, &s.hold_trigger));
                }
                open(ui, Page::Snap, &open_name(Page::Snap));
            });
            line(ui);
            topic(ui, Topic::Choose, "guide.flick", &mut |ui| {
                ui.label(t("guide.flick.1"));
                ui.label(t("guide.flick.2"));
                if !s.click_trigger.is_empty() {
                    ui.weak(t("guide.flick.click"));
                }
                ui.weak(t("guide.flick.cancel"));
            });
            line(ui);
            topic(ui, Topic::Sizes, "guide.size", &mut |ui| {
                ui.label(t("guide.size.1"));
                ui.label(t("guide.size.2"));
            });
        });

        section(ui, Page::Stash.name(), t("guide.stash.note"));
        card(ui, |ui| {
            topic(ui, Topic::Open, "guide.hold", &mut |ui| {
                ui.label(bold(t("guide.stash.same")));
                for keys in [&s.click_trigger, &s.hold_trigger] {
                    if !keys.is_empty() {
                        ui.horizontal(|ui| trigger_caps(ui, keys));
                    }
                }
                open(ui, Page::Stash, &open_name(Page::Stash));
            });
            line(ui);
            topic(ui, Topic::Tuck, "guide.tuck", &mut |ui| {
                key_line(ui, Direction::StashLeft, "guide.tuck.left");
                key_line(ui, Direction::StashRight, "guide.tuck.right");
                key_line(ui, Direction::StashBottom, "guide.tuck.bottom");
                ui.label(t("guide.tuck.1"));
            });
            line(ui);
            topic(ui, Topic::Peek, "guide.back", &mut |ui| {
                ui.label(t("guide.back.1"));
                if [Direction::Unstash, Direction::UnstashAll].iter().any(|d| keys_for(&s, *d).is_some()) {
                    ui.label(t("guide.back.2"));
                }
                key_line(ui, Direction::Unstash, "guide.back.one");
                key_line(ui, Direction::UnstashAll, "guide.back.all");
            });
        });

        section(ui, Page::Pin.name(), t("guide.pin.note"));
        card(ui, |ui| {
            topic(ui, Topic::Open, "guide.hold", &mut |ui| {
                ui.label(bold(t("guide.stash.same")));
                for keys in [&s.click_trigger, &s.hold_trigger] {
                    if !keys.is_empty() {
                        ui.horizontal(|ui| trigger_caps(ui, keys));
                    }
                }
                open(ui, Page::Pin, &open_name(Page::Pin));
            });
            line(ui);
            topic(ui, Topic::Pin, "guide.tuck", &mut |ui| {
                key_line(ui, Direction::Pin, "guide.pin.key");
                ui.label(t("guide.pin.opacity"));
                key_line(ui, Direction::MoreTransparent, "guide.pin.more");
                key_line(ui, Direction::LessTransparent, "guide.pin.less");
                ui.label(t("guide.pin.1"));
                ui.label(t("guide.pin.2"));
            });
        });

        let drag_note = if s.drag_to_snap { "" } else { t("guide.drag.off") };
        section(ui, Page::Drag.name(), drag_note);
        card(ui, |ui| {
            topic(ui, Topic::Drag, "guide.drag", &mut |ui| {
                ui.label(t("guide.drag.1"));
                match s.drag_to_snap {
                    true => open(ui, Page::Drag, &open_name(Page::Drag)),
                    false => open(ui, Page::Drag, t("guide.drag.turn-on")),
                }
            });
        });

        section(ui, Page::Keyboard.name(), "");
        card(ui, |ui| {
            topic(ui, Topic::Shortcuts, "guide.keyboard", &mut |ui| {
                ui.label(t("guide.keyboard.1"));
                open(ui, Page::Keyboard, &open_name(Page::Keyboard));
            });
        });

        section(ui, t("guide.good-to-know"), "");
        card(ui, |ui| {
            ui.label(t("guide.good-to-know.1"));
            ui.label(t("guide.good-to-know.2"));
        });
        if let Some(page) = go_to {
            self.go_to(page);
        }
    }
}
