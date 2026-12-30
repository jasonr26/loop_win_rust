//! The settings window. Every change works at once, and is saved shortly after.

use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Ui, ViewportCommand, vec2};
use loopwin_core::action::{Action, Anchor, CustomSize, Direction, GROUPS};
use loopwin_core::input::RecordWhat;
use loopwin_core::keys::Chord;
use loopwin_core::mice;
use loopwin_core::report::{self, Report};
use loopwin_core::settings::{
    AccentSource, Animation, Keybind, Part, SLOTS, Settings, Target, default_keybinds, default_menu_actions,
    suggested_shortcuts,
};
use loopwin_core::update::{Form, Version};
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::demo::Demo;
use crate::fluent::{self, Kind, ROUND, boxed, focus_ring};
use crate::guide::{self, Topic};
use crate::paint::Paint;
use crate::shared::{self, lock};
use crate::updates::{self, State};
use crate::{accent, hid, hooks, icons, startup, stash, win};

static OPEN: Mutex<Option<egui::Context>> = Mutex::new(None);
static RECORDED: Mutex<Option<Option<Chord>>> = Mutex::new(None);
/// The page to show next.
static GO_TO: Mutex<Option<Page>> = Mutex::new(None);

/// The window lives on its own thread, which is kept because windows can only be made on one thread per program.
static THREAD: LazyLock<Mutex<Sender<()>>> = LazyLock::new(|| {
    let (sender, receiver) = channel();
    std::thread::Builder::new()
        .name("settings".into())
        .spawn(move || {
            while receiver.recv().is_ok() {
                run();
                // Clicks from while it was already open
                while receiver.try_recv().is_ok() {}
            }
        })
        .expect("could not start a thread");
    Mutex::new(sender)
});

/// Opens the settings window, or brings it to the front.
pub fn open() {
    if let Some(ctx) = lock(&OPEN).as_ref() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
        return;
    }
    let _ = lock(&THREAD).send(());
}

pub fn open_about() {
    *lock(&GO_TO) = Some(Page::About);
    open();
}

/// Takes the keys or button that were pressed after [`hooks::start_recording`].
pub fn recorded(chord: Option<Chord>) {
    *lock(&RECORDED) = Some(chord);
    if let Some(ctx) = lock(&OPEN).as_ref() {
        ctx.request_repaint();
    }
}

/// Shows what changed outside the window.
pub fn refresh() {
    if let Some(ctx) = lock(&OPEN).as_ref() {
        ctx.request_repaint();
    }
}

fn run() {
    let icon = app_icon(64);
    let icon = egui::IconData { rgba: icon.into_raw(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LoopWin settings")
            .with_inner_size([1000.0, 660.0])
            .with_min_inner_size([660.0, 420.0])
            .with_icon(icon),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        centered: true,
        // Waiting for the screen here would hold up this window several times for each step when it is moved or resized
        glow_options: eframe::egui_glow::GlowConfiguration { vsync: false, ..Default::default() },
        ..Default::default()
    };
    let result = eframe::run_native(
        "LoopWin",
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            *lock(&OPEN) = Some(cc.egui_ctx.clone());
            Ok(Box::new(App::new()))
        }),
    );
    *lock(&OPEN) = None;
    hooks::stop_recording();
    hid::set_looking(false);
    shared::save_settings();
    if result.is_err() {
        // Without working graphics drivers, the file can still be edited
        shared::notify("The settings window can't open on this PC. Opening the settings file instead.");
        let path = shared::settings_path();
        if !path.exists() {
            let _ = shared::settings().save(&path);
        }
        let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    }
}

fn app_icon(size: u32) -> image::RgbaImage {
    let picture = image::load_from_memory(include_bytes!("../icon.png")).expect("the icon is part of the program");
    picture.resize_exact(size, size, image::imageops::FilterType::Triangle).to_rgba8()
}

/// The bolder letters for headings.
fn strong() -> egui::FontFamily {
    egui::FontFamily::Name("strong".into())
}

fn heading(text: &str, size: f32) -> RichText {
    RichText::new(text).font(egui::FontId::new(size, strong())).strong()
}

fn style(ctx: &egui::Context) {
    let folder = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts")).unwrap_or_default();
    let mut fonts = egui::FontDefinitions::default();
    let mut names = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    // Each one is used for the next too, in case that is missing
    for (file, family) in [("segoeui.ttf", egui::FontFamily::Proportional), ("seguisb.ttf", strong())] {
        if let Ok(bytes) = std::fs::read(folder.join(file)) {
            fonts.font_data.insert(file.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            names.insert(0, file.into());
        }
        fonts.families.insert(family, names.clone());
    }
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.interaction.selectable_labels = false;
        let c = fluent::colors(s.visuals.dark_mode);
        s.visuals.panel_fill = c.page;
        s.visuals.weak_text_color = Some(c.quiet_text);
        s.visuals.menu_corner_radius = egui::CornerRadius::same(8);
        // For menus. The window itself shows choices in the accent color.
        s.visuals.selection.bg_fill = c.hover;
        s.visuals.selection.stroke.color = c.text;
        s.visuals.window_fill = c.menu;
        s.visuals.window_stroke = egui::Stroke::new(1.0, c.edge);
        let w = &mut s.visuals.widgets;
        w.noninteractive.fg_stroke.color = c.text;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = egui::CornerRadius::same(ROUND);
        }
        // What can be clicked in menus and lists
        for state in [&mut w.hovered, &mut w.active, &mut w.open] {
            state.weak_bg_fill = c.hover;
            state.bg_stroke = egui::Stroke::NONE;
            state.expansion = 0.0;
        }
        for (text, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 28.0),
        ] {
            s.text_styles.insert(text, egui::FontId::proportional(size));
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Colors,
    Menu,
    Preview,
    Trigger,
    Keys,
    Behavior,
    Guide,
    About,
}

impl Page {
    /// The settings on it that can go back to their defaults.
    fn part(self) -> Option<Part> {
        Some(match self {
            Page::Colors => Part::Colors,
            Page::Menu => Part::Menu,
            Page::Preview => Part::Preview,
            Page::Trigger => Part::Trigger,
            Page::Keys => Part::Keyboard,
            Page::Behavior => Part::Behavior,
            Page::Guide | Page::About => return None,
        })
    }
}

/// Defaults that were just restored, kept until something else changes on that page.
struct Restored {
    part: Part,
    before: Settings,
    after: Settings,
}

/// To compare with, and to go back to.
static DEFAULTS: LazyLock<Settings> = LazyLock::new(Settings::default);

const PAGES: [(&str, &[(Page, &str)]); 3] = [
    ("Settings", &[(Page::Trigger, "Trigger"), (Page::Keys, "Keyboard"), (Page::Behavior, "Behavior")]),
    ("Look", &[(Page::Colors, "Colors"), (Page::Menu, "Radial menu"), (Page::Preview, "Preview")]),
    ("LoopWin", &[(Page::Guide, "Guide"), (Page::About, "About")]),
];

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

