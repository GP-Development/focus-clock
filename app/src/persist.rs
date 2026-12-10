//! Mapping between the engines' plain-data records (`focus-core`) and the on-disk schema (`focus-config`).
//!
//! The two layers deliberately validate independently (config on load, core on restore), so a bug or a hostile
//! file has to defeat both. This module is pure glue and is tested by round-tripping through real TOML text.

use std::time::Duration;

use focus_config::{
    AppState, LapRec, RepeatKind, SessionRec, StopwatchRec, TimerRec, TimerStateKind,
};
use focus_core::{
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

/// Snapshot of all persistent runtime state.
#[must_use]
pub fn to_state(
    timers: &TimerSet,
    stopwatch: &Stopwatch,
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
        ..AppState::default()
    }
}

/// Rebuilds the engines from stored state. The returned events are timers that elapsed while the app was closed.
#[must_use]
pub fn restore(
    state: &AppState,
    mono: Duration,
    now: Timestamp,
) -> (TimerSet, Stopwatch, Vec<TimerEvent>) {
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
    (timers, stopwatch, events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use focus_core::{ManualTimeSource, TimeSource, TimerCommand};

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

        let state = to_state(&timers, &sw, c.monotonic(), c.now_utc());
        let text = state.to_toml_string().unwrap();
        let (parsed, corrections) = AppState::from_toml_str(&text).unwrap();
        assert!(corrections.is_empty(), "{corrections:?}");
        assert_eq!(parsed, state);

        let (timers2, sw2, events) = restore(&parsed, c.monotonic(), c.now_utc());
        assert!(events.is_empty());
        assert_eq!(timers2, timers);
        assert_eq!(sw2.view(c.monotonic()), sw.view(c.monotonic()));
    }

    #[test]
    fn closed_for_an_hour_reports_the_elapsed_timer_once_and_keeps_the_stopwatch_running() {
        let c = clock();
        let (mut timers, mut sw) = (TimerSet::new(), Stopwatch::new());
        let id = add(&mut timers, c.now_utc(), "TEA", 180, Repeat::Once);
        timers.apply(TimerCommand::Start(id), c.now_utc()).unwrap();
        sw.start(c.monotonic());
        let saved = to_state(&timers, &sw, c.monotonic(), c.now_utc());

        c.advance(Duration::from_secs(3600));
        let (timers2, sw2, events) = restore(&saved, c.monotonic(), c.now_utc());
        assert_eq!(events.len(), 1);
        assert!(events[0].missed);
        assert!(timers2.any_elapsed());
        assert!(sw2.is_running());
        assert_eq!(sw2.elapsed(c.monotonic()), Duration::from_secs(3600));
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
}
