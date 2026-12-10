//! Stopwatch: a monotonic-clock state machine with laps and a bounded session history.
//!
//! Elapsed time is `accumulated + (monotonic_now - started_at)`. It deliberately uses the **monotonic** clock, so
//! wall-clock changes (NTP, manual edits, DST) can never alter a measurement (ADR-0006). The monotonic clock does
//! not count time the PC spends asleep; that is documented behaviour.
//!
//! Bounds: elapsed time saturates at [`MAX_ELAPSED`] (99:59:59.99), at most [`MAX_LAPS`] laps are kept, and the
//! session history ring holds [`MAX_HISTORY`] entries.

use std::time::Duration;

use jiff::Timestamp;

/// Elapsed time is capped here (what the display can show).
pub const MAX_ELAPSED: Duration = Duration::from_millis((99 * 3600 + 59 * 60 + 59) * 1000 + 990);
/// Most laps kept for one run.
pub const MAX_LAPS: usize = 200;
/// Most finished sessions kept in the history.
pub const MAX_HISTORY: usize = 50;

/// One recorded lap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lap {
    /// 1-based lap number.
    pub index: u32,
    /// Time since the previous lap (or since the start).
    pub split: Duration,
    /// Total elapsed time at the moment of the lap.
    pub total: Duration,
}

/// A finished (reset) stopwatch run, kept in the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    /// Wall-clock moment the run was reset/ended, Unix milliseconds.
    pub ended_ms: i64,
    /// Total elapsed time of the run.
    pub total: Duration,
    /// Number of laps recorded.
    pub laps: u32,
}

/// Where the stopwatch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopwatchState {
    /// Zero, not started.
    Idle,
    /// Counting.
    Running {
        /// Monotonic reading at the last start/resume.
        since: Duration,
        /// Time banked before `since`.
        accumulated: Duration,
    },
    /// Stopped with a banked total.
    Paused {
        /// Banked total.
        accumulated: Duration,
    },
}

/// A request to change the stopwatch (what the UI sends via the shell).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopwatchCommand {
    /// Start if stopped, pause if running.
    Toggle,
    /// Record a lap (only while running).
    Lap,
    /// Stop and clear the run, archiving it in the history.
    Reset,
    /// Forget the session history.
    ClearHistory,
}

/// The stopwatch.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stopwatch {
    state: Option<StopwatchState>,
    laps: Vec<Lap>,
    history: Vec<Session>,
}

/// Read-only description for display.
#[derive(Debug, Clone, PartialEq)]
pub struct StopwatchView {
    /// Total elapsed time.
    pub elapsed: Duration,
    /// Whether it is counting.
    pub running: bool,
    /// Whether it is stopped at a non-zero value.
    pub paused: bool,
    /// Time since the last lap (or start): the running split.
    pub current_split: Duration,
    /// Laps, oldest first.
    pub laps: Vec<Lap>,
    /// Finished sessions, oldest first.
    pub history: Vec<Session>,
}

/// Plain-data persisted form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopwatchRecord {
    /// Whether it was running when saved.
    pub running: bool,
    /// Elapsed milliseconds at save time (0 means idle).
    pub elapsed_ms: u64,
    /// Wall-clock moment of saving, Unix ms (to account for time the app was closed while running).
    pub saved_ms: i64,
    /// Laps as `(split_ms, total_ms)`.
    pub laps: Vec<(u64, u64)>,
    /// History as `(ended_ms, total_ms, laps)`.
    pub history: Vec<(i64, u64, u32)>,
}

