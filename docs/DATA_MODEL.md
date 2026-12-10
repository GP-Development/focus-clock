# Data Model

## 1. Implemented types (Milestones 1–3)

### `focus-core`

```text
trait TimeSource: Send + Sync { fn now_utc(&self) -> jiff::Timestamp; fn monotonic(&self) -> Duration; }
SystemTimeSource                         production: SystemTime (saturating, never panics) + std::time::Instant
ManualTimeSource                         tests: set_utc(), advance(Duration) — moves both clocks coherently

enum ClockZone { System, Iana(jiff::tz::TimeZone) }   // ClockZone::iana("Europe/London") -> Option; unknown names -> None

ClockEngine { source: Arc<dyn TimeSource>, zone: ClockZone }
  snapshot()                    -> ClockSnapshot
  time_until_next_tick(Tick)    -> Duration   // until displayed digits change (Tick::{Second, Minute, Millis})

ClockSnapshot {
  utc: jiff::Timestamp, local: jiff::ZonedDateTime,
  offset_seconds: i32, is_dst: bool, zone_label: String,   // "Europe/London" / "UTC+01:00"
  day: Progress, year: Progress, iso_week: u32, day_of_year: u32, days_in_year: u32,
}
Progress { fraction: f64 (0..=1), elapsed: Duration, remaining: Duration, length: Duration }
```

`is_dst` is the tz database's own DST flag (correct for Ireland and Lord Howe; ADR-0005).

Properties (tested): `elapsed + remaining == length`; fraction monotonic within a day; length is 23/24/25 h on DST days;
local midnight inside a DST gap resolves to the first valid instant after the gap.

### `focus-config`

`AppConfig { schema_version, theme, display, clock, performance, effects, panels, world, timers, focus }` (see CONFIGURATION.md),
`Theme { id, name, palette: Palette }`, `Palette { background, surface, primary, accent, secondary, grid, warning: Rgb }`,
`Rgb(u8,u8,u8)` serialised as `"#RRGGBB"`, `PerformanceProfile`, `HourFormat`, `LoadReport`, `Correction`, `ConfigStore`.

### `focus-ui`

`UiAction { ToggleFullscreen, SetFullscreen(bool), ConfigChanged, Timer(TimerCommand), Stopwatch(StopwatchCommand), Focus(FocusCommand), Quit }` — the only UI → shell channel (no longer `Copy`).
`Page { Clock, Timers, Stopwatch, Focus, World }` — which page the centre area shows (UI-only state, not persisted).
`RenderInfo { fps, frame_ms, target_fps, adapter, backend }` — shell → UI diagnostics (display only).

## 2. Event definitions

| Event | Direction | Status |
|---|---|---|
| `UiAction::{ToggleFullscreen, SetFullscreen, ConfigChanged, Quit}` | UI → shell | [IMPL] |
| `UiAction::Timer(TimerCommand)` / `UiAction::Stopwatch(StopwatchCommand)` / `UiAction::Focus(FocusCommand)` | UI → shell → engines | [IMPL] M2 / M4 |
| `TimerEvent { id, name, missed, restarted }` | `TimerSet::tick` / `restore` → shell (logged; the UI derives the alert from `TimerView.status`) | [IMPL] M2 |
| `ClockJump { kind: Forward\|Backward, magnitude }` | `ClockWatch::observe` → shell → `TimerSet::on_clock_jump` + transient message | [IMPL] M3 |
| `FocusEvent { phase, outcome, next }` | `FocusEngine::tick` / `restore` → shell (logged; the UI derives alerts from `FocusView.status`) | [IMPL] M4 |
| `SystemEvent::{Resumed, ClockChanged, DisplayChanged}` | native platform → shell | [PLAN] (portable jump detection is [IMPL]; native events deferred, ADR-0007) |

## 3. Timers **[IMPL — M2]** (ADR-0006)

```text
TimerId(u32)                                   unique per set, never reused within a session
Repeat { Once | Times(n ≤ 99) | Forever }      Times(n) = n further automatic restarts
TimerState {
  Idle,
  Running { deadline: Timestamp },             absolute UTC deadline; remaining = deadline - now, never decremented per frame
  Paused  { remaining: Duration },
  Elapsed { at: Timestamp, missed: bool },     awaiting acknowledgement; missed = noticed > 5 s late (asleep / closed)
}
Timer { id, name (≤ 32 chars, sanitised), duration (1 s ..= 99:59:59), repeat, repeats_done, state }
TimerCommand { Add, AddAndStart, Start, Pause, Resume, Reset, Remove, Acknowledge, AcknowledgeAll }
TimerSet { ≤ 16 timers }   apply(cmd, now) · tick(now) -> Vec<TimerEvent> · next_wakeup(now) · views(now)
                           on_clock_jump(&ClockJump) · records() / restore(records, now)
```

* **Clock changes** (ADR-0007): a backward wall-clock jump shifts running deadlines later by the same amount
  (remaining preserved); a forward jump leaves deadlines absolute, so overdue timers fire as *missed*.
* **Restart:** persisted deadlines are recomputed against the new `now`. A timer that elapsed while the app was closed
  fires **once** and is marked missed; a repeating timer skips the missed cycles and starts a fresh one.
