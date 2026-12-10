//! Focus mode (Pomodoro): an explicit `Idle → Focus → ShortBreak/LongBreak → …` state machine, an append-only
//! session history, and statistics **derived** from that history (ADR-0009).
//!
//! Design rules, shared with the timers (ADR-0006):
//!
//! * **Deadline-based.** A running phase stores an absolute UTC deadline; the time left is always
//!   `deadline - now`, never decremented per frame, so it is exact at any frame rate and survives a restart.
//! * **Pure.** Every transition is a function of `(state, command | tick, now, settings)`. Nothing here reads a
//!   clock; tests drive it with `ManualTimeSource`.
//! * **Honest statistics.** Only a phase that really ran to its end counts as *completed*. A phase that ended
//!   because the app was closed or the PC slept ([`Outcome::Missed`]) is recorded but never counted, and
//!   statistics are recomputed from the history on demand, never stored (so they cannot drift or be forged by
//!   editing a counter).
//! * **Bounded.** The history keeps at most [`MAX_HISTORY`] entries (oldest dropped); every duration and count
//!   coming from outside is clamped; restored state is validated again here even though `focus-config` already
//!   did (two independent layers).

use std::collections::BTreeSet;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::engine::ClockZone;
use crate::timer::{add, until};
use crate::watch::{ClockJump, JumpKind};

/// Most history entries kept (≈ 130 B each on disk; the full list stays far below the `state.toml` size cap).
pub const MAX_HISTORY: usize = 1000;
/// A phase noticed more than this long after its deadline is [`Outcome::Missed`] (asleep / closed), not completed.
pub const MISSED_GRACE: Duration = Duration::from_secs(5);
/// Shortest and longest accepted lengths, in minutes, per phase kind.
pub const FOCUS_MINUTES: (u64, u64) = (1, 180);
/// Short break length bounds, minutes.
pub const SHORT_BREAK_MINUTES: (u64, u64) = (1, 60);
/// Long break length bounds, minutes.
pub const LONG_BREAK_MINUTES: (u64, u64) = (1, 120);
/// Focus sessions per long break: bounds.
pub const CYCLES: (u32, u32) = (2, 12);
/// Largest daily goal (sessions); `0` means "no goal".
pub const MAX_DAILY_GOAL: u32 = 24;
/// Largest `planned` duration accepted when restoring (the longest phase a setting can produce).
const MAX_PLANNED: Duration = Duration::from_secs(180 * 60);
/// Sessions shown in the "recent" list.
pub const RECENT_COUNT: usize = 8;
/// Days in the weekly chart (today is the last one).
pub const WEEK_DAYS: usize = 7;

/// A phase of the cycle (being idle is not a phase; see [`FocusStatus`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPhase {
    /// Work.
    Focus,
    /// Short rest between focus sessions.
    ShortBreak,
    /// Longer rest after a full cycle.
    LongBreak,
}

impl FocusPhase {
    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "FOCUS",
            Self::ShortBreak => "SHORT BREAK",
            Self::LongBreak => "LONG BREAK",
        }
    }

    /// Whether this is a break.
    #[must_use]
    pub fn is_break(self) -> bool {
        !matches!(self, Self::Focus)
    }
}

/// How a phase ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Ran to its deadline while the app was watching.
    Completed,
    /// Ended early by the user, moving on to the next phase.
    Skipped,
    /// Abandoned by the user (back to idle).
    Stopped,
    /// The deadline passed while the app was closed or the PC slept; it cannot be known whether work happened.
    Missed,
}

impl Outcome {
    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Completed => "DONE",
            Self::Skipped => "SKIPPED",
            Self::Stopped => "STOPPED",
            Self::Missed => "MISSED",
        }
    }
}

/// One finished phase, as kept in the history (plain data; also the persisted form).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusSession {
    /// Which phase it was.
    pub phase: FocusPhase,
    /// How it ended.
    pub outcome: Outcome,
    /// Start, Unix milliseconds (UTC).
    pub started_ms: i64,
    /// End, Unix milliseconds (UTC).
    pub ended_ms: i64,
    /// Length the phase was planned for.
    pub planned_ms: u64,
    /// Time that actually ran (pauses excluded); `0` for [`Outcome::Missed`].
    pub actual_ms: u64,
}

/// The user-configurable lengths and policy. Every accessor clamps, so values from a config file are safe to use
/// directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusSettings {
    /// Focus length.
    pub focus: Duration,
    /// Short break length.
    pub short_break: Duration,
    /// Long break length.
    pub long_break: Duration,
    /// Completed focus sessions before a long break.
    pub cycles_before_long: u32,
    /// Daily goal in completed focus sessions (`0` = none).
    pub daily_goal: u32,
    /// Start the next phase automatically instead of waiting for the user.
    pub auto_advance: bool,
}

impl Default for FocusSettings {
    fn default() -> Self {
        Self {
            focus: Duration::from_secs(25 * 60),
            short_break: Duration::from_secs(5 * 60),
            long_break: Duration::from_secs(15 * 60),
            cycles_before_long: 4,
            daily_goal: 4,
            auto_advance: false,
        }
    }
}

fn clamp_minutes(d: Duration, (lo, hi): (u64, u64)) -> Duration {
    d.clamp(Duration::from_secs(lo * 60), Duration::from_secs(hi * 60))
}

impl FocusSettings {
    /// Planned length of `phase`, clamped to its allowed range.
    #[must_use]
    pub fn duration_of(&self, phase: FocusPhase) -> Duration {
        match phase {
            FocusPhase::Focus => clamp_minutes(self.focus, FOCUS_MINUTES),
            FocusPhase::ShortBreak => clamp_minutes(self.short_break, SHORT_BREAK_MINUTES),
            FocusPhase::LongBreak => clamp_minutes(self.long_break, LONG_BREAK_MINUTES),
        }
    }

    /// Focus sessions per cycle, clamped.
    #[must_use]
    pub fn cycle_len(&self) -> u32 {
        self.cycles_before_long.clamp(CYCLES.0, CYCLES.1)
    }

    /// Daily goal, clamped.
    #[must_use]
    pub fn goal(&self) -> u32 {
        self.daily_goal.min(MAX_DAILY_GOAL)
    }
}

