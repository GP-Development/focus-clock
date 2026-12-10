//! `state.toml`: runtime state that must survive a restart — timers, the stopwatch and its session history
//! (ADR-0006), and the focus-mode engine state plus its session history (ADR-0009).
//!
//! Kept separate from `config.toml` so a corrupt state file can never cost the user their preferences (and vice
//! versa). This crate stores **plain primitives** (milliseconds, strings); `focus-core` turns them into real
//! timers and re-validates everything, so there are two independent layers of defence.
//!
//! Treated as untrusted input like the config: size-capped by the store, parsed leniently *per entry* (one bad
//! timer is dropped, the rest survive), every number clamped, every string sanitised, every list capped.

use serde::{Deserialize, Serialize};

use crate::schema::{Correction, clean_text};
use crate::store::Document;

/// Schema version written by this build.
pub const STATE_SCHEMA_VERSION: u32 = 1;
/// Largest `state.toml` that will be read (256 KiB; a full file is ≈ 30 KiB).
pub const MAX_STATE_BYTES: u64 = 256 * 1024;
/// Most timers kept (matches `focus_core::timer::MAX_TIMERS`).
pub const MAX_TIMER_RECORDS: usize = 16;
/// Most laps kept (matches `focus_core::stopwatch::MAX_LAPS`).
pub const MAX_LAP_RECORDS: usize = 200;
/// Most history entries kept (matches `focus_core::stopwatch::MAX_HISTORY`).
pub const MAX_HISTORY_RECORDS: usize = 50;
/// Longest timer name, in characters.
pub const MAX_TIMER_NAME_CHARS: usize = 32;
/// Longest duration / elapsed value: 99:59:59.990 in milliseconds.
pub const MAX_MS: u64 = (99 * 3600 + 59 * 60 + 59) * 1000 + 990;
/// Most automatic restarts a repeating timer may have.
pub const MAX_REPEAT_COUNT: u32 = 99;
/// Most focus-history entries kept (matches `focus_core::focus::MAX_HISTORY`).
pub const MAX_FOCUS_HISTORY: usize = 1000;
/// Longest planned/actual focus phase: 180 minutes, in milliseconds.
pub const MAX_FOCUS_PHASE_MS: u64 = 180 * 60 * 1000;
/// Largest stored cycle counter.
pub const MAX_FOCUS_CYCLE: u32 = 12;
/// Entries examined in an array before giving up on it (bounds work on hostile input).
const MAX_SCAN: usize = 1000;

/// How a timer repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatKind {
    /// Once.
    #[default]
    Once,
    /// `repeat_count` more times.
    Times,
    /// Forever.
    Forever,
}

/// A timer's state tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerStateKind {
    /// Not started.
    #[default]
    Idle,
    /// Counting down to `deadline_ms`.
    Running,
    /// Paused with `remaining_ms` left.
    Paused,
    /// Elapsed at `at_ms`.
    Elapsed,
}

/// One stored timer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerRec {
    /// Unique id.
    pub id: u32,
    /// Display name.
    pub name: String,
    /// Length in milliseconds.
    pub duration_ms: u64,
    /// Repeat policy tag.
    #[serde(default)]
    pub repeat: RepeatKind,
    /// Count for [`RepeatKind::Times`].
    #[serde(default)]
    pub repeat_count: u32,
    /// Automatic restarts so far.
    #[serde(default)]
    pub repeats_done: u32,
    /// State tag.
    #[serde(default)]
    pub state: TimerStateKind,
    /// Deadline (Unix ms) when running.
    #[serde(default)]
    pub deadline_ms: Option<i64>,
    /// Time left (ms) when paused.
    #[serde(default)]
    pub remaining_ms: Option<u64>,
    /// Moment (Unix ms) it elapsed.
    #[serde(default)]
    pub at_ms: Option<i64>,
    /// Elapsed while the app was away.
    #[serde(default)]
    pub missed: bool,
}

/// One stored lap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LapRec {
    /// Split in ms.
    pub split_ms: u64,
    /// Total in ms.
    pub total_ms: u64,
}

/// One finished stopwatch run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRec {
    /// When it ended, Unix ms.
    pub ended_ms: i64,
    /// Total in ms.
    pub total_ms: u64,
    /// Laps recorded.
    pub laps: u32,
}

