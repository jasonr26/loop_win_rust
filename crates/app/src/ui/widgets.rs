//! The parts that the pages of the settings are made of.

use eframe::egui::{self, Color32, RichText, Ui, vec2};
use loopwin_core::action::{Action, Anchor, CustomSize, Direction, GROUPS};
use loopwin_core::keys::Chord;
use loopwin_core::settings::Target;
use loopwin_core::text::{self, t, tf};

use super::{DEFAULTS, Page, strong};
use crate::fluent::{self, Kind, ROUND, boxed, focus_ring};
use crate::paint::Paint;
use crate::{hid, icons, tray, win};

/// Text in the bolder letters.
pub fn bold(text: impl Into<String>) -> RichText {
    RichText::new(text).font(egui::FontId::new(14.0, strong())).strong()
}

pub fn bold_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::new(14.0, strong()), Color32::BLACK).size().x
}

pub fn heading(text: &str, size: f32) -> RichText {
    bold(text).size(size)
}

pub fn section(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(12.0);
    ui.label(bold(title));
    if !text.is_empty() {
        ui.add_space(-4.0);
        ui.label(RichText::new(text).weak());
    }
}

/// A quiet line that says more about the setting above it.
pub fn note(ui: &mut Ui, text: &str) {
    ui.add_space(-6.0);
    ui.label(RichText::new(text).weak().size(13.0));
}

/// Where the cards of a group end, noted by [`line`].
#[derive(Clone, Default)]
struct Breaks(Vec<f32>);

/// A group of cards as wide as the page. Every [`line`] starts another card.
pub fn card(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    let behind = ui.painter().add(egui::Shape::Noop);
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        contents(ui);
    });
    let breaks = ui.data_mut(|d| d.remove_temp::<Breaks>(egui::Id::NULL)).unwrap_or_default();
    let area = frame.response.rect;
    let tops = std::iter::once(area.top()).chain(breaks.0.iter().map(|y| y + GAP / 2.0));
    let bottoms = breaks.0.iter().map(|y| y - GAP / 2.0).chain(std::iter::once(area.bottom()));
    let cards = tops.zip(bottoms).map(|(top, bottom)| fluent::card(ui, area.with_min_y(top).with_max_y(bottom)));
    ui.painter().set(behind, egui::Shape::Vec(cards.collect()));
}

/// Space between two cards of a group.
pub const GAP: f32 = 4.0;

pub fn link(ui: &mut Ui, text: &str, url: &str) {
    if ui.link(text).on_hover_text(url).clicked() {
        win::open_link(url);
    }
}

pub fn button(ui: &mut Ui, text: &str) -> egui::Response {
    boxed(ui, Kind::Button, |ui| ui.button(text))
}

/// Starts the next card of a group.
pub fn line(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), egui::Sense::hover());
    ui.data_mut(|d| d.get_temp_mut_or_default::<Breaks>(egui::Id::NULL).0.push(area.center().y));
}

/// A thin line across a card.
pub fn divider(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    let color = fluent::colors(ui.visuals().dark_mode).card_edge;
    ui.painter().rect_filled(area.expand2(vec2(15.0, 0.0)), 0, color);
}

/// A darker part of a card, for details that were asked for.
pub fn inset(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    let fill = fluent::colors(ui.visuals().dark_mode).hover;
    egui::Frame::new().fill(fill).corner_radius(ROUND).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        contents(ui);
    });
}

/// A thin line between the details in an [`inset`].
pub fn rule(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    let color = ui.visuals().text_color().gamma_multiply(0.10);
    ui.painter().rect_filled(area, 0, color);
}

/// Text on the left and something to change on the right.
pub fn row<R>(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control).inner
    })
    .inner
}