/// Where the recorded keys go.
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Click,
    Hold,
    Keybind(usize),
    /// Keys that work without the menu.
    Shortcut(usize),
}

impl Slot {
    fn row(without_menu: bool, i: usize) -> Slot {
        if without_menu { Slot::Shortcut(i) } else { Slot::Keybind(i) }
    }

    fn is_trigger(self) -> bool {
        matches!(self, Slot::Click | Slot::Hold)
    }
}

struct App {
    page: Page,
    guide: guide::Time,
    settings: Settings,
    restored: Option<Restored>,
    recording: Option<Slot>,
    /// When the last unsaved change was made.
    changed_at: Option<Instant>,
    starts_with_windows: bool,
    new_app: String,
    problem: Option<String>,
    /// The row that is open for changes on the pages with actions.
    open_row: Option<usize>,
    /// The same for the shortcuts that work without the menu.
    open_shortcut: Option<usize>,
    icon: Option<egui::TextureHandle>,
    /// Shown while a problem or a mouse is being reported.
    report: Option<Report>,
    copied_at: Option<Instant>,
    demo: Demo,
}

impl App {
    fn new() -> Self {
        lock(&RECORDED).take();
        // Its colors are shown even when others are in use
        accent::look_at_wallpaper();
        Self {
            guide: guide::Time::default(),
            page: if shared::is_first_start() { Page::Guide } else { Page::Trigger },
            settings: (*shared::settings()).clone(),
            restored: None,
            recording: None,
            changed_at: None,
            starts_with_windows: startup::is_enabled(),
            new_app: String::new(),
            problem: None,
            open_row: None,
            open_shortcut: None,
            icon: None,
            report: None,
            copied_at: None,
            demo: Demo::new(),
        }
    }

    fn take_recorded(&mut self) {
        let Some(result) = lock(&RECORDED).take() else { return };
        let (Some(slot), Some(chord)) = (self.recording.take(), result) else { return };
        let text = chord.to_string();
        match slot {
            Slot::Click if text == self.settings.hold_trigger => self.problem = Some(taken(&text)),
            Slot::Hold if text == self.settings.click_trigger => self.problem = Some(taken(&text)),
            Slot::Click => self.settings.click_trigger = text,
            Slot::Hold => self.settings.hold_trigger = text,
            Slot::Keybind(i) => {
                if let Some(k) = self.settings.keybinds.get_mut(i) {
                    k.keys = text;
                }
            }
            Slot::Shortcut(_) if !chord.works_without_menu() => {
                self.problem = Some(format!("{text} is needed for typing. Add Ctrl, Alt or Win, or use an F key."));
            }
            Slot::Shortcut(i) => {
                let used = self.settings.shortcuts.iter().enumerate().any(|(j, k)| j != i && k.keys == text);
                if used || text == self.settings.click_trigger || text == self.settings.hold_trigger {
                    self.problem = Some(format!("{text} already does something else in LoopWin."));
                } else if let Some(k) = self.settings.shortcuts.get_mut(i) {
                    k.keys = text;
                }
            }
        }
    }

    fn record(&mut self, slot: Slot) {
        self.problem = None;
        self.recording = Some(slot);
        hooks::start_recording(if slot.is_trigger() { RecordWhat::Trigger } else { RecordWhat::Keybind });
    }

    fn stop_recording(&mut self) {
        self.recording = None;
        hooks::stop_recording();
    }

    /// Shows the current keys and a button to change them. Returns whether they were cleared.
    fn recorder(&mut self, ui: &mut Ui, slot: Slot, keys: &str) -> bool {
        let mut cleared = false;
        ui.horizontal(|ui| {
            if self.recording == Some(slot) {
                let hint = if slot.is_trigger() { "Press the mouse button or keys now" } else { "Press the keys now" };
                ui.label(RichText::new(hint).strong().color(ui.visuals().hyperlink_color));
                if button(ui, "Cancel").clicked() {
                    self.stop_recording();
                }
                return;
            }
            if keys.is_empty() {
                ui.weak("Not set");
            } else {
                keycaps(ui, keys);
            }
            if button(ui, if keys.is_empty() { "Record" } else { "Change" }).clicked() {
                self.record(slot);
            }
            if !keys.is_empty() && slot.is_trigger() && button(ui, "Clear").clicked() {
                cleared = true;
            }
        });
        cleared
    }

    /// Changes settings back, and offers to undo that.
    fn restore(&mut self, part: Part, change: impl FnOnce(&mut Settings)) {
        self.stop_recording();
        self.problem = None;
        self.open_row = None;
        self.open_shortcut = None;
        let before = self.settings.clone();
        change(&mut self.settings);
        self.restored = Some(Restored { part, before, after: self.settings.clone() });
    }