/// Stored stopwatch.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StopwatchRec {
    /// Was running when saved.
    pub running: bool,
    /// Elapsed ms at save time.
    pub elapsed_ms: u64,
    /// Wall-clock time of saving, Unix ms.
    pub saved_ms: i64,
    /// Laps of the current run.
    pub laps: Vec<LapRec>,
    /// Finished runs, oldest first.
    pub history: Vec<SessionRec>,
}

/// Focus phase tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusPhaseKind {
    /// Work.
    #[default]
    Focus,
    /// Short break.
    ShortBreak,
    /// Long break.
    LongBreak,
}

/// How a focus phase ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusOutcomeKind {
    /// Ran to its end while watched.
    #[default]
    Completed,
    /// Ended early, moving on.
    Skipped,
    /// Abandoned.
    Stopped,
    /// Ended while the app was closed / asleep.
    Missed,
}

/// Focus engine state tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusStateKind {
    /// Nothing running.
    #[default]
    Idle,
    /// Counting down to `deadline_ms`.
    Running,
    /// Paused with `remaining_ms` left.
    Paused,
    /// A phase ended; `phase` is the one awaiting a start.
    Waiting,
}

/// One finished focus phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusSessionRec {
    /// Which phase.
    pub phase: FocusPhaseKind,
    /// How it ended.
    pub outcome: FocusOutcomeKind,
    /// Start, Unix ms.
    pub started_ms: i64,
    /// End, Unix ms.
    pub ended_ms: i64,
    /// Planned length, ms.
    pub planned_ms: u64,
    /// Time that actually ran, ms.
    pub actual_ms: u64,
}

/// Stored focus-mode engine.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusRec {
    /// State tag.
    pub state: FocusStateKind,
    /// Active phase (running/paused) or the phase awaiting a start (waiting).
    pub phase: FocusPhaseKind,
    /// Planned length of the active phase, ms.
    pub planned_ms: u64,
    /// Start of the active phase, Unix ms.
    pub started_ms: Option<i64>,
    /// Deadline (Unix ms) when running.
    pub deadline_ms: Option<i64>,
    /// Time left (ms) when paused.
    pub remaining_ms: Option<u64>,
    /// When the engine began waiting, Unix ms.
    pub since_ms: Option<i64>,
    /// Focus sessions completed in the current cycle.
    pub cycle_done: u32,
    /// Finished phases, oldest first.
    pub history: Vec<FocusSessionRec>,
}

/// The whole `state.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    /// Schema version.
    pub schema_version: u32,
    /// Timers.
    pub timers: Vec<TimerRec>,
    /// Stopwatch.
    pub stopwatch: StopwatchRec,
    /// Focus mode.
    pub focus: FocusRec,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            timers: Vec::new(),
            stopwatch: StopwatchRec::default(),
            focus: FocusRec::default(),
        }
    }
}

fn note(field: &str, text: &str) -> Correction {
    Correction {
        field: field.to_owned(),
        note: text.to_owned(),
    }
}

/// Parses each element of `table[key]` independently; elements that fail are dropped with a correction.
fn lenient_list<T: for<'de> Deserialize<'de>>(
    table: &toml::Table,
    key: &str,
    out: &mut Vec<Correction>,
) -> Vec<T> {
    lenient_list_inner(table, key, out, false)
}

/// Like [`lenient_list`] for lists stored oldest-first (histories): when the list is longer than the scan
/// bound, the **newest** entries are examined, not the oldest.
fn lenient_list_newest<T: for<'de> Deserialize<'de>>(
    table: &toml::Table,
    key: &str,
    out: &mut Vec<Correction>,
) -> Vec<T> {
    lenient_list_inner(table, key, out, true)
}

fn lenient_list_inner<T: for<'de> Deserialize<'de>>(
    table: &toml::Table,
    key: &str,
    out: &mut Vec<Correction>,
    newest: bool,
) -> Vec<T> {
    let Some(value) = table.get(key) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        out.push(note(key, "not a list; ignored"));
        return Vec::new();
    };
    let skip = if newest {
        items.len().saturating_sub(MAX_SCAN)
    } else {
        0
    };
    let mut list = Vec::new();
    for (i, item) in items.iter().enumerate().skip(skip).take(MAX_SCAN) {
        match item.clone().try_into::<T>() {
            Ok(v) => list.push(v),
            Err(_) => out.push(note(&format!("{key}[{i}]"), "invalid entry dropped")),
        }
    }
    list
}