pub fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> bool {
    row(ui, label, |ui| {
        let (area, response) = ui.allocate_exact_size(vec2(40.0, 20.0), egui::Sense::click());
        if response.clicked() {
            *on = !*on;
        }
        let on = *on;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, label));
        let turned = ui.ctx().animate_bool_responsive(response.id, on);
        let c = fluent::colors(ui.visuals().dark_mode);
        let off = 1.0 - turned;
        let edge = egui::Stroke::new(1.0, c.edge_strong.gamma_multiply(off));
        ui.painter().rect(area, 10, c.hover.gamma_multiply(off), edge, egui::StrokeKind::Inside);
        ui.painter().rect_filled(area, 10, ui.visuals().selection.bg_fill.gamma_multiply(turned));
        // The knob grows under the pointer, and gets wider when pressed
        let hover = ui.ctx().animate_bool(response.id.with("hover"), response.hovered());
        let press = ui.ctx().animate_bool(response.id.with("press"), response.is_pointer_button_down_on());
        let size = vec2(12.0 + 2.0 * hover + 3.0 * press, 12.0 + 2.0 * hover);
        let x = egui::lerp(area.left() + 10.0 + 1.5 * press..=area.right() - 10.0 - 1.5 * press, turned);
        let knob = egui::Rect::from_center_size(egui::pos2(x, area.center().y), size);
        let color = c.quiet_text.lerp_to_gamma(ui.visuals().selection.stroke.color, turned);
        ui.painter().rect_filled(knob, size.y / 2.0, color);
        if response.has_focus() {
            focus_ring(ui, area.expand(4.0));
        }
        ui.add_space(4.0);
        ui.label(t(if on { "on" } else { "off" }));
        response.clicked()
    })
}