    /// The name of the page, with a way back to its defaults.
    fn title(&mut self, ui: &mut Ui) {
        let name = PAGES.iter().flat_map(|(_, pages)| *pages).find(|(p, _)| *p == self.page).map_or("", |p| p.1);
        let part = self.page.part();
        ui.horizontal(|ui| {
            ui.label(heading(name, 28.0));
            let Some(part) = part.filter(|p| !self.settings.is_same(*p, &DEFAULTS)) else { return };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(20.0);
                if button(ui, "Restore defaults").on_hover_text("Only for this page. You can undo it.").clicked() {
                    self.restore(part, |s| s.copy(part, &DEFAULTS));
                }
            });
        });
        // Something changed since, so going back would lose that
        self.restored.take_if(|r| !self.settings.is_same(r.part, &r.after));
        if self.restored.as_ref().is_some_and(|r| Some(r.part) == part) {
            ui.horizontal(|ui| {
                ui.label("The defaults are back.");
                if button(ui, "Undo").clicked()
                    && let Some(r) = self.restored.take()
                {
                    self.stop_recording();
                    self.open_row = None;
                    self.open_shortcut = None;
                    self.settings.copy(r.part, &r.before);
                }
            });
        }
    }

    fn trigger_page(&mut self, ui: &mut Ui) {
        let s = &self.settings;
        let has_job = |keys: &str| Chord::parse(keys).has_mouse_button();
        let waits = has_job(&s.click_trigger) && s.click_keeps_job;
        let how = match (s.click_twice, waits) {
            (true, _) => "Click twice and hold, move toward a side, and let go. Or click twice, move, and click again.",
            (_, true) => "Hold it, move toward a side, and let go. A quick click keeps its normal job.",
            _ => "Hold it, move toward a side, and let go. Or click it, move, and click again.",
        };
        section(ui, "Your trigger", how);
        card(ui, |ui| {
            let keys = self.settings.click_trigger.clone();
            if self.recorder(ui, Slot::Click, &keys) {
                self.settings.click_trigger.clear();
            }
            let s = &mut self.settings;
            trigger_notes(ui, &keys, self.recording == Some(Slot::Click));
            press_options(ui, &keys, &mut s.click_twice, &mut s.click_keeps_job, &mut s.button_hold_ms);
            line(ui);
            target_picker(ui, "click target", &mut s.click_target);
        });

        let how = match self.settings.hold_twice {
            true => "Press twice and hold, then move the mouse or press an arrow key. Let go to place the window.",
            false => "Hold it and move the mouse or press an arrow key. Let go to place the window.",
        };
        section(ui, "Open while holding", how);
        card(ui, |ui| {
            let keys = self.settings.hold_trigger.clone();
            if self.recorder(ui, Slot::Hold, &keys) {
                self.settings.hold_trigger.clear();
            }
            let s = &mut self.settings;
            trigger_notes(ui, &keys, self.recording == Some(Slot::Hold));
            press_options(ui, &keys, &mut s.hold_twice, &mut s.hold_keeps_job, &mut s.button_hold_ms);
            line(ui);
            target_picker(ui, "hold target", &mut s.hold_target);
            if !s.hold_waits() {
                line(ui);
                slider(
                    ui,
                    "Delay before the menu shows",
                    &mut s.hold_menu_delay_ms,
                    DEFAULTS.hold_menu_delay_ms,
                    0..=600,
                    " ms",
                );
            }
        });

        if let Some(problem) = &self.problem {
            ui.add_space(6.0);
            warn(ui, problem);
        }

        self.tested_mice(ui);

        ui.add_space(12.0);
        ui.collapsing("Nothing happens when I press my mouse button", |ui| {
            for text in [
                "Some buttons never reach Windows. On many Logitech mice LoopWin reads them from the mouse itself, \
                 such as mode shift and the gesture button. Press Record first, and give the mouse a second to wake up.",
                "If another app already controls the button, such as Mouser or Logi Options+, set the button to do \
                 nothing in that app, then record it here.",
                "For any other mouse, open the app that came with it, let the button press F13, and record that here. \
                 F13 to F24 are real keys that keyboards no longer have, so nothing else uses them.",
            ] {
                ui.label(text);
            }
        });
        ui.collapsing("What else can I do while the menu is open?", |ui| {
            for text in [
                "Turn the wheel to go through the sizes of the chosen side.",
                "Right-click or press Esc to close the menu without moving anything.",
                "Press the trigger again to place the window, the same as a left click.",
                "If you let go of the trigger without moving, the menu stays open. Move, then click to place the window.",
            ] {
                ui.label(format!("•  {text}"));
            }
        });
    }

    fn tested_mice(&mut self, ui: &mut Ui) {
        section(ui, "Tested mice", "Mice that people have tried. Others work too, as long as Windows sees the button.");
        card(ui, |ui| {
            let mice = hid::status().mice;
            let yours = mice.iter().find_map(|m| mice::find(&m.name));
            for t in mice::tested() {
                row(ui, t.name, |ui| {
                    ui.label(RichText::new(t.buttons).weak());
                    if yours == Some(t) {
                        ui.label(RichText::new("Yours").color(ui.visuals().hyperlink_color));
                    }
                });
                line(ui);
            }
            let name = if self.report.is_some() { "Close" } else { "Report your mouse" };
            if row(ui, "Does your mouse work with LoopWin?", |ui| button(ui, name).clicked()) {
                self.set_reporting(self.report.is_none());
            }
            if self.report.is_some() {
                let text = match yours {
                    Some(_) => {
                        "Your mouse is already on the list. A report still helps if other buttons work, or don't."
                    }
                    None => "Tell others which of its buttons work. Your report can then add it to the list.",
                };
                ui.label(text);
            }
            self.report_details(ui, true);
            link(ui, "See the newest list on GitHub", mice::LIST_URL);
        });
    }

    fn menu_page(&mut self, ui: &mut Ui) {
        section(ui, "Shape", "");
        card(ui, |ui| {
            let s = &mut self.settings;
            toggle(ui, "Show the radial menu", &mut s.show_menu);
            if s.show_menu {
                line(ui);
                slider(ui, "Thickness", &mut s.menu_thickness, DEFAULTS.menu_thickness, 8.0..=35.0, "");
                line(ui);
                slider(ui, "Roundness", &mut s.menu_corner_radius, DEFAULTS.menu_corner_radius, 5.0..=50.0, "");
            }
        });

        section(
            ui,
            "Actions",
            "Click a side to change it. Where there are several sizes, each repeat goes on to the next.",
        );
        let mut pointed = None;
        card(ui, |ui| {
            for (i, name) in SLOTS.iter().enumerate() {
                if i > 0 {
                    line(ui);
                }
                let row = ui.push_id(("slot", i), |ui| {
                    let open = self.open_row == Some(i);
                    let action = &mut self.settings.menu_actions[i];
                    if action_row(ui, open, name, action, |ui| _ = ui.label(RichText::new(*name).strong())) {
                        self.open_row = if open { None } else { Some(i) };
                    }
                    if open {
                        tray(ui, |ui| action_editor(ui, action));
                    }
                });
                if ui.rect_contains_pointer(row.response.rect) {
                    pointed = Some(i);
                }
            }
        });
        self.demo.focus(pointed);
        ui.add_space(8.0);
        if self.settings.menu_actions != DEFAULTS.menu_actions && button(ui, "Restore default actions").clicked() {
            self.restore(Part::Menu, |s| s.menu_actions = default_menu_actions());
        }
    }

    fn preview_page(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, "Shape", "");
        card(ui, |ui| {
            toggle(ui, "Show where the window will go", &mut s.show_preview);
            if s.show_preview {
                line(ui);
                slider(ui, "Padding", &mut s.preview_padding, DEFAULTS.preview_padding, 0.0..=30.0, " px");
                line(ui);
                slider(
                    ui,
                    "Corner radius",
                    &mut s.preview_corner_radius,
                    DEFAULTS.preview_corner_radius,
                    0.0..=30.0,
                    " px",
                );
                line(ui);
                slider(ui, "Border", &mut s.preview_border, DEFAULTS.preview_border, 0.0..=10.0, " px");
                line(ui);
                let mut percent = (s.preview_fill * 100.0).round();
                if slider(ui, "Color strength", &mut percent, (DEFAULTS.preview_fill * 100.0).round(), 0.0..=100.0, "%")
                {
                    s.preview_fill = percent / 100.0;
                }
            }
        });
    }

    fn colors_page(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, "Accent color", "Used for the menu and the preview.");
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
            for (source, name) in [
                (AccentSource::System, "Windows"),
                (AccentSource::Wallpaper, "Wallpaper"),
                (AccentSource::Custom, "Custom"),
            ] {
                let colors = accent::paint(&Settings { accent_source: source, ..s.clone() });
                if color_tile(ui, width, name, colors, s.accent_source == source).clicked() {
                    s.accent_source = source;
                }
            }
        });
        section(ui, "Presets", "");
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
            toggle(ui, "Blend into a second color", &mut s.use_gradient);
            if s.accent_source == AccentSource::Custom {
                line(ui);
                row(ui, "Color", |ui| ui.color_edit_button_srgb(&mut s.accent));
                if s.use_gradient {
                    line(ui);
                    row(ui, "Second color", |ui| ui.color_edit_button_srgb(&mut s.gradient));
                }
            }
        });

        section(ui, "Material", "Blurs what is behind the menu and the preview.");
        card(ui, |ui| {
            toggle(ui, "Frosted glass", &mut s.glass);
        });
    }

    fn keys_page(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, "General", "");
        card(ui, |ui| {
            toggle(ui, "Hold Shift to go through the sizes backwards", &mut s.shift_reverses_cycles);
            line(ui);
            slider(ui, "Step to move or resize", &mut s.step_size, DEFAULTS.step_size, 5.0..=200.0, " px");
        });

        section(ui, "Shortcuts", "Keys that work while the menu is open. Click a row to change it.");
        self.key_list(ui, false);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, "Add a shortcut").clicked() {
                self.add_keys(false);
            }
            let changed = self.settings.keybinds != DEFAULTS.keybinds;
            if changed && button(ui, "Restore default shortcuts").clicked() {
                self.restore(Part::Keyboard, |s| s.keybinds = default_keybinds());
            }
        });

        section(
            ui,
            "Shortcuts without the menu",
            "Keys that place the window in use right away. Repeat them to go through the sizes.",
        );
        if !self.settings.shortcuts.is_empty() {
            self.key_list(ui, true);
        }
        if let Some(problem) = &self.problem {
            ui.add_space(6.0);
            warn(ui, problem);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            // Another one with the same name is above
            ui.push_id("without menu", |ui| {
                if button(ui, "Add a shortcut").clicked() {
                    self.add_keys(true);
                }
                if self.settings.shortcuts.is_empty() && button(ui, "Add Ctrl + Alt with the arrow keys").clicked() {
                    self.settings.shortcuts = suggested_shortcuts();
                }
            });
        });
    }

    fn keys_of(&mut self, without_menu: bool) -> (&mut Vec<Keybind>, &mut Option<usize>) {
        if without_menu {
            (&mut self.settings.shortcuts, &mut self.open_shortcut)
        } else {
            (&mut self.settings.keybinds, &mut self.open_row)
        }
    }

    fn add_keys(&mut self, without_menu: bool) {
        let (list, open) = self.keys_of(without_menu);
        list.push(Keybind { keys: String::new(), action: Direction::Maximize.into() });
        let last = list.len() - 1;
        *open = Some(last);
        self.record(Slot::row(without_menu, last));
    }

    /// Keys with what they do, one per row.
    fn key_list(&mut self, ui: &mut Ui, without_menu: bool) {
        let mut remove = None;
        card(ui, |ui| {
            for i in 0..self.keys_of(without_menu).0.len() {
                if i > 0 {
                    line(ui);
                }
                ui.push_id(("key", without_menu, i), |ui| {
                    let (list, open_row) = self.keys_of(without_menu);
                    let open = *open_row == Some(i);
                    let Keybind { keys, action } = list[i].clone();
                    let shown_keys = |ui: &mut Ui| {
                        if keys.is_empty() {
                            ui.weak("Not set");
                        } else {
                            keycaps(ui, &keys);
                        }
                    };
                    if action_row(ui, open, &keys, &action, shown_keys) {
                        *open_row = if open { None } else { Some(i) };
                        self.stop_recording();
                    }
                    if open {
                        tray(ui, |ui| {
                            ui.horizontal(|ui| {
                                cell(ui, "Keys", 52.0);
                                self.recorder(ui, Slot::row(without_menu, i), &keys);
                            });
                            action_editor(ui, &mut self.keys_of(without_menu).0[i].action);
                            divider(ui);
                            if quiet_button(ui, "Remove this shortcut").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
            }
        });
        if let Some(i) = remove {
            self.stop_recording();
            let (list, open_row) = self.keys_of(without_menu);
            *open_row = None;
            list.remove(i);
        }
    }

    fn animation(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, "Animation", "How the preview, the menu and windows move.");
        card(ui, |ui| {
            row(ui, "Speed", |ui| {
                boxed(ui, Kind::Button, |ui| {
                    let now = format!("{:?}", s.animation);
                    egui::ComboBox::from_id_salt("speed")
                        .icon(combo_arrow)
                        .width(130.0)
                        .selected_text(now)
                        .show_ui(ui, |ui| {
                            for a in Animation::ALL {
                                ui.selectable_value(&mut s.animation, a, format!("{a:?}"));
                            }
                        })
                        .response
                });
            });
            line(ui);
            toggle(ui, "Glide windows into place", &mut s.glide);
            if s.glide && s.animation == Animation::Instant {
                warn(ui, "Windows still jump, because the speed is Instant.");
            }
        });
    }

    /// What happens when a window is dragged.
    fn dragging(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, "Dragging windows", "");
        card(ui, |ui| {
            toggle(ui, "Restore the original size when dragged", &mut s.restore_on_drag);
            let text = "Drag a snapped window, and it goes back to the size it had before.";
            ui.label(RichText::new(text).weak());
            line(ui);
            toggle(ui, "Snap a window by dragging it to a screen edge", &mut s.drag_to_snap);
            if s.drag_to_snap {
                ui.label(
                    RichText::new("Sides give halves, corners quarters, and the bottom thirds. The top maximizes.")
                        .weak(),
                );
            }
            let Some(mut on) = win::windows_snaps_at_edges() else { return };
            // Also shown while it is off for another reason, so that nobody has to look for it in Windows
            if !s.drag_to_snap && on {
                return;
            }
            line(ui);
            let label = if s.drag_to_snap { "Let Windows snap them too" } else { "Let Windows snap dragged windows" };
            if toggle(ui, label, &mut on) {
                s.windows_snaps_too = on && s.drag_to_snap;
                if on {
                    win::turn_on_windows_snapping();
                }
            }
            if s.drag_to_snap {
                let text = if on { "You will see both previews." } else { "Paused while LoopWin does it." };
                ui.label(RichText::new(text).weak());
            }
        });
    }

    fn stash(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(
            ui,
            "Stash",
            "Tuck a window behind a screen edge, so that only a strip of it shows. Point there to slide it out.",
        );
        card(ui, |ui| {
            let edges = [Direction::StashLeft, Direction::StashRight, Direction::StashBottom];
            for direction in edges.into_iter().chain([Direction::Unstash, Direction::UnstashAll]) {
                ui.horizontal(|ui| {
                    icons::action_in(ui, &direction.into());
                    row(ui, direction.label(), |ui| {
                        match s.keybinds.iter().find(|k| k.action.direction == direction && !k.keys.is_empty()) {
                            Some(k) => keycaps_from_right(ui, &k.keys),
                            None => _ = ui.weak("No key"),
                        }
                    });
                });
            }
            let text = "Open the menu, then press the key. The same key again shows or hides the window that is stashed \
                        there. Hold Shift with it to stash one more. You can change the keys on the Keyboard page.";
            ui.label(RichText::new(text).weak());
            line(ui);
            slider(ui, "Width of the strip", &mut s.stash_strip, DEFAULTS.stash_strip, 1.0..=60.0, " px");
            line(ui);
            slider(ui, "Border width", &mut s.stash_border, DEFAULTS.stash_border, 0.0..=10.0, " px");
            line(ui);
            toggle(ui, "Switch to the window when it slides out", &mut s.stash_focus);
            line(ui);
            toggle(ui, "Use the outer edge of all screens", &mut s.stash_outer_edge);
            line(ui);
            toggle(ui, "Bring windows back to their original place", &mut s.stash_returns_home);
            let text = "Otherwise they stay at the edge where they slide out, at the size they have.";
            ui.label(RichText::new(text).weak());
            let n = stash::count();
            if n > 0 {
                line(ui);
                let label = if n == 1 { "1 window is stashed".into() } else { format!("{n} windows are stashed") };
                let name = if n == 1 { "Bring it back" } else { "Bring them back" };
                if row(ui, &label, |ui| button(ui, name).clicked()) {
                    stash::ask_for_all_back();
                }
            }
        });
    }

    fn behavior_page(&mut self, ui: &mut Ui) {
        section(ui, "General", "");
        card(ui, |ui| {
            if toggle(ui, "Start with Windows", &mut self.starts_with_windows)
                && !startup::set_enabled(self.starts_with_windows)
            {
                self.starts_with_windows = startup::is_enabled();
            }
        });

        let s = &mut self.settings;
        section(ui, "Placing windows", "");
        card(ui, |ui| {
            toggle(ui, "Place windows on the pointer's screen", &mut s.move_to_pointer_screen);
            line(ui);
            toggle(ui, "Bring the window to the front", &mut s.focus_after_move);
            line(ui);
            toggle(ui, "Always start with the first size", &mut s.restart_cycles);
        });

        self.animation(ui);
        self.dragging(ui);

        self.stash(ui);

        let s = &mut self.settings;
        section(ui, "Spacing", "");
        card(ui, |ui| {
            slider(ui, "Between windows", &mut s.window_gap, DEFAULTS.window_gap, 0.0..=60.0, " px");
            line(ui);
            slider(ui, "At the screen edges", &mut s.screen_gap, DEFAULTS.screen_gap, 0.0..=60.0, " px");
        });

        section(ui, "Leave these apps alone", "");
        card(ui, |ui| {
            toggle(ui, "Full-screen apps, such as games", &mut s.ignore_fullscreen);
            let mut remove = None;
            for (i, app) in s.excluded_apps.iter().enumerate() {
                line(ui);
                if row(ui, app, |ui| button(ui, "Remove").clicked()) {
                    remove = Some(i);
                }
            }
            if let Some(i) = remove {
                s.excluded_apps.remove(i);
            }
            line(ui);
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
                if button(ui, "Add").clicked() {
                    add(std::mem::take(&mut self.new_app));
                }
                boxed(ui, Kind::Button, |ui| {
                    ui.menu_button("Pick an open app", |ui| {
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

    /// How to use everything, with a moving picture for each part.
    fn guide_page(&mut self, ui: &mut Ui) {
        let s = self.settings.clone();
        let accent = accent::paint(&s);
        let time = self.guide.go_on(ui);
        let key_for = |direction| {
            let found = s.keybinds.iter().find(|k| k.action.direction == direction && !k.keys.is_empty());
            found.map(|k| k.keys.as_str())
        };
        let hold = if s.hold_trigger.is_empty() { "Trigger" } else { &s.hold_trigger };
        let stash = key_for(Direction::StashLeft).unwrap_or("Stash");
        let topic = |ui: &mut Ui, topic: Topic, title: &str, text: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal_top(|ui| {
                let width = (ui.available_width() * 0.44).clamp(150.0, 270.0).round();
                guide::picture(ui, topic, time, width, accent, hold, stash);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(heading(title, 15.0));
                    text(ui);
                });
            });
        };
        let mut go_to = None;

        section(ui, "The menu", "Hold, flick, let go.");
        card(ui, |ui| {
            topic(ui, Topic::Open, "1.  Hold your trigger", &mut |ui| {
                if s.click_trigger.is_empty() {
                    ui.label("Choose a mouse button or a key to open the menu with. Then hold it over any window.");
                    if button(ui, "Choose a button").clicked() {
                        go_to = Some(Page::Trigger);
                    }
                } else {
                    ui.label(match s.click_twice {
                        true => "Point at a window. Click this twice, and hold it the second time:",
                        false => "Point at a window and hold this:",
                    });
                    keycaps(ui, &s.click_trigger);
                }
                if !s.hold_trigger.is_empty() {
                    ui.label(match s.hold_target {
                        Target::Focused => "Or hold this, for the window you are using:",
                        Target::UnderPointer => "Or hold this:",
                    });
                    keycaps(ui, &s.hold_trigger);
                }
            });
            line(ui);
            topic(ui, Topic::Choose, "2.  Flick and let go", &mut |ui| {
                ui.label(
                    "Move toward a side or a corner. Move just a little for the middle, which maximizes at first.",
                );
                ui.label("Let go, and the window glides into place.");
                if !s.click_trigger.is_empty() {
                    ui.label(RichText::new("Rather not hold it? Let go before you move, then click to place.").weak());
                }
                ui.label(RichText::new("Right-click or press Esc to change nothing.").weak());
            });
            line(ui);
            topic(ui, Topic::Sizes, "3.  Change the size", &mut |ui| {
                ui.label("Turn the wheel before you let go: a half, a third, two thirds.");
                ui.label("Picking the same side again later does the same.");
            });
            line(ui);
            topic(ui, Topic::Keys, "Or use the keys", &mut |ui| {
                ui.label("While the menu is open, press an arrow key for a side, or two for a corner.");
                for (direction, text) in
                    [(Direction::Maximize, "Maximize"), (Direction::Center, "Center"), (Direction::Undo, "Undo")]
                {
                    if let Some(keys) = key_for(direction) {
                        ui.horizontal(|ui| {
                            keycaps(ui, keys);
                            ui.label(text);
                        });
                    }
                }
            });
        });

        section(ui, "Stash", "Keep a chat, music or notes at hand, but out of the way.");
        card(ui, |ui| {
            topic(ui, Topic::Stash, "Hide a window at the edge", &mut |ui| {
                ui.label("Open the menu, then press a key:");
                for (direction, text) in [
                    (Direction::StashLeft, "Left edge"),
                    (Direction::StashRight, "Right edge"),
                    (Direction::StashBottom, "Bottom edge"),
                    (Direction::Unstash, "Bring it back"),
                    (Direction::UnstashAll, "Bring all back"),
                ] {
                    if let Some(keys) = key_for(direction) {
                        ui.horizontal(|ui| {
                            keycaps(ui, keys);
                            ui.label(text);
                        });
                    }
                }
                ui.label("Point at the strip that is left, and the window slides out. Move away, and it hides again.");
                ui.label("When you bring it back, it stays where it slides out, in front of the others.");
                ui.label(
                    "The same key again shows or hides it too. Hold Shift with the key to stash one more window there.",
                );
            });
        });

        section(ui, "More ways", "Both are off at first.");
        card(ui, |ui| {
            topic(ui, Topic::Shortcuts, "Shortcuts without the menu", &mut |ui| {
                ui.label("Place the window you are using with one press, such as Ctrl + Alt + Left.");
                if button(ui, "Set up shortcuts").clicked() {
                    go_to = Some(Page::Keys);
                }
            });
            line(ui);
            topic(ui, Topic::Drag, "Snap by dragging", &mut |ui| {
                ui.label("Drag a window to an edge of the screen and let go. Sides give halves, and corners quarters.");
                if button(ui, "Open Behavior").clicked() {
                    go_to = Some(Page::Behavior);
                }
            });
        });

        section(ui, "Good to know", "");
        card(ui, |ui| {
            for text in [
                "LoopWin runs in the background. Its icon is next to the clock: click it for the settings, \
                 right-click it to pause or quit.",
                "Hidden windows come back when you quit LoopWin.",
                "You can change what every side and key does, under Radial menu and Keyboard.",
            ] {
                ui.label(format!("•  {text}"));
            }
        });
        if let Some(page) = go_to {
            self.go_to(page);
        }
    }

    fn about_page(&mut self, ui: &mut Ui) {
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
                    ui.label("Window snapping, one flick away. Built in Rust.");
                    ui.weak(concat!("Version ", env!("CARGO_PKG_VERSION")));
                });
            });
            line(ui);
            self.updates(ui);
            line(ui);
            let name = if self.report.is_some() { "Close" } else { "Report a problem" };
            if row(ui, "Is something not working?", |ui| button(ui, name).clicked()) {
                self.set_reporting(self.report.is_none());
            }
            self.report_details(ui, false);
        });
        section(ui, "Your use", "");
        card(ui, |ui| {
            let usage = shared::usage();
            ui.horizontal(|ui| {
                ui.label(RichText::new(thousands(usage.total)).size(30.0).color(ui.visuals().strong_text_color()));
                let times = if usage.total == 1 { "time used" } else { "times used" };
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
            ui.label(RichText::new("Counted since version 0.3, and kept only on this PC.").weak());
        });
        section(ui, "Built with Rust", "");
        card(ui, |ui| {
            ui.label(
                "LoopWin is written in Rust, from the mouse and keyboard handling to the drawing of the menu and this \
                 window. It is one program file that needs nothing else installed.",
            );
            link(ui, "About Rust", "https://www.rust-lang.org");
        });
        section(ui, "Credits", "");
        card(ui, |ui| {
            ui.label("Works like Loop for macOS by Kai Azim and contributors.");
            ui.label(
                "Free software under the GNU General Public License, version 3. It comes with no warranty. \
                 This is a separate project, not made or endorsed by the authors of Loop.",
            );
            link(ui, "Loop for macOS", "https://github.com/MrKai77/Loop");
        });
        section(ui, "Privacy", "");
        card(ui, |ui| {
            ui.label(
                "LoopWin connects to the internet only to look for updates on GitHub, and to get one when you ask for \
                 it. It sends nothing about you or what you do. As with any website, GitHub sees your internet address.",
            );
            ui.label("LoopWin doesn't store or log what you type.");
            ui.label("For stashed windows, it keeps the program's name and the window's place on this PC, to bring them back.");
            ui.label(
                "For the frosted glass it takes a tiny blurred picture of the screen each time the menu opens. \
                 That picture is never saved.",
            );
        });
        section(ui, "Settings file", "");
        card(ui, |ui| {
            ui.monospace(shared::settings_path().display().to_string());
        });
    }

    fn updates(&mut self, ui: &mut Ui) {
        let state = updates::state();
        let text = match &state {
            State::Unknown => "Is there a newer version?".into(),
            State::Looking => "Looking for a newer version".into(),
            State::Newest => "You have the newest version".into(),
            State::Found(r) => format!("LoopWin {} is out", r.version),
            State::Downloading(r, _) => format!("Downloading LoopWin {}", r.version),
            State::Installing(r) => format!("Installing LoopWin {}. It restarts by itself.", r.version),
            State::Failed(_, Some(r)) => format!("LoopWin {} isn't installed yet", r.version),
            State::Failed(_, None) => "It isn't known if there is a newer version".into(),
        };
        row(ui, &text, |ui| match &state {
            State::Unknown | State::Newest | State::Failed(_, None) => {
                if button(ui, "Check now").clicked() {
                    updates::look_now();
                }
            }
            State::Found(_) | State::Failed(_, Some(_)) => {
                let name = if matches!(state, State::Found(_)) { "Update" } else { "Try again" };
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
                ui.label(RichText::new(format!("New in {}", r.version)).strong());
                ui.label(&r.notes);
            }
            link(ui, "See it on GitHub", &r.page());
        }
        line(ui);
        toggle(ui, "Look for updates automatically", &mut self.settings.check_updates);
        ui.label(
            RichText::new(
                "LoopWin asks GitHub when it starts and then once a day. It never installs anything without your click.",
            )
            .weak(),
        );
    }

    fn set_reporting(&mut self, open: bool) {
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
        let why = if about_mouse { "These details are added." } else { "These details help to find the cause." };
        ui.label(format!("{why} Reports are public, so your name, files and apps aren't in them."));
        let c = fluent::colors(ui.visuals().dark_mode);
        egui::Frame::new().fill(c.hover).corner_radius(ROUND).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&details).monospace().size(12.0));
        });
        ui.horizontal(|ui| {
            if button(ui, "Continue on GitHub").clicked() {
                win::open_link(&match about_mouse {
                    true => report::mouse_form(model.as_deref(), &details),
                    false => report::form(&details),
                });
            }
            let copied = self.copied_at.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
            if button(ui, if copied { "Copied" } else { "Copy details" }).clicked() {
                ui.ctx().copy_text(details);
                self.copied_at = Some(Instant::now());
            }
        });
        ui.label(
            RichText::new(
                "GitHub opens in your browser, with these details filled into a form. You can change them there \
                 before you submit it. You need a GitHub account.",
            )
            .weak(),
        );
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let mut page = self.page;
        for (group, pages) in PAGES {
            ui.add_space(10.0);
            ui.label(RichText::new(group).small().weak());
            for (p, name) in pages {
                if page_button(ui, *p, name, page == *p) {
                    page = *p;
                }
            }
        }
        self.go_to(page);
    }

    fn go_to(&mut self, page: Page) {
        if page != self.page {
            self.page = page;
            self.problem = None;
            self.open_row = None;
            self.open_shortcut = None;
            self.demo.focus(None);
            self.stop_recording();
            self.set_reporting(false);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let before = self.settings.clone();
        self.take_recorded();
        if let Some(page) = lock(&GO_TO).take() {
            self.go_to(page);
        }

        // Everything that is chosen takes on the color of the menu
        let start = accent::paint(&self.settings).start;
        let visuals = ui.visuals_mut();
        let accent = fluent::accent_on(visuals.dark_mode, start);
        visuals.selection.bg_fill = accent;
        visuals.hyperlink_color = accent;
        let [r, g, b, _] = accent.to_array();
        visuals.selection.stroke.color = readable_on([r, g, b]);
        ui.painter().rect_filled(ui.max_rect(), 0, ui.visuals().panel_fill);

        let wide = ui.available_width() > 900.0;
        let side = egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 8, top: 8, bottom: 8 });
        egui::Panel::left("pages")
            .exact_size(200.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(side)
            .show(ui, |ui| self.sidebar(ui));
        // The guide has its own pictures
        if wide && self.page != Page::Guide {
            let space = egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 16, top: 16, bottom: 16 });
            let width = (ui.available_width() - 480.0).clamp(290.0, 560.0);
            egui::Panel::right("demo")
                .exact_size(width)
                .resizable(false)
                .show_separator_line(false)
                .frame(space)
                .show(ui, |ui| self.demo.show(ui, &self.settings));
        }
        let body = egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 6, top: 14, bottom: 0 });
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            self.title(ui);
            egui::ScrollArea::vertical().id_salt(self.page as u8).auto_shrink(false).show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 14.0).min(700.0));
                match self.page {
                    Page::Colors => self.colors_page(ui),
                    Page::Menu => self.menu_page(ui),
                    Page::Preview => self.preview_page(ui),
                    Page::Trigger => self.trigger_page(ui),
                    Page::Keys => self.keys_page(ui),
                    Page::Behavior => self.behavior_page(ui),
                    Page::Guide => self.guide_page(ui),
                    Page::About => self.about_page(ui),
                }
                ui.add_space(20.0);
            });
        });

        if self.settings != before {
            accent::refresh(&self.settings);
            shared::apply_settings(self.settings.clone());
            self.changed_at = Some(Instant::now());
        }
        const SAVE_AFTER: Duration = Duration::from_millis(500);
        if let Some(at) = self.changed_at {
            if at.elapsed() >= SAVE_AFTER {
                shared::save_settings();
                self.changed_at = None;
            } else {
                ui.ctx().request_repaint_after(SAVE_AFTER - at.elapsed());
            }
        }
        // What is known about the mouse changes on its own
        if self.page == Page::Trigger || self.report.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
}

