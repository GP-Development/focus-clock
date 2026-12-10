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
//! * [`timer`]: deadline-based countdown [`TimerSet`] (ADR-0006).
//! * [`stopwatch`]: monotonic [`Stopwatch`] with laps and history.
//! * [`watch`]: [`ClockWatch`] wall-clock jump / resume detection (ADR-0007).
//! * [`world`]: [`WorldClock`] rows for several IANA zones.
//!
//! Planned here (not yet implemented): focus sessions — see `docs/DATA_MODEL.md`.

pub mod engine;
pub mod format;
pub mod progress;
pub mod source;
pub mod stopwatch;
pub mod timer;
pub mod watch;
pub mod world;

pub use engine::{ClockEngine, ClockSnapshot, ClockZone, Tick};
pub use format::{DateParts, TimeFormat, TimeParts, format_date, format_offset, format_time};
pub use progress::Progress;
pub use source::{ManualTimeSource, SystemTimeSource, TimeSource};
pub use stopwatch::{
    Lap, Session, Stopwatch, StopwatchCommand, StopwatchRecord, StopwatchState, StopwatchView,
};
pub use timer::{
    ParseDurationError, RecordState, Repeat, Timer, TimerCommand, TimerError, TimerEvent, TimerId,
    TimerRecord, TimerSet, TimerState, TimerStatus, TimerView, parse_duration,
};
pub use watch::{ClockJump, ClockWatch, JumpKind};
pub use world::{WorldClock, WorldRow, WorldSpec, format_delta};

/// The instant type used throughout the engines, re-exported so other crates can name it without depending on
/// jiff themselves (ADR-0005).
pub use jiff::Timestamp;
