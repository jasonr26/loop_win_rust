//! The settings window. Every change works at once, and is saved shortly after.

mod about;
mod pages;
mod widgets;

use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, FontFamily, RichText, Ui, ViewportCommand};
use loopwin_core::action::Direction;
use loopwin_core::input::RecordWhat;
use loopwin_core::keys::Chord;
use loopwin_core::report::Report;
use loopwin_core::settings::{Keybind, Part, Settings};
use loopwin_core::text::{self, t, tf};
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::demo::Demo;
use crate::fluent::{self, ROUND};
use crate::guide::{self, Topic};
use crate::shared::{self, lock};
use crate::{accent, hid, hooks, startup};
pub use pages::PictureKeys;
use widgets::{button, heading, keycaps, page_button, readable_on, warn};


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
            .with_title(t("window.title"))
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
        shared::notify(t("notice.no-window"));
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
fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

/// Uses the fonts of Windows. Which ones come first depends on the language.
fn set_fonts(ctx: &egui::Context) {
    // Each with its number in the file. The second ones in the Chinese files are made for windows like this one.
    const LATIN: (&str, &str, u32) = ("segoeui.ttf", "seguisb.ttf", 0);
    const SIMPLIFIED: (&str, &str, u32) = ("msyh.ttc", "msyhbd.ttc", 1);
    const TRADITIONAL: (&str, &str, u32) = ("msjh.ttc", "msjhbd.ttc", 1);
    // The others are for names of apps and languages, for which the usual letters are enough
    let (first, others) = match text::language() {
        "zh-Hans" => (SIMPLIFIED, [LATIN].as_slice()),
        "zh-Hant" => (TRADITIONAL, [SIMPLIFIED, LATIN].as_slice()),
        _ => (LATIN, [SIMPLIFIED].as_slice()),
    };
    let folder = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts")).unwrap_or_default();
    let mut fonts = egui::FontDefinitions::default();
    let built_in = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut load = |file: &str, index: u32| {
        if !fonts.font_data.contains_key(file) {
            let Ok(bytes) = std::fs::read(folder.join(file)) else { return None };
            let data = egui::FontData { index, ..egui::FontData::from_owned(bytes) };
            fonts.font_data.insert(file.into(), std::sync::Arc::new(data));
        }
        Some(file.to_owned())
    };
    let usual: Vec<String> = std::iter::once(&first).chain(others).filter_map(|f| load(f.0, f.2)).collect();
    let bold = load(first.1, first.2);
    // Each one is used for the next too, in case that is missing
    let usual: Vec<String> = usual.into_iter().chain(built_in).collect();
    fonts.families.insert(strong(), bold.into_iter().chain(usual.clone()).collect());
    fonts.families.insert(FontFamily::Proportional, usual);
    ctx.set_fonts(fonts);
}

fn style(ctx: &egui::Context) {
    set_fonts(ctx);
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
    Guide,
    Snap,
    Stash,
    Drag,
    General,
    Appearance,
    Keyboard,
    About,
}

impl Page {
    fn name(self) -> &'static str {
        t(match self {
            Page::Guide => "page.guide",
            Page::Snap => "page.snap",
            Page::Stash => "page.stash",
            Page::Drag => "page.drag",
            Page::General => "page.general",
            Page::Appearance => "page.appearance",
            Page::Keyboard => "page.keyboard",
            Page::About => "page.about",
        })
    }

    /// The settings on it that can go back to their defaults.
    fn part(self) -> Option<Part> {
        Some(match self {
            Page::Snap => Part::Snap,
            Page::Stash => Part::Stash,
            Page::Drag => Part::Drag,
            Page::General => Part::General,
            Page::Appearance => Part::Appearance,
            Page::Keyboard => Part::Keyboard,
            Page::Guide | Page::About => return None,
        })
    }

    /// Whether it starts with the triggers, which are the same on each such page.
    fn has_triggers(self) -> bool {
        matches!(self, Page::Snap | Page::Stash)
    }

    /// The moving picture beside it. Those that change how things look have the live demo instead.
    fn picture(self) -> Option<Topic> {
        match self {
            Page::Stash => Some(Topic::Stash),
            Page::Drag => Some(Topic::Drag),
            Page::Keyboard => Some(Topic::Shortcuts),
            _ => None,
        }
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

/// The list on the left, in groups. The first one has no name.
const PAGES: [(&str, &[Page]); 3] = [
    ("", &[Page::Guide]),
    ("nav.functions", &[Page::Snap, Page::Stash, Page::Drag]),
    ("nav.loopwin", &[Page::General, Page::Appearance, Page::Keyboard, Page::About]),
];

/// Where the recorded keys go.
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Click,
    Hold,
    Keybind(usize),
    /// The key for something with the stash, which may not have one yet.
    StashKey(Direction),
    /// Keys that work without the ring.
    Shortcut(usize),
}

