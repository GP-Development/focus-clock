//! Mapping between the engines' plain-data records (`focus-core`) and the on-disk schema (`focus-config`).
//!
//! The two layers deliberately validate independently (config on load, core on restore), so a bug or a hostile
//! file has to defeat both. This module is pure glue and is tested by round-tripping through real TOML text.

use std::time::Duration;

use focus_config::{
    AppState, FocusConfig, FocusOutcomeKind, FocusPhaseKind, FocusRec, FocusSessionRec,
    FocusStateKind, LapRec, RepeatKind, SessionRec, StopwatchRec, TimerRec, TimerStateKind,
};
use focus_core::focus::RecordState as FocusRecordState;
use focus_core::{
    FocusEngine, FocusEvent, FocusPhase, FocusRecord, FocusSession, FocusSettings, Outcome,
    RecordState, Repeat, Stopwatch, StopwatchRecord, TimerEvent, TimerRecord, TimerSet, Timestamp,
};

fn repeat_to_disk(r: Repeat) -> (RepeatKind, u32) {
    match r {
        Repeat::Once => (RepeatKind::Once, 0),
        Repeat::Times(n) => (RepeatKind::Times, n),
        Repeat::Forever => (RepeatKind::Forever, 0),
    }
}

fn repeat_from_disk(kind: RepeatKind, count: u32) -> Repeat {
    match kind {
        RepeatKind::Once => Repeat::Once,
        RepeatKind::Times => Repeat::Times(count),
        RepeatKind::Forever => Repeat::Forever,
    }
}

fn timer_to_disk(r: TimerRecord) -> TimerRec {
    let (repeat, repeat_count) = repeat_to_disk(r.repeat);
    let mut rec = TimerRec {
        id: r.id,
        name: r.name,
        duration_ms: r.duration_ms,
        repeat,
        repeat_count,
        repeats_done: r.repeats_done,
        state: TimerStateKind::Idle,
        deadline_ms: None,
        remaining_ms: None,
        at_ms: None,
        missed: false,
    };
    match r.state {
        RecordState::Idle => {}
        RecordState::Running { deadline_ms } => {
            rec.state = TimerStateKind::Running;
            rec.deadline_ms = Some(deadline_ms);
        }
        RecordState::Paused { remaining_ms } => {
            rec.state = TimerStateKind::Paused;
            rec.remaining_ms = Some(remaining_ms);
        }
        RecordState::Elapsed { at_ms, missed } => {
            rec.state = TimerStateKind::Elapsed;
            rec.at_ms = Some(at_ms);
            rec.missed = missed;
        }
    }
    rec
}

fn timer_from_disk(r: &TimerRec) -> TimerRecord {
    // A state tag without its payload (hand-edited file) degrades to Idle rather than guessing a time.
    let state = match (r.state, r.deadline_ms, r.remaining_ms, r.at_ms) {
        (TimerStateKind::Running, Some(deadline_ms), _, _) => RecordState::Running { deadline_ms },
        (TimerStateKind::Paused, _, Some(remaining_ms), _) => RecordState::Paused { remaining_ms },
        (TimerStateKind::Elapsed, _, _, Some(at_ms)) => RecordState::Elapsed {
            at_ms,
            missed: r.missed,
        },
        _ => RecordState::Idle,
    };
    TimerRecord {
        id: r.id,
        name: r.name.clone(),
        duration_ms: r.duration_ms,
        repeat: repeat_from_disk(r.repeat, r.repeat_count),
        repeats_done: r.repeats_done,
        state,
    }
}

/// Maps the validated `[focus]` config section to the engine's settings (the engine clamps again on use).
#[must_use]
pub fn focus_settings(c: &FocusConfig) -> FocusSettings {
    let minutes = |m: u32| Duration::from_secs(u64::from(m) * 60);
    FocusSettings {
        focus: minutes(c.focus_minutes),
        short_break: minutes(c.short_break_minutes),
        long_break: minutes(c.long_break_minutes),
        cycles_before_long: c.cycles_before_long,
        daily_goal: c.daily_goal,
        auto_advance: c.auto_advance,
    }
}

fn phase_to_disk(p: FocusPhase) -> FocusPhaseKind {
    match p {
        FocusPhase::Focus => FocusPhaseKind::Focus,
        FocusPhase::ShortBreak => FocusPhaseKind::ShortBreak,
        FocusPhase::LongBreak => FocusPhaseKind::LongBreak,
    }
}