fn taken(keys: &str) -> String {
    format!("{keys} already opens the menu in the other way. Clear it there first.")
}

fn section(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(12.0);
    ui.label(heading(title, 14.0));
    if !text.is_empty() {
        ui.add_space(-4.0);
        ui.label(RichText::new(text).weak());
    }
}

/// Where the cards of a group end, noted by [`line`].
#[derive(Clone, Default)]
struct Breaks(Vec<f32>);

/// A group of cards as wide as the page. Every [`line`] starts another card.
fn card(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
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
const GAP: f32 = 4.0;

fn link(ui: &mut Ui, text: &str, url: &str) {
    if ui.link(text).on_hover_text(url).clicked() {
        win::open_link(url);
    }
}

fn button(ui: &mut Ui, text: &str) -> egui::Response {
    boxed(ui, Kind::Button, |ui| ui.button(text))
}

/// Starts the next card of a group.
fn line(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), egui::Sense::hover());
    ui.data_mut(|d| d.get_temp_mut_or_default::<Breaks>(egui::Id::NULL).0.push(area.center().y));
}

/// A thin line across a card.
fn divider(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    let color = fluent::colors(ui.visuals().dark_mode).card_edge;
    ui.painter().rect_filled(area.expand2(vec2(15.0, 0.0)), 0, color);
}