impl Slot {
    fn row(any_time: bool, i: usize) -> Slot {
        if any_time { Slot::Shortcut(i) } else { Slot::Keybind(i) }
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
    /// The same for the shortcuts that work without the ring.
    open_shortcut: Option<usize>,
    /// The trigger whose details are shown.
    open_trigger: Option<Slot>,
    /// The language the window has now.
    language: &'static str,
    /// Whether the folder of LoopWin is where terminals look for programs.
    is_on_path: bool,
    icon: Option<egui::TextureHandle>,
    /// Shown while a problem or a mouse is being reported.
    report: Option<Report>,
    /// Whether that is about a mouse.
    about_mouse: bool,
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
            page: if shared::is_first_start() { Page::Guide } else { Page::Snap },
            settings: (*shared::settings()).clone(),
            restored: None,
            recording: None,
            changed_at: None,
            starts_with_windows: startup::is_enabled(),
            new_app: String::new(),
            problem: None,
            open_row: None,
            open_shortcut: None,
            open_trigger: None,
            language: text::language(),
            is_on_path: startup::is_on_path(),
            icon: None,
            report: None,
            about_mouse: false,
            copied_at: None,
            demo: Demo::new(),
        }
    }

    fn take_recorded(&mut self) {
        let Some(result) = lock(&RECORDED).take() else { return };
        let (Some(slot), Some(chord)) = (self.recording.take(), result) else { return };
        let keys = chord.to_string();
        let s = &mut self.settings;
        let problem = |name| Some(tf(name, &[("keys", &text::keys(&keys))]));
        let used_in = |list: &[Keybind], but: Option<usize>| {
            list.iter().enumerate().any(|(i, k)| Some(i) != but && k.keys == keys)
        };
        match slot {
            Slot::Click if keys == s.hold_trigger => self.problem = problem("trigger.taken"),
            Slot::Hold if keys == s.click_trigger => self.problem = problem("trigger.taken"),
            Slot::Click => s.click_trigger = keys,
            Slot::Hold => s.hold_trigger = keys,
            Slot::Keybind(i) if used_in(&s.keybinds, Some(i)) => self.problem = problem("keys.taken"),
            Slot::Keybind(i) => {
                if let Some(k) = s.keybinds.get_mut(i) {
                    k.keys = keys;
                }
            }
            Slot::StashKey(direction) => {
                let i = s.keybinds.iter().position(|k| k.action.direction == direction);
                if used_in(&s.keybinds, i) {
                    self.problem = problem("keys.taken");
                } else if let Some(i) = i {
                    s.keybinds[i].keys = keys;
                } else {
                    s.keybinds.push(Keybind { keys, action: direction.into() });
                }
            }
            Slot::Shortcut(_) if !chord.works_without_menu() => self.problem = problem("keys.needed"),
            Slot::Shortcut(i) => {
                if used_in(&s.shortcuts, Some(i)) || keys == s.click_trigger || keys == s.hold_trigger {
                    self.problem = problem("keys.taken");
                } else if let Some(k) = s.shortcuts.get_mut(i) {
                    k.keys = keys;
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

    /// Shows the current keys and a button to change them.
    fn recorder(&mut self, ui: &mut Ui, slot: Slot, keys: &str) {
        ui.horizontal(|ui| {
            if self.recording == Some(slot) {
                ui.label(RichText::new(t("trigger.press-keys")).strong().color(ui.visuals().hyperlink_color));
                if button(ui, t("cancel")).clicked() {
                    self.stop_recording();
                }
                return;
            }
            if keys.is_empty() {
                ui.weak(t("not-set"));
            } else {
                keycaps(ui, keys);
            }
            if button(ui, t(if keys.is_empty() { "record" } else { "change" })).clicked() {
                self.record(slot);
            }
        });
    }

    /// Closes everything that is open for changes.
    fn close_rows(&mut self) {
        self.stop_recording();
        self.problem = None;
        self.open_row = None;
        self.open_shortcut = None;
    }

    fn show_problem(&self, ui: &mut Ui) {
        if let Some(problem) = &self.problem {
            ui.add_space(6.0);
            warn(ui, problem);
        }
    }

    /// Changes settings back, and offers to undo that.
    fn restore(&mut self, part: Part, change: impl FnOnce(&mut Settings)) {
        self.close_rows();
        let before = self.settings.clone();
        change(&mut self.settings);
        self.restored = Some(Restored { part, before, after: self.settings.clone() });
    }

    /// The name of the page, with a way back to its defaults.
    fn title(&mut self, ui: &mut Ui) {
        let part = self.page.part();
        ui.horizontal(|ui| {
            ui.label(heading(self.page.name(), 28.0));
            let Some(part) = part.filter(|p| !self.settings.is_same(*p, &DEFAULTS)) else { return };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(20.0);
                let hint = if self.page.has_triggers() { "restore.page.hint.triggers" } else { "restore.page.hint" };
                if button(ui, t("restore.page")).on_hover_text(t(hint)).clicked() {
                    self.restore(part, |s| s.copy(part, &DEFAULTS));
                }
            });
        });
        // Something changed since, so going back would lose that
        self.restored.take_if(|r| !self.settings.is_same(r.part, &r.after));
        let is_here = |p| Some(p) == part || (p == Part::Triggers && self.page.has_triggers());
        if self.restored.as_ref().is_some_and(|r| is_here(r.part)) {
            ui.horizontal(|ui| {
                ui.label(t("restore.done"));
                if button(ui, t("undo")).clicked()
                    && let Some(r) = self.restored.take()
                {
                    self.close_rows();
                    self.settings.copy(r.part, &r.before);
                }
            });
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let mut page = self.page;
        for (group, pages) in PAGES {
            ui.add_space(10.0);
            if !group.is_empty() {
                ui.label(RichText::new(t(group)).small().weak());
            }
            for p in pages {
                if page_button(ui, *p, p.name(), page == *p) {
                    page = *p;
                }
            }
        }
        self.go_to(page);
    }

    fn go_to(&mut self, page: Page) {
        if page != self.page {
            self.page = page;
            self.close_rows();
            self.open_trigger = None;
            self.demo.focus(None);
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

        if self.language != text::language() {
            self.language = text::language();
            set_fonts(ui.ctx());
            ui.ctx().send_viewport_cmd(ViewportCommand::Title(t("window.title").into()));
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
        let picture = self.page.picture();
        if wide && (picture.is_some() || matches!(self.page, Page::Snap | Page::Appearance)) {
            let space = egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 16, top: 16, bottom: 16 });
            let width = (ui.available_width() - 520.0).clamp(290.0, 560.0);
            egui::Panel::right("demo")
                .exact_size(width)
                .resizable(false)
                .show_separator_line(false)
                .frame(space)
                .show(ui, |ui| match picture {
                    Some(topic) => {
                        let time = self.guide.go_on(ui);
                        let width = ui.available_width();
                        guide::picture(ui, topic, time, width, accent::paint(&self.settings), &self.picture_keys());
                    }
                    None => self.demo.show(ui, &self.settings),
                });
        }
        let body = egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 6, top: 14, bottom: 0 });
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            self.title(ui);
            egui::ScrollArea::vertical().id_salt(self.page as u8).auto_shrink(false).show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 14.0).min(700.0));
                match self.page {
                    Page::Guide => self.guide_page(ui),
                    Page::Snap => self.snap_page(ui),
                    Page::Stash => self.stash_page(ui),
                    Page::Drag => self.drag_page(ui),
                    Page::General => self.general_page(ui),
                    Page::Appearance => self.appearance_page(ui),
                    Page::Keyboard => self.keyboard_page(ui),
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
        if self.page.has_triggers() || self.page == Page::About {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
}
