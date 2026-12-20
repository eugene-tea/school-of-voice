//! School of Voice for macOS.
//!
//! Run with no arguments it is the app: a menu bar item, and the capture service behind it.
//! With a subcommand it is a tool for looking at what the app does (`cli.rs`).

#[cfg(not(target_os = "macos"))]
compile_error!("this is the macOS app; other systems get an app of their own on the same core");

mod about;
mod alert;
mod app;
mod apps;
mod chart;
mod dates;
mod cli;
mod engines;
mod form;
mod glyph;
mod history_copy;
mod icon;
mod log;
mod login_item;
mod look;
mod mic_access;
mod names;
mod practice;
mod report_model;
mod report_window;
mod session;
mod settings_window;
mod sound;
mod status_item;
mod updates;
mod uv;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    updates::init();
    match args.first().map(String::as_str) {
        None => app::run(),
        // The copy that quit to be replaced started this one, to put the new version in.
        Some(mac_app_updater::HELPER_FLAG) => updates::helper(&args[1..]),
        Some("--version" | "-V") => {
            println!("school-of-voice {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h" | "help") => {
            print!("{}", cli::HELP);
            ExitCode::SUCCESS
        }
        Some(command) => cli::run(command, &args[1..]),
    }
}
