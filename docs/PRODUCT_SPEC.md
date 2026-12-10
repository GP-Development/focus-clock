# Product Specification

## 1. Vision

Focus Clock is a customisable digital clock that behaves like a **visual instrument**: a permanent, beautiful ambient
object on a desk or wall display that is also a serious time/focus tool. It blends terminal (TUI) aesthetics,
ASCII/Unicode art, industrial instrumentation, futuristic computer interfaces and astronomical visualisation, powered by
GPU effects. The visual experience is a primary feature, not decoration.

* **Platform:** Windows 11 x64. Single native `.exe`; no Python/Node/Electron/browser runtime.
* **Display:** fullscreen-first, borderless, immersive; windowed fallback.
* **Input:** keyboard and mouse.
* **Local-only:** no network, accounts, telemetry, backend or plugin execution ([SECURITY.md](SECURITY.md)).

## 2. Visual identity — theme CHRONOS (default)

Near-black backgrounds, muted green phosphor highlights, pale-green primary type, monospaced technical typography, fine
grid lines and borders, large digital numerals, ASCII visualisations, subtle glow/atmosphere, technical telemetry,
minimal but purposeful animation.

| Role | Hex |
|---|---|
| Background | `#080D10` |
| Surface | `#101B19` |
| Primary (text, numerals) | `#D5F2D6` |
| Accent | `#A7D6A0` |
| Secondary | `#66847D` |
| Grid | `#244039` |
| Warning | `#E8B66B` |

Typography: JetBrains Mono (OFL), bundled. See [UI_UX.md](UI_UX.md).

## 3. Feature modules and status

| # | Module | Scope | Status |
|---|---|---|---|
| 1 | **Clock engine** | 12/24 h; seconds; optional ms; date + weekday; time-zone info; multiple zones; UTC reference; day & year progression; DST awareness | **[PART]** 12/24 h, seconds, ms, date/weekday, zone offset, UTC reference, day & year progress, DST-correct day length, injectable time — done. Multiple zones: engine supports `ClockZone::Iana`; UI/config for lists is [PLAN] (M3) |
| 2 | **Countdown timers** | Many concurrent timers, names, presets, pause/resume/reset, completion notification, recurring, persistence & recovery | **[PLAN]** M2 |
| 3 | **Stopwatch** | Start/pause/resume/reset, laps, splits, ms precision, session history | **[PLAN]** M2 |
| 4 | **World clock** | Configurable cities, IANA zones, UTC offsets, day/night indicator, difference from local | **[PLAN]** M3 |
| 5 | **Focus mode** | Pomodoro intervals, short/long breaks, daily goal, history, statistics, distraction-free presentation | **[PLAN]** M4 |
| 6 | **ASCII engine** | Static compositions, animated art, procedural visuals, density controls, palettes, box drawing, luminance→char, configurable resolution | **[PART]** ramps, grids, box drawing, progress bars, animated procedural orbit scene, static banner — done. User-selectable palettes/resolution UI: [PLAN] |
| 7 | **Scene engine** | Multiple environments, animated backgrounds, starfields, grids, particles, astronomical views | **[PART]** one GPU background scene (haze/stars/grid) + one ASCII scene. Scene switching, particles: [PLAN] |
| 8 | **Theme engine** | Colours, typography, borders, spacing, effects, charsets, animation speeds; arbitrary user palettes | **[PART]** palette schema (arbitrary hex) + built-in CHRONOS loaded from TOML. Typography/border/spacing/charset in theme files: [PLAN] M5 |
| 9 | **Layout engine** | Modular, resizable, positionable panels; visibility; saved layouts | **[PART]** panel visibility toggles + responsive fixed layout. Engine: [PLAN] M5 |
| 10 | **Astronomical mode** | Sun position, sunrise/sunset, lunar phase, day/night, starfields, orbital visualisation | **[PLAN]** M7 (starfield + orbit art exist as visuals only, not astronomically accurate) |

## 4. Milestone 1 acceptance (Visual Foundation)

1. Launches into a polished dashboard in borderless fullscreen (or windowed via config / `F11`).
2. Large digital clock from **real system time**; current date; **day progression** computed from actual local
   midnight-to-midnight (DST-aware); year progression.
3. Bundled monospaced font; coherent CHRONOS styling (no default-looking egui widgets).
4. ASCII artwork panel (static banner + animated procedural scene).
5. Animated GPU background (shader) and overlay effects, each configurable.
6. Keyboard navigation + mouse interaction; settings overlay; configurable fullscreen toggle.
7. Performance profiles Ambient / Standard / High refresh / Dynamic; idle ≈ one wake per second when nothing animates.
8. Config persisted; corrupt config recovered; everything documented.

## 5. Keyboard map (Milestone 1)

| Key | Action |
|---|---|
| `F11` / `Alt+Enter` | Toggle fullscreen ↔ window |
| `F1` / `S` | Toggle settings overlay |
| `Esc` | Close overlay; otherwise leave fullscreen |
| `Tab` / `Shift+Tab`, arrows, `Space`/`Enter` | Navigate and activate settings controls |
| `P` | Cycle performance profile |
| `A` / `T` / `H` | Toggle ASCII panel / telemetry panel / key hints |
| `F3` | Toggle diagnostics HUD |
| `Ctrl+Q` | Quit |

Mouse: double-click empty area toggles fullscreen; click the gear (top-right) for settings; hover tooltips; cursor
auto-hides after inactivity in fullscreen.

## 6. Non-goals (explicit)

Network features, cloud sync, accounts, telemetry, a backend service, a web frontend, a plugin execution system (initial
release), terminal-hosted rendering, non-Windows distribution (dev builds on Linux/macOS are best-effort only).

## 7. Future-feature requirements (for later milestones)

* Timers: deadline-based; survive restart (persist deadlines, recompute on load); elapsed-while-closed timers fire once on next launch with "missed" marking.
* Focus mode: explicit state machine `Idle → Focus → ShortBreak/LongBreak → …`; every transition recorded with UTC timestamps; statistics derived from the history, never stored redundantly.
* World clock: city list stored as IANA IDs; day/night from local hour until astronomy lands, then from sun altitude.
* Notifications: Windows toast + optional bundled audio cue; never blocks the UI thread.
