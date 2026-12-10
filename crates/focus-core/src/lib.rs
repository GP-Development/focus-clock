//! # focus-core
//!
//! Functional engines for Focus Clock. This crate has **no UI and no GPU dependencies** and never reads
//! the system clock directly: all time comes through [`TimeSource`] so that behaviour is deterministic
//! under test (ADR-0002).
//!
//! * [`source`]: [`TimeSource`], [`SystemTimeSource`], [`ManualTimeSource`].
//! * [`engine`]: [`ClockEngine`] → [`ClockSnapshot`] (zone conversion, DST, calendar fields, progress).
//! * [`progress`]: DST-aware day/year [`Progress`].
//! * [`format`]: pure time/date formatting.
//!
//! Planned here (not yet implemented): countdown timers, stopwatch, focus sessions — see `docs/DATA_MODEL.md`.

pub mod engine;
pub mod format;
pub mod progress;
pub mod source;

pub use engine::{ClockEngine, ClockSnapshot, ClockZone, Tick};
pub use format::{DateParts, TimeFormat, TimeParts, format_date, format_offset, format_time};
pub use progress::Progress;
pub use source::{ManualTimeSource, SystemTimeSource, TimeSource};