impl AppState {
    /// Leniently parses and validates a state document.
    ///
    /// # Errors
    /// The parser's message when `s` is not valid TOML.
    pub fn from_toml_str(s: &str) -> Result<(Self, Vec<Correction>), String> {
        let table: toml::Table = s.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let mut out = Vec::new();
        let mut state = Self::default();
        if let Some(v) = table.get("schema_version") {
            match v.as_integer().and_then(|i| u32::try_from(i).ok()) {
                Some(n) => state.schema_version = n,
                None => out.push(note(
                    "schema_version",
                    "not a valid integer; assuming current",
                )),
            }
        }
        state.timers = lenient_list(&table, "timers", &mut out);
        if let Some(v) = table.get("stopwatch") {
            // The stopwatch's lists are parsed leniently too, so one bad lap cannot discard the whole run.
            if let Some(t) = v.as_table() {
                let sw = StopwatchRec {
                    running: t
                        .get("running")
                        .and_then(toml::Value::as_bool)
                        .unwrap_or(false),
                    elapsed_ms: t
                        .get("elapsed_ms")
                        .and_then(toml::Value::as_integer)
                        .and_then(|i| u64::try_from(i).ok())
                        .unwrap_or(0),
                    saved_ms: t
                        .get("saved_ms")
                        .and_then(toml::Value::as_integer)
                        .unwrap_or(0),
                    laps: lenient_list(t, "laps", &mut out),
                    history: lenient_list_newest(t, "history", &mut out),
                };
                state.stopwatch = sw;
            } else {
                out.push(note("stopwatch", "not a table; ignored"));
            }
        }
        if let Some(v) = table.get("focus") {
            match v.as_table() {
                Some(t) => {
                    // Scalars first (one bad value resets only the engine state), then the history leniently.
                    let mut head = t.clone();
                    head.remove("history");
                    let mut rec: FocusRec =
                        toml::Value::Table(head).try_into().unwrap_or_else(|_| {
                            out.push(note("focus", "invalid engine state; reset to idle"));
                            FocusRec::default()
                        });
                    rec.history = lenient_list_newest(t, "history", &mut out);
                    state.focus = rec;
                }
                None => out.push(note("focus", "not a table; ignored")),
            }
        }
        out.extend(state.validate());
        Ok((state, out))
    }

    /// Serialises to TOML.
    ///
    /// # Errors
    /// The serialiser's message on failure.
    pub fn to_toml_string(&self) -> Result<String, String> {
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        Ok(format!(
            "# Focus Clock runtime state (timers, stopwatch, focus mode). Written by the application; safe to delete.\n{body}"
        ))
    }