fn phase_from_disk(p: FocusPhaseKind) -> FocusPhase {
    match p {
        FocusPhaseKind::Focus => FocusPhase::Focus,
        FocusPhaseKind::ShortBreak => FocusPhase::ShortBreak,
        FocusPhaseKind::LongBreak => FocusPhase::LongBreak,
    }
}

fn outcome_to_disk(o: Outcome) -> FocusOutcomeKind {
    match o {
        Outcome::Completed => FocusOutcomeKind::Completed,
        Outcome::Skipped => FocusOutcomeKind::Skipped,
        Outcome::Stopped => FocusOutcomeKind::Stopped,
        Outcome::Missed => FocusOutcomeKind::Missed,
    }
}

fn outcome_from_disk(o: FocusOutcomeKind) -> Outcome {
    match o {
        FocusOutcomeKind::Completed => Outcome::Completed,
        FocusOutcomeKind::Skipped => Outcome::Skipped,
        FocusOutcomeKind::Stopped => Outcome::Stopped,
        FocusOutcomeKind::Missed => Outcome::Missed,
    }
}

fn focus_to_disk(r: FocusRecord) -> FocusRec {
    let mut rec = FocusRec {
        cycle_done: r.cycle_done,
        history: r
            .history
            .into_iter()
            .map(|s| FocusSessionRec {
                phase: phase_to_disk(s.phase),
                outcome: outcome_to_disk(s.outcome),
                started_ms: s.started_ms,
                ended_ms: s.ended_ms,
                planned_ms: s.planned_ms,
                actual_ms: s.actual_ms,
            })
            .collect(),
        ..FocusRec::default()
    };
    match r.state {
        FocusRecordState::Idle => {}
        FocusRecordState::Running {
            phase,
            planned_ms,
            started_ms,
            deadline_ms,
        } => {
            rec.state = FocusStateKind::Running;
            rec.phase = phase_to_disk(phase);
            rec.planned_ms = planned_ms;
            rec.started_ms = Some(started_ms);
            rec.deadline_ms = Some(deadline_ms);
        }
        FocusRecordState::Paused {
            phase,
            planned_ms,
            started_ms,
            remaining_ms,
        } => {
            rec.state = FocusStateKind::Paused;
            rec.phase = phase_to_disk(phase);
            rec.planned_ms = planned_ms;
            rec.started_ms = Some(started_ms);
            rec.remaining_ms = Some(remaining_ms);
        }
        FocusRecordState::Waiting { next, since_ms } => {
            rec.state = FocusStateKind::Waiting;
            rec.phase = phase_to_disk(next);
            rec.since_ms = Some(since_ms);
        }
    }
    rec
}

fn focus_from_disk(r: &FocusRec) -> FocusRecord {
    let phase = phase_from_disk(r.phase);
    // A state tag without its payload (hand-edited file) degrades to Idle rather than guessing a time.
    let state = match (
        r.state,
        r.started_ms,
        r.deadline_ms,
        r.remaining_ms,
        r.since_ms,
    ) {
        (FocusStateKind::Running, Some(started_ms), Some(deadline_ms), _, _) => {
            FocusRecordState::Running {
                phase,
                planned_ms: r.planned_ms,
                started_ms,
                deadline_ms,
            }
        }
        (FocusStateKind::Paused, Some(started_ms), _, Some(remaining_ms), _) => {
            FocusRecordState::Paused {
                phase,
                planned_ms: r.planned_ms,
                started_ms,
                remaining_ms,
            }
        }
        (FocusStateKind::Waiting, _, _, _, Some(since_ms)) => FocusRecordState::Waiting {
            next: phase,
            since_ms,
        },
        _ => FocusRecordState::Idle,
    };
    FocusRecord {
        state,
        cycle_done: r.cycle_done,
        history: r
            .history
            .iter()
            .map(|h| FocusSession {
                phase: phase_from_disk(h.phase),
                outcome: outcome_from_disk(h.outcome),
                started_ms: h.started_ms,
                ended_ms: h.ended_ms,
                planned_ms: h.planned_ms,
                actual_ms: h.actual_ms,
            })
            .collect(),
    }
}

/// Everything rebuilt from `state.toml`.
#[derive(Debug)]
pub struct Restored {
    /// Timers.
    pub timers: TimerSet,
    /// Stopwatch.
    pub stopwatch: Stopwatch,
    /// Focus-mode engine.
    pub focus: FocusEngine,
    /// Timers that elapsed while the app was closed.
    pub timer_events: Vec<TimerEvent>,
    /// Focus phases that ended while the app was closed.
    pub focus_events: Vec<FocusEvent>,
}

