//! The page about LoopWin itself: its version and updates, reports, tested mice, credits and privacy.

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui, vec2};
use loopwin_core::mice;
use loopwin_core::report::{self, Report};
use loopwin_core::text::{self, t, tf};
use loopwin_core::update::{Form, Release, Version};

use super::widgets::*;
use super::{App, app_icon};
use crate::fluent::{self, ROUND};
use crate::updates::{self, State};
use crate::{hid, icons, shared, win};

impl App {
    pub fn about_page(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let icon = self.icon.get_or_insert_with(|| {
                    let size = (72.0 * ui.ctx().pixels_per_point()).round() as u32;
                    let picture = app_icon(size);
                    let image = egui::ColorImage::from_rgba_unmultiplied([size as usize; 2], picture.as_raw());
                    ui.ctx().load_texture("icon", image, egui::TextureOptions::LINEAR)
                });
                ui.image((icon.id(), vec2(72.0, 72.0)));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    ui.label(heading("LoopWin", 20.0));
                    ui.label(t("about.tagline"));
                    ui.weak(tf("about.version", &[("version", &env!("CARGO_PKG_VERSION"))]));
                });
            });
            line(ui);
            self.updates(ui);
            line(ui);
            let open = self.report.is_some() && !self.about_mouse;
            if row(ui, t("about.problem"), |ui| button(ui, t(if open { "close" } else { "about.report" })).clicked()) {
                self.about_mouse = false;
                self.set_reporting(!open);
            }
            if open {
                self.report_details(ui, false);
            }
        });
        self.tested_mice(ui);
        section(ui, t("use.title"), "");
        card(ui, |ui| {
            let usage = shared::usage();
            ui.horizontal(|ui| {
                ui.label(RichText::new(thousands(usage.total)).size(30.0).color(ui.visuals().strong_text_color()));
                let times = t(if usage.total == 1 { "use.one" } else { "use.many" });
                ui.label(times);
            });
            let favorites = usage.favorites(3);
            for &(direction, n) in &favorites {
                line(ui);
                ui.horizontal(|ui| {
                    icons::action_in(ui, &direction.into());
                    ui.label(direction.label());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(thousands(n));
                        let (area, _) = ui.allocate_exact_size(vec2(120.0, 6.0), egui::Sense::hover());
                        let share = n as f32 / favorites[0].1 as f32;
                        ui.painter().rect_filled(area, 3, ui.visuals().text_color().gamma_multiply(0.10));
                        let part = area.with_max_x(area.left() + area.width() * share);
                        ui.painter().rect_filled(part, 3, ui.visuals().selection.bg_fill);
                    });
                });
            }
            ui.label(RichText::new(t("use.note")).weak());
        });
        section(ui, t("credits.title"), "");
        card(ui, |ui| {
            ui.label(t("credits.loop"));
            ui.label(t("credits.license"));
            ui.label(t("credits.rust"));
            ui.horizontal(|ui| {
                link(ui, t("credits.link.loop"), "https://github.com/MrKai77/Loop");
                ui.add_space(8.0);
                link(ui, t("credits.link.rust"), "https://www.rust-lang.org");
            });
        });
        section(ui, t("privacy.title"), "");
        card(ui, |ui| {
            for name in ["privacy.1", "privacy.2", "privacy.3", "privacy.4"] {
                ui.label(t(name));
            }
        });
    }

    fn tested_mice(&mut self, ui: &mut Ui) {
        section(ui, t("mice.title"), t("mice.note"));
        card(ui, |ui| {
            let mice = hid::status().mice;
            let yours = mice.iter().find_map(|m| mice::find(&m.name));
            for tested in mice::tested() {
                let button_name = |name: &str| match text::find(&format!("mouse.{}", name.to_lowercase())) {
                    Some(known) => known.to_owned(),
                    None => name.to_owned(),
                };
                let buttons = tested.buttons.split(", ").map(button_name).collect::<Vec<_>>().join(", ");
                let mut letters = buttons.chars();
                let buttons: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
                row(ui, tested.name, |ui| {
                    ui.label(RichText::new(buttons).weak());
                    if yours == Some(tested) {
                        ui.label(RichText::new(t("mice.yours")).color(ui.visuals().hyperlink_color));
                    }
                });
                line(ui);
            }
            let open = self.report.is_some() && self.about_mouse;
            if row(ui, t("mice.ask"), |ui| button(ui, t(if open { "close" } else { "mice.report" })).clicked()) {
                self.about_mouse = true;
                self.set_reporting(!open);
            }
            if open {
                ui.label(t(if yours.is_some() { "mice.known" } else { "mice.unknown" }));
                self.report_details(ui, true);
            }
            link(ui, t("mice.list"), mice::LIST_URL);
        });
    }

    fn updates(&mut self, ui: &mut Ui) {
        let state = updates::state();
        let with = |name, r: &Release| tf(name, &[("version", &r.version)]);
        let text = match &state {
            State::Unknown => t("update.unknown").into(),
            State::Looking => t("update.looking").into(),
            State::Newest => t("update.newest").into(),
            State::Found(r) => with("update.found", r),
            State::Downloading(r, _) => with("update.downloading", r),
            State::Installing(r) => with("update.installing", r),
            State::Failed(_, Some(r)) => with("update.not-installed", r),
            State::Failed(_, None) => t("update.not-known").into(),
        };
        row(ui, &text, |ui| match &state {
            State::Unknown | State::Newest | State::Failed(_, None) => {
                if button(ui, t("update.check")).clicked() {
                    updates::look_now();
                }
            }
            State::Found(_) | State::Failed(_, Some(_)) => {
                let name = t(if matches!(state, State::Found(_)) { "update.install" } else { "update.again" });
                if button(ui, name).clicked() {
                    updates::install();
                }
            }
            State::Downloading(_, share) => {
                let (area, _) = ui.allocate_exact_size(vec2(120.0, 6.0), egui::Sense::hover());
                ui.painter().rect_filled(area, 3, ui.visuals().text_color().gamma_multiply(0.10));
                let part = area.with_max_x(area.left() + area.width() * share);
                ui.painter().rect_filled(part, 3, ui.visuals().selection.bg_fill);
            }
            State::Looking | State::Installing(_) => {
                ui.spinner();
            }
        });
        if let State::Failed(problem, _) = &state {
            ui.label(problem);
        }
        if let State::Found(r) | State::Downloading(r, _) | State::Installing(r) | State::Failed(_, Some(r)) = &state {
            if !r.notes.is_empty() {
                ui.label(bold(with("update.new-in", r)));
                ui.label(&r.notes);
            }
            link(ui, t("update.on-github"), &r.page());
        }
        line(ui);
        toggle(ui, t("update.auto"), &mut self.settings.check_updates);
        note(ui, t("update.auto.note"));
    }

    pub fn set_reporting(&mut self, open: bool) {
        self.report = open.then(|| Report {
            version: format!(
                "{} ({})",
                Version::current(),
                match updates::form() {
                    Form::Setup => "installed",
                    Form::Portable => "portable",
                }
            ),
            windows: win::version(),
            screens: win::screens(),
            click_trigger: trigger_text(
                &self.settings.click_trigger,
                self.settings.click_twice,
                self.settings.click_keeps_job,
            ),
            hold_trigger: trigger_text(
                &self.settings.hold_trigger,
                self.settings.hold_twice,
                self.settings.hold_keeps_job,
            ),
            logitech: None,
            pointers: win::pointers(),
        });
        self.copied_at = None;
        hid::set_looking(open);
    }

    /// Shows exactly what goes into a report, before anything leaves the PC.
    fn report_details(&mut self, ui: &mut Ui, about_mouse: bool) {
        let Some(report) = &mut self.report else { return };
        let status = hid::status();
        report.logitech = status.ready.then_some(status.mice);
        let details = if about_mouse { report.mouse_details() } else { report.to_string() };
        let mice = report.logitech.iter().flatten();
        let model = mice.map(|m| m.name.clone()).find(|name| about_mouse && !name.is_empty());
        let why = t(if about_mouse { "report.mouse" } else { "report.problem" });
        ui.label(format!("{why} {}", t("report.public")));
        let c = fluent::colors(ui.visuals().dark_mode);
        egui::Frame::new().fill(c.hover).corner_radius(ROUND).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&details).monospace().size(12.0));
        });
        ui.horizontal(|ui| {
            if button(ui, t("report.continue")).clicked() {
                win::open_link(&match about_mouse {
                    true => report::mouse_form(model.as_deref(), &details),
                    false => report::form(&details),
                });
            }
            let copied = self.copied_at.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
            if button(ui, t(if copied { "report.copied" } else { "report.copy" })).clicked() {
                ui.ctx().copy_text(details);
                self.copied_at = Some(Instant::now());
            }
        });
        ui.weak(t("report.how"));
    }
}
