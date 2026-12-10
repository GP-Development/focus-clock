# Architecture

> Status legend used across all docs: **[IMPL]** implemented and tested · **[PART]** partially implemented ·
> **[PLAN]** designed, not built. Never describe a **[PLAN]** item as working.

## 1. Goals that shape the design

1. Functional engines (time, timers, focus) are **UI-independent and GPU-independent**, and testable with a fake clock.
2. The renderer **never owns authoritative state**. It receives a plain parameter struct every frame.
3. One GPU device, one render loop, owned by eframe. We add *paint callbacks*, not a second renderer.
4. Lightweight, single-threaded-by-default, event-driven: UI emits `UiAction`s, the app shell executes side effects.
5. Security first: no network, no `unsafe`, no telemetry, validated local files only (see [SECURITY.md](SECURITY.md)).

## 2. Workspace layout

```
focus-clock/
├── app/                      binary crate `focus-clock`  — composition root (eframe shell)
├── crates/
│   ├── focus-core/           time sources, clock engine, day/year progress, formatting      [IMPL]
│   ├── focus-ascii/          ASCII engine: ramps, grids, box drawing, procedural scenes, moon [IMPL]
│   ├── focus-astro/          sun position, sunrise/sunset/twilight, moon phase (pure maths, 0 deps) [IMPL]
│   ├── focus-cosmos/         universe model: catalogues, VSOP87/Meeus ephemerides, cameras, procedural layers (pure, M8) [IMPL]
│   ├── focus-online/         optional allow-listed HTTPS fetch (JPL small bodies); linked only with the app's `online` feature [IMPL]
│   ├── focus-config/         schema, validation, themes + user-theme catalogue, layout, atomic persistence [IMPL]
│   ├── focus-platform/       per-user directories; future Windows-only integration          [PART]
│   ├── focus-renderer/       WGSL pipelines + egui-wgpu paint callbacks                     [IMPL]
│   └── focus-ui/             CHRONOS dashboard, widgets, settings overlay, input mapping     [IMPL]
├── assets/                   fonts, shaders (WGSL), themes (TOML), ascii art
└── docs/                     this documentation (+ decisions/, plans/)
```

### Structural changes versus the original proposal (all intentional)

| Change | Reason |
|---|---|
| Added `focus-ascii` crate | ASCII is a major product pillar with real, UI-free logic (ramps, scenes, grids). Keeping it out of `focus-ui` keeps it unit-testable and reusable by the future scene engine. |
| No top-level `tests/` directory | A virtual workspace manifest has no package to own it. Integration tests live in each crate's `tests/` directory (e.g. `crates/focus-config/tests/`). |
| No `windows-rs` dependency yet | Milestone 1 needs no Windows API that `std`/winit does not already cover. It is added to `focus-platform` when the first real need (sleep/resume, execution-state, toast) lands. See [WINDOWS_INTEGRATION.md](WINDOWS_INTEGRATION.md). |
| `bytemuck` not used | The workspace forbids `unsafe`; `bytemuck`'s derives emit `unsafe impl`. The single uniform block is serialised with safe `f32::to_ne_bytes`. |

## 3. Dependency direction

Arrows mean "depends on". There are no cycles; lower rows know nothing about higher rows.

```
                    app  (composition root: eframe::App, I/O, side effects)
        ┌────────┬───┴────┬──────────┬───────────┐
        ▼        ▼        ▼          ▼           ▼
   focus-ui  focus-platform  focus-config  focus-renderer  focus-core
        │                         ▲            (egui,wgpu)      ▲
        ├─────────────────────────┘                             │
        ├───────────────────────────────────────────────────────┤
        ├──► focus-renderer                                     │
        └──► focus-ascii                                  (jiff)
```

Hard rules (enforced by review; see CLAUDE.md):

* `focus-core`, `focus-ascii`, `focus-astro`, `focus-config` depend on **no** GUI/GPU crate. `focus-astro` depends on nothing; only `focus-core` depends on it.
* `focus-cosmos` depends on no GUI/GPU/IO crate (glam + vsop87 only); `focus-ui` consumes it. `focus-online` is the **only** crate that may open a socket (feature `net`), and only `app --features online` links it.
* `focus-renderer` depends on **no** other workspace crate. The UI translates theme/config into `BackgroundParams`.
* `focus-ui` performs **no file or OS I/O**. It reads snapshots and emits `UiAction`.
* `focus-platform` is the only crate allowed to call OS APIs directly.
* Only `app` knows about `eframe` and window lifecycle.

## 4. Application lifecycle

1. `main()` → `init_logging()` (tracing, `RUST_LOG`-filterable, stderr only).
2. `focus_platform::config_dir()` → `ConfigStore::load()`. Missing file → defaults. Corrupt file → moved aside to
   `config.toml.corrupt`, defaults used, a warning is logged and surfaced in the settings overlay. Values are validated/clamped.
