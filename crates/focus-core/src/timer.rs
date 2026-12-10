//! Countdown timers: deadline-based state machines (ADR-0006).
//!
//! A running timer stores an absolute UTC **deadline**; its remaining time is always recomputed as
//! `deadline - now`, never decremented per frame, so frame rate, stalls and restarts cannot make it drift.
//! All functions take `now` explicitly (read from a [`TimeSource`](crate::TimeSource) by the caller), so every
//! behaviour here is testable with a [`ManualTimeSource`](crate::ManualTimeSource).
//!
//! Clock changes: see [`TimerSet::on_clock_jump`]. Restart recovery: see [`TimerSet::restore`].
//!
//! Security: everything that can arrive from outside (persisted state, UI text) is bounded here — at most
//! [`MAX_TIMERS`] timers, durations within [`MIN_DURATION`]..=[`MAX_DURATION`], names ≤ [`MAX_NAME_CHARS`]
//! without control characters, repeat counts ≤ [`MAX_REPEATS`]. Arithmetic is saturating or checked.

use std::fmt;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use crate::watch::{ClockJump, JumpKind};

/// Most timers that can exist at once.
pub const MAX_TIMERS: usize = 16;
/// Shortest allowed timer.
pub const MIN_DURATION: Duration = Duration::from_secs(1);
/// Longest allowed timer: 99 h 59 m 59 s (what the display can show).
pub const MAX_DURATION: Duration = Duration::from_secs(99 * 3600 + 59 * 60 + 59);
/// Longest timer name, in characters.
pub const MAX_NAME_CHARS: usize = 32;
/// Most automatic restarts a [`Repeat::Times`] timer may be given.
pub const MAX_REPEATS: u32 = 99;
/// A timer that fires later than this after its deadline is reported as *missed* (the app was asleep, closed or
/// stalled) rather than as an ordinary alarm.
pub const MISSED_GRACE: Duration = Duration::from_secs(5);
/// Name given to a timer whose requested name is empty after sanitising.
pub const DEFAULT_NAME: &str = "TIMER";

/// Identifier of a timer, unique within one [`TimerSet`] for its lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(pub u32);

/// What a timer does when it reaches zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// Fire once, then wait to be acknowledged.
    Once,
    /// Restart automatically this many more times (so `Times(2)` fires three times in total).
    Times(u32),
    /// Restart forever.
    Forever,
}

/// Where a timer is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerState {
    /// Not started (or reset).
    Idle,
    /// Counting down to an absolute instant.
    Running {
        /// The instant the timer reaches zero.
        deadline: Timestamp,
    },
    /// Stopped with time left.
    Paused {
        /// Time that was left when it was paused.
        remaining: Duration,
    },
    /// Reached zero and awaiting [`TimerCommand::Acknowledge`].
    Elapsed {
        /// When it elapsed (the deadline, not the moment it was noticed).
        at: Timestamp,
        /// Noticed more than [`MISSED_GRACE`] late (e.g. the app was closed or the PC slept).
        missed: bool,
    },
}

/// A countdown timer.
#[derive(Debug, Clone, PartialEq)]
pub struct Timer {
    /// Identity.
    pub id: TimerId,
    /// Sanitised display name.
    pub name: String,
    /// Full length.
    pub duration: Duration,
    /// Repeat policy.
    pub repeat: Repeat,
    /// Automatic restarts performed since the last reset.
    pub repeats_done: u32,
    /// Current state.
    pub state: TimerState,
}

/// Why a timer operation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerError {
    /// [`MAX_TIMERS`] reached.
    TooMany,
    /// Duration outside [`MIN_DURATION`]..=[`MAX_DURATION`].
    InvalidDuration,
    /// No timer has that id.
    UnknownId,
    /// The command does not apply in the timer's current state.
    WrongState,
}

impl fmt::Display for TimerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooMany => "too many timers",
            Self::InvalidDuration => "duration must be between 00:00:01 and 99:59:59",
            Self::UnknownId => "no such timer",
            Self::WrongState => "not possible in the timer's current state",
        })
    }
}

impl std::error::Error for TimerError {}

/// A request to change timers. This is what the UI sends (via the shell); [`TimerSet::apply`] executes it.
#[derive(Debug, Clone, PartialEq)]
pub enum TimerCommand {
    /// Create an idle timer.
    Add {
        /// Requested name (sanitised on arrival).
        name: String,
        /// Length.
        duration: Duration,
        /// Repeat policy (counts are clamped to [`MAX_REPEATS`]).
        repeat: Repeat,
    },
    /// Create a timer and start it immediately (one-key presets).
    AddAndStart {
        /// Requested name (sanitised on arrival).
        name: String,
        /// Length.
        duration: Duration,
        /// Repeat policy.
        repeat: Repeat,
    },
    /// Start from the full duration (from idle, or restarting an elapsed timer).
    Start(TimerId),
    /// Pause a running timer.
    Pause(TimerId),
    /// Continue a paused timer.
    Resume(TimerId),
    /// Back to idle with the full duration.
    Reset(TimerId),
    /// Delete the timer.
    Remove(TimerId),
    /// Dismiss an elapsed timer (back to idle).
    Acknowledge(TimerId),
    /// Dismiss every elapsed timer.
    AcknowledgeAll,
}

