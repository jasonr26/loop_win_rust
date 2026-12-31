#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod accent;
#[cfg(windows)]
mod command;
#[cfg(windows)]
mod controller;
#[cfg(windows)]
mod cover;
#[cfg(windows)]
mod demo;
#[cfg(windows)]
mod fluent;
#[cfg(windows)]
mod frost;
#[cfg(windows)]
mod glass;
#[cfg(windows)]
mod guide;
#[cfg(windows)]
mod hid;
#[cfg(windows)]
mod hooks;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod label;
#[cfg(windows)]
mod mark;
#[cfg(windows)]
mod motion;
#[cfg(windows)]
mod mover;
#[cfg(windows)]
mod net;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod pin;
#[cfg(windows)]
mod shared;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod stash;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod updates;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    // An update asks this first, to find out whether the new version starts at all
    if std::env::args().any(|a| a == updates::CHECK) {
        return;
    }
    if stash::guard() {
        return;
    }
    if std::env::args().any(|a| a == startup::FORGET_PATH) {
        startup::set_on_path(false);
        startup::announce_path();
        return;
    }
    shared::use_language(&shared::settings());
    if let Some(number) = command::from_arguments() {
        std::process::exit(number);
    }
    controller::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("LoopWin only runs on Windows.");
    std::process::exit(1);
}