3. Build `eframe::NativeOptions` (borderless fullscreen or decorated window, wgpu renderer, vsync).
4. eframe creates the window, wgpu instance/adapter/device and the egui context; `FocusClockApp::new`:
   installs fonts + style (`focus_ui::install`), registers GPU pipelines (`focus_renderer::register`) into
   egui-wgpu's `callback_resources`, builds the `ClockEngine` with `SystemTimeSource`.
5. Every frame `App::ui` → `engine.snapshot()` → `Dashboard::show()` → returns `Vec<UiAction>` → shell executes them
   (toggle fullscreen, persist config, quit) → shell schedules the next repaint (§6).
6. `on_exit` flushes any pending config write.

## 5. Event flow

```
OS/winit events ─► egui input ─► Dashboard::show ─► UiAction ─► FocusClockApp::apply
                                       │                              │
              ClockSnapshot (read-only)│                              ├─► ViewportCommand (fullscreen, cursor)
                                       ▼                              ├─► ConfigStore::save (debounced, atomic)
                           egui shapes + PaintCallback                └─► process exit
                                       │
                                       ▼
                       focus-renderer callbacks (prepare → paint)

Each frame, before drawing:  ClockWatch.observe → TimerSet.on_clock_jump · TimerSet.tick → TimerEvents · build read-only
FocusEngine.tick → FocusEvents · build read-only TimerView / StopwatchView / WorldRow / FocusView (+ FocusStats on the Focus page)
lists → FrameContext.   UiAction::Timer / ::Stopwatch / ::Focus commands are executed by the
shell against the focus-core engines and persisted to state.toml (debounced, atomic).
```

`UiAction` is the *only* channel from UI to side effects; timer/stopwatch changes travel as `UiAction::Timer(cmd)` /
`UiAction::Stopwatch(cmd)` / `UiAction::Focus(cmd)` and are executed by the shell against `focus-core` engines. Engines report back through
`TimerEvent`s from `tick`, consumed once per frame, and through read-only `*View` structs. No background threads are
required until audio/notifications need them.

## 6. Time and frame scheduling

* **Authoritative time** = `TimeSource` (wall clock UTC + monotonic). Frames and FPS never influence time.
* **Clock cadence is separate from animation cadence.** `ClockEngine::time_until_next_tick(precision)` tells the shell
  when the *displayed digits* next change; the performance profile decides how often *animation* needs frames.
  The shell requests a repaint at `min(animation_interval, next_clock_tick)`; with all animation off the app wakes
  once per displayed second (or minute).
* **Animation time** is egui's monotonic `input.time`, uploaded as a shader uniform. Animation speed changes scale
  the uniform; no state accumulates per frame.

See [PERFORMANCE.md](PERFORMANCE.md) for the profile table and [RENDERING.md](RENDERING.md) for the GPU side.

## 7. Persistence architecture

* One TOML file `config.toml` under the per-user config directory (`%APPDATA%\FocusClock\` on Windows).
* Writes are atomic (write temp file in the same directory → `rename`), debounced to ≥500 ms after the last change.
* Reads are size-capped (256 KiB), parsed with serde (`#[serde(default)]` so older/newer files load), then validated.
* Runtime state (timers, stopwatch; later focus history) lives in a separate `state.toml` so a corrupt state file never
  loses user preferences, and vice-versa. Both files go through the generic `TomlStore<D: Document>` (ADR-0006).
  See [DATA_MODEL.md](DATA_MODEL.md).
* On start-up the shell restores timers/stopwatch from `state.toml` (`app/src/persist.rs`); elapsed-while-closed timers
  raise a "missed" alert. State is written debounced after changes and once more on exit.

## 8. Threading model

Single UI thread today. Rules for adding threads: only for blocking I/O or audio; communicate by channel; never block the
UI thread; never touch egui from another thread except `Context::request_repaint`. Any thread addition requires an ADR.

## 9. Extension points (where future features plug in)

| Feature | Crate / module | Hook |
|---|---|---|
| Countdown timers, stopwatch **[IMPL]**; focus sessions **[PLAN]** | `focus-core::{timer,stopwatch}` (`focus` in M4) | Deadline-based state machines driven by `TimeSource`; UI panels in `focus-ui::panels::{timers,stopwatch}` |
| World clock **[IMPL]** | `focus-core::world` on top of `ClockZone::Iana` | `focus-ui::panels::world`; zone list in `config.toml` `[world]` |
| Clock jump / resume detection **[IMPL]** | `focus-core::watch` | Native Windows power events **[PLAN]** (ADR-0007) |
| Scenes | `focus-ascii::scenes` (CPU) and `focus-renderer` passes (GPU) | `Scene` selection in config |
| Post-processing (bloom, CRT, grading) **[IMPL]** | `focus-renderer::post` + `app` (`output_hook`) | Offscreen UI target; see [RENDERING.md](RENDERING.md) §7, ADR-0011 |
| Layout engine | `focus-ui::layout` | Replaces the fixed M1 column layout |
| Astronomy **[IMPL]** | `focus-astro` (pure maths) → `focus-core::sky::SkyReport` | SKY page (`focus-ui::panels::sky`); manual `[location]`, ADR-0012 |

Decision records: [decisions/](decisions/README.md).