/// A request to change focus mode (what the UI sends through the shell).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusCommand {
    /// Idle → start a focus session; running → pause; paused → resume; waiting → start the next phase.
    Toggle,
    /// End the current phase early and start the next one (a skipped focus session is not counted).
    Skip,
    /// Abandon everything and go idle (the current phase is recorded as stopped; the cycle restarts).
    Stop,
    /// Forget the history (and therefore the statistics).
    ClearHistory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Running { deadline: Timestamp },
    Paused { remaining: Duration },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Active {
        phase: FocusPhase,
        planned: Duration,
        started: Timestamp,
        run: Run,
    },
    /// A phase finished and the next one waits for the user (only when auto-advance is off).
    Waiting {
        next: FocusPhase,
        since: Timestamp,
    },
}

/// Something that happened during [`FocusEngine::tick`] (the shell logs it; the UI derives alerts from the view).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusEvent {
    /// The phase that ended.
    pub phase: FocusPhase,
    /// How it ended.
    pub outcome: Outcome,
    /// The phase that started or is now waiting, if any.
    pub next: Option<FocusPhase>,
}

/// What the engine is doing, for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusStatus {
    /// Nothing running.
    Idle,
    /// A phase is counting down.
    Running,
    /// A phase is paused.
    Paused,
    /// A phase ended; the next one waits for the user (attention needed).
    Waiting,
}

/// Read-only description of the engine for one frame. Cheap to build (no history walk).
#[derive(Debug, Clone, PartialEq)]
pub struct FocusView {
    /// Overall status.
    pub status: FocusStatus,
    /// The phase counting down (or paused); `None` when idle or waiting.
    pub phase: Option<FocusPhase>,
    /// The phase that will start next (waiting: the one awaiting a start; idle: always focus).
    pub next: FocusPhase,
    /// Time left in the active phase (zero when idle/waiting).
    pub remaining: Duration,
    /// Planned length of the active phase (the configured focus length when idle).
    pub planned: Duration,
    /// Fraction of the active phase elapsed, `0.0..=1.0`.
    pub fraction: f64,
    /// 1-based position of the current/next focus session within the cycle.
    pub cycle_position: u32,
    /// Focus sessions per cycle.
    pub cycle_len: u32,
}

impl FocusView {
    /// A view of an idle engine with default settings (for tests and the very first frame).
    #[must_use]
    pub fn idle() -> Self {
        FocusEngine::new().view(Timestamp::UNIX_EPOCH, &FocusSettings::default())
    }
}

/// One line of the "recent" list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentSession {
    /// Local `MM-DD HH:MM` at which the phase ended.
    pub when: String,
    /// Phase.
    pub phase: FocusPhase,
    /// Outcome.
    pub outcome: Outcome,
    /// Time that actually ran.
    pub actual: Duration,
}

/// Statistics derived from the history (never stored).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FocusStats {
    /// Completed focus sessions that ended today (local).
    pub today_sessions: u32,
    /// Focus time that actually ran today, including partial sessions.
    pub today_focus: Duration,
    /// Daily goal in sessions (`0` = none).
    pub goal: u32,
    /// Consecutive local days (ending today, or yesterday if nothing is done yet today) with ≥ 1 completed session.
    pub streak_days: u32,
    /// Completed focus sessions on each of the last [`WEEK_DAYS`] days, oldest first, today last.
    pub week: [u32; WEEK_DAYS],
    /// Completed focus sessions in the kept history.
    pub total_sessions: u32,
    /// Focus time that actually ran in the kept history.
    pub total_focus: Duration,
    /// Newest phases first.
    pub recent: Vec<RecentSession>,
}

/// Plain-data persisted form (`focus-config` stores the equivalent primitives; `app/src/persist.rs` maps).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusRecord {
    /// Where the engine was.
    pub state: RecordState,
    /// Focus sessions completed in the current cycle.
    pub cycle_done: u32,
    /// History, oldest first.
    pub history: Vec<FocusSession>,
}

/// Persisted engine state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordState {
    /// Nothing running.
    Idle,
    /// Counting down to `deadline_ms`.
    Running {
        /// Phase.
        phase: FocusPhase,
        /// Planned length, ms.
        planned_ms: u64,
        /// Start, Unix ms.
        started_ms: i64,
        /// Deadline, Unix ms.
        deadline_ms: i64,
    },
    /// Paused with `remaining_ms` left.
    Paused {
        /// Phase.
        phase: FocusPhase,
        /// Planned length, ms.
        planned_ms: u64,
        /// Start, Unix ms.
        started_ms: i64,
        /// Time left, ms.
        remaining_ms: u64,
    },
    /// Waiting for the user to start `next`.
    Waiting {
        /// The phase awaiting a start.
        next: FocusPhase,
        /// Since when, Unix ms.
        since_ms: i64,
    },
}

/// The focus-mode engine.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusEngine {
    state: State,
    cycle_done: u32,
    history: Vec<FocusSession>,
}

impl Default for FocusEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn ms(ts: Timestamp) -> i64 {
    ts.as_millisecond()
}

fn ts_from(ms: i64) -> Option<Timestamp> {
    Timestamp::from_millisecond(ms).ok()
}

