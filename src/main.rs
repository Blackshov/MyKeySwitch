#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod config;
mod dictionary;
mod engine;
mod flags;
mod guide;
mod history;
mod hotkeys;
mod input;
mod keymap;
mod layouts;
mod log;
mod processes;
mod selection;
mod settings;
mod snippets;
mod text;
mod theme;
mod tray;
mod undo_button;
mod update;
mod win32;

fn main() {
    if let Err(err) = app::run() {
        log::error(&format!("fatal: {err:#}"));
        win32::fatal_error(&format!("MyKeySwitch не смог запуститься:\n\n{err:#}"));
        std::process::exit(1);
    }
}