    /// Clamps, sanitises and caps everything in place.
    pub fn validate(&mut self) -> Vec<Correction> {
        let mut out = Vec::new();
        if self.timers.len() > MAX_TIMER_RECORDS {
            out.push(note("timers", "too many timers; extra entries dropped"));
            self.timers.truncate(MAX_TIMER_RECORDS);
        }
        let mut seen = Vec::new();
        self.timers.retain(|t| {
            let fresh = !seen.contains(&t.id);
            seen.push(t.id);
            if !fresh {
                out.push(note("timers", "duplicate timer id; entry dropped"));
            }
            fresh
        });
        for t in &mut self.timers {
            t.name =
                clean_text(&t.name, MAX_TIMER_NAME_CHARS).unwrap_or_else(|| "TIMER".to_owned());
            t.duration_ms = t.duration_ms.clamp(1000, MAX_MS);
            t.repeat_count = t.repeat_count.min(MAX_REPEAT_COUNT);
            t.repeats_done = t.repeats_done.min(MAX_REPEAT_COUNT);
            t.remaining_ms = t.remaining_ms.map(|r| r.min(t.duration_ms));
        }
        let sw = &mut self.stopwatch;
        sw.elapsed_ms = sw.elapsed_ms.min(MAX_MS);
        if sw.laps.len() > MAX_LAP_RECORDS {
            sw.laps.truncate(MAX_LAP_RECORDS);
            out.push(note(
                "stopwatch.laps",
                "too many laps; extra entries dropped",
            ));
        }
        if sw.history.len() > MAX_HISTORY_RECORDS {
            let excess = sw.history.len() - MAX_HISTORY_RECORDS;
            sw.history.drain(..excess); // keep the newest
            out.push(note(
                "stopwatch.history",
                "too many entries; oldest dropped",
            ));
        }
        for l in &mut sw.laps {
            l.split_ms = l.split_ms.min(MAX_MS);
            l.total_ms = l.total_ms.min(MAX_MS);
        }
        for h in &mut sw.history {
            h.total_ms = h.total_ms.min(MAX_MS);
            h.laps = h.laps.min(u32::try_from(MAX_LAP_RECORDS).unwrap_or(200));
        }
        let f = &mut self.focus;
        f.planned_ms = f.planned_ms.min(MAX_FOCUS_PHASE_MS);
        f.cycle_done = f.cycle_done.min(MAX_FOCUS_CYCLE);
        f.remaining_ms = f.remaining_ms.map(|r| r.min(MAX_FOCUS_PHASE_MS));
        if f.history.len() > MAX_FOCUS_HISTORY {
            let excess = f.history.len() - MAX_FOCUS_HISTORY;
            f.history.drain(..excess); // keep the newest
            out.push(note("focus.history", "too many entries; oldest dropped"));
        }
        for h in &mut f.history {
            h.planned_ms = h.planned_ms.min(MAX_FOCUS_PHASE_MS);
            h.actual_ms = h.actual_ms.min(h.planned_ms);
            h.ended_ms = h.ended_ms.max(h.started_ms);
        }
        out
    }
}

impl Document for AppState {
    const FILE: &'static str = "state.toml";
    const LABEL: &'static str = "State";
    const MAX_BYTES: u64 = MAX_STATE_BYTES;

    fn parse(text: &str) -> Result<(Self, Vec<Correction>), String> {
        Self::from_toml_str(text)
    }

