# Configuration

Rationale and failure behaviour: [ADR-0003](decisions/0003-config-format-and-persistence.md). Code: `crates/focus-config`.

## 1. Location

| OS | Path |
|---|---|
| Windows | `%APPDATA%\FocusClock\config.toml` |
| Linux (dev only) | `$XDG_CONFIG_HOME/focus-clock/config.toml` or `~/.config/focus-clock/config.toml` |
| macOS (dev only) | `~/Library/Application Support/FocusClock/config.toml` |
| Override | `FOCUS_CLOCK_CONFIG_DIR=<absolute dir>` (relative paths are rejected) |

Files next to it: `config.toml.tmp` (transient during a save), `config.toml.corrupt` (last unreadable config).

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
```

### Validation rules (`AppConfig::validate`)

* Floats: NaN/∞ → default; otherwise clamped to the documented range.
* `schema_version` newer than supported → loaded best-effort, warning logged, file is **not** rewritten until the user changes a setting.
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
