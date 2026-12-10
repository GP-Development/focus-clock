# CLAUDE.md — Focus Clock

Operating manual for Claude Code sessions in this repo. Keep it short and true; details live in `docs/`.
If this file and the code disagree, the code wins — then fix this file.

## A. Project summary
Focus Clock: offline, GPU-accelerated fullscreen clock for **Windows 11 x64**, Rust, egui/eframe + wgpu/WGSL.
Product spec: `docs/PRODUCT_SPEC.md`. Roadmap: `docs/DEVELOPMENT_ROADMAP.md`.
Non-goals (do not add without an ADR): network, accounts, telemetry, plugins, backend, auto-update.

## B. Security first (owner's top priority — applies to everything)
1. **Say what security step you are taking, and record it** in `docs/SECURITY.md` §6 (the security log).
2. `unsafe` is forbidden (`[workspace.lints] unsafe_code = "forbid"`). Do not add `bytemuck`/derive crates that emit it.
3. No network code, no new I/O surface, no secrets, no telemetry. Anything touching files, env, CLI, parsing or the OS
   needs: size caps, validation/clamping, absolute-path checks, tests, and a SECURITY.md note.
4. OS APIs only in `focus-platform`. Every new dependency: justify in `docs/DEPENDENCIES.md`, run `cargo audit` + `cargo deny check`.
5. Never claim a check passed unless you ran it. Never paste user email/personal details into outside requests.

## C. Architecture (see `docs/ARCHITECTURE.md`, ADRs in `docs/decisions/`)
```
app ──► ui ──► core, ascii, config, renderer
 │  └─► platform, config, renderer, core
renderer: no workspace deps · core/ascii/config: no GUI/GPU deps · platform: only OS-API crate
```
- `focus-core` — time model (`TimeSource`), DST-aware progress, formatting, **timers, stopwatch, world clock, clock-jump watch, focus (Pomodoro) engine + derived statistics** (ADR-0006/0007/0009). The **only** crate that depends on jiff (ADR-0005; `focus_core::Timestamp` is a re-export).
- `focus-ascii` — ASCII grids/ramps/box drawing/orbit scene. Pure and deterministic.
- `focus-config` — `config.toml` + `state.toml` schemas (plain primitives), theme, generic `TomlStore<D: Document>` (atomic save, size cap, quarantine). Add a new persisted file by implementing `Document`, not by copying the store.
- `focus-platform` — config dir, system time-zone name.
- `focus-renderer` — WGSL pipelines as `egui_wgpu::CallbackTrait` callbacks (ADR-0001). Uniform = 128 B (8×vec4); size is test-enforced via naga.
- `focus-ui` — layout (pure), widgets, pages (Clock/Timers/Stopwatch/Focus/World), dashboard, settings. No jiff/date-time library, no file I/O; timer/stopwatch/focus changes leave as `UiAction::Timer/Stopwatch/Focus` commands.
- `app` — window/event loop, repaint governor (`repaint.rs`), CLI, logging, engine driving + `state.toml` restore/save (`persist.rs`).

## D. Commands
```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit && cargo deny check
cargo build --release -p focus-clock
cargo check --workspace --target x86_64-pc-windows-gnu     # cfg type-check only
```
Linux visual check (no GPU): `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json xvfb-run -a -s "-screen 0 1280x720x24" ./target/debug/focus-clock --windowed`
(needs `mesa-vulkan-drivers libxkbcommon-x11-0 libegl1 xvfb xdotool x11-utils`; use `FOCUS_CLOCK_CONFIG_DIR` to isolate config; Xvfb has no WM so `--fullscreen` is not honoured).

## E. Conventions
- Rust stable, edition 2024. No `unwrap`/`expect`/`println!` outside tests (clippy-enforced).
- Dependency versions only in root `Cargo.toml`. egui/eframe/egui-wgpu/epaint **and wgpu 30** move together.
- Animation is a function of accumulated time, never frame count. Tests use `ManualTimeSource`.
- Docs are part of the change: update the relevant `docs/*.md`, and add an ADR (`docs/decisions/`) for architectural decisions.
- Do not commit/push unless asked. Work branch for the M4 session: `claude/practical-brown-fha6un` (earlier branches are merged). Do not open PRs unless asked.