/// Something that happened during [`TimerSet::tick`] / [`TimerSet::restore`], for the shell to surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimerEvent {
    /// The timer.
    pub id: TimerId,
    /// Its name at the time.
    pub name: String,
    /// Noticed late (see [`MISSED_GRACE`]).
    pub missed: bool,
    /// `true` if the timer restarted itself (repeat), `false` if it now awaits acknowledgement.
    pub restarted: bool,
}

/// Display status of a timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerStatus {
    /// Not started.
    Idle,
    /// Counting down.
    Running,
    /// Paused.
    Paused,
    /// Elapsed, awaiting acknowledgement.
    Elapsed {
        /// See [`TimerState::Elapsed`].
        missed: bool,
    },
}

/// Read-only description of a timer for display.
#[derive(Debug, Clone, PartialEq)]
pub struct TimerView {
    /// Identity.
    pub id: TimerId,
    /// Name.
    pub name: String,
    /// Full length.
    pub duration: Duration,
    /// Time left (the full duration when idle, zero when elapsed).
    pub remaining: Duration,
    /// Fraction of the duration already used, `0.0..=1.0`.
    pub fraction: f64,
    /// Status.
    pub status: TimerStatus,
    /// Repeat policy.
    pub repeat: Repeat,
    /// Automatic restarts so far.
    pub repeats_done: u32,
}

/// Plain-data form of a timer for persistence. Times are Unix milliseconds / milliseconds so that storage code
/// needs no date-time library. Produced by [`TimerSet::records`], consumed (and re-validated) by
/// [`TimerSet::restore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimerRecord {
    /// Timer id.
    pub id: u32,
    /// Name.
    pub name: String,
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// Repeat policy.
    pub repeat: Repeat,
    /// Restarts done.
    pub repeats_done: u32,
    /// State.
    pub state: RecordState,
}

/// Persisted timer state (see [`TimerRecord`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordState {
    /// Idle.
    Idle,
    /// Running to this Unix-millisecond deadline.
    Running {
        /// Deadline, Unix ms.
        deadline_ms: i64,
    },
    /// Paused with this many milliseconds left.
    Paused {
        /// Remaining ms.
        remaining_ms: u64,
    },
    /// Elapsed (awaiting acknowledgement).
    Elapsed {
        /// Moment it elapsed, Unix ms.
        at_ms: i64,
        /// Was missed.
        missed: bool,
    },
}

/// The collection of timers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimerSet {
    timers: Vec<Timer>,
    next_id: u32,
}

/// Cleans a user-supplied name: control characters removed, whitespace trimmed and collapsed at the ends, at most
/// [`MAX_NAME_CHARS`] characters; empty results become [`DEFAULT_NAME`].
#[must_use]
pub fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS * 4) // bound the work on absurd input before trimming
        .collect();
    let trimmed: String = cleaned.trim().chars().take(MAX_NAME_CHARS).collect();
    let trimmed = trimmed.trim_end().to_owned();
    if trimmed.is_empty() {
        DEFAULT_NAME.to_owned()
    } else {
        trimmed
    }
}

fn to_signed(d: Duration) -> SignedDuration {
    SignedDuration::try_from(d).unwrap_or(SignedDuration::MAX)
}

/// `deadline - now`, floored at zero.
pub(crate) fn until(deadline: Timestamp, now: Timestamp) -> Duration {
    Duration::try_from(deadline.duration_since(now)).unwrap_or(Duration::ZERO)
}

pub(crate) fn add(ts: Timestamp, d: Duration) -> Timestamp {
    ts.checked_add(to_signed(d)).unwrap_or(Timestamp::MAX)
}

fn clamp_repeat(r: Repeat) -> Repeat {
    match r {
        Repeat::Times(n) => Repeat::Times(n.min(MAX_REPEATS)),
        other => other,
    }
}

