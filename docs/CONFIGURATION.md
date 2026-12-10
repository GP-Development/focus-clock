# Configuration

Rationale and failure behaviour: [ADR-0003](decisions/0003-config-format-and-persistence.md). Code: `crates/focus-config`.

## 1. Location

| OS | Path |
|---|---|
| Windows | `%APPDATA%\FocusClock\config.toml` |
| Linux (dev only) | `$XDG_CONFIG_HOME/focus-clock/config.toml` or `~/.config/focus-clock/config.toml` |
| macOS (dev only) | `~/Library/Application Support/FocusClock/config.toml` |
| Override | `FOCUS_CLOCK_CONFIG_DIR=<absolute dir>` (relative paths are rejected) |

Files next to it: `config.toml.tmp` (transient during a save), `config.toml.corrupt` (last unreadable config),
and the runtime-state pair `state.toml` / `state.toml.tmp` / `state.toml.corrupt` (§7).

## 2. Schema v1 **[IMPL]**

```toml
schema_version = 1          # integer; files from the future still load (unknown keys ignored)
theme = "chronos"           # theme id; unknown id falls back to chronos (warning)

[display]
fullscreen = true                 # borderless fullscreen at start
hide_cursor_after_secs = 3.0      # 0 = never hide. Range 0..=60

[clock]
hour_format = "h24"               # "h24" | "h12"
show_seconds = true
show_millis = false               # forces continuous repainting while visible

[performance]
profile = "dynamic"               # "ambient" | "standard" | "high_refresh" | "dynamic"

[effects]
background = true                 # GPU background pass
starfield = 0.8                   # all intensities 0.0..=1.0; 0 disables that layer's work
grid = 0.6
haze = 0.5
scanlines = 0.35                  # overlay pass
vignette = 0.6
flicker = 0.10
animation_speed = 1.0             # 0.0..=4.0 (0 freezes all animation: shader, scene, colon pulse)

[panels]
ascii = true
telemetry = true
hints = true

[world]                           # M3 — at most 12 entries; invalid ones are dropped with a notice
zones = [
  { label = "UTC",      zone = "UTC" },
  { label = "LONDON",   zone = "Europe/London" },
  { label = "NEW YORK", zone = "America/New_York" },
  { label = "TOKYO",    zone = "Asia/Tokyo" },
  { label = "SYDNEY",   zone = "Australia/Sydney" },
]

[timers]                          # M2 — at most 12 presets; the first nine get number keys on the Timers page
presets = [
  { name = "FOCUS",       seconds = 1500 },
  { name = "SHORT BREAK", seconds = 300 },
  { name = "LONG BREAK",  seconds = 900 },
  { name = "TEA",         seconds = 180 },
  { name = "EGG",         seconds = 600 },
]

[focus]                           # M4 — Pomodoro (ADR-0009); changes apply from the next phase
focus_minutes = 25                # 1..=180
short_break_minutes = 5           # 1..=60
long_break_minutes = 15           # 1..=120
cycles_before_long = 4            # 2..=12 completed focus sessions before a long break
daily_goal = 4                    # 0..=24 completed sessions per day (0 = no goal)
auto_advance = false              # true: the next phase starts by itself; false: wait for Space/Enter
```

### Validation rules (`AppConfig::validate`)

* Floats: NaN/∞ → default; otherwise clamped to the documented range.
* `schema_version` newer than supported → loaded best-effort, warning logged, file is **not** rewritten until the user changes a setting.
* `world.zones[].zone`: 1–64 bytes of `A-Z a-z 0-9 / _ + -`, no empty/`.`/`..` path segment; otherwise the entry is dropped.
  A well-formed name that is not in the bundled tz database is skipped at start-up and listed in the settings notice.
* `focus.*`: integers outside the documented ranges are clamped (a `Correction` is logged); a negative or non-integer
  value is a type error that resets the whole `[focus]` section to its defaults. Not-a-table `focus = …` is ignored.
* `world.zones[].label`, `timers.presets[].name`: control characters removed, trimmed, ≤ 24 / 32 characters (empty → derived
  from the zone / `TIMER`). Lists longer than 12 are truncated. `timers.presets[].seconds`: `0` drops the entry, values above
  359 999 (99:59:59) are clamped; a negative number is a type error that resets the whole `[timers]` section.
* Every correction is returned as a `Correction { field, was, now }` list for logging/UI; the app never operates on invalid values.

## 3. Theme schema v1 **[IMPL: palette]**

`assets/themes/chronos.toml` (embedded in the binary; same schema will be accepted from `%APPDATA%\FocusClock\themes\*.toml`, **[PLAN]**).