pub fn page_button(ui: &mut Ui, page: Page, name: &str, selected: bool) -> bool {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let fill = fluent::colors(ui.visuals().dark_mode).hover;
    ui.painter().rect_filled(area, ROUND, fill.gamma_multiply(if selected { 1.0 } else { hover }));
    if selected {
        let mark = egui::Rect::from_center_size(area.left_center() + vec2(1.5, 0.0), vec2(3.0, 16.0));
        ui.painter().rect_filled(mark, 2, ui.visuals().selection.bg_fill);
    }
    if response.has_focus() {
        focus_ring(ui, area);
    }
    let icon = egui::Rect::from_center_size(egui::pos2(area.left() + 22.0, area.center().y), vec2(22.0, 22.0));
    icons::page(ui.painter(), icon, page, ui.visuals().text_color());
    let color = if selected { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    let at = egui::pos2(area.left() + 39.0, area.center().y);
    ui.painter().text(at, egui::Align2::LEFT_CENTER, name, egui::TextStyle::Body.resolve(ui.style()), color);
    response.clicked()
}

/// Reminds of an update, below the pages. The icon next to the clock has the same dot.
pub fn update_button(ui: &mut Ui, text: &str) -> bool {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let c = fluent::colors(ui.visuals().dark_mode);
    ui.painter().rect_filled(area, ROUND, c.hover.gamma_multiply(hover));
    ui.painter().rect_stroke(area, ROUND, egui::Stroke::new(1.0, c.edge), egui::StrokeKind::Inside);
    if response.has_focus() {
        focus_ring(ui, area);
    }
    let [r, g, b] = tray::DOT;
    ui.painter().circle_filled(egui::pos2(area.left() + 22.0, area.center().y), 4.0, Color32::from_rgb(r, g, b));
    let at = egui::pos2(area.left() + 39.0, area.center().y);
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(at, egui::Align2::LEFT_CENTER, text, font, ui.visuals().text_color());
    response.clicked()
}

/// A color source to pick, with its two colors blended from corner to corner.
pub fn color_tile(ui: &mut Ui, width: f32, name: &str, colors: Paint, selected: bool) -> egui::Response {
    let (area, response) = ui.allocate_exact_size(vec2(width, 92.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    let swatch = area.with_max_y(area.bottom() - 26.0);
    let box_ = swatch.shrink(1.0);
    fluent::blend(ui.painter(), box_, ROUND as f32, colors);
    chosen(ui, box_, &response, selected, colors);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let at = egui::pos2(area.center().x, area.bottom() - 12.0);
    ui.painter().text(at, egui::Align2::CENTER_CENTER, name, font, ui.visuals().text_color());
    response
}

/// A round preset with its name.
pub fn swatch(ui: &mut Ui, width: f32, name: &str, colors: Paint, selected: bool) -> egui::Response {
    let (area, response) = ui.allocate_exact_size(vec2(width, 60.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    let center = egui::pos2(area.center().x, area.top() + 21.0);
    let tile = egui::Rect::from_center_size(center, vec2((width - 6.0).min(54.0), 38.0));
    fluent::blend(ui.painter(), tile, ROUND as f32, colors);
    chosen(ui, tile, &response, selected, colors);
    let color = if selected { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    let at = egui::pos2(area.center().x, area.bottom() - 9.0);
    ui.painter().text(at, egui::Align2::CENTER_CENTER, name, egui::TextStyle::Small.resolve(ui.style()), color);
    response
}

pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn readable_on([r, g, b]: [u8; 3]) -> Color32 {
    let light = r as f32 * 0.3 + g as f32 * 0.59 + b as f32 * 0.11;
    if light > 150.0 { Color32::from_gray(20) } else { Color32::WHITE }
}

/// Draws keys as small flat boxes.
pub fn keycaps(ui: &mut Ui, keys: &str) {
    caps(ui, keys, false);
}

/// The same for a trigger, in the accent color and with bolder letters, so that it stands out.
pub fn trigger_caps(ui: &mut Ui, keys: &str) {
    caps(ui, keys, true);
}

pub fn caps(ui: &mut Ui, keys: &str, is_trigger: bool) {
    let mut keys: Vec<&str> = keys.split(" + ").map(text::key).collect();
    if ui.layout().prefer_right_to_left() {
        keys.reverse();
    }
    let accent = ui.visuals().selection.bg_fill;
    let dark = ui.visuals().dark_mode;
    let (family, color) = match is_trigger {
        true if dark => (strong(), accent.lerp_to_gamma(Color32::WHITE, 0.45)),
        true => (strong(), accent.lerp_to_gamma(Color32::BLACK, 0.45)),
        false => (egui::FontFamily::Proportional, ui.visuals().text_color()),
    };
    for key in keys {
        let text = ui.painter().layout_no_wrap(key.to_owned(), egui::FontId::new(13.0, family.clone()), color);
        let size = vec2((text.size().x + 16.0).max(28.0), 28.0);
        let (area, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, key));
        if is_trigger {
            let edge = egui::Stroke::new(1.0, accent.gamma_multiply(0.55));
            ui.painter().rect(area, ROUND, accent.gamma_multiply(0.12), edge, egui::StrokeKind::Inside);
        } else {
            ui.painter().add(fluent::control(ui, area, Kind::Key, 0.0, 0.0, false));
        }
        ui.painter().galley(area.center() - text.size() / 2.0, text, color);
    }
}

/// Marks the chosen color with an edge and a check mark.
pub fn chosen(ui: &Ui, area: egui::Rect, response: &egui::Response, selected: bool, colors: Paint) {
    let ink = ui.visuals().strong_text_color();
    if selected {
        let page = egui::Stroke::new(1.5, fluent::colors(ui.visuals().dark_mode).card);
        ui.painter().rect_stroke(area.shrink(2.0), 2, page, egui::StrokeKind::Inside);
        ui.painter().rect_stroke(area, ROUND, egui::Stroke::new(2.0, ink), egui::StrokeKind::Inside);
        let center = area.center();
        let check = [vec2(-5.0, 0.5), vec2(-1.5, 4.0), vec2(5.5, -4.0)].map(|v| center + v).to_vec();
        let color = readable_on(colors.at(0.5).map(|c| c as u8));
        ui.painter().add(egui::Shape::line(check, egui::Stroke::new(1.8, color)));
    } else if response.hovered() {
        let edge = egui::Stroke::new(1.0, ink.gamma_multiply(0.6));
        ui.painter().rect_stroke(area, ROUND, edge, egui::StrokeKind::Inside);
    }
    if response.has_focus() {
        focus_ring(ui, area.expand(3.0));
    }
}

pub fn combo_arrow(ui: &Ui, area: egui::Rect, _: &egui::style::WidgetVisuals, _: bool) {
    fluent::chevron(ui.painter(), area.center(), 1.0, ui.visuals().weak_text_color());
}

pub fn warn(ui: &mut Ui, text: &str) {
    let color = if ui.visuals().dark_mode { Color32::from_rgb(255, 190, 90) } else { Color32::from_rgb(138, 66, 0) };
    ui.label(RichText::new(text).color(color));
}

pub fn cell(ui: &mut Ui, text: impl Into<egui::WidgetText>, width: f32) {
    ui.allocate_ui_with_layout(egui::vec2(width, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}

pub fn slider<N: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    default: N,
    range: std::ops::RangeInclusive<N>,
    unit: &str,
) -> bool {
    row(ui, label, |ui| {
        // From right to left: the number, then the slider
        let number = egui::DragValue::new(value).range(range.clone()).suffix(unit).max_decimals(0);
        let typed = boxed(ui, Kind::Field, |ui| ui.add_sized([72.0, 30.0], number)).changed();
        ui.add_space(6.0);
        let moved = slide(ui, label, value, range);
        // Last, so that nothing moves when it comes and goes
        let reset = *value != default
            && back_arrow(ui, &tf("back-to", &[("value", &format!("{:.0}{unit}", default.to_f64()))]));
        if reset {
            *value = default;
        }
        moved || typed || reset
    })
}

pub fn slide<N: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
) -> bool {
    const KNOB: egui::Vec2 = vec2(20.0, 20.0);
    // A long label needs some room beside it
    let width = (ui.available_width() - 14.0 - BACK_ARROW - ui.spacing().item_spacing.x).clamp(80.0, 150.0);
    let (area, mut response) = ui.allocate_exact_size(vec2(width, 30.0), egui::Sense::click_and_drag());
    let (low, high) = (range.start().to_f64(), range.end().to_f64());
    let way = area.shrink2(vec2(KNOB.x / 2.0, 0.0));
    let before = value.to_f64();
    let mut now = before;
    if let Some(p) = response.interact_pointer_pos() {
        now = low + ((p.x - way.left()) / way.width()).clamp(0.0, 1.0) as f64 * (high - low);
    }
    if response.has_focus() {
        let arrows = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        let presses = |key| ui.input(|i| i.num_presses(key)) as f64;
        now += presses(egui::Key::ArrowRight) - presses(egui::Key::ArrowLeft);
    }
    if now != before {
        now = now.round().clamp(low, high);
    }
    let changed = now != before;
    if changed {
        *value = N::from_f64(now);
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, now, label));

    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let press = ui.ctx().animate_bool(response.id.with("press"), response.is_pointer_button_down_on());
    let x = way.left() + way.width() * ((now - low) / (high - low)) as f32;
    let accent = ui.visuals().selection.bg_fill;
    let dark = ui.visuals().dark_mode;
    let c = fluent::colors(dark);
    let track = way.with_min_y(area.center().y - 2.0).with_max_y(area.center().y + 2.0);
    ui.painter().rect_filled(track, 2, c.edge_strong);
    ui.painter().rect_filled(track.with_max_x(x), 2, accent);
    // A thin rim with a dot, which grows under the pointer and shrinks when pressed
    let center = egui::pos2(x, area.center().y);
    let rim = if dark { Color32::from_gray(69) } else { Color32::WHITE };
    ui.painter().circle(center, KNOB.x / 2.0, rim, egui::Stroke::new(1.0, c.edge_below));
    ui.painter().circle_filled(center, 6.0 + 1.2 * hover - 2.2 * press, accent);
    if response.has_focus() {
        focus_ring(ui, egui::Rect::from_center_size(center, KNOB).expand(3.0));
    }
    changed
}

pub fn target_picker(ui: &mut Ui, id: &str, target: &mut Target) {
    let name = |target| match target {
        Target::UnderPointer => t("trigger.moves.pointer"),
        Target::Focused => t("trigger.moves.focused"),
    };
    row(ui, t("trigger.moves"), |ui| {
        boxed(ui, Kind::Button, |ui| {
            egui::ComboBox::from_id_salt(id)
                .icon(combo_arrow)
                .width(210.0)
                .selected_text(name(*target))
                .show_ui(ui, |ui| {
                    for t in [Target::UnderPointer, Target::Focused] {
                        ui.selectable_value(target, t, name(t));
                    }
                })
                .response
        });
    });
    note(ui, t("trigger.moves.note"));
}

/// Says what a person should know about the trigger they picked.
pub fn trigger_notes(ui: &mut Ui, keys: &str, recording: bool) {
    let chord = Chord::parse(keys);
    let status = hid::status();
    if recording {
        let mice = match status.mice.len() {
            _ if !status.ready => t("trigger.looking"),
            0 => t("trigger.no-logitech"),
            _ => t("trigger.logitech"),
        };
        ui.label(RichText::new(mice).weak());
        return;
    }
    if chord.keys().any(|k| k.logitech_control().is_some()) {
        if status.shared {
            warn(ui, t("trigger.also-used"));
        } else if status.ready && status.mice.is_empty() {
            warn(ui, t("trigger.asleep"));
        }
    }
}

/// Settings for how a trigger has to be pressed.
pub fn press_options(ui: &mut Ui, keys: &str, twice: &mut bool, keeps_job: &mut bool, hold_ms: &mut u64) {
    let chord = Chord::parse(keys);
    let is_button = chord.keys().any(|k| k.is_mouse_button() || k.logitech_control().is_some());
    toggle(ui, t(if is_button { "trigger.double-click" } else { "trigger.two-presses" }), twice);
    note(ui, t("trigger.twice.note"));
    if !chord.has_mouse_button() {
        return;
    }
    rule(ui);
    toggle(ui, t("trigger.keep-job"), keeps_job);
    note(
        ui,
        t(match (*keeps_job, *twice) {
            (false, _) => "trigger.keep-job.off",
            (_, true) => "trigger.keep-job.twice",
            _ => "trigger.keep-job.on",
        }),
    );
    if *keeps_job && !*twice {
        rule(ui);
        slider(ui, t("trigger.hold"), hold_ms, DEFAULTS.button_hold_ms, 50..=600, " ms");
        note(ui, t("trigger.hold.note"));
    }
}

/// How a report describes a trigger.
pub fn trigger_text(keys: &str, twice: bool, keeps_job: bool) -> String {
    let mut text = keys.to_owned();
    if !keys.is_empty() && twice {
        text.push_str(", double click");
    }
    if Chord::parse(keys).has_mouse_button() && keeps_job {
        text.push_str(", keeps its normal job");
    }
    text
}

/// Room for what a row is about, before what it does.
pub const LEFT: f32 = 140.0;

/// A row like those of [`action_row`], for what is always the same.
pub fn fact_row(ui: &mut Ui, text: &str, left: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 32.0);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(size);
        left(ui);
        let used = ui.min_rect().width().min(ui.cursor().left() - ui.min_rect().left());
        ui.add_space((LEFT + 8.0 - used).max(4.0));
        ui.add(egui::Label::new(text).truncate());
    });
}

/// One line that sums up an action, with something on the left to tell it by. Returns whether it was clicked.
pub fn action_row(ui: &mut Ui, open: bool, name: &str, action: &Action, left: impl FnOnce(&mut Ui)) -> bool {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::click());
    let is_cycle = action.direction == Direction::Cycle;
    let text = if is_cycle { tf("edit.steps", &[("n", &action.steps.len())]) } else { action.label() };
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("{name}: {text}")));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let ink = ui.visuals().text_color();
    let whole = area.expand2(vec2(15.0, 8.0));
    let light = fluent::colors(ui.visuals().dark_mode).hover;
    ui.painter().rect_filled(whole, ROUND, light.gamma_multiply(hover));
    if response.has_focus() {
        focus_ring(ui, whole);
    }

    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(area.with_max_x(area.right() - 20.0)).layout(layout), |ui| {
        left(ui);
        let used = ui.min_rect().width();
        ui.add_space((LEFT - used).max(4.0));
        if is_cycle {
            const MOST: usize = 5;
            for step in action.steps.iter().take(MOST) {
                icons::action_in(ui, step);
            }
            if action.steps.len() > MOST {
                ui.label(format!("+{}", action.steps.len() - MOST));
            }
        } else {
            icons::action_in(ui, action);
            ui.add(egui::Label::new(text).truncate());
        }
    });

    // Points down while the row is closed, and up while it is open
    let turn = 1.0 - 2.0 * ui.ctx().animate_bool(response.id.with("open"), open);
    let c = egui::pos2(area.right() - 7.0, area.center().y);
    fluent::chevron(ui.painter(), c, turn, ink.gamma_multiply(0.8));
    response.clicked()
}