/// Text on the left and something to change on the right.
fn row<R>(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control).inner
    })
    .inner
}

fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> bool {
    row(ui, label, |ui| {
        let (area, response) = ui.allocate_exact_size(vec2(40.0, 20.0), egui::Sense::click());
        if response.clicked() {
            *on = !*on;
        }
        let on = *on;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, label));
        let t = ui.ctx().animate_bool_responsive(response.id, on);
        let c = fluent::colors(ui.visuals().dark_mode);
        let off = 1.0 - t;
        let edge = egui::Stroke::new(1.0, c.edge_strong.gamma_multiply(off));
        ui.painter().rect(area, 10, c.hover.gamma_multiply(off), edge, egui::StrokeKind::Inside);
        ui.painter().rect_filled(area, 10, ui.visuals().selection.bg_fill.gamma_multiply(t));
        // The knob grows under the pointer, and gets wider when pressed
        let hover = ui.ctx().animate_bool(response.id.with("hover"), response.hovered());
        let press = ui.ctx().animate_bool(response.id.with("press"), response.is_pointer_button_down_on());
        let size = vec2(12.0 + 2.0 * hover + 3.0 * press, 12.0 + 2.0 * hover);
        let x = egui::lerp(area.left() + 10.0 + 1.5 * press..=area.right() - 10.0 - 1.5 * press, t);
        let knob = egui::Rect::from_center_size(egui::pos2(x, area.center().y), size);
        let color = c.quiet_text.lerp_to_gamma(ui.visuals().selection.stroke.color, t);
        ui.painter().rect_filled(knob, size.y / 2.0, color);
        if response.has_focus() {
            focus_ring(ui, area.expand(4.0));
        }
        ui.add_space(4.0);
        ui.label(if on { "On" } else { "Off" });
        response.clicked()
    })
}

