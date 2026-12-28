//! The settings window. Every change works at once, and is saved shortly after.

use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Ui, ViewportCommand};
use loopwin_core::action::{Action, Anchor, CustomSize, Direction, GROUPS};
use loopwin_core::input::RecordWhat;
use loopwin_core::keys::{Chord, Key};
use loopwin_core::settings::{Animation, Keybind, SLOTS, Settings, Target, default_keybinds, default_menu_actions};
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::shared::{self, lock};
use crate::{hid, hooks, startup, win};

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

fn run() {
    let icon = egui::IconData { rgba: ICON.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LoopWin settings")
            .with_inner_size([820.0, 620.0])
            .with_min_inner_size([640.0, 420.0])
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

const ICON: &[u8; 64 * 64 * 4] = include_bytes!("../icon.rgba");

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
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.slider_width = 180.0;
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
enum Page {
    Trigger,
    Menu,
    Keys,
    Behavior,
    Look,
    About,
}

const PAGES: [(Page, &str); 6] = [
    (Page::Trigger, "Trigger"),
    (Page::Menu, "Radial menu"),
    (Page::Keys, "Keyboard"),
    (Page::Behavior, "Behavior"),
    (Page::Look, "Look"),
    (Page::About, "About"),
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
}

impl App {
    fn new() -> Self {
        lock(&RECORDED).take();
        Self {
            page: Page::Trigger,
            settings: (*shared::settings()).clone(),
            recording: None,
            changed_at: None,
            starts_with_windows: startup::is_enabled(),
            new_app: String::new(),
            problem: None,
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
                if ui.button("Cancel").clicked() {
                    self.stop_recording();
                }
                return;
            }
            if keys.is_empty() {
                ui.weak("Not set");
            } else {
                egui::Frame::new()
                    .fill(ui.visuals().widgets.inactive.bg_fill)
                    .corner_radius(5)
                    .inner_margin(egui::Margin::symmetric(9, 4))
                    .show(ui, |ui| ui.label(RichText::new(keys).strong()));
            }
            if ui.button(if keys.is_empty() { "Record" } else { "Change" }).clicked() {
                self.record(slot);
            }
            if !keys.is_empty() && !matches!(slot, Slot::Keybind(_)) && ui.button("Clear").clicked() {
                cleared = true;
            }
        });
        cleared
    }

    fn trigger_page(&mut self, ui: &mut Ui) {
        heading(ui, "Trigger", "How the radial menu opens. Any mouse button or key works.");

        section(ui, "Open with one click");
        ui.label("Click once to open the menu, move toward a side, then click to place the window.");
        let keys = self.settings.click_trigger.clone();
        if self.recorder(ui, Slot::Click, &keys) {
            self.settings.click_trigger.clear();
        }
        trigger_notes(ui, &keys, self.recording == Some(Slot::Click));
        target_picker(ui, "click target", &mut self.settings.click_target);

        section(ui, "Open while holding");
        ui.label("Hold it and move the mouse or press an arrow key. Let go to place the window.");
        let keys = self.settings.hold_trigger.clone();
        if self.recorder(ui, Slot::Hold, &keys) {
            self.settings.hold_trigger.clear();
        }
        trigger_notes(ui, &keys, self.recording == Some(Slot::Hold));
        target_picker(ui, "hold target", &mut self.settings.hold_target);
        slider(ui, "Wait before showing the menu", &mut self.settings.hold_menu_delay_ms, 0..=600, " ms");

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
        heading(ui, "Radial menu", "What each side does. A cycle goes on to the next size every time you choose it.");
        for (i, name) in SLOTS.iter().enumerate() {
            ui.push_id(("slot", i), |ui| {
                ui.horizontal_top(|ui| {
                    label_cell(ui, name, 130.0);
                    action_editor(ui, &mut self.settings.menu_actions[i]);
                });
            });
            ui.separator();
        }
        if ui.button("Restore defaults").clicked() {
            self.settings.menu_actions = default_menu_actions();
        }
    }

    fn keys_page(&mut self, ui: &mut Ui) {
        heading(ui, "Keyboard", "Keys that work while the menu is open.");
        let mut remove = None;
        for i in 0..self.settings.keybinds.len() {
            ui.push_id(("key", i), |ui| {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(260.0, 26.0),
                        egui::Layout::left_to_right(egui::Align::TOP),
                        |ui| {
                            ui.set_min_width(260.0);
                            let keys = self.settings.keybinds[i].keys.clone();
                            self.recorder(ui, Slot::Keybind(i), &keys);
                        },
                    );
                    action_editor(ui, &mut self.settings.keybinds[i].action);
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
            ui.separator();
        }
        if let Some(i) = remove {
            self.stop_recording();
            self.settings.keybinds.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button("Add").clicked() {
                self.settings.keybinds.push(Keybind { keys: String::new(), action: Direction::Maximize.into() });
                self.record(Slot::Keybind(self.settings.keybinds.len() - 1));
            }
            if ui.button("Restore defaults").clicked() {
                self.stop_recording();
                self.settings.keybinds = default_keybinds();
            }
        });
    }

    fn behavior_page(&mut self, ui: &mut Ui) {
        heading(ui, "Behavior", "What happens when a window is placed.");
        if ui.checkbox(&mut self.starts_with_windows, "Start with Windows").changed()
            && !startup::set_enabled(self.starts_with_windows)
        {
            self.starts_with_windows = startup::is_enabled();
        }
        let s = &mut self.settings;
        ui.checkbox(&mut s.move_to_pointer_screen, "Place windows on the screen the pointer is on");
        ui.checkbox(&mut s.focus_after_move, "Bring the window to the front");
        ui.checkbox(&mut s.restart_cycles, "Always start cycles at the first size");
        ui.checkbox(&mut s.shift_reverses_cycles, "Hold Shift to go through cycles backwards");

        section(ui, "Spacing");
        slider(ui, "Gap between windows", &mut s.window_gap, 0.0..=60.0, " px");
        slider(ui, "Gap at the screen edges", &mut s.screen_gap, 0.0..=60.0, " px");
        slider(ui, "Step for moving and resizing", &mut s.step_size, 5.0..=200.0, " px");

        section(ui, "Leave these apps alone");
        ui.checkbox(&mut s.ignore_fullscreen, "Apps that fill the whole screen, such as games");
        let mut remove = None;
        for (i, app) in s.excluded_apps.iter().enumerate() {
            ui.horizontal(|ui| {
                label_cell(ui, app, 210.0);
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            s.excluded_apps.remove(i);
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.new_app).hint_text("game.exe").desired_width(180.0));
            let mut add = |name: String| {
                let name = name.trim().to_owned();
                if !name.is_empty() && !s.excluded_apps.iter().any(|a| a.eq_ignore_ascii_case(&name)) {
                    s.excluded_apps.push(name);
                }
            };
            if ui.button("Add").clicked() {
                add(std::mem::take(&mut self.new_app));
            }
            ui.menu_button("Pick an open app", |ui| {
                let mut names: Vec<_> = win::ordinary_windows().into_iter().filter_map(win::program_name).collect();
                names.sort_by_key(|n| n.to_lowercase());
                names.dedup();
                for name in names {
                    if ui.button(&name).clicked() {
                        add(name);
                        ui.close();
                    }
                }
            });
        });
    }

    fn look_page(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        heading(ui, "Look", "Open the menu to see a change right away.");
        ui.checkbox(&mut s.show_menu, "Show the radial menu");
        ui.add_enabled_ui(s.show_menu, |ui| {
            slider(ui, "Thickness", &mut s.menu_thickness, 8.0..=35.0, "");
            slider(ui, "Roundness", &mut s.menu_corner_radius, 5.0..=50.0, "");
        });

        section(ui, "Preview");
        ui.checkbox(&mut s.show_preview, "Show where the window will go");
        ui.add_enabled_ui(s.show_preview, |ui| {
            slider(ui, "Padding", &mut s.preview_padding, 0.0..=30.0, " px");
            slider(ui, "Corner radius", &mut s.preview_corner_radius, 0.0..=30.0, " px");
            slider(ui, "Border", &mut s.preview_border, 0.0..=10.0, " px");
            let mut percent = (s.preview_fill * 100.0).round();
            if slider(ui, "Fill", &mut percent, 0.0..=100.0, "%") {
                s.preview_fill = percent / 100.0;
            }
        });

        section(ui, "Animation");
        ui.horizontal(|ui| {
            for a in Animation::ALL {
                ui.selectable_value(&mut s.animation, a, format!("{a:?}"));
            }
        });

        section(ui, "Color");
        ui.checkbox(&mut s.use_system_accent, "Use the accent color of Windows");
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!s.use_system_accent, |ui| ui.color_edit_button_srgb(&mut s.accent));
            ui.checkbox(&mut s.use_gradient, "Blend into a second color");
            ui.add_enabled_ui(s.use_gradient, |ui| ui.color_edit_button_srgb(&mut s.gradient));
        });
    }

    fn about_page(&mut self, ui: &mut Ui) {
        heading(ui, "LoopWin", concat!("Version ", env!("CARGO_PKG_VERSION")));
        ui.label("A window manager for Windows that works like Loop for macOS by Kai Azim and contributors.");
        ui.label(
            "Free software under the GNU General Public License, version 3. It comes with no warranty. \
             This is a separate project, not made or endorsed by the authors of Loop.",
        );
        ui.hyperlink_to("Loop for macOS", "https://github.com/MrKai77/Loop");
        section(ui, "Privacy");
        ui.label("LoopWin never connects to the internet. It doesn't store or log what you type.");
        section(ui, "Settings file");
        ui.monospace(shared::settings_path().display().to_string());
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let before = self.settings.clone();
        self.take_recorded();

        let mut page = self.page;
        egui::Panel::left("pages").exact_size(150.0).resizable(false).show(ui, |ui| {
            ui.add_space(10.0);
            for (p, name) in PAGES {
                let button = egui::Button::selectable(page == p, name).min_size(egui::vec2(134.0, 30.0));
                if ui.add(button).clicked() {
                    page = p;
                }
            }
        });
        if page != self.page {
            self.page = page;
            self.problem = None;
            self.stop_recording();
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(self.page as u8).auto_shrink(false).show(ui, |ui| {
                ui.add_space(4.0);
                match self.page {
                    Page::Trigger => self.trigger_page(ui),
                    Page::Menu => self.menu_page(ui),
                    Page::Keys => self.keys_page(ui),
                    Page::Behavior => self.behavior_page(ui),
                    Page::Look => self.look_page(ui),
                    Page::About => self.about_page(ui),
                }
                ui.add_space(16.0);
            });
        });

        if self.settings != before {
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

fn heading(ui: &mut Ui, title: &str, text: &str) {
    ui.heading(title);
    ui.label(RichText::new(text).weak());
    ui.add_space(8.0);
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).strong().size(16.0));
}