* **Presets** are `[[timers.presets]] { name, seconds }` in `config.toml` (≤ 12; number keys 1–9 start the first nine).
* `parse_duration("25:00" | "1:30:00" | "90s" | "5m" | "1h30m" | "25")` is the only way typed text becomes a duration.

## 4. Stopwatch **[IMPL — M2]**

```text
StopwatchState { Idle | Running{ since: mono, accumulated } | Paused{ accumulated } }
elapsed = accumulated + (mono_now - since), saturating at 99:59:59.99   // monotonic only: wall-clock changes never matter
Lap { index, split, total }     ≤ 200 per run
Session { ended_ms, total, laps }   history ring ≤ 50, appended on Reset when elapsed > 0
StopwatchCommand { Toggle, Lap, Reset, ClearHistory }
```
Display truncates to centiseconds (never shows time that has not elapsed). The monotonic clock does not advance
while the PC sleeps, so sleep time is not counted. A stopwatch that was running when the app closed continues,
advanced by the wall-clock time away (clamped to 0..=99:59:59.99).

## 4b. World clock **[IMPL — M3]**

```text
WorldSpec { label, zone }                  from [[world.zones]] (≤ 12; zone names shape-checked in config)
WorldClock::new(&[WorldSpec]) -> (WorldClock, unknown_zone_names)     unknown names are skipped and reported
WorldClock::rows(utc, home: &ClockZone, TimeFormat) -> Vec<WorldRow>
WorldRow { label, zone_name, time, date, offset_label, offset_seconds, delta_seconds, delta_label ("+5H 30M"),
           day_shift (-1 yesterday .. +n), is_day (06:00 ≤ local hour < 18:00), is_dst }
```
Day/night is derived from the zone's local hour until astronomy (M7) provides sun altitude.

## 5. Focus sessions **[IMPL — M4]** (ADR-0009)

```text
FocusPhase { Focus | ShortBreak | LongBreak }          (being idle is a FocusStatus, not a phase)
Outcome    { Completed | Skipped | Stopped | Missed }  Missed = deadline passed unwatched (closed / asleep): recorded, never counted
FocusSettings { focus, short_break, long_break: Duration, cycles_before_long: 2..=12, daily_goal: 0..=24, auto_advance }
                                                        every accessor clamps; passed to each call, never stored in the engine
State { Idle | Active{ phase, planned, started, run: Running{deadline} | Paused{remaining} } | Waiting{ next, since } }
FocusSession { phase, outcome, started_ms, ended_ms, planned_ms, actual_ms }     append-only history, ≤ 1000, oldest first
FocusCommand { Toggle | Skip | Stop | ClearHistory }
FocusEngine  apply(cmd, now, &cfg) -> bool · tick(now, &cfg) -> Vec<FocusEvent> · next_wakeup(now)
             on_clock_jump(&ClockJump) · view(now, &cfg) -> FocusView · stats(now, &ClockZone, &cfg) -> FocusStats
             record_state() / restore(&FocusRecord, now, &cfg) -> (engine, events)
FocusView  { status: Idle|Running|Paused|Waiting, phase, next, remaining, planned, fraction, cycle_position, cycle_len }   cheap, per frame
FocusStats { today_sessions, today_focus, goal, streak_days, week[7], total_sessions, total_focus, recent[8] }            derived, Focus page only
```

* **Transitions:** `Toggle`: idle → focus; running ⇄ paused; waiting → start the pending phase. `Skip`: record
  `Skipped` (time that ran) and start the next phase (a skipped focus earns no cycle credit; skipping a pending phase
  starts the one after it). `Stop`: record `Stopped`, go idle, cycle restarts. A phase reaching its deadline while
  watched is `Completed`; after a focus the next phase is a long break when `cycle_done ≥ cycles_before_long`, else a short
  one; after a long break the cycle resets. `auto_advance` starts the next phase anchored at the previous deadline;
  otherwise the engine waits (`Waiting`) and the UI raises an alert.
* **Missed:** noticed > 5 s after the deadline (or found past it on restore) → `Missed`, idle, cycle reset (ADR-0007: a
  forward clock jump is indistinguishable from sleep). A backward jump shifts the deadline later (remaining preserved).
* **Statistics** are recomputed from the history in the display zone: *today* = local calendar day; *streak* = consecutive
  local days ending today (or yesterday while today is empty) with ≥ 1 completed focus session; focus *time* includes
  the partial time of skipped/stopped sessions, *sessions* count only completed ones.
* Entries with < 1 s of actual time are not recorded. Restore sorts the history by end time, then keeps the newest 1000.

## 6. Persistence files **[PART]**

| File | Contents | Status |
|---|---|---|
| `config.toml` | user preferences | [IMPL] |
| `themes/*.toml` | user themes | [PLAN] |
| `state.toml` | timers, stopwatch (+ laps, ≤ 50-entry session history), focus engine state + ≤ 1000-entry focus history, schema_version | [IMPL] M2 / M4 |
| `layouts.toml` | saved layouts | [PLAN] |

All use the atomic-write + corrupt-quarantine mechanism of `TomlStore<D: Document>` (`ConfigStore` is the alias
`TomlStore<AppConfig>`; `state.toml` is `TomlStore<AppState>`). Do not copy-paste it for a third file type — implement
`Document` instead. `focus-config` stores plain primitives (milliseconds, strings); `app/src/persist.rs` maps them to the
`focus-core` records, and both layers validate (ADR-0006).
