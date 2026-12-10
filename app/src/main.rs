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
mod online;
mod persist;
mod repaint;

use focus_config::{AppConfig, AppState, ConfigStore, LoadReport, ThemeCatalog, TomlStore};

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
    // `state.toml` lives next to `config.toml` but is loaded (and, if corrupt, quarantined) independently, so
    // damage to one never costs the user the other.
    let state_store: Option<TomlStore<AppState>> = store
        .as_ref()
        .and_then(|s| TomlStore::new(s.dir().to_path_buf()).ok());
    let (state, state_notice) = match &state_store {
        Some(s) => {
            let report = s.load();
            tracing::info!(outcome = ?report.outcome, repaired = report.corrections.len(), "state loaded");
            let notice = report.notice();
            (report.value, notice)
        }
        None => (AppState::default(), None),
    };
    let (mut config, notice) = match &store {
        Some(s) => {
            let LoadReport {
                value: config,
                outcome,
                corrections,
            } = s.load();
            tracing::info!(
                ?outcome,
                repaired = corrections.len(),
                "configuration loaded"
            );
            let report = LoadReport {
                value: config,
                outcome,
                corrections,
            };
            let notice = report.notice();
            (report.value, notice)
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
    let notice = match (notice, state_notice) {
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.or(b),
    };
    // Built-in themes plus any user themes in `<config dir>/themes` (size-capped, validated, never followed through
    // symlinks; see `focus_config::theme_store`).
    let themes = store
        .as_ref()
        .map_or_else(ThemeCatalog::builtin_only, |s| ThemeCatalog::scan(s.dir()));
    Startup {
        config,
        notice,
        store,
        state,
        state_store,
        themes,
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
