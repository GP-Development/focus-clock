//! # focus-config
//!
//! Configuration schema, validation, themes and persistence for Focus Clock (ADR-0003).
//!
//! * [`schema`]: [`AppConfig`] and its sections, lenient parsing, validation/clamping.
//! * [`theme`]: [`Theme`] / [`Palette`] and the built-in CHRONOS theme.
//! * [`color`]: [`Rgb`], strict `#RRGGBB`.
//! * [`store`]: [`ConfigStore`] — size-capped load, corruption quarantine, atomic save.
//!
//! This crate depends on no other workspace crate and performs I/O only in [`store`].

pub mod color;
pub mod schema;
pub mod store;
pub mod theme;

pub use color::{ColorError, Rgb};
pub use schema::{
    AppConfig, ClockConfig, Correction, DisplayConfig, EffectsConfig, HourFormat, PanelsConfig,
    PerformanceConfig, PerformanceProfile, SCHEMA_VERSION,
};
pub use store::{ConfigStore, LoadOutcome, LoadReport, MAX_CONFIG_BYTES, StoreError};
pub use theme::{DEFAULT_THEME_ID, Palette, Theme};