```toml
id = "chronos"
name = "CHRONOS"

[palette]                 # every colour is "#RRGGBB" (case-insensitive); anything else is a load error
background = "#080D10"
surface    = "#101B19"
primary    = "#D5F2D6"
accent     = "#A7D6A0"
secondary  = "#66847D"
grid       = "#244039"
warning    = "#E8B66B"
```

Planned theme sections **[PLAN]** (additive — no schema bump needed): `[typography]` (font family ids, scale),
`[borders]` (style: light/heavy/double/rounded, width), `[spacing]`, `[effects]` (theme-default intensities),
`[ascii]` (default ramp, density), `[animation]` (speed multipliers).

## 4. Layouts and scenes **[PLAN]**

```toml
# Future: saved layouts live in layouts.toml, scenes in config [scene]
[[layout.panels]]
id = "clock"        # clock | day_progress | telemetry | ascii | timers | stopwatch | world | focus
rect = [0.25, 0.2, 0.5, 0.5]   # normalised x, y, w, h
visible = true
```

## 5. Migrations

Rules: additive changes need no bump (new field + `#[serde(default)]`). A rename/removal/semantic change bumps
`SCHEMA_VERSION`, adds `migrate_vN_to_vN+1(&mut toml::Table)` run *before* deserialisation, and a test with a frozen
fixture of the old file in `crates/focus-config/tests/fixtures/`. Never rewrite a user's file on a failed migration.

## 6. Corruption & recovery behaviour (tested)

| Situation | Result |
|---|---|
| File missing | Defaults; file created on first change |
| Invalid TOML syntax | File moved to `config.toml.corrupt`; defaults used; notice shown in settings |
| Valid TOML but a section has wrong types / bad values | Only that section falls back to defaults (other sections kept); out-of-range numbers are clamped; each correction is reported in the notice |
| File > 256 KiB | Treated as corrupt (not read into memory) |
| Out-of-range values | Clamped; `Correction`s logged |
| Crash mid-write | Old `config.toml` intact (atomic rename); stale `.tmp` is overwritten next save |
| Read-only directory | App runs with in-memory settings; save errors logged once per change burst |

## 7. `state.toml` (runtime state) **[IMPL — M2]**

Written automatically (debounced ≥ 500 ms after a change, and on exit); safe to delete (timers and stopwatch reset).
Same location, size cap (256 KiB), quarantine (`state.toml.corrupt`) and atomic-write rules as `config.toml`, handled by
the same `TomlStore`. Corruption of one file never affects the other. Schema (ADR-0006, DATA_MODEL.md §3–4):

```toml
schema_version = 1

[[timers]]
id = 0
name = "TEA"
duration_ms = 180000
repeat = "once"              # "once" | "times" | "forever"
repeat_count = 0             # for "times": 0..=99
repeats_done = 0
state = "running"            # "idle" | "running" | "paused" | "elapsed"
deadline_ms = 1796878301419  # Unix ms; running
# remaining_ms = 90000       # paused
# at_ms = ...                # elapsed
missed = false

[stopwatch]
running = false
elapsed_ms = 0
saved_ms = 1796878070275     # Unix ms when written (to account for time away while running)
laps = [{ split_ms = 1000, total_ms = 1000 }]
history = [{ ended_ms = 1796878000000, total_ms = 65000, laps = 3 }]
```

```toml
[focus]                      # M4 — engine state (ADR-0009); history is derived into statistics, never stored as counters
state = "running"            # "idle" | "running" | "paused" | "waiting"
phase = "short_break"        # active phase, or (waiting) the phase awaiting a start: "focus" | "short_break" | "long_break"
planned_ms = 300000
started_ms = 1796878000000
deadline_ms = 1796878300000  # running
# remaining_ms = 120000      # paused
# since_ms = 1796878300000   # waiting
cycle_done = 1               # focus sessions completed in the current cycle (0..=12)

[[focus.history]]            # oldest first on write; sorted by end time on load
phase = "focus"
outcome = "completed"        # "completed" | "skipped" | "stopped" | "missed"
started_ms = 1796876800000
ended_ms = 1796878300000
planned_ms = 1500000
actual_ms = 1500000
```

Focus limits (enforced on load, then again by the engine): ≤ 1000 history entries (newest kept, sorted by end time),
phase lengths ≤ 180 min, `actual ≤ planned`, `ended ≥ started`, cycle counter ≤ 12; a bad history entry is dropped and
the rest kept; a bad engine header resets only the engine (to idle). Worst case the file stays ≈ 190 KB < 256 KiB cap.

Limits (enforced on load): ≤ 16 timers (unique ids), duration 1 s..=99:59:59, names ≤ 32 chars without control characters,
≤ 200 laps, ≤ 50 history entries; each timer/lap/session entry is parsed on its own, so one bad entry is dropped and the rest kept.
Integers must fit a signed 64-bit TOML integer (larger values are a syntax error → the file is quarantined).
