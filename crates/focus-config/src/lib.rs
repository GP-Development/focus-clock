//! # focus-config
//!
//! Configuration schema, validation, themes and persistence for Focus Clock (ADR-0003).
//!
//! * [`schema`]: [`AppConfig`] and its sections, lenient parsing, validation/clamping.
//! * [`theme`]: [`Theme`] / [`Palette`] and the built-in CHRONOS theme.
//! * [`color`]: [`Rgb`], strict `#RRGGBB`.
//! * [`state`]: [`AppState`] — `state.toml` (timers, stopwatch, focus mode) with the same validation discipline.
//! * [`store`]: [`TomlStore`] / [`ConfigStore`] — size-capped load, corruption quarantine, atomic save.
//!
//! This crate depends on no other workspace crate and performs I/O only in [`store`].

pub mod color;
pub mod schema;
pub mod state;
pub mod store;
pub mod theme;

pub use color::{ColorError, Rgb};
pub use schema::{
    AppConfig, ClockConfig, Correction, DisplayConfig, EffectsConfig, FocusConfig, HourFormat,
    PanelsConfig, PerformanceConfig, PerformanceProfile, SCHEMA_VERSION, TimerPreset, TimersConfig,
    WorldConfig, WorldZone, clean_text, is_zone_name_shape,
};
pub use state::{
    AppState, FocusOutcomeKind, FocusPhaseKind, FocusRec, FocusSessionRec, FocusStateKind, LapRec,
    RepeatKind, SessionRec, StopwatchRec, TimerRec, TimerStateKind,
};
pub use store::{
    ConfigStore, Document, LoadOutcome, LoadReport, MAX_CONFIG_BYTES, StoreError, TomlStore,
};
pub use theme::{DEFAULT_THEME_ID, Palette, Theme};