impl TimerSet {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of timers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.timers.len()
    }

    /// `true` when there are no timers.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.timers.is_empty()
    }

    /// The timers in creation order.
    #[must_use]
    pub fn timers(&self) -> &[Timer] {
        &self.timers
    }

    /// Whether any timer is currently counting down (the shell then needs per-second repaints).
    #[must_use]
    pub fn any_running(&self) -> bool {
        self.timers
            .iter()
            .any(|t| matches!(t.state, TimerState::Running { .. }))
    }

    /// Whether any timer is waiting to be acknowledged (drives the alert banner).
    #[must_use]
    pub fn any_elapsed(&self) -> bool {
        self.timers
            .iter()
            .any(|t| matches!(t.state, TimerState::Elapsed { .. }))
    }

    /// Time until the earliest running deadline, so the shell can wake exactly then. `None` if nothing runs.
    #[must_use]
    pub fn next_wakeup(&self, now: Timestamp) -> Option<Duration> {
        self.timers
            .iter()
            .filter_map(|t| match t.state {
                TimerState::Running { deadline } => Some(until(deadline, now)),
                _ => None,
            })
            .min()
    }

    fn index(&self, id: TimerId) -> Result<usize, TimerError> {
        self.timers
            .iter()
            .position(|t| t.id == id)
            .ok_or(TimerError::UnknownId)
    }

    fn allocate_id(&mut self) -> TimerId {
        // Ids are never reused within a session; `wrapping_add` + a uniqueness probe keeps this total.
        loop {
            let id = TimerId(self.next_id);
            self.next_id = self.next_id.wrapping_add(1);
            if self.timers.iter().all(|t| t.id != id) {
                return id;
            }
        }
    }

    /// Executes a command. Call [`tick`](Self::tick) first so state is current.
    ///
    /// # Errors
    /// See [`TimerError`]; a refused command changes nothing.
    pub fn apply(
        &mut self,
        cmd: TimerCommand,
        now: Timestamp,
    ) -> Result<Option<TimerId>, TimerError> {
        match cmd {
            TimerCommand::Add {
                name,
                duration,
                repeat,
            } => {
                if self.timers.len() >= MAX_TIMERS {
                    return Err(TimerError::TooMany);
                }
                if !(MIN_DURATION..=MAX_DURATION).contains(&duration) {
                    return Err(TimerError::InvalidDuration);
                }
                let id = self.allocate_id();
                self.timers.push(Timer {
                    id,
                    name: sanitize_name(&name),
                    duration,
                    repeat: clamp_repeat(repeat),
                    repeats_done: 0,
                    state: TimerState::Idle,
                });
                Ok(Some(id))
            }
            TimerCommand::AddAndStart {
                name,
                duration,
                repeat,
            } => {
                let id = self
                    .apply(
                        TimerCommand::Add {
                            name,
                            duration,
                            repeat,
                        },
                        now,
                    )?
                    .ok_or(TimerError::UnknownId)?;
                self.apply(TimerCommand::Start(id), now)?;
                Ok(Some(id))
            }
            TimerCommand::Start(id) => {
                let i = self.index(id)?;
                let t = &mut self.timers[i];
                match t.state {
                    TimerState::Idle | TimerState::Elapsed { .. } => {
                        t.repeats_done = 0;
                        t.state = TimerState::Running {
                            deadline: add(now, t.duration),
                        };
                        Ok(None)
                    }
                    _ => Err(TimerError::WrongState),
                }
            }
            TimerCommand::Pause(id) => {
                let i = self.index(id)?;
                let t = &mut self.timers[i];
                if let TimerState::Running { deadline } = t.state {
                    t.state = TimerState::Paused {
                        remaining: until(deadline, now),
                    };
                    Ok(None)
                } else {
                    Err(TimerError::WrongState)
                }
            }
            TimerCommand::Resume(id) => {
                let i = self.index(id)?;
                let t = &mut self.timers[i];
                if let TimerState::Paused { remaining } = t.state {
                    t.state = TimerState::Running {
                        deadline: add(now, remaining),
                    };
                    Ok(None)
                } else {
                    Err(TimerError::WrongState)
                }
            }
            TimerCommand::Reset(id) => {
                let i = self.index(id)?;
                let t = &mut self.timers[i];
                t.state = TimerState::Idle;
                t.repeats_done = 0;
                Ok(None)
            }
            TimerCommand::Remove(id) => {
                let i = self.index(id)?;
                self.timers.remove(i);
                Ok(None)
            }
            TimerCommand::Acknowledge(id) => {
                let i = self.index(id)?;
                let t = &mut self.timers[i];
                if matches!(t.state, TimerState::Elapsed { .. }) {
                    t.state = TimerState::Idle;
                    t.repeats_done = 0;
                    Ok(None)
                } else {
                    Err(TimerError::WrongState)
                }
            }
            TimerCommand::AcknowledgeAll => {
                for t in &mut self.timers {
                    if matches!(t.state, TimerState::Elapsed { .. }) {
                        t.state = TimerState::Idle;
                        t.repeats_done = 0;
                    }
                }
                Ok(None)
            }
        }
    }

    /// Advances the state machines to `now` and returns one event per timer that reached zero.
    pub fn tick(&mut self, now: Timestamp) -> Vec<TimerEvent> {
        self.tick_inner(now, false)
    }

    fn tick_inner(&mut self, now: Timestamp, force_missed: bool) -> Vec<TimerEvent> {
        let mut events = Vec::new();
        for t in &mut self.timers {
            let TimerState::Running { deadline } = t.state else {
                continue;
            };
            if now < deadline {
                continue;
            }
            let late = until(now, deadline);
            let mut missed = force_missed || late > MISSED_GRACE;
            let restart = match t.repeat {
                Repeat::Once => false,
                Repeat::Times(n) => t.repeats_done < n,
                Repeat::Forever => true,
            };
            if restart {
                t.repeats_done = t.repeats_done.saturating_add(1);
                let next = add(deadline, t.duration);
                t.state = if next > now {
                    TimerState::Running { deadline: next }
                } else {
                    // Whole cycles were skipped (asleep / closed): do not replay them, start a fresh one.
                    missed = true;
                    TimerState::Running {
                        deadline: add(now, t.duration),
                    }
                };
            } else {
                t.state = TimerState::Elapsed {
                    at: deadline,
                    missed,
                };
            }
            events.push(TimerEvent {
                id: t.id,
                name: t.name.clone(),
                missed,
                restarted: restart,
            });
        }
        events
    }

    /// Reacts to a wall-clock discontinuity reported by [`ClockWatch`](crate::ClockWatch).
    ///
    /// * **Backward** jump (clock set earlier): every running deadline moves later by the same amount, so the
    ///   time *remaining* is preserved. Otherwise the user would silently gain time.
    /// * **Forward** jump (clock set later, or the PC slept): deadlines are left alone. A timer is an alarm for a
    ///   real moment, so one that is now overdue fires on the next tick and is marked *missed*.
    ///
    /// The two cannot be told apart for a forward jump without OS power events; ADR-0007 records this choice.
    pub fn on_clock_jump(&mut self, jump: &ClockJump) {
        if jump.kind != JumpKind::Backward {
            return;
        }
        for t in &mut self.timers {
            if let TimerState::Running { deadline } = &mut t.state {
                *deadline = add(*deadline, jump.magnitude);
            }
        }
    }

    /// Read-only views for display.
    #[must_use]
    pub fn views(&self, now: Timestamp) -> Vec<TimerView> {
        self.timers.iter().map(|t| view(t, now)).collect()
    }

    /// Plain-data records for persistence.
    #[must_use]
    pub fn records(&self) -> Vec<TimerRecord> {
        self.timers
            .iter()
            .map(|t| TimerRecord {
                id: t.id.0,
                name: t.name.clone(),
                duration_ms: u64::try_from(t.duration.as_millis()).unwrap_or(u64::MAX),
                repeat: t.repeat,
                repeats_done: t.repeats_done,
                state: match t.state {
                    TimerState::Idle => RecordState::Idle,
                    TimerState::Running { deadline } => RecordState::Running {
                        deadline_ms: deadline.as_millisecond(),
                    },
                    TimerState::Paused { remaining } => RecordState::Paused {
                        remaining_ms: u64::try_from(remaining.as_millis()).unwrap_or(u64::MAX),
                    },
                    TimerState::Elapsed { at, missed } => RecordState::Elapsed {
                        at_ms: at.as_millisecond(),
                        missed,
                    },
                },
            })
            .collect()
    }

    /// Rebuilds a set from stored records at start-up, treating them as **untrusted**: excess timers are dropped,
    /// duplicate ids skipped, names sanitised, durations/repeats clamped, out-of-range instants discarded.
    ///
    /// A timer that was running and whose deadline passed while the app was closed fires **once** and is marked
    /// *missed*; the returned events say which.
    #[must_use]
    pub fn restore(records: Vec<TimerRecord>, now: Timestamp) -> (Self, Vec<TimerEvent>) {
        let mut set = Self::new();
        for r in records.into_iter().take(MAX_TIMERS * 4) {
            if set.timers.len() >= MAX_TIMERS {
                break;
            }
            let id = TimerId(r.id);
            if set.timers.iter().any(|t| t.id == id) {
                continue;
            }
            let duration = Duration::from_millis(r.duration_ms).clamp(MIN_DURATION, MAX_DURATION);
            let ts = |ms: i64| Timestamp::from_millisecond(ms).ok();
            let state = match r.state {
                RecordState::Idle => TimerState::Idle,
                RecordState::Running { deadline_ms } => ts(deadline_ms)
                    .map_or(TimerState::Idle, |deadline| TimerState::Running {
                        deadline,
                    }),
                RecordState::Paused { remaining_ms } => TimerState::Paused {
                    remaining: Duration::from_millis(remaining_ms).min(duration),
                },
                RecordState::Elapsed { at_ms, missed } => {
                    ts(at_ms).map_or(TimerState::Idle, |at| TimerState::Elapsed { at, missed })
                }
            };
            set.next_id = set.next_id.max(r.id.saturating_add(1));
            set.timers.push(Timer {
                id,
                name: sanitize_name(&r.name),
                duration,
                repeat: clamp_repeat(r.repeat),
                repeats_done: r.repeats_done.min(MAX_REPEATS),
                state,
            });
        }
        let events = set.tick_inner(now, true);
        (set, events)
    }
}

