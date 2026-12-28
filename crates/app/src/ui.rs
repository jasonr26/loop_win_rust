//! The settings window. Every change works at once, and is saved shortly after.

use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Ui, ViewportCommand, vec2};
use loopwin_core::action::{Action, Anchor, CustomSize, Direction, GROUPS};
use loopwin_core::input::RecordWhat;
use loopwin_core::keys::{Chord, Key};
use loopwin_core::settings::{
    AccentSource, Animation, Keybind, SLOTS, Settings, Target, default_keybinds, default_menu_actions,
};
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::demo::Demo;
use crate::glass::{self, Kind, on_glass};
use crate::paint::Paint;
use crate::shared::{self, lock};
use crate::{accent, hid, hooks, icons, startup, win};

static OPEN: Mutex<Option<egui::Context>> = Mutex::new(None);
static RECORDED: Mutex<Option<Option<Chord>>> = Mutex::new(None);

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

fn style(ctx: &egui::Context) {
    let fonts = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"));
    if let Some(bytes) = fonts.and_then(|f| std::fs::read(f.join("segoeui.ttf")).ok()) {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("segoe".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "segoe".into());
        ctx.set_fonts(fonts);
    }
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        // Fades to a flat color, and there is none behind the glass
        s.spacing.scroll.fade.strength = 0.0;
        s.spacing.interact_size.y = 26.0;
        s.interaction.selectable_labels = false;
        let dark = s.visuals.dark_mode;
        let text = if dark { 225 } else { 35 };
        s.visuals.weak_text_color = Some(if dark { Color32::from_gray(172) } else { Color32::from_gray(82) });
        s.visuals.menu_corner_radius = egui::CornerRadius::same(12);
        let (fill, edge) = if dark {
            (Color32::from_rgba_unmultiplied(44, 45, 54, 246), Color32::from_white_alpha(38))
        } else {
            (Color32::from_rgba_unmultiplied(250, 251, 254, 246), Color32::from_black_alpha(24))
        };
        s.visuals.window_fill = fill;
        s.visuals.window_stroke = egui::Stroke::new(1.0, edge);
        let w = &mut s.visuals.widgets;
        w.noninteractive.fg_stroke.color = Color32::from_gray(text);
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = egui::CornerRadius::same(9);
        }
        for (text, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 21.0),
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
    About,
}

const PAGES: [(&str, &[(Page, &str)]); 3] = [
    ("Look", &[(Page::Colors, "Colors"), (Page::Menu, "Radial menu"), (Page::Preview, "Preview")]),
    ("Settings", &[(Page::Trigger, "Trigger"), (Page::Keys, "Keyboard"), (Page::Behavior, "Behavior")]),
    ("LoopWin", &[(Page::About, "About")]),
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
}

struct App {
    page: Page,
    settings: Settings,
    recording: Option<Slot>,
    /// When the last unsaved change was made.
    changed_at: Option<Instant>,
    starts_with_windows: bool,
    new_app: String,
    problem: Option<String>,
    /// The row that is open for changes on the pages with actions.
    open_row: Option<usize>,
    icon: Option<egui::TextureHandle>,
    demo: Demo,
}

impl App {
    fn new() -> Self {
        lock(&RECORDED).take();
        // Its colors are shown even when others are in use
        accent::look_at_wallpaper();
        Self {
            page: Page::Trigger,
            settings: (*shared::settings()).clone(),
            recording: None,
            changed_at: None,
            starts_with_windows: startup::is_enabled(),
            new_app: String::new(),
            problem: None,
            open_row: None,
            icon: None,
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
        }
    }

