//! # focus-ui
//!
//! The Focus Clock user interface: the CHRONOS dashboard, custom widgets, settings overlay and keyboard/mouse
//! handling, built on egui.
//!
//! Boundaries (ARCHITECTURE.md §3):
//! * Reads a [`focus_core::ClockSnapshot`] and a [`RenderInfo`]; never reads the clock itself.
//! * Performs **no file or OS I/O**; all side effects are returned as [`UiAction`]s for the shell to execute.
//! * Does not depend on the date-time library (jiff); its details stay inside `focus-core` (ADR-0005).
//! * GPU work is delegated to `focus-renderer` paint callbacks.
//!
//! Entry points: [`install`] once at start-up, then [`Dashboard::show`] every frame.

pub mod actions;
pub mod dashboard;
pub mod fmt;
pub mod layout;
pub mod page;
pub mod panels;
pub mod style;
pub mod widgets;

pub use actions::{RenderInfo, UiAction};
pub use dashboard::{Dashboard, FrameContext};
pub use page::Page;
pub use style::UiColors;

use focus_config::Theme;

/// Installs the bundled fonts and the theme's egui style. Call once when the egui context is created.
pub fn install(ctx: &egui::Context, theme: &Theme) {
    style::install_fonts(ctx);
    style::apply(ctx, &UiColors::from_palette(&theme.palette), 1.0);
}