fn view(t: &Timer, now: Timestamp) -> TimerView {
    let (remaining, status) = match t.state {
        TimerState::Idle => (t.duration, TimerStatus::Idle),
        TimerState::Running { deadline } => {
            (until(deadline, now).min(t.duration), TimerStatus::Running)
        }
        TimerState::Paused { remaining } => (remaining, TimerStatus::Paused),
        TimerState::Elapsed { missed, .. } => (Duration::ZERO, TimerStatus::Elapsed { missed }),
    };
    let fraction = if t.duration.is_zero() {
        0.0
    } else {
        (1.0 - remaining.as_secs_f64() / t.duration.as_secs_f64()).clamp(0.0, 1.0)
    };
    TimerView {
        id: t.id,
        name: t.name.clone(),
        duration: t.duration,
        remaining,
        fraction,
        status,
        repeat: t.repeat,
        repeats_done: t.repeats_done,
    }
}

/// Failure to parse a user-typed duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseDurationError {
    /// Nothing (or only whitespace) was typed.
    Empty,
    /// The text is not one of the accepted shapes.
    Syntax,
    /// The value is outside [`MIN_DURATION`]..=[`MAX_DURATION`].
    OutOfRange,
}

impl fmt::Display for ParseDurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "enter a duration",
            Self::Syntax => "use 25:00, 1:30:00, 90s, 5m or 1h30m",
            Self::OutOfRange => "duration must be between 00:00:01 and 99:59:59",
        })
    }
}