fn warn(ui: &mut Ui, text: &str) {
    let color = if ui.visuals().dark_mode { Color32::from_rgb(255, 190, 90) } else { Color32::from_rgb(160, 85, 0) };
    ui.label(RichText::new(text).color(color));
}

fn label_cell(ui: &mut Ui, text: &str, width: f32) {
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
    ui.horizontal(|ui| {
        label_cell(ui, label, 210.0);
        ui.add(egui::Slider::new(value, range).suffix(unit).max_decimals(0).step_by(1.0)).changed()
    })
    .inner
}

fn target_picker(ui: &mut Ui, id: &str, target: &mut Target) {
    let name = |t| match t {
        Target::UnderPointer => "The window under the pointer",
        Target::Focused => "The window in use",
    };
    ui.horizontal(|ui| {
        ui.label("Moves");
        egui::ComboBox::from_id_salt(id).width(230.0).selected_text(name(*target)).show_ui(ui, |ui| {
            for t in [Target::UnderPointer, Target::Focused] {
                ui.selectable_value(target, t, name(t));
            }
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

/// Lets a person pick an action from grouped menus.
fn action_picker(ui: &mut Ui, action: &mut Action, allow_cycle: bool) {
    let name = if action.direction == Direction::Cycle { "Cycle".into() } else { action.label() };
    ui.menu_button(name, |ui| {
        let mut picked = None;
        for (group, directions) in GROUPS {
            ui.menu_button(*group, |ui| {
                for d in *directions {
                    if ui.button(d.label()).clicked() {
                        picked = Some(*d);
                    }
                }
            });
        }
        ui.separator();
        if ui.button(Direction::Custom.label()).clicked() {
            picked = Some(Direction::Custom);
        }
        if allow_cycle && ui.button(Direction::Cycle.label()).clicked() {
            picked = Some(Direction::Cycle);
        }
        match picked {
            // Keeps the current action as the first step
            Some(Direction::Cycle) if action.direction != Direction::Cycle => {
                let first = action.clone();
                *action = Action { steps: vec![first], ..Direction::Cycle.into() };
            }
            Some(d) if d != action.direction => *action = d.into(),
            _ => {}
        }
        if picked.is_some() {
            ui.close();
        }
    });
}

fn custom_size(ui: &mut Ui, size: &mut CustomSize) {
    ui.add(egui::DragValue::new(&mut size.width).range(5.0..=100.0).max_decimals(0).suffix("% wide"));
    ui.add(egui::DragValue::new(&mut size.height).range(5.0..=100.0).max_decimals(0).suffix("% high"));
    let name = Anchor::ALL.iter().find(|(a, _)| *a == size.anchor).map_or("", |(_, n)| n);
    egui::ComboBox::from_id_salt("anchor").width(110.0).selected_text(name).show_ui(ui, |ui| {
        for (a, n) in Anchor::ALL {
            ui.selectable_value(&mut size.anchor, a, n);
        }
    });
}

fn action_editor(ui: &mut Ui, action: &mut Action) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            action_picker(ui, action, true);
            if let Some(size) = &mut action.custom {
                custom_size(ui, size);
            }
        });
        if action.direction != Direction::Cycle {
            return;
        }
        let mut remove = None;
        let only_one = action.steps.len() == 1;
        for (i, step) in action.steps.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.weak(format!("{}.", i + 1));
                    action_picker(ui, step, false);
                    if let Some(size) = &mut step.custom {
                        custom_size(ui, size);
                    }
                    if !only_one && ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            action.steps.remove(i);
        }
        if ui.small_button("Add a step").clicked() {
            action.steps.push(Direction::Maximize.into());
        }
    });
}
