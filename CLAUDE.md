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
- `focus-core` — time model (`TimeSource`), DST-aware progress, formatting, **timers, stopwatch, world clock, clock-jump watch** (ADR-0006/0007). The **only** crate that depends on jiff (ADR-0005; `focus_core::Timestamp` is a re-export).
- `focus-ascii` — ASCII grids/ramps/box drawing/orbit scene. Pure and deterministic.
- `focus-config` — `config.toml` + `state.toml` schemas (plain primitives), theme, generic `TomlStore<D: Document>` (atomic save, size cap, quarantine). Add a new persisted file by implementing `Document`, not by copying the store.
- `focus-platform` — config dir, system time-zone name.
- `focus-renderer` — WGSL pipelines as `egui_wgpu::CallbackTrait` callbacks (ADR-0001). Uniform = 128 B (8×vec4); size is test-enforced via naga.
- `focus-ui` — layout (pure), widgets, pages (Clock/Timers/Stopwatch/World), dashboard, settings. No jiff/date-time library, no file I/O; timer/stopwatch changes leave as `UiAction::Timer/Stopwatch` commands.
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
- Do not commit/push unless asked. Work branch for the M2/M3 session: `claude/tender-archimedes-bhc3t4` (earlier branches are merged). Do not open PRs unless asked.

## F. Current project state
**M0, M1 (PR #1) and the zone-label change (PR #2) are merged. M2 (Timers & Stopwatch) and M3 (World clock & time
robustness) are implemented on branch `claude/tender-archimedes-bhc3t4`** (🟡: verified on Linux only).
* Pages: `Tab`/`Shift+Tab` or the status-bar tabs switch Clock / Timers / Stopwatch / World (`focus-ui::Page`).
* Timers: deadline-based `TimerSet` (≤ 16, repeat, pause/resume, "missed while away"), config presets (`[timers]`), form with
  `parse_duration`; pulsing alert banner on every page until dismissed (Enter/click). Stopwatch: monotonic, laps, ≤ 50-session history.
* World clock: `[world]` zones in `config.toml` (≤ 12), offsets/difference/day shift/day-night strip. `ClockWatch` detects wall-clock
  jumps and sleep; backward jumps preserve timer remaining time, forward jumps fire overdue timers as *missed* (ADR-0007).
* Persistence: `state.toml` (timers + stopwatch) next to `config.toml`, generic `TomlStore`, two validation layers (ADR-0006).
* **Deferred on purpose:** completion sound / OS toast (needs a dependency or `unsafe`), native Windows power/time-change events
  (`windows` crate + `unsafe`), in-app editing of the world-clock list. No dependency was added.
Next milestone: M4 (Focus mode).

## G. Verification status (Linux checks re-run 2026-12-10 after M2/M3)
| Check | Result |
|---|---|
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass (no `#[allow]` added to library code) |
| `cargo test --workspace` | pass — 215 tests (ascii 23, app 19, config 33+16, core 81+5 [incl. DST properties over every bundled zone], platform 6, renderer 6, ui 26) |
| `cargo audit` | 351 packages scanned, nothing reported (no vulnerabilities, no warnings); lockfile unchanged by M2/M3 |
| `cargo deny check` | advisories/bans/licenses/sources ok (only "unmatched licence allowance" notes) |
| `cargo build --release -p focus-clock` | pass (Linux; 14.6 MB ELF) |
| `cargo check --target x86_64-pc-windows-gnu` | pass, no warnings (type-check of `cfg(windows)` paths only; no link) |
| Real run (Linux, Xvfb + llvmpipe Vulkan, `--windowed`, xdotool) | M2/M3 exercised: all four pages via Tab, presets, typed new timer, stopwatch + laps, live elapse banner + dismiss, quit-with-running-timer → restart after expiry shows "ELAPSED WHILE AWAY"; `state.toml` inspected. Screenshots reviewed by eye. Not exercised: `--fullscreen`, clock-jump message in a real run (covered by unit tests only), mouse clicks on the new buttons |
| **Windows 11 (owner-reported, manual, M1 only)** | Owner confirmed: a successful Rust build runs; fullscreen toggle, high-DPI scaling and multi-monitor all work. Not recorded: toolchain (MSVC vs GNU unconfirmed), GPU/backend, exact scaling factors, frame times |
| **Not verified** | **Everything M2/M3 on Windows** (timers, stopwatch, world page, `state.toml` location/atomic rename on NTFS, sleep/resume + clock-change behaviour — TESTING.md §6 lists the checks); MSVC link/release exe; DX12 as active backend; real-GPU frame times; Windows time-zone lookup path; firewall/Procmon no-network check |

## H. Known limitations
- Time zones use jiff with a **bundled** IANA database (ADR-0005). Tz rule updates arrive only via `cargo update -p jiff-tzdb` — do this before each release. The Windows zone lookup (`GetDynamicTimeZoneInformation` inside jiff) is compiled for the Windows target but never run.
- wgpu pinned to 30 because egui-wgpu 0.38 requires it (crates.io has 31).
- Governor lowered the frame cap to 30 FPS under llvmpipe (software rendering is slow) — expected, not a bug.
- `--fullscreen` untestable without a window manager; Windows behaviour is by-design only.
- Windows exe has no embedded icon resource/manifest yet (runtime window icon is procedural). See `docs/WINDOWS_INTEGRATION.md`.
- Timer completion is **visual only** (no sound/toast). A forward clock edit and a sleep are indistinguishable, so both fire overdue timers as "missed" (ADR-0007). The stopwatch does not count sleep time (monotonic clock).
- The world-clock list is edited in `config.toml` only (no in-app editor yet). `state.toml` has no periodic autosave: it is written ≥ 500 ms after a change and on exit (a crash loses at most the last change; running timers/stopwatch recover from stored deadlines/elapsed).

## I. Next tasks
1. Review/merge the M2/M3 PR. Then Windows follow-up (owner): run TESTING.md §5–6 incl. the new M2/M3 items (sleep/resume with a
   running timer, clock set back/forward, restart recovery, `%APPDATA%\FocusClock\state.toml`), and confirm MSVC + DX12.
2. Implement ADR-0008 option A: `ViewportCommand::RequestUserAttention` when a timer elapses while the window is unfocused (no dependency, no unsafe). Sound/toast and native power events are deferred by decision.
3. In-app editor for the world-clock list and timer presets (validation already exists in `focus-config`).
4. M4 Focus mode (`docs/DEVELOPMENT_ROADMAP.md`): plan first; reuse `TimerSet`/`TomlStore`; anything persisted needs validation, caps and clamping.

## J. Prohibited shortcuts
- Don't weaken lints, skip/quarantine tests, or `#[allow]` to get green. Don't add `unsafe`.
- Don't claim Windows/GPU verification that wasn't done. Don't bump wgpu independently of egui-wgpu.
- Don't add network/telemetry/plugin code, or OS calls outside `focus-platform`.
- Don't rewrite history or force-push; don't commit `target/`, config files, logs, or secrets.