fn page_button(ui: &mut Ui, page: Page, name: &str, selected: bool) -> bool {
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

/// A color source to pick, with its two colors blended from corner to corner.
fn color_tile(ui: &mut Ui, width: f32, name: &str, colors: Paint, selected: bool) -> egui::Response {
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
fn swatch(ui: &mut Ui, width: f32, name: &str, colors: Paint, selected: bool) -> egui::Response {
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

fn thousands(n: u64) -> String {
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

fn readable_on([r, g, b]: [u8; 3]) -> Color32 {
    let light = r as f32 * 0.3 + g as f32 * 0.59 + b as f32 * 0.11;
    if light > 150.0 { Color32::from_gray(20) } else { Color32::WHITE }
}

/// Draws keys as small flat boxes.
fn keycaps(ui: &mut Ui, keys: &str) {
    let color = ui.visuals().text_color();
    for key in keys.split(" + ") {
        let font = egui::FontId::proportional(13.0);
        let text = ui.painter().layout_no_wrap(key.to_owned(), font, color);
        let size = vec2((text.size().x + 16.0).max(28.0), 28.0);
        let (area, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, key));
        ui.painter().add(fluent::control(ui, area, Kind::Key, 0.0, 0.0, false));
        ui.painter().galley(area.center() - text.size() / 2.0, text, color);
    }
}

/// The same in a place that is filled from the right.
fn keycaps_from_right(ui: &mut Ui, keys: &str) {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let parts = keys.split(" + ").count() as f32;
        ui.add_space((ui.available_width() - parts * 36.0).max(0.0));
        keycaps(ui, keys);
    });
}

/// Marks the chosen color with an edge and a check mark.
fn chosen(ui: &Ui, area: egui::Rect, response: &egui::Response, selected: bool, colors: Paint) {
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

fn combo_arrow(ui: &Ui, area: egui::Rect, _: &egui::style::WidgetVisuals, _: bool) {
    fluent::chevron(ui.painter(), area.center(), 1.0, ui.visuals().weak_text_color());
}

fn warn(ui: &mut Ui, text: &str) {
    let color = if ui.visuals().dark_mode { Color32::from_rgb(255, 190, 90) } else { Color32::from_rgb(138, 66, 0) };
    ui.label(RichText::new(text).color(color));
}

fn cell(ui: &mut Ui, text: &str, width: f32) {
    ui.allocate_ui_with_layout(egui::vec2(width, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}

fn slider<N: egui::emath::Numeric>(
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
        let reset = *value != default && back_arrow(ui, &format!("Back to {:.0}{unit}", default.to_f64()));
        if reset {
            *value = default;
        }
        moved || typed || reset
    })
}

fn slide<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, value: &mut N, range: std::ops::RangeInclusive<N>) -> bool {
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

fn target_picker(ui: &mut Ui, id: &str, target: &mut Target) {
    let name = |t| match t {
        Target::UnderPointer => "The window under the pointer",
        Target::Focused => "The window in use",
    };
    row(ui, "Moves", |ui| {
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
}

/// Says what a person should know about the trigger they picked.
fn trigger_notes(ui: &mut Ui, keys: &str, recording: bool) {
    let chord = Chord::parse(keys);
    let status = hid::status();
    if recording {
        let mice = match status.mice.len() {
            _ if !status.ready => "Looking for Logitech mice...",
            0 => "No Logitech mouse with extra buttons found. All buttons that Windows sees still work.",
            _ => "Logitech mouse found. Its hidden buttons can be recorded too.",
        };
        ui.label(RichText::new(mice).weak());
        return;
    }
    if chord.keys().any(|k| k.logitech_control().is_some()) {
        if status.shared {
            warn(
                ui,
                "Another app also uses this button, so both will react. \
                 Set the button to do nothing in Mouser or Logi Options+.",
            );
        } else if status.ready && status.mice.is_empty() {
            warn(ui, "The mouse isn't connected, or it is asleep. Move it to wake it up.");
        }
    }
}

/// Settings for how a trigger has to be pressed.
fn press_options(ui: &mut Ui, keys: &str, twice: &mut bool, keeps_job: &mut bool, wait_ms: &mut u64) {
    if keys.is_empty() {
        return;
    }
    let chord = Chord::parse(keys);
    let is_button = chord.keys().any(|k| k.is_mouse_button() || k.logitech_control().is_some());
    line(ui);
    toggle(ui, if is_button { "Needs a double click" } else { "Needs two quick presses" }, twice);
    if !chord.has_mouse_button() {
        return;
    }
    line(ui);
    toggle(ui, "Keep the button's normal job", keeps_job);
    let text = match (*keeps_job, *twice) {
        (false, _) => "This button stops doing its normal job in other apps.",
        (_, true) => "A single click does what it always did, such as closing a browser tab, after a short pause.",
        _ => "A quick click does what it always did, such as closing a browser tab.",
    };
    ui.label(RichText::new(text).weak());
    if *keeps_job && !*twice {
        line(ui);
        slider(ui, "Hold this long to open the menu", wait_ms, DEFAULTS.button_hold_ms, 50..=600, " ms");
        ui.label(RichText::new("Moving toward a side opens it right away.").weak());
    }
}

/// How a report describes a trigger.
fn trigger_text(keys: &str, twice: bool, keeps_job: bool) -> String {
    let mut text = keys.to_owned();
    if !keys.is_empty() && twice {
        text.push_str(", double click");
    }
    if Chord::parse(keys).has_mouse_button() && keeps_job {
        text.push_str(", keeps its normal job");
    }
    text
}

/// One line that sums up an action, with something on the left to tell it by. Returns whether it was clicked.
fn action_row(ui: &mut Ui, open: bool, name: &str, action: &Action, left: impl FnOnce(&mut Ui)) -> bool {
    const LEFT: f32 = 126.0;
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::click());
    let is_cycle = action.direction == Direction::Cycle;
    let text = if is_cycle { format!("{} sizes in turn", action.steps.len()) } else { action.label() };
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
fn tray(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    divider(ui);
    contents(ui);
}

/// A button that stays in the background until it is pointed at.
fn quiet_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text)).frame_when_inactive(false))
}