impl FocusEngine {
    /// An idle engine with an empty history.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            cycle_done: 0,
            history: Vec::new(),
        }
    }

    /// Whether a phase is counting down.
    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(
            self.state,
            State::Active {
                run: Run::Running { .. },
                ..
            }
        )
    }

    /// Whether a finished phase awaits the user (drives the alert banner).
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        matches!(self.state, State::Waiting { .. })
    }

    /// The finished-phase history, oldest first.
    #[must_use]
    pub fn history(&self) -> &[FocusSession] {
        &self.history
    }

    /// Time until the running phase reaches its deadline, so the shell can wake exactly then.
    #[must_use]
    pub fn next_wakeup(&self, now: Timestamp) -> Option<Duration> {
        match self.state {
            State::Active {
                run: Run::Running { deadline },
                ..
            } => Some(until(deadline, now)),
            _ => None,
        }
    }

    fn push_history(&mut self, s: FocusSession) {
        self.history.push(s);
        if self.history.len() > MAX_HISTORY {
            let excess = self.history.len() - MAX_HISTORY;
            self.history.drain(..excess); // keep the newest
        }
    }

    /// Records the end of an active phase. Entries with no actual time (stopped/skipped within the same second)
    /// are noise and not recorded.
    fn record(
        &mut self,
        phase: FocusPhase,
        outcome: Outcome,
        planned: Duration,
        started: Timestamp,
        ended: Timestamp,
        actual: Duration,
    ) {
        if outcome != Outcome::Missed && actual < Duration::from_secs(1) {
            return;
        }
        // A backwards clock step can put `ended` before `started`; never store a negative span.
        let ended = ended.max(started);
        self.push_history(FocusSession {
            phase,
            outcome,
            started_ms: ms(started),
            ended_ms: ms(ended),
            planned_ms: millis(planned),
            actual_ms: millis(actual.min(planned)),
        });
    }

    /// What follows `phase` when it ends with `outcome`; updates the cycle counter.
    fn next_after(
        &mut self,
        phase: FocusPhase,
        outcome: Outcome,
        cfg: &FocusSettings,
    ) -> FocusPhase {
        match phase {
            FocusPhase::Focus => {
                if outcome == Outcome::Completed {
                    self.cycle_done = self.cycle_done.saturating_add(1);
                    if self.cycle_done >= cfg.cycle_len() {
                        return FocusPhase::LongBreak;
                    }
                }
                FocusPhase::ShortBreak
            }
            FocusPhase::LongBreak => {
                self.cycle_done = 0;
                FocusPhase::Focus
            }
            FocusPhase::ShortBreak => FocusPhase::Focus,
        }
    }

    fn begin(&mut self, phase: FocusPhase, at: Timestamp, cfg: &FocusSettings) {
        let planned = cfg.duration_of(phase);
        self.state = State::Active {
            phase,
            planned,
            started: at,
            run: Run::Running {
                deadline: add(at, planned),
            },
        };
    }

    /// Time that actually ran in an active phase.
    fn ran(planned: Duration, run: Run, now: Timestamp) -> Duration {
        let left = match run {
            Run::Running { deadline } => until(deadline, now),
            Run::Paused { remaining } => remaining,
        };
        planned.saturating_sub(left.min(planned))
    }

    /// Applies a command. Returns whether anything changed (so the shell knows to persist).
    pub fn apply(&mut self, cmd: FocusCommand, now: Timestamp, cfg: &FocusSettings) -> bool {
        match (cmd, self.state) {
            (FocusCommand::ClearHistory, _) => {
                let changed = !self.history.is_empty();
                self.history.clear();
                changed
            }
            (FocusCommand::Toggle, State::Idle) => {
                self.begin(FocusPhase::Focus, now, cfg);
                true
            }
            (FocusCommand::Toggle, State::Waiting { next, .. }) => {
                self.begin(next, now, cfg);
                true
            }
            (
                FocusCommand::Toggle,
                State::Active {
                    phase,
                    planned,
                    started,
                    run,
                },
            ) => {
                let run = match run {
                    Run::Running { deadline } => Run::Paused {
                        remaining: until(deadline, now).min(planned),
                    },
                    Run::Paused { remaining } => Run::Running {
                        deadline: add(now, remaining),
                    },
                };
                self.state = State::Active {
                    phase,
                    planned,
                    started,
                    run,
                };
                true
            }
            (
                FocusCommand::Skip,
                State::Active {
                    phase,
                    planned,
                    started,
                    run,
                },
            ) => {
                let actual = Self::ran(planned, run, now);
                self.record(phase, Outcome::Skipped, planned, started, now, actual);
                let next = self.next_after(phase, Outcome::Skipped, cfg);
                self.begin(next, now, cfg);
                true
            }
            (FocusCommand::Skip, State::Waiting { next, .. }) => {
                // Nothing is running; "skip" the pending phase by moving on to the one after it.
                let after = self.next_after(next, Outcome::Skipped, cfg);
                self.begin(after, now, cfg);
                true
            }
            (
                FocusCommand::Stop,
                State::Active {
                    phase,
                    planned,
                    started,
                    run,
                },
            ) => {
                let actual = Self::ran(planned, run, now);
                self.record(phase, Outcome::Stopped, planned, started, now, actual);
                self.state = State::Idle;
                self.cycle_done = 0;
                true
            }
            (FocusCommand::Stop, State::Waiting { .. }) => {
                self.state = State::Idle;
                self.cycle_done = 0;
                true
            }
            (FocusCommand::Skip | FocusCommand::Stop, State::Idle) => false,
        }
    }

    /// Advances to `now`: ends the running phase if its deadline has passed.
    pub fn tick(&mut self, now: Timestamp, cfg: &FocusSettings) -> Vec<FocusEvent> {
        self.tick_inner(now, cfg, false)
    }

    fn tick_inner(
        &mut self,
        now: Timestamp,
        cfg: &FocusSettings,
        force_missed: bool,
    ) -> Vec<FocusEvent> {
        let State::Active {
            phase,
            planned,
            started,
            run: Run::Running { deadline },
        } = self.state
        else {
            return Vec::new();
        };
        if now < deadline {
            return Vec::new();
        }
        if force_missed || until(now, deadline) > MISSED_GRACE {
            // Nobody was watching: do not claim the work happened, and do not carry a stale cycle forward.
            self.record(
                phase,
                Outcome::Missed,
                planned,
                started,
                deadline,
                Duration::ZERO,
            );
            self.state = State::Idle;
            self.cycle_done = 0;
            return vec![FocusEvent {
                phase,
                outcome: Outcome::Missed,
                next: None,
            }];
        }
        self.record(
            phase,
            Outcome::Completed,
            planned,
            started,
            deadline,
            planned,
        );
        let next = self.next_after(phase, Outcome::Completed, cfg);
        if cfg.auto_advance {
            // Anchor the next phase at the previous deadline, so chained phases never accumulate drift.
            self.begin(next, deadline, cfg);
        } else {
            self.state = State::Waiting {
                next,
                since: deadline,
            };
        }
        vec![FocusEvent {
            phase,
            outcome: Outcome::Completed,
            next: Some(next),
        }]
    }

    /// Reacts to a wall-clock discontinuity (same policy as timers, ADR-0007): after a **backward** jump the
    /// running deadline moves later by the same amount so the time left is preserved; after a **forward** jump the
    /// deadline stays absolute, so an overdue phase ends as [`Outcome::Missed`] on the next tick.
    pub fn on_clock_jump(&mut self, jump: &ClockJump) {
        if jump.kind != JumpKind::Backward {
            return;
        }
        if let State::Active {
            started,
            run: Run::Running { deadline },
            ..
        } = &mut self.state
        {
            *deadline = add(*deadline, jump.magnitude);
            *started = add(*started, jump.magnitude);
        }
    }

    /// Read-only description for display.
    #[must_use]
    pub fn view(&self, now: Timestamp, cfg: &FocusSettings) -> FocusView {
        let cycle_len = cfg.cycle_len();
        let position = (self.cycle_done + 1).min(cycle_len);
        let mut v = FocusView {
            status: FocusStatus::Idle,
            phase: None,
            next: FocusPhase::Focus,
            remaining: Duration::ZERO,
            planned: cfg.duration_of(FocusPhase::Focus),
            fraction: 0.0,
            cycle_position: position,
            cycle_len,
        };
        match self.state {
            State::Idle => {}
            State::Waiting { next, .. } => {
                v.status = FocusStatus::Waiting;
                v.next = next;
                v.planned = cfg.duration_of(next);
            }
            State::Active {
                phase,
                planned,
                run,
                ..
            } => {
                let (status, remaining) = match run {
                    Run::Running { deadline } => {
                        (FocusStatus::Running, until(deadline, now).min(planned))
                    }
                    Run::Paused { remaining } => (FocusStatus::Paused, remaining.min(planned)),
                };
                v.status = status;
                v.phase = Some(phase);
                v.remaining = remaining;
                v.planned = planned;
                v.fraction = if planned.is_zero() {
                    0.0
                } else {
                    (1.0 - remaining.as_secs_f64() / planned.as_secs_f64()).clamp(0.0, 1.0)
                };
                // During a break the "next" focus session is the following cycle slot; during focus, this one.
                if phase.is_break() {
                    v.next = FocusPhase::Focus;
                }
                if phase == FocusPhase::LongBreak {
                    v.cycle_position = cycle_len;
                } else if phase == FocusPhase::ShortBreak {
                    v.cycle_position = self.cycle_done.clamp(1, cycle_len);
                }
            }
        }
        v
    }

    /// Statistics derived from the history, bucketed by local calendar day in `zone`. Walks the (≤ 1000-entry)
    /// history, so call it only while the numbers are on screen.
    #[must_use]
    pub fn stats(&self, now: Timestamp, zone: &ClockZone, cfg: &FocusSettings) -> FocusStats {
        let tz = zone.time_zone();
        let today = day_key(&tz, now);
        let mut stats = FocusStats {
            goal: cfg.goal(),
            ..FocusStats::default()
        };
        let mut days_with_session = BTreeSet::new();
        let mut total_focus_ms = 0_u64;
        let mut today_focus_ms = 0_u64;
        for s in &self.history {
            if s.phase != FocusPhase::Focus {
                continue;
            }
            let Some(ended) = ts_from(s.ended_ms) else {
                continue;
            };
            let day = day_key(&tz, ended);
            total_focus_ms = total_focus_ms.saturating_add(s.actual_ms);
            if day == today {
                today_focus_ms = today_focus_ms.saturating_add(s.actual_ms);
            }
            if s.outcome == Outcome::Completed {
                stats.total_sessions += 1;
                days_with_session.insert(day);
                if day == today {
                    stats.today_sessions += 1;
                }
                let ago = today.saturating_sub(day);
                if (0..WEEK_DAYS as i64).contains(&ago) {
                    let i = WEEK_DAYS - 1 - usize::try_from(ago).unwrap_or(0);
                    stats.week[i] += 1;
                }
            }
        }
        stats.today_focus = Duration::from_millis(today_focus_ms);
        stats.total_focus = Duration::from_millis(total_focus_ms);
        // Streak: walk back from today (or yesterday when today is still empty) while each day has a session.
        let mut day = if days_with_session.contains(&today) {
            today
        } else {
            today.saturating_sub(1)
        };
        while days_with_session.contains(&day) {
            stats.streak_days += 1;
            day -= 1;
        }
        stats.recent = self
            .history
            .iter()
            .rev()
            .take(RECENT_COUNT)
            .map(|s| RecentSession {
                when: ts_from(s.ended_ms).map_or_else(|| "--".to_owned(), |t| local_stamp(&tz, t)),
                phase: s.phase,
                outcome: s.outcome,
                actual: Duration::from_millis(s.actual_ms),
            })
            .collect();
        stats
    }

    /// Plain-data records for persistence.
    #[must_use]
    pub fn record_state(&self) -> FocusRecord {
        let state = match self.state {
            State::Idle => RecordState::Idle,
            State::Waiting { next, since } => RecordState::Waiting {
                next,
                since_ms: ms(since),
            },
            State::Active {
                phase,
                planned,
                started,
                run,
            } => match run {
                Run::Running { deadline } => RecordState::Running {
                    phase,
                    planned_ms: millis(planned),
                    started_ms: ms(started),
                    deadline_ms: ms(deadline),
                },
                Run::Paused { remaining } => RecordState::Paused {
                    phase,
                    planned_ms: millis(planned),
                    started_ms: ms(started),
                    remaining_ms: millis(remaining),
                },
            },
        };
        FocusRecord {
            state,
            cycle_done: self.cycle_done,
            history: self.history.clone(),
        }
    }

    /// Rebuilds the engine from stored data, validating everything again (the data may have been edited by hand).
    ///
    /// A phase that was running and whose deadline has passed ends as [`Outcome::Missed`] (reported in the returned
    /// events); one still in the future keeps counting down.
    #[must_use]
    pub fn restore(
        rec: &FocusRecord,
        now: Timestamp,
        cfg: &FocusSettings,
    ) -> (Self, Vec<FocusEvent>) {
        let mut e = Self::new();
        e.cycle_done = rec.cycle_done.min(CYCLES.1);
        for s in &rec.history {
            let (Some(started), Some(ended)) = (ts_from(s.started_ms), ts_from(s.ended_ms)) else {
                continue; // an instant outside the representable range: drop the entry
            };
            let planned = s.planned_ms.min(millis(MAX_PLANNED));
            e.history.push(FocusSession {
                phase: s.phase,
                outcome: s.outcome,
                started_ms: ms(started),
                ended_ms: ms(ended.max(started)),
                planned_ms: planned,
                actual_ms: s.actual_ms.min(planned),
            });
        }
        // The history is documented (and displayed) oldest-first, but a hand-edited or merged file need not be:
        // order it by end time, *then* keep the newest MAX_HISTORY.
        e.history.sort_by_key(|h| h.ended_ms);
        if e.history.len() > MAX_HISTORY {
            let excess = e.history.len() - MAX_HISTORY;
            e.history.drain(..excess);
        }
        let planned_of =
            |p: u64| Duration::from_millis(p).clamp(Duration::from_secs(1), MAX_PLANNED);
        e.state = match rec.state {
            RecordState::Idle => State::Idle,
            RecordState::Waiting { next, since_ms } => {
                ts_from(since_ms).map_or(State::Idle, |since| State::Waiting { next, since })
            }
            RecordState::Running {
                phase,
                planned_ms,
                started_ms,
                deadline_ms,
            } => match (ts_from(started_ms), ts_from(deadline_ms)) {
                (Some(started), Some(deadline)) => State::Active {
                    phase,
                    planned: planned_of(planned_ms),
                    started: started.min(deadline),
                    run: Run::Running { deadline },
                },
                _ => State::Idle,
            },
            RecordState::Paused {
                phase,
                planned_ms,
                started_ms,
                remaining_ms,
            } => match ts_from(started_ms) {
                Some(started) => {
                    let planned = planned_of(planned_ms);
                    State::Active {
                        phase,
                        planned,
                        started,
                        run: Run::Paused {
                            remaining: Duration::from_millis(remaining_ms).min(planned),
                        },
                    }
                }
                None => State::Idle,
            },
        };
        let events = e.tick_inner(now, cfg, true);
        (e, events)
    }
}