## F. Current project state
**M0, M1 (PR #1), the zone-label change (PR #2) and M2/M3 (PR #3) are merged. M4 (Focus mode) is implemented on branch
`claude/practical-brown-fha6un`** (🟡: verified on Linux only; uncommitted until the owner asks).
* Pages: `Tab`/`Shift+Tab` or the status-bar tabs switch Clock / Timers / Stopwatch / **Focus** / World (`focus-ui::Page`).
* Timers: deadline-based `TimerSet` (≤ 16, repeat, pause/resume, "missed while away"), config presets (`[timers]`), form with
  `parse_duration`; pulsing alert banner on every page until dismissed (Enter/click). Stopwatch: monotonic, laps, ≤ 50-session history.
* World clock: `[world]` zones in `config.toml` (≤ 12), offsets/difference/day shift/day-night strip. `ClockWatch` detects wall-clock
  jumps and sleep; backward jumps preserve timer remaining time, forward jumps fire overdue timers as *missed* (ADR-0007).
* **Focus mode (M4, ADR-0009):** `focus-core::focus::FocusEngine` — `Idle → Focus → Short/Long break`, pause/resume, skip, stop,
  optional auto-advance (anchored at the previous deadline, no drift), settings from `[focus]` (clamped; passed per call).
  Outcomes `Completed/Skipped/Stopped/Missed`; **a phase that ended unwatched is `Missed` and never counted** (same 5 s grace /
  clock-jump policy as timers). History ≤ 1000 entries in `state.toml` (`[focus]` + `[[focus.history]]`, sorted by end time on load,
  newest kept); statistics (today, 7-day chart, streak, totals) are **derived on demand** in the display zone, never stored.
  Focus page keys: `Space` start/pause/resume/begin-next · `N` skip · `R` stop · `Z` zen view (UI-only, hides all chrome; `Esc`/`Tab`
  leave). Waiting phase: banner on every page except Focus, ticker entry on the clock page.
* Persistence: `state.toml` (timers + stopwatch + focus) next to `config.toml`, generic `TomlStore`, two validation layers (ADR-0006/0009).
* **Deferred on purpose:** completion sound / OS toast (needs a dependency or `unsafe`), native Windows power/time-change events
  (`windows` crate + `unsafe`), in-app editing of the world-clock list / timer presets / `[focus]` settings. No dependency was added.
Next milestone: M5 (Layout & theme engine).

## G. Verification status (Linux checks re-run 2026-12-10 after M4)
| Check | Result |
|---|---|
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass (no `#[allow]` added) |
| `cargo test --workspace` | pass — 257 tests (ascii 23, app 23, config 41+16, core 108+5, platform 6, renderer 6, ui 29). New ordering tests mutation-checked |
| `cargo audit` / `cargo deny check` | **not run after M4** (tools were being installed when this was written). `Cargo.toml`/`Cargo.lock` are unchanged by M4, so the M2/M3 results (clean) should still hold — re-run to confirm |
| `cargo build --release -p focus-clock` | **not run after M4** |
| `cargo check --workspace --target x86_64-pc-windows-gnu` | pass, no warnings (type-check of `cfg(windows)` paths only; no link) |
| Real run (Linux, Xvfb + llvmpipe Vulkan, `--windowed`, xdotool) | M4 exercised: Focus page, real 1-min phase completing → waiting → Enter starts break, zen view, quit/restore with `state.toml` inspected; seeded multi-day history checked by hand (streak, chart, totals); corrupt entry dropped. Not exercised: `--fullscreen`, mouse clicks on new buttons, paused/long-break restore in a real run |
| **Windows 11 (owner-reported, manual, M1 only)** | Owner confirmed: a successful Rust build runs; fullscreen toggle, high-DPI scaling and multi-monitor all work. Toolchain/GPU/scaling/frame times not recorded |
| **Not verified** | **Everything M2/M3/M4 on Windows** (timers, stopwatch, world, focus incl. sleep/resume and local-midnight/DST buckets, `state.toml` on NTFS — TESTING.md §6); MSVC link/release exe; DX12 as active backend; real-GPU frame times; firewall/Procmon no-network check |

## H. Known limitations
- Time zones use jiff with a **bundled** IANA database (ADR-0005). Tz rule updates arrive only via `cargo update -p jiff-tzdb` — do this before each release. The Windows zone lookup (`GetDynamicTimeZoneInformation` inside jiff) is compiled for the Windows target but never run.
- wgpu pinned to 30 because egui-wgpu 0.38 requires it (crates.io has 31).
- Governor lowered the frame cap to 30 FPS under llvmpipe (software rendering is slow) — expected, not a bug.
- `--fullscreen` untestable without a window manager; Windows behaviour is by-design only.
- Windows exe has no embedded icon resource/manifest yet (runtime window icon is procedural). See `docs/WINDOWS_INTEGRATION.md`.
- Timer completion is **visual only** (no sound/toast). A forward clock edit and a sleep are indistinguishable, so both fire overdue timers as "missed" (ADR-0007). The stopwatch does not count sleep time (monotonic clock).
- The world-clock list, timer presets and `[focus]` settings are edited in `config.toml` only (no in-app editor yet).
- A focus phase that ends while the PC sleeps or the app is closed is recorded as *missed* and not counted, even if the user worked until the lid closed (ADR-0009, same trade-off as timers). Focus completion is visual only. `state.toml` has no periodic autosave: it is written ≥ 500 ms after a change and on exit (a crash loses at most the last change; running timers/stopwatch recover from stored deadlines/elapsed).

## I. Next tasks
1. Review/commit/merge M4 (nothing is committed yet). Then Windows follow-up (owner): run TESTING.md §5–6 incl. the M2/M3/**M4** items
   (sleep/resume with a running timer *and* focus phase, clock set back/forward, restart recovery, local-midnight/DST day buckets,
   `%APPDATA%\FocusClock\state.toml`), and confirm MSVC + DX12.
2. Implement ADR-0008 option A: `ViewportCommand::RequestUserAttention` when a timer elapses or a focus phase ends while the window is unfocused (no dependency, no unsafe). Sound/toast and native power events are deferred by decision.
3. In-app editor for the world-clock list, timer presets and `[focus]` settings (validation already exists in `focus-config`).
4. M5 Layout & theme engine (`docs/DEVELOPMENT_ROADMAP.md`): plan first; anything persisted needs validation, caps and clamping.

## J. Prohibited shortcuts
- Don't weaken lints, skip/quarantine tests, or `#[allow]` to get green. Don't add `unsafe`.
- Don't claim Windows/GPU verification that wasn't done. Don't bump wgpu independently of egui-wgpu.
- Don't add network/telemetry/plugin code, or OS calls outside `focus-platform`.
- Don't rewrite history or force-push; don't commit `target/`, config files, logs, or secrets.