    fn render(&self) -> Result<String, String> {
        self.to_toml_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timer(id: u32) -> TimerRec {
        TimerRec {
            id,
            name: format!("T{id}"),
            duration_ms: 60_000,
            repeat: RepeatKind::Times,
            repeat_count: 2,
            repeats_done: 1,
            state: TimerStateKind::Running,
            deadline_ms: Some(1_800_000_000_000),
            remaining_ms: None,
            at_ms: None,
            missed: false,
        }
    }

    #[test]
    fn default_round_trips() {
        let d = AppState::default();
        let (back, corr) = AppState::from_toml_str(&d.to_toml_string().unwrap()).unwrap();
        assert_eq!(back, d);
        assert!(corr.is_empty());
    }

    #[test]
    fn populated_state_round_trips() {
        let mut paused = timer(2);
        paused.state = TimerStateKind::Paused;
        paused.deadline_ms = None;
        paused.remaining_ms = Some(12_345);
        let s = AppState {
            timers: vec![timer(1), paused],
            stopwatch: StopwatchRec {
                running: true,
                elapsed_ms: 5000,
                saved_ms: 1_800_000_000_000,
                laps: vec![LapRec {
                    split_ms: 1000,
                    total_ms: 1000,
                }],
                history: vec![SessionRec {
                    ended_ms: 1,
                    total_ms: 2,
                    laps: 3,
                }],
            },
            ..AppState::default()
        };
        let (back, corr) = AppState::from_toml_str(&s.to_toml_string().unwrap()).unwrap();
        assert_eq!(back, s);
        assert!(corr.is_empty(), "{corr:?}");
    }

    #[test]
    fn one_bad_timer_does_not_discard_the_others() {
        let doc = r#"
[[timers]]
id = 1
name = "good"
duration_ms = 5000

[[timers]]
id = "not a number"
name = "bad"
duration_ms = 5000

[[timers]]
id = 3
name = "also good"
duration_ms = 5000
state = "running"
deadline_ms = 1
"#;
        let (s, corr) = AppState::from_toml_str(doc).unwrap();
        assert_eq!(s.timers.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(corr.len(), 1);
    }

    #[test]
    fn hostile_values_are_clamped_and_sanitised() {
        let doc = "[[timers]]\nid = 1\nname = \"\\u001b[2J\\u0000evil\"\nduration_ms = 18446744073709551615\nrepeat = \"times\"\nrepeat_count = 4000000000\nrepeats_done = 4000000000\nstate = \"paused\"\nremaining_ms = 18446744073709551615\n\n[stopwatch]\nelapsed_ms = 18446744073709551615\n";
        // TOML integers are i64: anything larger is a *syntax* error, so the store quarantines the whole file.
        assert!(AppState::from_toml_str(doc).is_err());

        let doc = "[[timers]]\nid = 1\nname = \"\\u001b[2J\\u0000evil\"\nduration_ms = 9223372036854775807\nrepeat = \"times\"\nrepeat_count = 2000000000\nrepeats_done = 2000000000\nstate = \"paused\"\nremaining_ms = 9223372036854775807\n\n[stopwatch]\nelapsed_ms = 9223372036854775807\n";
        let (s, _) = AppState::from_toml_str(doc).unwrap();
        let t = &s.timers[0];
        assert_eq!(t.name, "[2Jevil");
        assert_eq!(t.duration_ms, MAX_MS);
        assert_eq!(t.repeat_count, MAX_REPEAT_COUNT);
        assert_eq!(t.repeats_done, MAX_REPEAT_COUNT);
        assert_eq!(t.remaining_ms, Some(MAX_MS));
        assert_eq!(s.stopwatch.elapsed_ms, MAX_MS);
    }

    #[test]
    fn counts_are_capped_and_duplicate_ids_dropped() {
        let mut doc = String::new();
        for i in 0..100 {
            doc.push_str(&format!(
                "[[timers]]\nid = {}\nname = \"t\"\nduration_ms = 1000\n",
                i % 40
            ));
        }
        doc.push_str("[stopwatch]\n");
        for _ in 0..500 {
            doc.push_str("[[stopwatch.laps]]\nsplit_ms = 1\ntotal_ms = 1\n");
        }
        for i in 0..500 {
            doc.push_str(&format!(
                "[[stopwatch.history]]\nended_ms = {i}\ntotal_ms = 1\nlaps = 0\n"
            ));
        }
        let (s, _) = AppState::from_toml_str(&doc).unwrap();
        assert_eq!(s.timers.len(), MAX_TIMER_RECORDS);
        let mut ids: Vec<_> = s.timers.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), s.timers.len());
        assert_eq!(s.stopwatch.laps.len(), MAX_LAP_RECORDS);
        assert_eq!(s.stopwatch.history.len(), MAX_HISTORY_RECORDS);
        assert_eq!(
            s.stopwatch.history.last().unwrap().ended_ms,
            499,
            "newest history kept"
        );
    }

    #[test]
    fn wrong_shapes_are_ignored_not_fatal() {
        let (s, corr) =
            AppState::from_toml_str("timers = 5\nstopwatch = \"x\"\nschema_version = \"y\"\n")
                .unwrap();
        assert_eq!(s, AppState::default());
        assert_eq!(corr.len(), 3);
        assert!(AppState::from_toml_str("= = =").is_err());
    }

    fn focus_rec() -> FocusRec {
        FocusRec {
            state: FocusStateKind::Running,
            phase: FocusPhaseKind::ShortBreak,
            planned_ms: 300_000,
            started_ms: Some(1_800_000_000_000),
            deadline_ms: Some(1_800_000_300_000),
            remaining_ms: None,
            since_ms: None,
            cycle_done: 2,
            history: vec![FocusSessionRec {
                phase: FocusPhaseKind::Focus,
                outcome: FocusOutcomeKind::Completed,
                started_ms: 1_799_999_000_000,
                ended_ms: 1_800_000_500_000,
                planned_ms: 1_500_000,
                actual_ms: 1_500_000,
            }],
        }
    }

    #[test]
    fn focus_state_round_trips() {
        let s = AppState {
            focus: focus_rec(),
            ..AppState::default()
        };
        let (back, corr) = AppState::from_toml_str(&s.to_toml_string().unwrap()).unwrap();
        assert_eq!(back, s);
        assert!(corr.is_empty(), "{corr:?}");
    }