impl std::error::Error for ParseDurationError {}

/// Parses a duration typed by a person. Accepted shapes (case-insensitive, spaces ignored):
///
/// * `MM:SS` and `H:MM:SS` — `25:00`, `1:30:00`
/// * unit groups — `90s`, `5m`, `1h30m`, `2h 15m 10s`
/// * a bare number — minutes (`25` = 25 minutes)
///
/// Input longer than 32 bytes is rejected before any work is done, and all arithmetic is checked.
///
/// # Errors
/// [`ParseDurationError`] describing why the text was refused.
pub fn parse_duration(text: &str) -> Result<Duration, ParseDurationError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ParseDurationError::Empty);
    }
    if text.len() > 32 || !text.is_ascii() {
        return Err(ParseDurationError::Syntax);
    }
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();

    let secs = if compact.contains(':') {
        parse_colon(&compact)?
    } else if compact.bytes().all(|b| b.is_ascii_digit()) {
        number(&compact)?
            .checked_mul(60)
            .ok_or(ParseDurationError::OutOfRange)?
    } else {
        parse_units(&compact)?
    };
    let d = Duration::from_secs(secs);
    if (MIN_DURATION..=MAX_DURATION).contains(&d) {
        Ok(d)
    } else {
        Err(ParseDurationError::OutOfRange)
    }
}

fn number(s: &str) -> Result<u64, ParseDurationError> {
    if s.is_empty() || s.len() > 9 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ParseDurationError::Syntax);
    }
    s.parse().map_err(|_| ParseDurationError::Syntax)
}

fn parse_colon(s: &str) -> Result<u64, ParseDurationError> {
    let parts: Vec<&str> = s.split(':').collect();
    let nums: Vec<u64> = parts.iter().map(|p| number(p)).collect::<Result<_, _>>()?;
    let (h, m, sec) = match nums.as_slice() {
        [m, s] => (0, *m, *s),
        [h, m, s] => (*h, *m, *s),
        _ => return Err(ParseDurationError::Syntax),
    };
    // Seconds (and minutes when hours are given) must be in range; `90:00` for minutes is allowed in MM:SS form.
    if sec > 59 || (nums.len() == 3 && m > 59) {
        return Err(ParseDurationError::Syntax);
    }
    h.checked_mul(3600)
        .and_then(|a| m.checked_mul(60).and_then(|b| a.checked_add(b)))
        .and_then(|a| a.checked_add(sec))
        .ok_or(ParseDurationError::OutOfRange)
}