    fn record(&mut self, slot: Slot) {
        self.problem = None;
        self.recording = Some(slot);
        let keybind = matches!(slot, Slot::Keybind(_));
        hooks::start_recording(if keybind { RecordWhat::Keybind } else { RecordWhat::Trigger });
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
                let hint = match slot {
                    Slot::Keybind(_) => "Press the keys now",
                    _ => "Press the mouse button or keys now",
                };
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
            if !keys.is_empty() && !matches!(slot, Slot::Keybind(_)) && button(ui, "Clear").clicked() {
                cleared = true;
            }
        });
        cleared
    }

    fn trigger_page(&mut self, ui: &mut Ui) {
        section(ui, "Open with one click", "Click once, move toward a side, then click to place the window.");
        card(ui, |ui| {
            let keys = self.settings.click_trigger.clone();
            if self.recorder(ui, Slot::Click, &keys) {
                self.settings.click_trigger.clear();
            }
            trigger_notes(ui, &keys, self.recording == Some(Slot::Click));
            line(ui);
            target_picker(ui, "click target", &mut self.settings.click_target);
        });

        section(
            ui,
            "Open while holding",
            "Hold it and move the mouse or press an arrow key. Let go to place the window.",
        );
        card(ui, |ui| {
            let keys = self.settings.hold_trigger.clone();
            if self.recorder(ui, Slot::Hold, &keys) {
                self.settings.hold_trigger.clear();
            }
            trigger_notes(ui, &keys, self.recording == Some(Slot::Hold));
            line(ui);
            target_picker(ui, "hold target", &mut self.settings.hold_target);
            line(ui);
            slider(ui, "Wait before showing", &mut self.settings.hold_menu_delay_ms, 0..=600, " ms");
        });

        if let Some(problem) = &self.problem {
            ui.add_space(6.0);
            warn(ui, problem);
        }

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
                "Press and drag toward a side in one go, and let go to place the window.",
            ] {
                ui.label(format!("•  {text}"));
            }
        });
    }

    fn menu_page(&mut self, ui: &mut Ui) {
        section(ui, "Shape", "");
        card(ui, |ui| {
            let s = &mut self.settings;
            toggle(ui, "Show the radial menu", &mut s.show_menu);
            if s.show_menu {
                line(ui);
                slider(ui, "Thickness", &mut s.menu_thickness, 8.0..=35.0, "");
                line(ui);
                slider(ui, "Roundness", &mut s.menu_corner_radius, 5.0..=50.0, "");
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
        if button(ui, "Restore default actions").clicked() {
            self.open_row = None;
            self.settings.menu_actions = default_menu_actions();
        }
    }

    fn preview_page(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, "Shape", "");
        card(ui, |ui| {
            toggle(ui, "Show where the window will go", &mut s.show_preview);
            if s.show_preview {
                line(ui);
                slider(ui, "Padding", &mut s.preview_padding, 0.0..=30.0, " px");
                line(ui);
                slider(ui, "Corner radius", &mut s.preview_corner_radius, 0.0..=30.0, " px");
                line(ui);
                slider(ui, "Border", &mut s.preview_border, 0.0..=10.0, " px");
                line(ui);
                let mut percent = (s.preview_fill * 100.0).round();
                if slider(ui, "Color strength", &mut percent, 0.0..=100.0, "%") {
                    s.preview_fill = percent / 100.0;
                }
            }
        });

        section(ui, "Animation", "How the preview and the menu move.");
        card(ui, |ui| {
            segments(ui, &Animation::ALL.map(|a| (a, format!("{a:?}"))), &mut s.animation);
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
        section(ui, "Shortcuts", "Keys that work while the menu is open. Click a row to change it.");
        let mut remove = None;
        card(ui, |ui| {
            for i in 0..self.settings.keybinds.len() {
                if i > 0 {
                    line(ui);
                }
                ui.push_id(("key", i), |ui| {
                    let open = self.open_row == Some(i);
                    let Keybind { keys, action } = self.settings.keybinds[i].clone();
                    let shown_keys = |ui: &mut Ui| {
                        if keys.is_empty() {
                            ui.weak("Not set");
                        } else {
                            keycaps(ui, &keys);
                        }
                    };
                    if action_row(ui, open, &keys, &action, shown_keys) {
                        self.stop_recording();
                        self.open_row = if open { None } else { Some(i) };
                    }
                    if open {
                        tray(ui, |ui| {
                            ui.horizontal(|ui| {
                                cell(ui, "Keys", 52.0);
                                self.recorder(ui, Slot::Keybind(i), &keys);
                            });
                            action_editor(ui, &mut self.settings.keybinds[i].action);
                            line(ui);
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
            self.open_row = None;
            self.settings.keybinds.remove(i);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, "Add a shortcut").clicked() {
                self.settings.keybinds.push(Keybind { keys: String::new(), action: Direction::Maximize.into() });
                self.open_row = Some(self.settings.keybinds.len() - 1);
                self.record(Slot::Keybind(self.settings.keybinds.len() - 1));
            }
            if button(ui, "Restore defaults").clicked() {
                self.stop_recording();
                self.open_row = None;
                self.settings.keybinds = default_keybinds();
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
            let s = &mut self.settings;
            for (text, value) in [
                ("Place windows on the pointer's screen", &mut s.move_to_pointer_screen),
                ("Bring the window to the front", &mut s.focus_after_move),
                ("Always start cycles at the first size", &mut s.restart_cycles),
                ("Hold Shift to go through cycles backwards", &mut s.shift_reverses_cycles),
            ] {
                line(ui);
                toggle(ui, text, value);
            }
        });

        let s = &mut self.settings;
        section(ui, "Spacing", "");
        card(ui, |ui| {
            slider(ui, "Between windows", &mut s.window_gap, 0.0..=60.0, " px");
            line(ui);
            slider(ui, "At the screen edges", &mut s.screen_gap, 0.0..=60.0, " px");
            line(ui);
            slider(ui, "Step to move or resize", &mut s.step_size, 5.0..=200.0, " px");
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
                on_glass(ui, |ui| {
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
                on_glass(ui, |ui| {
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
                    ui.add_space(12.0);
                    ui.heading("LoopWin");
                    ui.weak(concat!("Version ", env!("CARGO_PKG_VERSION")));
                });
            });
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
        section(ui, "Credits", "");
        card(ui, |ui| {
            ui.label("Works like Loop for macOS by Kai Azim and contributors.");
            ui.label(
                "Free software under the GNU General Public License, version 3. It comes with no warranty. \
                 This is a separate project, not made or endorsed by the authors of Loop.",
            );
            ui.hyperlink_to("Loop for macOS", "https://github.com/MrKai77/Loop");
        });
        section(ui, "Privacy", "");
        card(ui, |ui| {
            ui.label("LoopWin never connects to the internet, and doesn't store or log what you type.");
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
        if page != self.page {
            self.page = page;
            self.problem = None;
            self.open_row = None;
            self.demo.focus(None);
            self.stop_recording();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let before = self.settings.clone();
        self.take_recorded();

        // Everything that is chosen takes on the color of the menu
        let start = accent::paint(&self.settings).start;
        let [r, g, b] = start;
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = Color32::from_rgb(r, g, b);
        visuals.selection.stroke.color = readable_on(start);

        glass::Scene::new(ui.max_rect(), accent::paint(&self.settings), ui.visuals().dark_mode).paint(ui);

        let wide = ui.available_width() > 860.0;
        // The sidebar floats above the light
        let side = egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 10, top: 14, bottom: 14 });
        egui::Panel::left("pages").exact_size(196.0).resizable(false).show_separator_line(false).frame(side).show(
            ui,
            |ui| {
                let area = ui.max_rect().expand2(vec2(10.0, 4.0));
                ui.painter().add(glass::pane(ui, area, 18.0, Kind::Panel, None, 1.0));
                self.sidebar(ui);
            },
        );
        if wide {
            let space = egui::Frame::new().inner_margin(10);
            let width = (ui.available_width() - 440.0).clamp(290.0, 560.0);
            egui::Panel::right("demo")
                .exact_size(width)
                .resizable(false)
                .show_separator_line(false)
                .frame(space)
                .show(ui, |ui| self.demo.show(ui, &self.settings));
        }
        let body = egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 6, top: 14, bottom: 0 });
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            let name = PAGES.iter().flat_map(|(_, pages)| *pages).find(|(p, _)| *p == self.page).map_or("", |p| p.1);
            ui.horizontal(|ui| {
                let (area, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
                icons::page(ui.painter(), area, self.page);
                ui.heading(name);
            });
            egui::ScrollArea::vertical().id_salt(self.page as u8).auto_shrink(false).show(ui, |ui| {
                // Room for the shadows of the cards
                let width = (ui.available_width() - 14.0).min(620.0);
                ui.set_max_width(width + 4.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                match self.page {
                    Page::Colors => self.colors_page(ui),
                    Page::Menu => self.menu_page(ui),
                    Page::Preview => self.preview_page(ui),
                    Page::Trigger => self.trigger_page(ui),
                    Page::Keys => self.keys_page(ui),
                    Page::Behavior => self.behavior_page(ui),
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
        if self.page == Page::Trigger {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
}

fn taken(keys: &str) -> String {
    format!("{keys} already opens the menu in the other way. Clear it there first.")
}

fn section(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).strong().size(15.0));
    if !text.is_empty() {
        ui.add_space(-4.0);
        ui.label(RichText::new(text).weak());
    }
}

/// A pane of glass as wide as the page.
fn card(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    let behind = ui.painter().add(egui::Shape::Noop);
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        contents(ui);
    });
    ui.painter().set(behind, glass::pane(ui, frame.response.rect, 16.0, Kind::Panel, None, 1.0));
}

fn button(ui: &mut Ui, text: &str) -> egui::Response {
    on_glass(ui, |ui| ui.button(text))
}

fn line(ui: &mut Ui) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(area, 0, ui.visuals().text_color().gamma_multiply(0.10));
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
        let (area, response) = ui.allocate_exact_size(vec2(48.0, 24.0), egui::Sense::click());
        if response.clicked() {
            *on = !*on;
        }
        let on = *on;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, label));
        let t = ui.ctx().animate_bool_responsive(response.id, on);
        groove(ui, area, 1.0 - t);
        ui.painter().rect_filled(area, 12, ui.visuals().selection.bg_fill.gamma_multiply(t));
        // The knob clears up while it slides or is held
        let held = ui.ctx().animate_bool(response.id.with("held"), response.is_pointer_button_down_on());
        let clear = held.max(1.0 - (2.0 * t - 1.0).abs());
        let x = egui::lerp(area.left() + 16.5..=area.right() - 16.5, t);
        knob(ui, egui::pos2(x, area.center().y), vec2(29.0, 20.0) + vec2(5.0, 4.0) * held, clear);
        if response.has_focus() {
            focus_ring(ui, area.expand(2.5), 14);
        }
        response.clicked()
    })
}

/// The empty part of a toggle or a slider, pressed into the glass.
fn groove(ui: &Ui, area: egui::Rect, presence: f32) {
    let ink = ui.visuals().text_color();
    ui.painter().rect_filled(area, area.height() / 2.0, ink.gamma_multiply(0.15 * presence));
}

/// What slides in a toggle or a slider: white at rest, and clear while it is held.
fn knob(ui: &Ui, center: egui::Pos2, size: egui::Vec2, clear: f32) {
    let area = egui::Rect::from_center_size(center, size);
    let radius = size.y / 2.0;
    ui.painter().add(glass::pane(ui, area, radius, Kind::Lens, None, clear));
    ui.painter().add(glass::pane(ui, area, radius, Kind::Knob, None, 1.0 - clear));
}

/// A few choices next to each other, with glass on the current one.
fn segments<T: PartialEq + Copy>(ui: &mut Ui, choices: &[(T, String)], current: &mut T) {
    let (whole, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::hover());
    groove(ui, whole, 0.55);
    let inside = whole.shrink(3.0);
    let width = inside.width() / choices.len() as f32;
    let part = |i: f32| egui::Rect::from_min_size(inside.min + vec2(width * i, 0.0), vec2(width, inside.height()));
    let mut parts = Vec::new();
    for (i, (value, name)) in choices.iter().enumerate() {
        let clicks = ui.interact(part(i as f32), response.id.with(i), egui::Sense::click());
        if clicks.clicked() {
            *current = *value;
        }
        parts.push((clicks, name, *value));
    }
    let chosen = parts.iter().position(|(_, _, v)| v == current).unwrap_or(0);
    let at = ui.ctx().animate_value_with_time(response.id, chosen as f32, 0.16);
    ui.painter().add(glass::pane(ui, part(at), inside.height() / 2.0, Kind::Control, None, 1.0));
    for (i, (clicks, name, _)) in parts.into_iter().enumerate() {
        clicks.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == chosen, name));
        if clicks.has_focus() {
            focus_ring(ui, clicks.rect, 13);
        }
        let strong = i == chosen || clicks.hovered();
        let color = if strong { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().text(clicks.rect.center(), egui::Align2::CENTER_CENTER, name, font, color);
    }
}

fn focus_ring(ui: &Ui, area: egui::Rect, radius: u8) {
    let pen = egui::Stroke::new(1.5, ui.visuals().text_color());
    ui.painter().rect_stroke(area, radius, pen, egui::StrokeKind::Inside);
}

fn page_button(ui: &mut Ui, page: Page, name: &str, selected: bool) -> bool {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    if selected {
        ui.painter().add(glass::pane(ui, area, 17.0, Kind::Control, None, 1.0));
    } else {
        ui.painter().rect_filled(area, 17, ui.visuals().text_color().gamma_multiply(0.06 * hover));
    }
    if response.has_focus() {
        focus_ring(ui, area, 17);
    }
    let icon = egui::Rect::from_center_size(egui::pos2(area.left() + 19.0, area.center().y), vec2(23.0, 23.0));
    icons::page(ui.painter(), icon, page);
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
    glass::blend(ui.painter(), swatch.shrink(4.0), 11.0, colors);
    if selected || response.hovered() {
        let pen = if selected {
            egui::Stroke::new(2.5, ui.visuals().selection.bg_fill)
        } else {
            egui::Stroke::new(1.0, ui.visuals().text_color().gamma_multiply(0.4))
        };
        ui.painter().rect_stroke(swatch.shrink(1.0), 14, pen, egui::StrokeKind::Middle);
    }
    if response.has_focus() {
        focus_ring(ui, area, 8);
    }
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
    let radius = 15.0 + 1.5 * ui.ctx().animate_bool(response.id, response.hovered());
    let bead = egui::Rect::from_center_size(center, egui::Vec2::splat(2.0 * radius));
    glass::blend(ui.painter(), bead, radius, colors);
    if selected {
        ui.painter().circle_stroke(center, radius + 3.0, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill));
        let check = [vec2(-5.0, 0.5), vec2(-1.5, 4.0), vec2(5.5, -4.0)].map(|v| center + v).to_vec();
        let ink = readable_on(colors.at(0.5).map(|c| c as u8));
        ui.painter().add(egui::Shape::line(check, egui::Stroke::new(2.2, ink)));
    }
    if response.has_focus() {
        focus_ring(ui, area.shrink(1.0), 8);
    }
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

/// Draws keys as small flat pieces of glass.
fn keycaps(ui: &mut Ui, keys: &str) {
    let color = ui.visuals().strong_text_color();
    for key in keys.split(" + ") {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let text = ui.painter().layout_no_wrap(key.to_owned(), font, color);
        let size = vec2((text.size().x + 18.0).max(28.0), 26.0);
        let (area, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, key));
        ui.painter().add(glass::pane(ui, area, 8.0, Kind::Control, None, 1.0));
        ui.painter().galley(area.center() - text.size() / 2.0, text, color);
    }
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
    range: std::ops::RangeInclusive<N>,
    unit: &str,
) -> bool {
    row(ui, label, |ui| {
        // From right to left: the number, then the slider
        let number = egui::DragValue::new(value).range(range.clone()).suffix(unit).max_decimals(0);
        let typed = on_glass(ui, |ui| ui.add_sized([64.0, 26.0], number)).changed();
        ui.add_space(6.0);
        slide(ui, label, value, range) || typed
    })
}

fn slide<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, value: &mut N, range: std::ops::RangeInclusive<N>) -> bool {
    const KNOB: egui::Vec2 = vec2(26.0, 18.0);
    let (area, mut response) = ui.allocate_exact_size(vec2(150.0, 26.0), egui::Sense::click_and_drag());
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

    let held = ui.ctx().animate_bool(response.id, response.is_pointer_button_down_on());
    let x = way.left() + way.width() * ((now - low) / (high - low)) as f32;
    let accent = ui.visuals().selection.bg_fill;
    let track =
        |height: f32| area.with_min_y(area.center().y - height / 2.0).with_max_y(area.center().y + height / 2.0);
    let thin = track(6.0);
    groove(ui, thin, 1.0);
    ui.painter().rect_filled(thin.with_max_x(x.max(thin.left() + 6.0)), 3, accent);
    let size = KNOB + vec2(10.0, 7.0) * held;
    let center = egui::pos2(x, area.center().y);
    if held > 0.0 {
        // Seen through the knob, the track is larger
        let lens = egui::Rect::from_center_size(center, size - vec2(6.0, 0.0));
        let near = track(6.0 + 5.0 * held).intersect(lens);
        groove(ui, near, held);
        ui.painter().rect_filled(near.with_max_x(x), 4, accent.gamma_multiply(held));
    }
    knob(ui, center, size, held);
    if response.has_focus() {
        focus_ring(ui, egui::Rect::from_center_size(center, size).expand(3.0), 12);
    }
    changed
}

fn target_picker(ui: &mut Ui, id: &str, target: &mut Target) {
    let name = |t| match t {
        Target::UnderPointer => "The window under the pointer",
        Target::Focused => "The window in use",
    };
    row(ui, "Moves", |ui| {
        on_glass(ui, |ui| {
            egui::ComboBox::from_id_salt(id)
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
        let mice = match status.mice {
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
        } else if status.ready && status.mice == 0 {
            warn(ui, "The mouse isn't connected, or it is asleep. Move it to wake it up.");
        }
    }
    if chord.keys().any(|k| matches!(k, Key::BACK_BUTTON | Key::FORWARD_BUTTON | Key::MIDDLE_BUTTON)) {
        ui.label(RichText::new("This button stops doing its normal job in other apps.").weak());
    }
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
    ui.painter().rect_filled(area.expand2(vec2(6.0, 2.0)), 7, ink.gamma_multiply(0.05 * hover));
    if response.has_focus() {
        focus_ring(ui, area.expand2(vec2(6.0, 2.0)), 7);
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
    let arrow = [vec2(-4.0, -2.0 * turn), vec2(0.0, 2.0 * turn), vec2(4.0, -2.0 * turn)].map(|v| c + v).to_vec();
    ui.painter().add(egui::Shape::line(arrow, egui::Stroke::new(1.6, ink.gamma_multiply(0.6))));
    response.clicked()
}

/// The part below an open row.
fn tray(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Color32::from_black_alpha(if ui.visuals().dark_mode { 60 } else { 9 }))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui);
        });
}

/// A button that stays in the background until it is pointed at.
fn quiet_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text)).frame_when_inactive(false))
}

/// A small cross to take something out of a list.
fn cross(ui: &mut Ui, name: &str) -> bool {
    let (area, response) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let ink = ui.visuals().text_color();
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter().rect_filled(area, 6, ink.gamma_multiply(0.10 * hover));
    if response.has_focus() {
        focus_ring(ui, area, 6);
    }
    let (c, pen) = (area.center(), egui::Stroke::new(1.5, ink.gamma_multiply(0.55 + 0.45 * hover)));
    ui.painter().line_segment([c - vec2(3.5, 3.5), c + vec2(3.5, 3.5)], pen);
    ui.painter().line_segment([c - vec2(3.5, -3.5), c + vec2(3.5, -3.5)], pen);
    response.on_hover_text(name).clicked()
}

/// Lets a person pick an action from grouped menus.
fn action_picker(ui: &mut Ui, action: &mut Action) {
    on_glass(ui, |ui| {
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
    on_glass(ui, |ui| {
        ui.add(egui::DragValue::new(&mut size.width).range(5.0..=100.0).max_decimals(0).suffix("% wide"))
    });
    on_glass(ui, |ui| {
        ui.add(egui::DragValue::new(&mut size.height).range(5.0..=100.0).max_decimals(0).suffix("% high"))
    });
    let name = Anchor::ALL.iter().find(|(a, _)| *a == size.anchor).map_or("", |(_, n)| n);
    on_glass(ui, |ui| {
        egui::ComboBox::from_id_salt("anchor")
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
