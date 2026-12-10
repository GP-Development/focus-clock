//! Focus Clock application entry point (composition root).
//!
//! Responsibilities: logging, command line, configuration load, native window options, and handing control to eframe.
//! Everything else lives in the workspace crates (see docs/ARCHITECTURE.md).

// Release builds on Windows run as a GUI-subsystem app (no console window). Debug builds keep the console for logs.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// A command-line front end legitimately prints help/version/usage errors.
#![allow(clippy::print_stdout, clippy::print_stderr)]

mod app;
mod cli;
mod icon;
mod repaint;

use focus_config::{AppConfig, ConfigStore, LoadReport};

use crate::app::{FocusClockApp, Startup};
use crate::cli::Command;

fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(
            "warn,focus_clock=info,focus_renderer=info,focus_config=info,focus_core=info",
        )
    });
    // stderr, never stdout; `try_init` so a second initialisation (tests) cannot panic.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
    std::panic::set_hook(Box::new(|info| {
        // With panic = "abort" in release this is the only trace of a crash.
        tracing::error!("panic: {info}");
    }));
}

/// Loads configuration from the per-user directory, falling back to in-memory defaults.
fn load_startup(fullscreen_override: Option<bool>) -> Startup {
    let store = focus_platform::config_dir().and_then(|dir| {
        tracing::debug!(dir = %dir.display(), "config directory");
        ConfigStore::new(dir)
            .map_err(|e| tracing::warn!("config disabled: {e}"))
            .ok()
    });
    let (mut config, notice) = match &store {
        Some(s) => {
            let LoadReport {
                config,
                outcome,
                corrections,
            } = s.load();
            tracing::info!(
                ?outcome,
                repaired = corrections.len(),
                "configuration loaded"
            );
            let report = LoadReport {
                config,
                outcome,
                corrections,
            };
            let notice = report.notice();
            (report.config, notice)
        }
        None => (
            AppConfig::default(),
            Some(
                "No safe configuration directory was found; settings will not be saved.".to_owned(),
            ),
        ),
    };
    if let Some(fs) = fullscreen_override {
        config.display.fullscreen = fs;
    }
    Startup {
        config,
        notice,
        store,
    }
}

fn main() -> eframe::Result {
    let command = match cli::parse(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("error: {msg}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    let fullscreen_override = match command {
        Command::Help => {
            println!("{}", cli::USAGE);
            return Ok(());
        }
        Command::Version => {
            println!("focus-clock {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Command::Run { fullscreen } => fullscreen,
    };

    init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting focus-clock");

    let startup = load_startup(fullscreen_override);
    let fullscreen = startup.config.display.fullscreen;

    let viewport = egui::ViewportBuilder::default()
        .with_title("Focus Clock")
        .with_app_id("focus-clock")
        .with_icon(icon::icon_data(64))
        .with_inner_size([1280.0, 720.0])
        .with_min_inner_size([640.0, 400.0])
        .with_fullscreen(fullscreen);

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Focus Clock",
        options,
        Box::new(move |cc| Ok(Box::new(FocusClockApp::new(cc, startup)))),
    )
}