/// The part below an open row.
pub fn tray(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    divider(ui);
    contents(ui);
}

/// A button that stays in the background until it is pointed at.
pub fn quiet_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text)).frame_when_inactive(false))
}

pub const BACK_ARROW: f32 = 24.0;

/// A small round arrow that takes one setting back to its default.
pub fn back_arrow(ui: &mut Ui, name: &str) -> bool {
    let (area, response) = ui.allocate_exact_size(egui::Vec2::splat(BACK_ARROW), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let ink = ui.visuals().text_color();
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter().rect_filled(area, 6, ink.gamma_multiply(0.10 * hover));
    if response.has_focus() {
        focus_ring(ui, area);
    }
    let pen = egui::Stroke::new(1.5, ink.gamma_multiply(0.55 + 0.45 * hover));
    // Most of a circle against the clock, which ends in the corner of the arrowhead at the upper left
    let at = |degrees: f32| area.center() + 5.6 * egui::Vec2::angled(degrees.to_radians());
    let corner = area.center() + vec2(-5.6, -2.4);
    let mut line: Vec<_> = (0..=24).map(|i| at(180.0 - 315.0 * i as f32 / 24.0)).collect();
    line.push(corner);
    ui.painter().add(egui::Shape::line(line, pen));
    ui.painter().add(egui::Shape::line(vec![corner - vec2(0.0, 3.4), corner, corner + vec2(3.4, 0.0)], pen));
    response.on_hover_text(name).clicked()
}

/// A small cross to take something out of a list.
pub fn cross(ui: &mut Ui, name: &str) -> bool {
    let (area, response) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let ink = ui.visuals().text_color();
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter().rect_filled(area, 6, ink.gamma_multiply(0.10 * hover));
    if response.has_focus() {
        focus_ring(ui, area);
    }
    let (c, pen) = (area.center(), egui::Stroke::new(1.5, ink.gamma_multiply(0.55 + 0.45 * hover)));
    ui.painter().line_segment([c - vec2(3.5, 3.5), c + vec2(3.5, 3.5)], pen);
    ui.painter().line_segment([c - vec2(3.5, -3.5), c + vec2(3.5, -3.5)], pen);
    response.on_hover_text(name).clicked()
}

/// Lets a person pick an action from grouped menus.
pub fn action_picker(ui: &mut Ui, action: &mut Action) {
    boxed(ui, Kind::Button, |ui| {
        ui.menu_button(action.label(), |ui| {
            let mut picked = None;
            for (group, directions) in GROUPS {
                ui.menu_button(t(&format!("group.{group}")), |ui| {
                    for d in *directions {
                        ui.horizontal(|ui| {
                            icons::action_in(ui, &(*d).into());
                            if ui.button(d.label()).clicked() {
                                picked = Some(*d);
                            }
                        });
                    }
                });
            }
            ui.separator();
            if ui.button(Direction::Custom.label()).clicked() {
                picked = Some(Direction::Custom);
            }
            if let Some(d) = picked {
                if d != action.direction {
                    *action = d.into();
                }
                ui.close();
            }
        })
        .response
    });
}

pub fn custom_size(ui: &mut Ui, size: &mut CustomSize) {
    boxed(ui, Kind::Field, |ui| {
        ui.add(egui::DragValue::new(&mut size.width).range(5.0..=100.0).max_decimals(0).suffix(t("edit.wide")))
    });
    boxed(ui, Kind::Field, |ui| {
        ui.add(egui::DragValue::new(&mut size.height).range(5.0..=100.0).max_decimals(0).suffix(t("edit.high")))
    });
    boxed(ui, Kind::Button, |ui| {
        egui::ComboBox::from_id_salt("anchor")
            .icon(combo_arrow)
            .width(110.0)
            .selected_text(size.anchor.label())
            .show_ui(ui, |ui| {
                for a in Anchor::ALL {
                    ui.selectable_value(&mut size.anchor, a, a.label());
                }
            })
            .response
    });
}

/// Changes an action, or the steps of a cycle.
pub fn action_editor(ui: &mut Ui, action: &mut Action) {
    let is_cycle = action.direction == Direction::Cycle;
    let steps = if is_cycle { &mut action.steps } else { std::slice::from_mut(&mut *action) };
    let many = steps.len() > 1;
    let mut remove = None;
    for (i, step) in steps.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                let name = if is_cycle { tf("edit.step", &[("n", &(i + 1))]) } else { t("edit.action").into() };
                cell(ui, name, 52.0);
                icons::action_in(ui, step);
                action_picker(ui, step);
                if many {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if cross(ui, t("edit.step.remove")) {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(size) = &mut step.custom {
                ui.horizontal(|ui| {
                    ui.add_space(60.0);
                    custom_size(ui, size);
                });
            }
        });
    }
    if let Some(i) = remove {
        action.steps.remove(i);
        // A cycle with one step is the same as the step itself
        if let [only] = action.steps.as_slice() {
            *action = only.clone();
        }
        return;
    }
    let hint = t(if is_cycle { "edit.step.add" } else { "edit.step.add-first" });
    if quiet_button(ui, hint).clicked() {
        if !is_cycle {
            let first = action.clone();
            *action = Action { steps: vec![first], ..Direction::Cycle.into() };
        }
        action.steps.push(Direction::Maximize.into());
    }
}