impl Stopwatch {
    /// A stopped stopwatch at zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> StopwatchState {
        self.state.unwrap_or(StopwatchState::Idle)
    }

    /// Whether it is counting.
    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(self.state(), StopwatchState::Running { .. })
    }

    /// Total elapsed time at monotonic reading `mono`.
    #[must_use]
    pub fn elapsed(&self, mono: Duration) -> Duration {
        match self.state() {
            StopwatchState::Idle => Duration::ZERO,
            StopwatchState::Paused { accumulated } => accumulated,
            StopwatchState::Running { since, accumulated } => accumulated
                .saturating_add(mono.saturating_sub(since))
                .min(MAX_ELAPSED),
        }
    }

    /// Starts or resumes. No effect if already running.
    pub fn start(&mut self, mono: Duration) {
        match self.state() {
            StopwatchState::Idle => {
                self.state = Some(StopwatchState::Running {
                    since: mono,
                    accumulated: Duration::ZERO,
                });
            }
            StopwatchState::Paused { accumulated } => {
                self.state = Some(StopwatchState::Running {
                    since: mono,
                    accumulated,
                });
            }
            StopwatchState::Running { .. } => {}
        }
    }

    /// Pauses. No effect unless running.
    pub fn pause(&mut self, mono: Duration) {
        if self.is_running() {
            self.state = Some(StopwatchState::Paused {
                accumulated: self.elapsed(mono),
            });
        }
    }

    /// Start/pause toggle (the Space key).
    pub fn toggle(&mut self, mono: Duration) {
        if self.is_running() {
            self.pause(mono);
        } else {
            self.start(mono);
        }
    }

    /// Records a lap while running. Returns it, or `None` if not running or [`MAX_LAPS`] is reached.
    pub fn lap(&mut self, mono: Duration) -> Option<Lap> {
        if !self.is_running() || self.laps.len() >= MAX_LAPS {
            return None;
        }
        let total = self.elapsed(mono);
        let previous = self.laps.last().map_or(Duration::ZERO, |l| l.total);
        let lap = Lap {
            index: u32::try_from(self.laps.len() + 1).unwrap_or(u32::MAX),
            split: total.saturating_sub(previous),
            total,
        };
        self.laps.push(lap);
        Some(lap)
    }

    /// Stops and clears the run. A run with non-zero elapsed time is pushed to the history (oldest dropped once
    /// [`MAX_HISTORY`] is exceeded). `now_utc` timestamps the history entry.
    pub fn reset(&mut self, mono: Duration, now_utc: Timestamp) {
        let total = self.elapsed(mono);
        if !total.is_zero() {
            if self.history.len() >= MAX_HISTORY {
                self.history.remove(0);
            }
            self.history.push(Session {
                ended_ms: now_utc.as_millisecond(),
                total,
                laps: u32::try_from(self.laps.len()).unwrap_or(u32::MAX),
            });
        }
        self.state = Some(StopwatchState::Idle);
        self.laps.clear();
    }

    /// Executes a [`StopwatchCommand`].
    pub fn apply(&mut self, cmd: StopwatchCommand, mono: Duration, now_utc: Timestamp) {
        match cmd {
            StopwatchCommand::Toggle => self.toggle(mono),
            StopwatchCommand::Lap => {
                self.lap(mono);
            }
            StopwatchCommand::Reset => self.reset(mono, now_utc),
            StopwatchCommand::ClearHistory => self.clear_history(),
        }
    }

    /// Forgets the session history.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Display view at monotonic reading `mono`.
    #[must_use]
    pub fn view(&self, mono: Duration) -> StopwatchView {
        let elapsed = self.elapsed(mono);
        let last = self.laps.last().map_or(Duration::ZERO, |l| l.total);
        StopwatchView {
            elapsed,
            running: self.is_running(),
            paused: matches!(self.state(), StopwatchState::Paused { .. }),
            current_split: elapsed.saturating_sub(last),
            laps: self.laps.clone(),
            history: self.history.clone(),
        }
    }

    /// Persistable form. `now_utc` is recorded so a run that was *running* when the app closed can be advanced by
    /// the wall-clock time that passed (see [`restore`](Self::restore)).
    #[must_use]
    pub fn record(&self, mono: Duration, now_utc: Timestamp) -> StopwatchRecord {
        StopwatchRecord {
            running: self.is_running(),
            elapsed_ms: u64::try_from(self.elapsed(mono).as_millis()).unwrap_or(u64::MAX),
            saved_ms: now_utc.as_millisecond(),
            laps: self
                .laps
                .iter()
                .map(|l| (millis(l.split), millis(l.total)))
                .collect(),
            history: self
                .history
                .iter()
                .map(|s| (s.ended_ms, millis(s.total), s.laps))
                .collect(),
        }
    }

    /// Rebuilds from an **untrusted** record: elapsed and laps are capped, counts bounded, and lap totals forced to
    /// be non-decreasing. A stopwatch that was running continues, advanced by the wall-clock time since it was saved
    /// (clamped to `0..=MAX_ELAPSED`, so a hostile or wrong clock cannot inflate it beyond the display range).
    #[must_use]
    pub fn restore(rec: &StopwatchRecord, mono: Duration, now_utc: Timestamp) -> Self {
        let cap = |ms: u64| Duration::from_millis(ms).min(MAX_ELAPSED);
        let mut elapsed = cap(rec.elapsed_ms);
        if rec.running {
            let away = now_utc.as_millisecond().saturating_sub(rec.saved_ms).clamp(
                0,
                i64::try_from(MAX_ELAPSED.as_millis()).unwrap_or(i64::MAX),
            );
            elapsed = elapsed
                .saturating_add(Duration::from_millis(u64::try_from(away).unwrap_or(0)))
                .min(MAX_ELAPSED);
        }
        let mut sw = Self::new();
        let mut prev = Duration::ZERO;
        for (i, (split, total)) in rec.laps.iter().take(MAX_LAPS).enumerate() {
            let total = cap(*total).max(prev).min(elapsed.max(prev));
            sw.laps.push(Lap {
                index: u32::try_from(i + 1).unwrap_or(u32::MAX),
                split: cap(*split).min(total),
                total,
            });
            prev = total;
        }
        for (ended_ms, total, laps) in rec.history.iter().rev().take(MAX_HISTORY).rev() {
            sw.history.push(Session {
                ended_ms: *ended_ms,
                total: cap(*total),
                laps: (*laps).min(u32::try_from(MAX_LAPS).unwrap_or(200)),
            });
        }
        sw.state = Some(if elapsed.is_zero() {
            StopwatchState::Idle
        } else if rec.running {
            StopwatchState::Running {
                since: mono,
                accumulated: elapsed,
            }
        } else {
            StopwatchState::Paused {
                accumulated: elapsed,
            }
        });
        sw
    }
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{ManualTimeSource, TimeSource};

    fn clock() -> ManualTimeSource {
        ManualTimeSource::new("2026-03-01T12:00:00Z".parse().unwrap())
    }
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn start_pause_resume_accumulates_only_while_running() {
        let c = clock();
        let mut sw = Stopwatch::new();
        assert_eq!(sw.elapsed(c.monotonic()), Duration::ZERO);
        sw.start(c.monotonic());
        c.advance(ms(1500));
        sw.pause(c.monotonic());
        c.advance(ms(60_000));
        assert_eq!(sw.elapsed(c.monotonic()), ms(1500));
        sw.start(c.monotonic());
        c.advance(ms(500));
        assert_eq!(sw.elapsed(c.monotonic()), ms(2000));
    }

    #[test]
    fn wall_clock_changes_do_not_affect_elapsed() {
        let c = clock();
        let mut sw = Stopwatch::new();
        sw.start(c.monotonic());
        c.advance(ms(1000));
        c.set_utc("1999-01-01T00:00:00Z".parse().unwrap()); // wall clock jumps; monotonic is untouched
        assert_eq!(sw.elapsed(c.monotonic()), ms(1000));
    }

    #[test]
    fn toggle_and_idempotent_start() {
        let c = clock();
        let mut sw = Stopwatch::new();
        sw.toggle(c.monotonic());
        assert!(sw.is_running());
        c.advance(ms(100));
        sw.start(c.monotonic()); // already running: must not restart the measurement
        c.advance(ms(100));
        assert_eq!(sw.elapsed(c.monotonic()), ms(200));
        sw.toggle(c.monotonic());
        assert!(!sw.is_running());
        sw.pause(c.monotonic()); // no-op
        assert_eq!(sw.elapsed(c.monotonic()), ms(200));
    }

    #[test]
    fn laps_record_splits_and_totals() {
        let c = clock();
        let mut sw = Stopwatch::new();
        assert!(sw.lap(c.monotonic()).is_none(), "no laps while idle");
        sw.start(c.monotonic());
        c.advance(ms(1000));
        let l1 = sw.lap(c.monotonic()).unwrap();
        c.advance(ms(2500));
        let l2 = sw.lap(c.monotonic()).unwrap();
        assert_eq!((l1.index, l1.split, l1.total), (1, ms(1000), ms(1000)));
        assert_eq!((l2.index, l2.split, l2.total), (2, ms(2500), ms(3500)));
        c.advance(ms(300));
        assert_eq!(sw.view(c.monotonic()).current_split, ms(300));
        sw.pause(c.monotonic());
        assert!(sw.lap(c.monotonic()).is_none(), "no laps while paused");
    }

    #[test]
    fn laps_are_capped() {
        let c = clock();
        let mut sw = Stopwatch::new();
        sw.start(c.monotonic());
        for _ in 0..MAX_LAPS + 50 {
            c.advance(ms(10));
            sw.lap(c.monotonic());
        }
        assert_eq!(sw.view(c.monotonic()).laps.len(), MAX_LAPS);
    }

    #[test]
    fn elapsed_saturates_at_display_range() {
        let c = clock();
        let mut sw = Stopwatch::new();
        sw.start(c.monotonic());
        c.advance(Duration::from_secs(10_000_000));
        assert_eq!(sw.elapsed(c.monotonic()), MAX_ELAPSED);
    }

    #[test]
    fn reset_archives_non_zero_runs_in_a_bounded_ring() {
        let c = clock();
        let mut sw = Stopwatch::new();
        sw.reset(c.monotonic(), c.now_utc());
        assert!(
            sw.view(c.monotonic()).history.is_empty(),
            "zero runs are not archived"
        );
        for i in 1..=(MAX_HISTORY as u64 + 5) {
            sw.start(c.monotonic());
            c.advance(ms(i * 10));
            sw.lap(c.monotonic());
            sw.reset(c.monotonic(), c.now_utc());
        }
        let h = sw.view(c.monotonic()).history;
        assert_eq!(h.len(), MAX_HISTORY);
        assert_eq!(h.last().unwrap().total, ms((MAX_HISTORY as u64 + 5) * 10));
        assert_eq!(h.last().unwrap().laps, 1);
        assert_eq!(h[0].total, ms(60), "oldest entries were dropped");
        assert_eq!(sw.elapsed(c.monotonic()), Duration::ZERO);
        assert!(sw.view(c.monotonic()).laps.is_empty());
    }

    #[test]
    fn record_round_trips_paused_state() {
        let c = clock();
        let mut sw = Stopwatch::new();
        sw.start(c.monotonic());
        c.advance(ms(1200));
        sw.lap(c.monotonic());
        c.advance(ms(800));
        sw.pause(c.monotonic());
        let rec = sw.record(c.monotonic(), c.now_utc());
        c.advance(Duration::from_secs(3600));
        let back = Stopwatch::restore(&rec, c.monotonic(), c.now_utc());
        assert_eq!(back.view(c.monotonic()), sw.view(c.monotonic()));
    }

    #[test]
    fn running_stopwatch_catches_up_by_time_the_app_was_closed() {
        let c = clock();
        let mut sw = Stopwatch::new();
        sw.start(c.monotonic());
        c.advance(ms(5000));
        let rec = sw.record(c.monotonic(), c.now_utc());
        c.advance(Duration::from_secs(60));
        let back = Stopwatch::restore(&rec, c.monotonic(), c.now_utc());
        assert!(back.is_running());
        assert_eq!(back.elapsed(c.monotonic()), ms(65_000));
    }

    #[test]
    fn restore_is_robust_against_hostile_records() {
        let c = clock();
        let rec = StopwatchRecord {
            running: true,
            elapsed_ms: u64::MAX,
            saved_ms: i64::MIN, // makes "time away" enormous
            laps: (0..10_000)
                .map(|i| (u64::MAX, if i % 2 == 0 { u64::MAX } else { 0 }))
                .collect(),
            history: (0..10_000).map(|i| (i, u64::MAX, u32::MAX)).collect(),
        };
        let sw = Stopwatch::restore(&rec, c.monotonic(), c.now_utc());
        let v = sw.view(c.monotonic());
        assert_eq!(v.elapsed, MAX_ELAPSED);
        assert_eq!(v.laps.len(), MAX_LAPS);
        assert_eq!(v.history.len(), MAX_HISTORY);
        assert!(
            v.laps.windows(2).all(|w| w[0].total <= w[1].total),
            "lap totals never decrease"
        );
        assert!(
            v.laps
                .iter()
                .all(|l| l.split <= l.total && l.total <= MAX_ELAPSED)
        );
        assert!(
            v.history
                .iter()
                .all(|s| s.total <= MAX_ELAPSED && s.laps <= 200)
        );
        // A clock set to the past after saving must not subtract time.
        let rec2 = StopwatchRecord {
            running: true,
            elapsed_ms: 1000,
            saved_ms: i64::MAX,
            laps: vec![],
            history: vec![],
        };
        let sw2 = Stopwatch::restore(&rec2, c.monotonic(), c.now_utc());
        assert_eq!(sw2.elapsed(c.monotonic()), ms(1000));
    }
}