fn parse_units(s: &str) -> Result<u64, ParseDurationError> {
    let mut total: u64 = 0;
    let mut digits = String::new();
    let mut last_rank = 0u8; // h=1, m=2, s=3: units must appear once, in descending order
    for c in s.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let (mult, rank) = match c {
            'h' => (3600, 1),
            'm' => (60, 2),
            's' => (1, 3),
            _ => return Err(ParseDurationError::Syntax),
        };
        if rank <= last_rank {
            return Err(ParseDurationError::Syntax);
        }
        last_rank = rank;
        let n = number(&digits)?;
        digits.clear();
        total = n
            .checked_mul(mult)
            .and_then(|v| total.checked_add(v))
            .ok_or(ParseDurationError::OutOfRange)?;
    }
    if !digits.is_empty() || last_rank == 0 {
        return Err(ParseDurationError::Syntax); // trailing digits without a unit, or no unit at all
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{ManualTimeSource, TimeSource};

    fn clock() -> ManualTimeSource {
        ManualTimeSource::new("2026-03-01T12:00:00Z".parse().unwrap())
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn add_timer(set: &mut TimerSet, now: Timestamp, s: u64, repeat: Repeat) -> TimerId {
        set.apply(
            TimerCommand::Add {
                name: "t".into(),
                duration: secs(s),
                repeat,
            },
            now,
        )
        .unwrap()
        .unwrap()
    }

    fn state(set: &TimerSet, id: TimerId) -> TimerState {
        set.timers().iter().find(|t| t.id == id).unwrap().state
    }

    #[test]
    fn runs_down_and_elapses_once() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 60, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.advance(secs(30));
        assert!(set.tick(c.now_utc()).is_empty());
        assert_eq!(set.views(c.now_utc())[0].remaining, secs(30));
        c.advance(secs(30));
        let ev = set.tick(c.now_utc());
        assert_eq!(ev.len(), 1);
        assert!(!ev[0].missed && !ev[0].restarted);
        assert!(matches!(
            state(&set, id),
            TimerState::Elapsed { missed: false, .. }
        ));
        c.advance(secs(10));
        assert!(set.tick(c.now_utc()).is_empty(), "fires exactly once");
    }

    #[test]
    fn remaining_is_derived_from_the_deadline_not_from_frame_count() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 100, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        // Ten thousand "frames" in which no time passes change nothing.
        for _ in 0..10_000 {
            set.tick(c.now_utc());
        }
        assert_eq!(set.views(c.now_utc())[0].remaining, secs(100));
        c.advance(Duration::from_millis(1500));
        assert_eq!(
            set.views(c.now_utc())[0].remaining,
            Duration::from_millis(98_500)
        );
    }

    #[test]
    fn pause_and_resume_preserve_remaining() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 60, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.advance(secs(20));
        set.apply(TimerCommand::Pause(id), c.now_utc()).unwrap();
        c.advance(secs(1000));
        assert!(set.tick(c.now_utc()).is_empty(), "paused timers never fire");
        assert_eq!(set.views(c.now_utc())[0].remaining, secs(40));
        set.apply(TimerCommand::Resume(id), c.now_utc()).unwrap();
        c.advance(secs(40));
        assert_eq!(set.tick(c.now_utc()).len(), 1);
    }

    #[test]
    fn wrong_state_commands_are_refused_and_change_nothing() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 60, Repeat::Once);
        let before = set.clone();
        assert_eq!(
            set.apply(TimerCommand::Pause(id), c.now_utc()),
            Err(TimerError::WrongState)
        );
        assert_eq!(
            set.apply(TimerCommand::Resume(id), c.now_utc()),
            Err(TimerError::WrongState)
        );
        assert_eq!(
            set.apply(TimerCommand::Acknowledge(id), c.now_utc()),
            Err(TimerError::WrongState)
        );
        assert_eq!(
            set.apply(TimerCommand::Start(TimerId(99)), c.now_utc()),
            Err(TimerError::UnknownId)
        );
        assert_eq!(set, before);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        assert_eq!(
            set.apply(TimerCommand::Start(id), c.now_utc()),
            Err(TimerError::WrongState)
        );
    }

    #[test]
    fn late_noticing_marks_missed() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 60, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.advance(secs(60) + MISSED_GRACE + Duration::from_millis(1));
        let ev = set.tick(c.now_utc());
        assert!(ev[0].missed);
        // "at" is the deadline, not the moment it was noticed.
        let TimerState::Elapsed { at, .. } = state(&set, id) else {
            panic!("elapsed")
        };
        assert_eq!(at, "2026-03-01T12:01:00Z".parse().unwrap());
    }

    #[test]
    fn acknowledge_and_restart_from_elapsed() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 5, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.advance(secs(5));
        set.tick(c.now_utc());
        set.apply(TimerCommand::Acknowledge(id), c.now_utc())
            .unwrap();
        assert_eq!(state(&set, id), TimerState::Idle);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.advance(secs(5));
        set.tick(c.now_utc());
        // Starting an elapsed timer directly restarts it too.
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        assert!(matches!(state(&set, id), TimerState::Running { .. }));
        set.apply(TimerCommand::AcknowledgeAll, c.now_utc())
            .unwrap();
        assert!(matches!(state(&set, id), TimerState::Running { .. }));
    }

    #[test]
    fn repeat_times_fires_n_plus_one_then_waits() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 10, Repeat::Times(2));
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        let mut restarts = 0;
        let mut finals = 0;
        for _ in 0..3 {
            c.advance(secs(10));
            for e in set.tick(c.now_utc()) {
                if e.restarted {
                    restarts += 1;
                } else {
                    finals += 1;
                }
            }
        }
        assert_eq!((restarts, finals), (2, 1));
        assert!(matches!(state(&set, id), TimerState::Elapsed { .. }));
    }

    #[test]
    fn repeating_timer_does_not_replay_skipped_cycles() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 10, Repeat::Forever);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.advance(secs(10_000)); // asleep for ~1000 cycles
        let ev = set.tick(c.now_utc());
        assert_eq!(ev.len(), 1, "one event, not a thousand");
        assert!(ev[0].missed && ev[0].restarted);
        assert_eq!(set.views(c.now_utc())[0].remaining, secs(10));
    }

    #[test]
    fn backward_clock_jump_preserves_remaining() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 600, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        // The wall clock is set one hour back: without the rebase the timer would now have 4200 s left.
        c.set_utc(
            c.now_utc()
                .checked_sub(SignedDuration::from_secs(3600))
                .unwrap(),
        );
        set.on_clock_jump(&ClockJump {
            kind: JumpKind::Backward,
            magnitude: secs(3600),
        });
        assert_eq!(set.views(c.now_utc())[0].remaining, secs(600));
        assert!(set.tick(c.now_utc()).is_empty());
    }

    #[test]
    fn forward_clock_jump_leaves_deadlines_absolute_so_overdue_timers_fire_as_missed() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 600, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.set_utc(
            c.now_utc()
                .checked_add(SignedDuration::from_secs(3600))
                .unwrap(),
        );
        set.on_clock_jump(&ClockJump {
            kind: JumpKind::Forward,
            magnitude: secs(3600),
        });
        let ev = set.tick(c.now_utc());
        assert_eq!(ev.len(), 1);
        assert!(ev[0].missed);
    }

    #[test]
    fn limits_are_enforced() {
        let now = clock().now_utc();
        let mut set = TimerSet::new();
        for _ in 0..MAX_TIMERS {
            add_timer(&mut set, now, 5, Repeat::Once);
        }
        let add = |d| TimerCommand::Add {
            name: "x".into(),
            duration: d,
            repeat: Repeat::Once,
        };
        assert_eq!(set.apply(add(secs(5)), now), Err(TimerError::TooMany));
        let mut set = TimerSet::new();
        assert_eq!(
            set.apply(add(Duration::ZERO), now),
            Err(TimerError::InvalidDuration)
        );
        assert_eq!(
            set.apply(add(MAX_DURATION + secs(1)), now),
            Err(TimerError::InvalidDuration)
        );
        assert!(set.apply(add(MAX_DURATION), now).is_ok());
        assert!(set.apply(add(MIN_DURATION), now).is_ok());
    }

    #[test]
    fn add_and_start_creates_a_running_timer_or_nothing() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = set
            .apply(
                TimerCommand::AddAndStart {
                    name: "Tea".into(),
                    duration: secs(180),
                    repeat: Repeat::Once,
                },
                c.now_utc(),
            )
            .unwrap()
            .unwrap();
        assert!(matches!(state(&set, id), TimerState::Running { .. }));
        // An invalid duration must not leave a half-created timer behind.
        let before = set.clone();
        let bad = TimerCommand::AddAndStart {
            name: "x".into(),
            duration: Duration::ZERO,
            repeat: Repeat::Once,
        };
        assert_eq!(
            set.apply(bad, c.now_utc()),
            Err(TimerError::InvalidDuration)
        );
        assert_eq!(set, before);
    }

    #[test]
    fn names_are_sanitised() {
        assert_eq!(sanitize_name("  Tea\u{0}\n time  "), "Tea time");
        assert_eq!(sanitize_name(""), DEFAULT_NAME);
        assert_eq!(sanitize_name("\u{7}\u{1b}[31m"), "[31m");
        assert_eq!(
            sanitize_name(&"x".repeat(10_000)).chars().count(),
            MAX_NAME_CHARS
        );
        assert_eq!(
            sanitize_name("é".repeat(40).as_str()).chars().count(),
            MAX_NAME_CHARS
        );
    }

    #[test]
    fn ids_are_not_reused_after_removal() {
        let now = clock().now_utc();
        let mut set = TimerSet::new();
        let a = add_timer(&mut set, now, 5, Repeat::Once);
        set.apply(TimerCommand::Remove(a), now).unwrap();
        let b = add_timer(&mut set, now, 5, Repeat::Once);
        assert_ne!(a, b);
    }

    #[test]
    fn next_wakeup_is_the_earliest_running_deadline() {
        let c = clock();
        let mut set = TimerSet::new();
        assert_eq!(set.next_wakeup(c.now_utc()), None);
        let a = add_timer(&mut set, c.now_utc(), 100, Repeat::Once);
        let b = add_timer(&mut set, c.now_utc(), 30, Repeat::Once);
        let _idle = add_timer(&mut set, c.now_utc(), 1, Repeat::Once);
        set.apply(TimerCommand::Start(a), c.now_utc()).unwrap();
        set.apply(TimerCommand::Start(b), c.now_utc()).unwrap();
        assert_eq!(set.next_wakeup(c.now_utc()), Some(secs(30)));
    }

    // ---- persistence / restart recovery -------------------------------------------------

    #[test]
    fn records_round_trip_through_restore() {
        let c = clock();
        let mut set = TimerSet::new();
        let a = add_timer(&mut set, c.now_utc(), 600, Repeat::Times(3));
        let b = add_timer(&mut set, c.now_utc(), 60, Repeat::Once);
        let _idle = add_timer(&mut set, c.now_utc(), 5, Repeat::Forever);
        set.apply(TimerCommand::Start(a), c.now_utc()).unwrap();
        set.apply(TimerCommand::Start(b), c.now_utc()).unwrap();
        c.advance(secs(10));
        set.apply(TimerCommand::Pause(b), c.now_utc()).unwrap();
        let (back, events) = TimerSet::restore(set.records(), c.now_utc());
        assert!(events.is_empty());
        assert_eq!(back, set);
    }

    #[test]
    fn timer_that_elapsed_while_closed_fires_once_as_missed() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 60, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        let saved = set.records();
        c.advance(secs(3600)); // app closed for an hour
        let (restored, events) = TimerSet::restore(saved.clone(), c.now_utc());
        assert_eq!(events.len(), 1);
        assert!(events[0].missed);
        assert!(matches!(
            state(&restored, id),
            TimerState::Elapsed { missed: true, .. }
        ));
        // A second restart from the *same* stored state still reports it once per restore, but the
        // restored+saved state (now Elapsed) does not fire again.
        let (again, ev2) = TimerSet::restore(restored.records(), c.now_utc());
        assert!(ev2.is_empty());
        assert_eq!(again, restored);
    }

    #[test]
    fn restore_just_before_deadline_keeps_running() {
        let c = clock();
        let mut set = TimerSet::new();
        let id = add_timer(&mut set, c.now_utc(), 60, Repeat::Once);
        set.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        c.advance(secs(59));
        let (restored, events) = TimerSet::restore(set.records(), c.now_utc());
        assert!(events.is_empty());
        assert_eq!(restored.views(c.now_utc())[0].remaining, secs(1));
    }

    #[test]
    fn restore_treats_records_as_hostile() {
        let now = clock().now_utc();
        let rec = |id: u32, name: &str, ms: u64, state| TimerRecord {
            id,
            name: name.into(),
            duration_ms: ms,
            repeat: Repeat::Times(u32::MAX),
            repeats_done: u32::MAX,
            state,
        };
        let mut records = vec![
            rec(1, "ok", 5000, RecordState::Idle),
            rec(1, "duplicate id", 5000, RecordState::Idle),
            rec(
                2,
                "\u{0}\u{1b}evil\n",
                u64::MAX,
                RecordState::Paused {
                    remaining_ms: u64::MAX,
                },
            ),
            rec(
                3,
                "bad ts",
                0,
                RecordState::Running {
                    deadline_ms: i64::MAX,
                },
            ),
            rec(
                u32::MAX,
                "max id",
                1000,
                RecordState::Elapsed {
                    at_ms: i64::MIN,
                    missed: true,
                },
            ),
        ];
        for i in 0..200 {
            records.push(rec(1000 + i, "flood", 5000, RecordState::Idle));
        }
        let (set, _) = TimerSet::restore(records, now);
        assert_eq!(set.len(), MAX_TIMERS);
        let by = |id| set.timers().iter().find(|t| t.id == TimerId(id)).unwrap();
        assert_eq!(by(2).name, "evil");
        assert_eq!(by(2).duration, MAX_DURATION);
        assert_eq!(
            by(2).state,
            TimerState::Paused {
                remaining: MAX_DURATION
            }
        );
        assert_eq!(by(1).repeat, Repeat::Times(MAX_REPEATS));
        assert_eq!(by(1).repeats_done, MAX_REPEATS);
        assert_eq!(by(3).duration, MIN_DURATION);
        assert_eq!(
            by(3).state,
            TimerState::Idle,
            "out-of-range timestamps are discarded"
        );
        // A new timer after restoring must not collide with a stored id.
        let mut set = set;
        set.timers.truncate(2);
        let id = add_timer(&mut set, now, 5, Repeat::Once);
        assert!(set.timers().iter().filter(|t| t.id == id).count() == 1);
    }

    // ---- duration parsing ---------------------------------------------------------------

    #[test]
    fn parses_common_shapes() {
        for (text, want) in [
            ("25:00", 1500),
            ("1:30:00", 5400),
            ("90s", 90),
            ("5m", 300),
            ("1h30m", 5400),
            ("2H 15M 10S", 8110),
            ("25", 1500),
            ("  7  ", 420),
            ("0:01", 1),
            ("90:00", 5400),
            ("99:59:59", 359_999),
        ] {
            assert_eq!(parse_duration(text), Ok(secs(want)), "{text}");
        }
    }

    #[test]
    fn rejects_bad_and_hostile_input() {
        assert_eq!(parse_duration(""), Err(ParseDurationError::Empty));
        assert_eq!(parse_duration("   "), Err(ParseDurationError::Empty));
        for bad in [
            "abc", "1:2:3:4", "1:60", "1:60:00", "5m1h", "5m5m", "-5m", "+5m", "1.5m", "m", "h5",
            "5 x", ":", "1::2", "١٢", "5ｍ",
        ] {
            assert_eq!(
                parse_duration(bad),
                Err(ParseDurationError::Syntax),
                "{bad:?}"
            );
        }
        assert_eq!(parse_duration("0"), Err(ParseDurationError::OutOfRange));
        assert_eq!(parse_duration("0s"), Err(ParseDurationError::OutOfRange));
        assert_eq!(
            parse_duration("100:00:00"),
            Err(ParseDurationError::OutOfRange)
        );
        assert_eq!(
            parse_duration("999999999h"),
            Err(ParseDurationError::OutOfRange)
        );
        assert_eq!(
            parse_duration(&"9".repeat(500)),
            Err(ParseDurationError::Syntax)
        );
        assert_eq!(
            parse_duration("99999999999999999999m"),
            Err(ParseDurationError::Syntax)
        );
    }
}
