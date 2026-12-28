#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod controller;
#[cfg(windows)]
mod hid;
#[cfg(windows)]
mod hooks;
#[cfg(windows)]
mod mover;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod shared;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    controller::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("LoopWin only runs on Windows.");
    std::process::exit(1);
}
