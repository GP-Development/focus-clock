//! # focus-config
//!
//! Configuration schema, validation, themes and persistence for Focus Clock (ADR-0003).
//!
//! * [`schema`]: [`AppConfig`] and its sections, lenient parsing, validation/clamping.
//! * [`theme`]: [`Theme`] / [`Palette`], look-and-feel sections and the built-in themes.
//! * [`layout`]: persisted panel rectangles and the pure move/resize geometry (M5).
//! * [`theme_store`]: [`ThemeCatalog`] — built-ins plus size-capped user themes from `themes/`, with change detection.
//! * [`color`]: [`Rgb`], strict `#RRGGBB`.
//! * [`state`]: [`AppState`] — `state.toml` (timers, stopwatch, focus mode) with the same validation discipline.
//! * [`store`]: [`TomlStore`] / [`ConfigStore`] — size-capped load, corruption quarantine, atomic save.
//!
//! This crate depends on no other workspace crate and performs I/O only in [`store`] and [`theme_store`].

pub mod color;
pub mod layout;
pub mod schema;
pub mod state;
pub mod store;
pub mod theme;
pub mod theme_store;

pub use color::{ColorError, Rgb, contrast_ratio};
pub use layout::{GRID, LayoutConfig, LayoutMode, NormRect, PanelId};
pub use schema::{
    AppConfig, AsciiConfig, ClockConfig, Correction, DisplayConfig, EffectsConfig, FocusConfig,
    HourFormat, LocationConfig, MAX_LOCATION_NAME_CHARS, PanelsConfig, PerformanceConfig,
    PerformanceProfile, PostConfig, RampChoice, SCHEMA_VERSION, StarsConfig, StarsOnlineConfig,
    TimerPreset, TimersConfig, WorldConfig, WorldZone, clean_text, is_zone_name_shape,
};
pub use state::{
    AppState, FocusOutcomeKind, FocusPhaseKind, FocusRec, FocusSessionRec, FocusStateKind, LapRec,
    RepeatKind, SessionRec, StopwatchRec, TimerRec, TimerStateKind,
};
pub use store::{
    ConfigStore, Document, LoadOutcome, LoadReport, MAX_CONFIG_BYTES, StoreError, TomlStore,
};
pub use theme::{
    AnimationStyle, AsciiStyle, BorderKind, Borders, DEFAULT_THEME_ID, Palette, RampId, Spacing,
    Theme, TintRole, Typography,
};
pub use theme_store::ThemeCatalog;