    #[test]
    fn one_bad_focus_entry_is_dropped_and_the_rest_survive() {
        let doc = r#"
[focus]
state = "paused"
phase = "focus"
planned_ms = 1500000
started_ms = 1
remaining_ms = 60000

[[focus.history]]
phase = "focus"
outcome = "completed"
started_ms = 1
ended_ms = 2
planned_ms = 3
actual_ms = 3

[[focus.history]]
phase = "dancing"
outcome = "completed"
started_ms = 1
ended_ms = 2
planned_ms = 3
actual_ms = 3

[[focus.history]]
phase = "short_break"
outcome = "skipped"
started_ms = 5
ended_ms = 6
planned_ms = 7
actual_ms = 1
"#;
        let (s, corr) = AppState::from_toml_str(doc).unwrap();
        assert_eq!(s.focus.state, FocusStateKind::Paused);
        assert_eq!(s.focus.history.len(), 2);
        assert_eq!(corr.len(), 1, "{corr:?}");
    }

    #[test]
    fn a_bad_focus_header_resets_the_engine_but_keeps_other_state() {
        let doc = "[focus]\nstate = \"exploding\"\n\n[[timers]]\nid = 1\nname = \"keep\"\nduration_ms = 5000\n";
        let (s, corr) = AppState::from_toml_str(doc).unwrap();
        assert_eq!(s.focus, FocusRec::default());
        assert_eq!(s.timers.len(), 1);
        assert!(corr.iter().any(|c| c.field == "focus"));
        let (s, _) = AppState::from_toml_str("focus = 3\n").unwrap();
        assert_eq!(s.focus, FocusRec::default());
    }

    #[test]
    fn hostile_focus_values_are_clamped_and_history_capped() {
        let mut doc = String::from(
            "[focus]\nstate = \"paused\"\nplanned_ms = 9223372036854775807\nremaining_ms = 9223372036854775807\ncycle_done = 4000000000\n",
        );
        for i in 0..1500_i64 {
            doc.push_str(&format!(
                "[[focus.history]]\nphase = \"focus\"\noutcome = \"completed\"\nstarted_ms = {}\nended_ms = 5\nplanned_ms = 9223372036854775807\nactual_ms = 9223372036854775807\n",
                10 + i
            ));
        }
        let (s, _) = AppState::from_toml_str(&doc).unwrap();
        let f = &s.focus;
        assert_eq!(f.planned_ms, MAX_FOCUS_PHASE_MS);
        assert_eq!(f.remaining_ms, Some(MAX_FOCUS_PHASE_MS));
        assert_eq!(f.cycle_done, MAX_FOCUS_CYCLE);
        assert_eq!(f.history.len(), MAX_FOCUS_HISTORY);
        assert!(
            f.history
                .iter()
                .all(|h| h.actual_ms <= h.planned_ms && h.ended_ms >= h.started_ms)
        );
        assert_eq!(
            f.history.last().unwrap().started_ms,
            10 + 1499,
            "newest kept"
        );
    }

    #[test]
    fn a_completely_full_state_file_stays_readable_under_the_size_cap() {
        // Worst case the app can legitimately write: every list at its cap, longest names.
        let mut s = AppState::default();
        for id in 0..MAX_TIMER_RECORDS as u32 {
            let mut t = timer(id);
            t.name = "N".repeat(MAX_TIMER_NAME_CHARS);
            s.timers.push(t);
        }
        s.stopwatch.laps = vec![
            LapRec {
                split_ms: MAX_MS,
                total_ms: MAX_MS
            };
            MAX_LAP_RECORDS
        ];
        s.stopwatch.history = vec![
            SessionRec {
                ended_ms: i64::MAX,
                total_ms: MAX_MS,
                laps: 200
            };
            MAX_HISTORY_RECORDS
        ];
        s.focus = focus_rec();
        s.focus.history = vec![
            FocusSessionRec {
                phase: FocusPhaseKind::ShortBreak,
                outcome: FocusOutcomeKind::Completed,
                started_ms: i64::MAX - 1,
                ended_ms: i64::MAX,
                planned_ms: MAX_FOCUS_PHASE_MS,
                actual_ms: MAX_FOCUS_PHASE_MS,
            };
            MAX_FOCUS_HISTORY
        ];
        // The app must never write a file it cannot read back (the store would quarantine it as corrupt), so the
        // worst case has to stay under the cap with a margin (here: at most 80 %).
        let bytes = s.to_toml_string().unwrap().len() as u64;
        assert!(
            bytes * 5 < MAX_STATE_BYTES * 4,
            "{bytes} bytes is too close to the {MAX_STATE_BYTES} cap"
        );
    }
}
