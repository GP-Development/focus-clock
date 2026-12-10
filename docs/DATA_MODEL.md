# Data Model

## 1. Implemented types (Milestone 1)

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

`AppConfig { schema_version, theme, display, clock, performance, effects, panels }` (see CONFIGURATION.md),
`Theme { id, name, palette: Palette }`, `Palette { background, surface, primary, accent, secondary, grid, warning: Rgb }`,
`Rgb(u8,u8,u8)` serialised as `"#RRGGBB"`, `PerformanceProfile`, `HourFormat`, `LoadReport`, `Correction`, `ConfigStore`.

### `focus-ui`

`UiAction { ToggleFullscreen, SetFullscreen(bool), ConfigChanged, Quit }` — the only UI → shell channel.
`RenderInfo { fps, frame_ms, target_fps, adapter, backend }` — shell → UI diagnostics (display only).

## 2. Event definitions

| Event | Direction | Status |
|---|---|---|
| `UiAction::*` | UI → shell | [IMPL] |
| `EngineEvent::TimerElapsed{id}` / `StopwatchLap{..}` / `FocusPhaseChanged{..}` | engines → shell/UI, drained once per frame | [PLAN] |
| `SystemEvent::{Resumed, ClockChanged, DisplayChanged}` | platform → shell | [PLAN] (clock-jump detection portable in core) |

## 3. Timers **[PLAN — M2]**

```text
TimerId(u64)
Timer { id, name, duration: Duration, repeat: Repeat{None|Count(n)|Forever}, state: TimerState }
enum TimerState {
  Idle,
  Running { deadline_utc: DateTime<Utc>, anchor_mono: Duration },   // deadline-based; never decremented per frame
  Paused  { remaining: Duration },
  Elapsed { at_utc: DateTime<Utc>, acknowledged: bool },
}
```
Remaining = `deadline_utc - now_utc` cross-checked against the monotonic anchor; if they disagree by > 2 s (clock
changed / sleep) the monotonic value wins for *running intervals*, and the discrepancy is logged. Persistence stores
`deadline_utc` so a restart recomputes remaining; timers that elapsed while the app was closed fire once, marked "missed".
Presets: ordered list of `(name, duration)` in config.

## 4. Stopwatch **[PLAN — M2]**

`Stopwatch { state: Idle | Running{start_mono, accumulated} | Paused{accumulated}, laps: Vec<Lap{ index, split: Duration, total: Duration }> }`.
Elapsed always = `accumulated + (monotonic_now - start_mono)`. Millisecond precision via `Duration`; display rounds,
never truncates state. Session history persisted in `state.toml` (bounded ring, e.g. last 200 sessions).

## 5. Focus sessions **[PLAN — M4]**

```text
enum FocusPhase { Idle, Focus, ShortBreak, LongBreak }
FocusConfig { focus: 25m, short_break: 5m, long_break: 15m, cycles_before_long: 4, daily_goal_sessions: u32, auto_advance: bool }
FocusSession { started_utc, ended_utc, phase, completed: bool, interrupted_reason: Option<_> }
```
Transitions are explicit functions `fn advance(state, event, now) -> (state, Vec<Effect>)` (pure, table-tested); history
is append-only and statistics (streaks, daily totals) are *derived*, never stored.

## 6. Persistence files **[PART]**

| File | Contents | Status |
|---|---|---|
| `config.toml` | user preferences | [IMPL] |
| `themes/*.toml` | user themes | [PLAN] |
| `state.toml` | timers, stopwatch history, focus history, schema_version | [PLAN] |
| `layouts.toml` | saved layouts | [PLAN] |

All use the atomic-write + corrupt-quarantine mechanism of `ConfigStore` (generalised to `TomlStore<T>` when the second
file type arrives — do not copy-paste).
