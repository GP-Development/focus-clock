//! `state.toml`: runtime state that must survive a restart — timers, the stopwatch and its session history
//! (ADR-0006).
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
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            timers: Vec::new(),
            stopwatch: StopwatchRec::default(),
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
    let Some(value) = table.get(key) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        out.push(note(key, "not a list; ignored"));
        return Vec::new();
    };
    let mut list = Vec::new();
    for (i, item) in items.iter().take(MAX_SCAN).enumerate() {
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
                    history: lenient_list(t, "history", &mut out),
                };
                state.stopwatch = sw;
            } else {
                out.push(note("stopwatch", "not a table; ignored"));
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
            "# Focus Clock runtime state (timers, stopwatch). Written by the application; safe to delete.\n{body}"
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
}