const BACK_ARROW: f32 = 24.0;

/// A small round arrow that takes one setting back to its default.
fn back_arrow(ui: &mut Ui, name: &str) -> bool {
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
fn cross(ui: &mut Ui, name: &str) -> bool {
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
fn action_picker(ui: &mut Ui, action: &mut Action) {
    boxed(ui, Kind::Button, |ui| {
        ui.menu_button(action.label(), |ui| {
            let mut picked = None;
            for (group, directions) in GROUPS {
                ui.menu_button(*group, |ui| {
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

fn custom_size(ui: &mut Ui, size: &mut CustomSize) {
    boxed(ui, Kind::Field, |ui| {
        ui.add(egui::DragValue::new(&mut size.width).range(5.0..=100.0).max_decimals(0).suffix("% wide"))
    });
    boxed(ui, Kind::Field, |ui| {
        ui.add(egui::DragValue::new(&mut size.height).range(5.0..=100.0).max_decimals(0).suffix("% high"))
    });
    let name = Anchor::ALL.iter().find(|(a, _)| *a == size.anchor).map_or("", |(_, n)| n);
    boxed(ui, Kind::Button, |ui| {
        egui::ComboBox::from_id_salt("anchor")
            .icon(combo_arrow)
            .width(110.0)
            .selected_text(name)
            .show_ui(ui, |ui| {
                for (a, n) in Anchor::ALL {
                    ui.selectable_value(&mut size.anchor, a, n);
                }
            })
            .response
    });
}

/// Changes an action, or the steps of a cycle.
fn action_editor(ui: &mut Ui, action: &mut Action) {
    let is_cycle = action.direction == Direction::Cycle;
    let steps = if is_cycle { &mut action.steps } else { std::slice::from_mut(&mut *action) };
    let many = steps.len() > 1;
    let mut remove = None;
    for (i, step) in steps.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                let name = if is_cycle { format!("Step {}", i + 1) } else { "Action".into() };
                cell(ui, &name, 52.0);
                icons::action_in(ui, step);
                action_picker(ui, step);
                if many {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if cross(ui, "Remove this step") {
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
    let hint = if is_cycle { "+  Add a step" } else { "+  Add a step for when you repeat it" };
    if quiet_button(ui, hint).clicked() {
        if !is_cycle {
            let first = action.clone();
            *action = Action { steps: vec![first], ..Direction::Cycle.into() };
        }
        action.steps.push(Direction::Maximize.into());
    }
}