/// Snapshot of all persistent runtime state.
#[must_use]
pub fn to_state(
    timers: &TimerSet,
    stopwatch: &Stopwatch,
    focus: &FocusEngine,
    mono: Duration,
    now: Timestamp,
) -> AppState {
    let sw = stopwatch.record(mono, now);
    AppState {
        timers: timers.records().into_iter().map(timer_to_disk).collect(),
        stopwatch: StopwatchRec {
            running: sw.running,
            elapsed_ms: sw.elapsed_ms,
            saved_ms: sw.saved_ms,
            laps: sw
                .laps
                .into_iter()
                .map(|(split_ms, total_ms)| LapRec { split_ms, total_ms })
                .collect(),
            history: sw
                .history
                .into_iter()
                .map(|(ended_ms, total_ms, laps)| SessionRec {
                    ended_ms,
                    total_ms,
                    laps,
                })
                .collect(),
        },
        focus: focus_to_disk(focus.record_state()),
        ..AppState::default()
    }
}

/// Rebuilds the engines from stored state. The returned events are timers that elapsed while the app was closed.
#[must_use]
pub fn restore(
    state: &AppState,
    mono: Duration,
    now: Timestamp,
    focus_cfg: &FocusSettings,
) -> Restored {
    let records = state.timers.iter().map(timer_from_disk).collect();
    let (timers, events) = TimerSet::restore(records, now);
    let sw = &state.stopwatch;
    let stopwatch = Stopwatch::restore(
        &StopwatchRecord {
            running: sw.running,
            elapsed_ms: sw.elapsed_ms,
            saved_ms: sw.saved_ms,
            laps: sw.laps.iter().map(|l| (l.split_ms, l.total_ms)).collect(),
            history: sw
                .history
                .iter()
                .map(|h| (h.ended_ms, h.total_ms, h.laps))
                .collect(),
        },
        mono,
        now,
    );
    let (focus, focus_events) =
        FocusEngine::restore(&focus_from_disk(&state.focus), now, focus_cfg);
    Restored {
        timers,
        stopwatch,
        focus,
        timer_events: events,
        focus_events,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use focus_core::{FocusCommand, ManualTimeSource, TimeSource, TimerCommand};

    fn clock() -> ManualTimeSource {
        ManualTimeSource::new("2026-03-01T12:00:00Z".parse().unwrap())
    }

    fn add(
        set: &mut TimerSet,
        now: Timestamp,
        name: &str,
        secs: u64,
        repeat: Repeat,
    ) -> focus_core::TimerId {
        set.apply(
            TimerCommand::Add {
                name: name.into(),
                duration: Duration::from_secs(secs),
                repeat,
            },
            now,
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn full_round_trip_through_toml_text() {
        let c = clock();
        let (mut timers, mut sw) = (TimerSet::new(), Stopwatch::new());
        let focus = FocusEngine::new();
        let a = add(&mut timers, c.now_utc(), "RUN", 600, Repeat::Times(2));
        let b = add(&mut timers, c.now_utc(), "PAUSED", 300, Repeat::Forever);
        let _idle = add(&mut timers, c.now_utc(), "IDLE", 60, Repeat::Once);
        timers.apply(TimerCommand::Start(a), c.now_utc()).unwrap();
        timers.apply(TimerCommand::Start(b), c.now_utc()).unwrap();
        c.advance(Duration::from_secs(10));
        timers.apply(TimerCommand::Pause(b), c.now_utc()).unwrap();
        sw.start(c.monotonic());
        c.advance(Duration::from_millis(1500));
        sw.lap(c.monotonic());
        sw.pause(c.monotonic());
        sw.reset(c.monotonic(), c.now_utc());
        sw.start(c.monotonic());
        c.advance(Duration::from_secs(2));

        let state = to_state(&timers, &sw, &focus, c.monotonic(), c.now_utc());
        let text = state.to_toml_string().unwrap();
        let (parsed, corrections) = AppState::from_toml_str(&text).unwrap();
        assert!(corrections.is_empty(), "{corrections:?}");
        assert_eq!(parsed, state);

        let r = restore(
            &parsed,
            c.monotonic(),
            c.now_utc(),
            &FocusSettings::default(),
        );
        assert!(r.timer_events.is_empty() && r.focus_events.is_empty());
        assert_eq!(r.timers, timers);
        assert_eq!(r.stopwatch.view(c.monotonic()), sw.view(c.monotonic()));
        assert_eq!(r.focus, focus);
    }

    #[test]
    fn closed_for_an_hour_reports_the_elapsed_timer_once_and_keeps_the_stopwatch_running() {
        let c = clock();
        let (mut timers, mut sw) = (TimerSet::new(), Stopwatch::new());
        let id = add(&mut timers, c.now_utc(), "TEA", 180, Repeat::Once);
        timers.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        sw.start(c.monotonic());
        let saved = to_state(
            &timers,
            &sw,
            &FocusEngine::new(),
            c.monotonic(),
            c.now_utc(),
        );

        c.advance(Duration::from_secs(3600));
        let r = restore(
            &saved,
            c.monotonic(),
            c.now_utc(),
            &FocusSettings::default(),
        );
        assert_eq!(r.timer_events.len(), 1);
        assert!(r.timer_events[0].missed);
        assert!(r.timers.any_elapsed());
        assert!(r.stopwatch.is_running());
        assert_eq!(
            r.stopwatch.elapsed(c.monotonic()),
            Duration::from_secs(3600)
        );
    }

    #[test]
    fn state_tag_without_payload_degrades_to_idle() {
        let rec = TimerRec {
            id: 1,
            name: "x".into(),
            duration_ms: 5000,
            repeat: RepeatKind::Once,
            repeat_count: 0,
            repeats_done: 0,
            state: TimerStateKind::Running,
            deadline_ms: None,
            remaining_ms: None,
            at_ms: None,
            missed: false,
        };
        assert_eq!(timer_from_disk(&rec).state, RecordState::Idle);
    }

    fn focus_after_one_session(c: &ManualTimeSource, cfg: &FocusSettings) -> FocusEngine {
        let mut f = FocusEngine::new();
        f.apply(FocusCommand::Toggle, c.now_utc(), cfg);
        c.advance(Duration::from_secs(25 * 60));
        f.tick(c.now_utc(), cfg);
        f.apply(FocusCommand::Toggle, c.now_utc(), cfg); // start the short break
        c.advance(Duration::from_secs(60));
        f
    }

    #[test]
    fn focus_state_round_trips_through_toml_text() {
        let c = clock();
        let cfg = FocusSettings::default();
        let focus = focus_after_one_session(&c, &cfg);
        let state = to_state(
            &TimerSet::new(),
            &Stopwatch::new(),
            &focus,
            c.monotonic(),
            c.now_utc(),
        );
        let (parsed, corrections) =
            AppState::from_toml_str(&state.to_toml_string().unwrap()).unwrap();
        assert!(corrections.is_empty(), "{corrections:?}");
        assert_eq!(parsed, state);
        let r = restore(&parsed, c.monotonic(), c.now_utc(), &cfg);
        assert!(r.focus_events.is_empty());
        assert_eq!(
            r.focus, focus,
            "a running break and its history survive a restart"
        );
    }

    #[test]
    fn focus_phase_that_ended_while_closed_is_missed_and_not_counted() {
        let c = clock();
        let cfg = FocusSettings::default();
        let mut focus = FocusEngine::new();
        focus.apply(FocusCommand::Toggle, c.now_utc(), &cfg);
        let saved = to_state(
            &TimerSet::new(),
            &Stopwatch::new(),
            &focus,
            c.monotonic(),
            c.now_utc(),
        );
        c.advance(Duration::from_secs(2 * 3600));
        let r = restore(&saved, c.monotonic(), c.now_utc(), &cfg);
        assert_eq!(r.focus_events.len(), 1);
        assert_eq!(r.focus_events[0].outcome, Outcome::Missed);
        let zone = focus_core::ClockZone::iana("UTC").unwrap();
        assert_eq!(r.focus.stats(c.now_utc(), &zone, &cfg).total_sessions, 0);
    }

    #[test]
    fn focus_state_tag_without_payload_degrades_to_idle() {
        let rec = FocusRec {
            state: FocusStateKind::Running,
            ..FocusRec::default()
        };
        assert_eq!(focus_from_disk(&rec).state, FocusRecordState::Idle);
        let rec = FocusRec {
            state: FocusStateKind::Waiting,
            ..FocusRec::default()
        };
        assert_eq!(focus_from_disk(&rec).state, FocusRecordState::Idle);
    }

    #[test]
    fn config_maps_to_engine_settings() {
        let s = focus_settings(&FocusConfig {
            focus_minutes: 50,
            short_break_minutes: 10,
            long_break_minutes: 30,
            cycles_before_long: 3,
            daily_goal: 6,
            auto_advance: true,
        });
        assert_eq!(s.focus, Duration::from_secs(3000));
        assert_eq!(
            (s.cycles_before_long, s.daily_goal, s.auto_advance),
            (3, 6, true)
        );
    }
}