/// Days since 1970-01-01 of the local calendar date of `ts` in `tz`.
fn day_key(tz: &TimeZone, ts: Timestamp) -> i64 {
    let date = ts.to_zoned_datetime(tz.clone()).date();
    // Midnight UTC of that civil date, divided into whole days: a pure calendar index, independent of DST.
    date.to_zoned_datetime(TimeZone::UTC)
        .map_or(0, |z| z.timestamp().as_second().div_euclid(86_400))
}

fn local_stamp(tz: &TimeZone, ts: Timestamp) -> String {
    let z = ts.to_zoned_datetime(tz.clone());
    format!(
        "{:02}-{:02} {:02}:{:02}",
        z.month(),
        z.day(),
        z.hour(),
        z.minute()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{ManualTimeSource, TimeSource};

    fn clock() -> ManualTimeSource {
        ManualTimeSource::new("2026-03-02T09:00:00Z".parse().unwrap())
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn cfg() -> FocusSettings {
        FocusSettings::default() // 25 / 5 / 15, long break after 4, goal 4, manual advance
    }

    fn utc_zone() -> ClockZone {
        ClockZone::iana("UTC").unwrap()
    }

    /// Runs one full focus phase to completion (the clock is advanced exactly to the deadline).
    fn finish_phase(
        e: &mut FocusEngine,
        c: &ManualTimeSource,
        cfg: &FocusSettings,
    ) -> Vec<FocusEvent> {
        let left = e.next_wakeup(c.now_utc()).unwrap();
        c.advance(left);
        e.tick(c.now_utc(), cfg)
    }

    #[test]
    fn idle_start_runs_a_focus_phase_with_an_exact_deadline() {
        let (c, mut e) = (clock(), FocusEngine::new());
        assert!(e.apply(FocusCommand::Toggle, c.now_utc(), &cfg()));
        let v = e.view(c.now_utc(), &cfg());
        assert_eq!(v.status, FocusStatus::Running);
        assert_eq!(v.phase, Some(FocusPhase::Focus));
        assert_eq!(v.remaining, secs(25 * 60));
        c.advance(secs(60));
        assert_eq!(e.view(c.now_utc(), &cfg()).remaining, secs(24 * 60));
        assert!(e.is_running());
    }

    #[test]
    fn pause_freezes_the_remaining_time_and_resume_continues_it() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        c.advance(secs(600));
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg()); // pause
        assert_eq!(e.view(c.now_utc(), &cfg()).status, FocusStatus::Paused);
        c.advance(secs(3600));
        assert!(e.tick(c.now_utc(), &cfg()).is_empty()); // paused phases never expire
        assert_eq!(e.view(c.now_utc(), &cfg()).remaining, secs(15 * 60));
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg()); // resume
        c.advance(secs(15 * 60));
        let ev = e.tick(c.now_utc(), &cfg());
        assert_eq!(ev[0].outcome, Outcome::Completed);
    }

    #[test]
    fn completion_waits_for_the_user_unless_auto_advance_is_on() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        let ev = finish_phase(&mut e, &c, &cfg());
        assert_eq!(
            ev,
            vec![FocusEvent {
                phase: FocusPhase::Focus,
                outcome: Outcome::Completed,
                next: Some(FocusPhase::ShortBreak)
            }]
        );
        let v = e.view(c.now_utc(), &cfg());
        assert_eq!(v.status, FocusStatus::Waiting);
        assert_eq!(v.next, FocusPhase::ShortBreak);
        assert!(e.is_waiting());
        // The user starts the break.
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        assert_eq!(
            e.view(c.now_utc(), &cfg()).phase,
            Some(FocusPhase::ShortBreak)
        );
    }

    #[test]
    fn auto_advance_chains_phases_without_drift() {
        let auto = FocusSettings {
            auto_advance: true,
            ..cfg()
        };
        let (c, mut e) = (clock(), FocusEngine::new());
        let t0 = c.now_utc();
        e.apply(FocusCommand::Toggle, t0, &auto);
        // Noticed 3 s late (inside the grace period): the break is anchored at the focus deadline, not at `now`.
        c.advance(secs(25 * 60 + 3));
        let ev = e.tick(c.now_utc(), &auto);
        assert_eq!(ev[0].next, Some(FocusPhase::ShortBreak));
        assert_eq!(
            e.view(c.now_utc(), &auto).remaining,
            secs(5 * 60 - 3),
            "3 s of the break already elapsed"
        );
        assert!(!e.is_waiting());
    }

    #[test]
    fn long_break_follows_the_configured_number_of_focus_sessions() {
        let s = FocusSettings {
            cycles_before_long: 3,
            auto_advance: true,
            ..cfg()
        };
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &s);
        let mut order = Vec::new();
        for _ in 0..7 {
            let ev = finish_phase(&mut e, &c, &s);
            order.push(ev[0].phase);
        }
        use FocusPhase::{Focus as F, LongBreak as L, ShortBreak as S};
        assert_eq!(order, vec![F, S, F, S, F, L, F]);
    }

    #[test]
    fn view_reports_the_cycle_position() {
        let s = cfg();
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &s);
        assert_eq!(e.view(c.now_utc(), &s).cycle_position, 1);
        finish_phase(&mut e, &c, &s);
        e.apply(FocusCommand::Toggle, c.now_utc(), &s); // short break
        assert_eq!(e.view(c.now_utc(), &s).cycle_position, 1);
        finish_phase(&mut e, &c, &s);
        e.apply(FocusCommand::Toggle, c.now_utc(), &s); // second focus
        let v = e.view(c.now_utc(), &s);
        assert_eq!((v.cycle_position, v.cycle_len), (2, 4));
    }

    #[test]
    fn skipping_focus_is_not_counted_and_moves_to_a_break() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        c.advance(secs(300));
        e.apply(FocusCommand::Skip, c.now_utc(), &cfg());
        assert_eq!(
            e.view(c.now_utc(), &cfg()).phase,
            Some(FocusPhase::ShortBreak)
        );
        let h = e.history();
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].outcome, h[0].actual_ms), (Outcome::Skipped, 300_000));
        let stats = e.stats(c.now_utc(), &utc_zone(), &cfg());
        assert_eq!(stats.today_sessions, 0);
        assert_eq!(
            stats.today_focus,
            secs(300),
            "partial focus time is still time"
        );
        // The skipped session earned no cycle credit.
        assert_eq!(e.record_state().cycle_done, 0);
    }

    #[test]
    fn stop_records_partial_work_resets_the_cycle_and_goes_idle() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        finish_phase(&mut e, &c, &cfg());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg()); // break
        e.apply(FocusCommand::Skip, c.now_utc(), &cfg()); // zero seconds ran: not recorded
        c.advance(secs(90));
        e.apply(FocusCommand::Stop, c.now_utc(), &cfg());
        assert_eq!(e.view(c.now_utc(), &cfg()).status, FocusStatus::Idle);
        assert_eq!(e.record_state().cycle_done, 0);
        let last = e.history().last().unwrap();
        assert_eq!((last.outcome, last.actual_ms), (Outcome::Stopped, 90_000));
        assert_eq!(
            e.history().len(),
            2,
            "completed focus + stopped focus; the instant skip left no entry"
        );
    }

    #[test]
    fn skip_and_stop_when_idle_do_nothing() {
        let (c, mut e) = (clock(), FocusEngine::new());
        assert!(!e.apply(FocusCommand::Skip, c.now_utc(), &cfg()));
        assert!(!e.apply(FocusCommand::Stop, c.now_utc(), &cfg()));
        assert!(!e.apply(FocusCommand::ClearHistory, c.now_utc(), &cfg()));
        assert_eq!(e, FocusEngine::new());
    }

    #[test]
    fn waiting_can_be_skipped_or_stopped() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        finish_phase(&mut e, &c, &cfg()); // waiting for the short break
        e.apply(FocusCommand::Skip, c.now_utc(), &cfg()); // skip the break → focus starts
        assert_eq!(e.view(c.now_utc(), &cfg()).phase, Some(FocusPhase::Focus));
        finish_phase(&mut e, &c, &cfg());
        assert!(e.is_waiting());
        e.apply(FocusCommand::Stop, c.now_utc(), &cfg());
        assert_eq!(e.view(c.now_utc(), &cfg()).status, FocusStatus::Idle);
    }

    #[test]
    fn late_noticing_marks_missed_and_never_counts() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        c.advance(secs(25 * 60) + MISSED_GRACE + Duration::from_millis(1)); // e.g. the PC slept
        let ev = e.tick(c.now_utc(), &cfg());
        assert_eq!(ev[0].outcome, Outcome::Missed);
        assert_eq!(ev[0].next, None);
        assert_eq!(e.view(c.now_utc(), &cfg()).status, FocusStatus::Idle);
        let stats = e.stats(c.now_utc(), &utc_zone(), &cfg());
        assert_eq!((stats.today_sessions, stats.total_sessions), (0, 0));
        assert_eq!(stats.total_focus, Duration::ZERO);
        assert_eq!(e.history()[0].outcome, Outcome::Missed);
    }

    #[test]
    fn just_inside_the_grace_period_still_completes() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        c.advance(secs(25 * 60) + MISSED_GRACE);
        assert_eq!(e.tick(c.now_utc(), &cfg())[0].outcome, Outcome::Completed);
    }

    #[test]
    fn backward_clock_jump_preserves_remaining_time_forward_does_not() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        let before = e.view(c.now_utc(), &cfg()).remaining;
        let back = ClockJump {
            kind: JumpKind::Backward,
            magnitude: secs(3600),
        };
        // The wall clock goes back an hour; the engine compensates.
        c.set_utc(
            c.now_utc()
                .checked_sub(jiff::SignedDuration::from_secs(3600))
                .unwrap(),
        );
        e.on_clock_jump(&back);
        assert_eq!(e.view(c.now_utc(), &cfg()).remaining, before);

        let fwd = ClockJump {
            kind: JumpKind::Forward,
            magnitude: secs(10800),
        };
        c.set_utc(
            c.now_utc()
                .checked_add(jiff::SignedDuration::from_secs(10800))
                .unwrap(),
        );
        e.on_clock_jump(&fwd);
        assert_eq!(e.view(c.now_utc(), &cfg()).remaining, Duration::ZERO); // deadline is absolute
        assert_eq!(e.tick(c.now_utc(), &cfg())[0].outcome, Outcome::Missed);
    }

    #[test]
    fn history_is_bounded_keeping_the_newest() {
        let mut e = FocusEngine::new();
        for i in 0..(MAX_HISTORY + 50) {
            e.push_history(FocusSession {
                phase: FocusPhase::Focus,
                outcome: Outcome::Completed,
                started_ms: i64::try_from(i).unwrap(),
                ended_ms: i64::try_from(i).unwrap(),
                planned_ms: 1,
                actual_ms: 1,
            });
        }
        assert_eq!(e.history().len(), MAX_HISTORY);
        assert_eq!(e.history()[0].started_ms, 50);
    }

    #[test]
    fn stats_count_today_week_streak_and_goal() {
        let (c, mut e) = (clock(), FocusEngine::new());
        let s = FocusSettings {
            auto_advance: true,
            daily_goal: 3,
            ..cfg()
        };
        // 3 completed focus sessions "today" (UTC 09:00 on 2026-03-02).
        e.apply(FocusCommand::Toggle, c.now_utc(), &s);
        for _ in 0..5 {
            finish_phase(&mut e, &c, &s);
        }
        let stats = e.stats(c.now_utc(), &utc_zone(), &s);
        assert_eq!(stats.today_sessions, 3);
        assert_eq!(stats.goal, 3);
        assert_eq!(stats.today_focus, secs(3 * 25 * 60));
        assert_eq!(stats.week[WEEK_DAYS - 1], 3);
        assert_eq!(stats.streak_days, 1);
        assert_eq!(stats.total_sessions, 3);
        assert!(!stats.recent.is_empty());
        assert_eq!(stats.recent.len(), 5);
        assert!(stats.recent[0].when.contains(':'));
    }

    fn done_on(day_offset: i64, utc_hour: i64) -> FocusSession {
        let base: Timestamp = "2026-03-02T00:00:00Z".parse().unwrap();
        let end = base.as_millisecond() + day_offset * 86_400_000 + utc_hour * 3_600_000;
        FocusSession {
            phase: FocusPhase::Focus,
            outcome: Outcome::Completed,
            started_ms: end - 1_500_000,
            ended_ms: end,
            planned_ms: 1_500_000,
            actual_ms: 1_500_000,
        }
    }

    #[test]
    fn streak_counts_consecutive_days_and_survives_an_empty_today() {
        let now: Timestamp = "2026-03-02T09:00:00Z".parse().unwrap();
        let mk = |days: &[i64]| FocusRecord {
            state: RecordState::Idle,
            cycle_done: 0,
            history: days.iter().map(|d| done_on(*d, 8)).collect(),
        };
        let stats = |days: &[i64]| {
            FocusEngine::restore(&mk(days), now, &cfg())
                .0
                .stats(now, &utc_zone(), &cfg())
        };
        assert_eq!(stats(&[0, -1, -2]).streak_days, 3);
        assert_eq!(
            stats(&[-1, -2]).streak_days,
            2,
            "today not done yet: the streak is still alive"
        );
        assert_eq!(stats(&[0, -2]).streak_days, 1, "a gap breaks it");
        assert_eq!(
            stats(&[-2, -3]).streak_days,
            0,
            "yesterday missed: streak over"
        );
        assert_eq!(stats(&[]).streak_days, 0);
        let w = stats(&[0, -6, -7]).week;
        assert_eq!(
            (w[WEEK_DAYS - 1], w[0]),
            (1, 1),
            "day -7 is outside the 7-day window"
        );
    }

    #[test]
    fn day_buckets_follow_the_local_zone_not_utc() {
        // 2026-03-02 23:30 UTC is already March 3rd in Tokyo (UTC+9) but still March 2nd in New York.
        let now: Timestamp = "2026-03-02T23:45:00Z".parse().unwrap();
        let rec = FocusRecord {
            state: RecordState::Idle,
            cycle_done: 0,
            history: vec![done_on(0, 23)],
        };
        let (e, _) = FocusEngine::restore(&rec, now, &cfg());
        let tokyo = ClockZone::iana("Asia/Tokyo").unwrap();
        let ny = ClockZone::iana("America/New_York").unwrap();
        // Same instant, "now" is also Tokyo's March 3rd, so the session is "today" in both zones.
        assert_eq!(e.stats(now, &tokyo, &cfg()).today_sessions, 1);
        assert_eq!(e.stats(now, &ny, &cfg()).today_sessions, 1);
        // One hour later it is the next UTC day for everyone east of UTC-1... but still the same NY day.
        let later: Timestamp = "2026-03-03T01:00:00Z".parse().unwrap();
        assert_eq!(e.stats(later, &ny, &cfg()).today_sessions, 1);
        assert_eq!(e.stats(later, &utc_zone(), &cfg()).today_sessions, 0);
    }

    #[test]
    fn restore_continues_a_future_deadline_and_misses_a_past_one() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        let rec = e.record_state();

        c.advance(secs(600)); // closed for 10 minutes: still 15 left
        let (resumed, ev) = FocusEngine::restore(&rec, c.now_utc(), &cfg());
        assert!(ev.is_empty());
        assert_eq!(resumed.view(c.now_utc(), &cfg()).remaining, secs(15 * 60));

        c.advance(secs(3600)); // closed for over an hour: the phase ended unseen
        let (gone, ev) = FocusEngine::restore(&rec, c.now_utc(), &cfg());
        assert_eq!(ev[0].outcome, Outcome::Missed);
        assert_eq!(gone.view(c.now_utc(), &cfg()).status, FocusStatus::Idle);
        assert_eq!(gone.history().last().unwrap().outcome, Outcome::Missed);
    }

    #[test]
    fn restore_keeps_paused_and_waiting_states_and_the_cycle() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        finish_phase(&mut e, &c, &cfg());
        let (w, _) = FocusEngine::restore(&e.record_state(), c.now_utc(), &cfg());
        assert_eq!(w, e);
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        c.advance(secs(30));
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg()); // paused break
        let (p, ev) = FocusEngine::restore(&e.record_state(), c.now_utc(), &cfg());
        assert!(ev.is_empty());
        assert_eq!(p, e);
        assert_eq!(p.record_state().cycle_done, 1);
    }

    #[test]
    fn restore_sanitises_hostile_records() {
        let now: Timestamp = "2026-03-02T09:00:00Z".parse().unwrap();
        let rec = FocusRecord {
            state: RecordState::Paused {
                phase: FocusPhase::Focus,
                planned_ms: u64::MAX,
                started_ms: i64::MAX, // outside jiff's range
                remaining_ms: u64::MAX,
            },
            cycle_done: u32::MAX,
            history: vec![
                FocusSession {
                    phase: FocusPhase::Focus,
                    outcome: Outcome::Completed,
                    started_ms: i64::MIN,
                    ended_ms: i64::MAX,
                    planned_ms: 1,
                    actual_ms: 1,
                },
                FocusSession {
                    phase: FocusPhase::Focus,
                    outcome: Outcome::Completed,
                    started_ms: 2_000_000_000_000,
                    ended_ms: 1_000_000_000_000, // ends before it starts
                    planned_ms: u64::MAX,
                    actual_ms: u64::MAX,
                },
            ],
        };
        let (e, _) = FocusEngine::restore(&rec, now, &cfg());
        assert_eq!(
            e.view(now, &cfg()).status,
            FocusStatus::Idle,
            "unrepresentable instant → idle"
        );
        assert_eq!(e.record_state().cycle_done, CYCLES.1);
        assert_eq!(e.history().len(), 1, "the out-of-range entry is dropped");
        let h = e.history()[0];
        assert!(h.ended_ms >= h.started_ms);
        assert!(h.planned_ms <= millis(MAX_PLANNED) && h.actual_ms <= h.planned_ms);
        // And the survivors can be used without panicking.
        let _ = e.stats(now, &utc_zone(), &cfg());
    }

    #[test]
    fn restore_orders_an_unordered_history_by_end_time() {
        let now: Timestamp = "2026-03-02T09:00:00Z".parse().unwrap();
        let rec = FocusRecord {
            state: RecordState::Idle,
            cycle_done: 0,
            history: vec![
                done_on(0, 8),
                done_on(-2, 8),
                done_on(-1, 8),
                done_on(-3, 8),
            ],
        };
        let (e, _) = FocusEngine::restore(&rec, now, &cfg());
        let ends: Vec<i64> = e.history().iter().map(|h| h.ended_ms).collect();
        assert!(ends.windows(2).all(|w| w[0] <= w[1]), "{ends:?}");
        // "Recent" is therefore genuinely newest-first.
        let stats = e.stats(now, &utc_zone(), &cfg());
        assert_eq!(stats.recent[0].when, "03-02 08:00");
    }

    #[test]
    fn restore_caps_an_oversized_history_keeping_the_newest_by_time() {
        let now: Timestamp = "2026-03-02T09:00:00Z".parse().unwrap();
        // Newest entries first in the file: file order must not decide what is "newest".
        let history: Vec<FocusSession> = (0..(MAX_HISTORY + 10))
            .map(|i| done_on(-(i64::try_from(i).unwrap()), 8))
            .collect();
        let newest = history[0].ended_ms;
        let (e, _) = FocusEngine::restore(
            &FocusRecord {
                state: RecordState::Idle,
                cycle_done: 0,
                history,
            },
            now,
            &cfg(),
        );
        assert_eq!(e.history().len(), MAX_HISTORY);
        assert_eq!(e.history().last().unwrap().ended_ms, newest);
    }

    #[test]
    fn restore_caps_an_oversized_history() {
        let now: Timestamp = "2026-03-02T09:00:00Z".parse().unwrap();
        let rec = FocusRecord {
            state: RecordState::Idle,
            cycle_done: 0,
            history: (0..(MAX_HISTORY * 3))
                .map(|i| done_on(-(i64::try_from(i).unwrap() % 30), 8))
                .collect(),
        };
        let (e, _) = FocusEngine::restore(&rec, now, &cfg());
        assert_eq!(e.history().len(), MAX_HISTORY);
    }

    #[test]
    fn settings_are_clamped_wherever_they_come_from() {
        let wild = FocusSettings {
            focus: Duration::ZERO,
            short_break: Duration::MAX,
            long_break: secs(1),
            cycles_before_long: 0,
            daily_goal: u32::MAX,
            auto_advance: false,
        };
        assert_eq!(wild.duration_of(FocusPhase::Focus), secs(60));
        assert_eq!(wild.duration_of(FocusPhase::ShortBreak), secs(60 * 60));
        assert_eq!(wild.duration_of(FocusPhase::LongBreak), secs(60));
        assert_eq!(wild.cycle_len(), CYCLES.0);
        assert_eq!(wild.goal(), MAX_DAILY_GOAL);
        // An engine driven by wild settings neither panics nor overflows.
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &wild);
        c.advance(secs(61));
        let _ = e.tick(c.now_utc(), &wild);
    }

    #[test]
    fn extreme_instants_do_not_panic() {
        let mut e = FocusEngine::new();
        for now in [Timestamp::MIN, Timestamp::MAX] {
            e.apply(FocusCommand::Toggle, now, &cfg());
            let _ = e.view(now, &cfg());
            let _ = e.tick(now, &cfg());
            let _ = e.stats(now, &utc_zone(), &cfg());
            e.apply(FocusCommand::Stop, now, &cfg());
        }
    }

    #[test]
    fn clear_history_removes_the_statistics() {
        let (c, mut e) = (clock(), FocusEngine::new());
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        finish_phase(&mut e, &c, &cfg());
        assert_eq!(e.stats(c.now_utc(), &utc_zone(), &cfg()).total_sessions, 1);
        assert!(e.apply(FocusCommand::ClearHistory, c.now_utc(), &cfg()));
        assert_eq!(e.stats(c.now_utc(), &utc_zone(), &cfg()).total_sessions, 0);
        assert!(
            e.is_waiting(),
            "clearing history does not disturb the running state"
        );
    }

    #[test]
    fn next_wakeup_only_while_running() {
        let (c, mut e) = (clock(), FocusEngine::new());
        assert_eq!(e.next_wakeup(c.now_utc()), None);
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        assert_eq!(e.next_wakeup(c.now_utc()), Some(secs(25 * 60)));
        e.apply(FocusCommand::Toggle, c.now_utc(), &cfg());
        assert_eq!(e.next_wakeup(c.now_utc()), None);
    }
}
