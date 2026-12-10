# CLAUDE.md — Focus Clock

Operating manual for Claude Code sessions in this repo. Keep it short and true; details live in `docs/`.
If this file and the code disagree, the code wins — then fix this file.

## A. Project summary
Focus Clock: offline, GPU-accelerated fullscreen clock for **Windows 11 x64**, Rust, egui/eframe + wgpu/WGSL.
Product spec: `docs/PRODUCT_SPEC.md`. Roadmap: `docs/DEVELOPMENT_ROADMAP.md`.
Non-goals (do not add without an ADR): accounts, telemetry, plugins, backend, auto-update. **Network** exists only as the optional, default-OFF `online` cargo feature (ADR-0014); the default build contains no networking code.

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
- `focus-core` — time model (`TimeSource`), DST-aware progress, formatting, **timers, stopwatch, world clock, clock-jump watch, focus (Pomodoro) engine + derived statistics, `sky::SkyReport`** (ADR-0006/0007/0009/0012). The **only** crate that depends on jiff (ADR-0005; `focus_core::Timestamp` is a re-export).
- `focus-ascii` — ASCII grids/ramps/box drawing/orbit scene/moon disc. Pure and deterministic.
- `focus-cosmos` — M8 universe model (ADR-0013): embedded `assets/cosmos/cosmos.fcos` catalogue decoder, frames/sidereal time, VSOP87 planets, Meeus Moon, Kepler small bodies, procedural Milky Way/belts/web, curated Local Group, orbit + sky cameras, `SimClock`, `Cosmos` registry/search/info with per-object `Provenance`. Pure (glam + vsop87). `focus-ui` depends on it; the GPU side is `focus-renderer::stars` + `assets/shaders/stars.wgsl`.
- `focus-online` — optional (ADR-0014): URL policy (one allow-listed host), JPL SBDB parser, `online-cache.toml`; socket code only behind its `net` feature; linked only by `focus-clock --features online`. The only crate allowed to touch the network.
- `focus-astro` — sun position, sunrise/sunset/civil twilight/solar noon, moon phase (ADR-0012). Pure maths, **zero dependencies**; only `focus-core` depends on it.
- `focus-config` — `config.toml` + `state.toml` schemas (plain primitives), themes (palette + typography/borders/spacing/ASCII/animation, contrast floor), `layout` (persisted band-relative rectangles + pure move/resize geometry), `ThemeCatalog` (built-in + validated user themes from `themes/`, polled change detection — ADR-0010), generic `TomlStore<D: Document>` (atomic save, size cap, quarantine). Add a new persisted file by implementing `Document`, not by copying the store. I/O only in `store` and `theme_store`.
- `focus-platform` — config dir, system time-zone name.
- `focus-renderer` — WGSL pipelines as `egui_wgpu::CallbackTrait` callbacks (ADR-0001). Effect uniform = 128 B (8×vec4), post uniform = 64 B (4×vec4); sizes are test-enforced via naga. `post` module = M6 offscreen UI + bloom/CRT/grading composite (ADR-0011).
- `focus-ui` — layout (pure: auto + custom), widgets, pages (Clock/Timers/Stopwatch/Focus/World/Sky), dashboard (incl. the Clock-page layout editor), settings. No jiff/date-time library, no file I/O; timer/stopwatch/focus changes leave as `UiAction::Timer/Stopwatch/Focus` commands.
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
- Commit and push to your work branch at your own discretion (the owner's review gate is merging, not committing). Never push to `main` or other branches. Work branch for the M7 session: `claude/upbeat-fermat-tmwl3a` (earlier branches are merged). Do not open PRs unless asked.

## F. Current project state
**M0–M6 and the release workflow are merged (PRs #1–#7). M7 (Astronomical mode) is implemented on `claude/upbeat-fermat-tmwl3a`** (🟡: verified
on Linux only; check `git log`/`git status` for what has actually landed).
* Pages: `Tab`/`Shift+Tab` or the status-bar tabs switch Clock / Timers / Stopwatch / **Focus** / World / **Sky** (`focus-ui::Page`).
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
* **Layout & theme engine (M5, ADR-0010):** `L` on the Clock page opens the layout editor (drag panel / corner handle; `1/2/3`
  select, arrows move, `Shift`+arrows resize, `R` reset, `L`/`Esc` done). `[layout]` = `mode auto|custom` + clock/telemetry/ascii
  rectangles as fractions of the band, sanitised on load and every edit; opening the editor changes nothing, the first edit
  freezes the automatic layout into `custom`. Custom layout applies to the Clock page only. Themes: `C` cycles; optional
  `[typography] [borders] [spacing] [ascii] [animation]` sections (clamped); `primary`/`accent` must reach 3:1 contrast against
  the background or the theme is rejected; built-ins CHRONOS/AMBER/ICE; user themes = `<config dir>/themes/*.toml`
  (≤ 32 files, ≤ 16 KiB, symlinks never followed, unique ids), polled every 2 s (hot reload), last valid version kept on a
  broken edit. `[ascii] ramp` overrides the theme's ASCII palette. egui key matching ignores an extra Shift: check
  `Shift+key` **before** plain `key` (this fixed a real `Shift+Tab` bug).
* **Post-processing (M6, ADR-0011):** `[post]` in `config.toml` (+ Settings → POST-PROCESSING), **off by default** and never used in the Ambient
  profile. `App::output_hook` tessellates the frame's shapes and swaps them for one full-window callback; `focus-renderer::post` renders the UI
  offscreen with a private `egui_wgpu::Renderer` (texture deltas are cloned into it every frame via `mirror_textures`), then bloom chain →
  composite (curvature, aberration, bloom, grading, 0.45 s page-switch glitch). No new dependency, one device. Any new paint callback used
  inside the UI must also be installed into the inner renderer (`install_effects`). Pointer is not un-warped under strong curvature.
* **Astronomical mode (M7, ADR-0012):** `[location]` in `config.toml` (`enabled` default **false**, `name`, `latitude`, `longitude`) is **manual entry only** —
  no network/OS geolocation ever; out-of-range/non-finite coordinates are *not clamped*, the location is reset and disabled. SKY page (computed only while
  visible): altitude curve of the local day (DST-aware real length), state/next-event countdown, sunrise/sunset/civil dawn+dusk/solar noon/day length,
  polar day/night, moon phase + ASCII moon. Times are shown in the display (OS) zone. Not done: moon position, sun-altitude world-clock day/night
  (world rows have no coordinates), in-app location editor.
* **Deferred on purpose:** completion sound / OS toast (needs a dependency or `unsafe`), native Windows power/time-change events
  (`windows` crate + `unsafe`), in-app editing of the world-clock list / timer presets / `[focus]` settings; named/per-page layouts, per-theme effect defaults and an in-app theme editor (M5 scope trimmed, ADR-0010). No dependency was added in M4 or M5.
Next milestone: none planned (M8 would need a plan + ADR).

* **Stars page (M8, ADR-0013/0014):** page `STARS` (7th tab). Keys `1`–`6` scale ladder (Sky, Solar, Stars, Galaxy, Group, Cosmos), drag look/orbit, wheel zoom, arrows pan, `[` `]` time rate, `Space` pause, `0` live, `,` `.` ∓1 day, `/` search, `B V G O D` overlays, click = info card with provenance. `[stars]` config; `[stars.online] enabled=false` + cargo feature `online` for JPL comets (read at start-up). Data licence: HYG is CC BY-SA 4.0 (`assets/cosmos/NOTICE.md`, owner decision). **Online layer never run against the live server.** Deferred: exoplanet hosts, moon-phase shading, planet textures.

**Release v1.0.0 (owner-requested 2026-12-10):** workspace version bumped to 1.0.0 on the work branch; the tag `v1.0.0` is created only after that commit is merged to `main` (BUILD_AND_RELEASE.md §8).

## G. Verification status (Linux checks re-run 2026-12-10 after M8)
| Check | Result |
|---|---|
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass (no `#[allow]` added) |
| `cargo test --workspace` | pass — 424 tests (343 before M8; cosmos 59, online 9 (10 with `--features net`), ui 59, config 79+16, renderer 13) |
| `cargo audit` / `cargo deny check` | **re-run after M8:** audit 379 crates, no findings; deny ok both default and `--all-features` (`CDLA-Permissive-2.0` added to `deny.toml` for the optional `webpki-roots`) |
| `cargo build --release -p focus-clock` | pass after M8 (Linux, default features). `--features online` was type-checked + clippy'd, not release-built |
| `cargo check --workspace --target x86_64-pc-windows-gnu` | **not re-run after M7** (the Windows target is not installed in this container; M7 added no `cfg(windows)` code). Last pass: after M6 |
| Real run (Linux, Xvfb + llvmpipe Vulkan, `--windowed`, xdotool) | **M8 exercised:** STARS page via real `Tab` presses at all six scales (screens inspected; label/HUD collisions and neighbourhood sprite size retuned and re-checked on the Sky and Stars screens only). **M7 exercised:** SKY page via real `Tab` presses with a London `[location]` (sunrise 07:54 / sunset 15:51 / 7h57 on 10 Dec — consistent with published almanac values; curve, next-event countdown, ASCII moon drawn) and with no location ("NO LOCATION SET" message). Not exercised: other zones/DST days in the real app (covered by unit tests only), high-DPI, small windows (pure-UI test only). **M6 exercised:** post off vs. on (strong settings), neutral post vs. off (pixel diff = only the ticking digits), real `Tab` page switch with post on; the 0.45 s glitch only inspected with the duration temporarily stretched to 8 s (restored). Shader gains were retuned after seeing aberration smear thin ASCII. **Not exercised:** `--fullscreen`, high-DPI, resize/run-time toggle with post on, any real GPU. M5/M4 runs: see TESTING.md §3 |
| **Windows 11 (owner-reported, manual, M1 only)** | Owner confirmed: a successful Rust build runs; fullscreen toggle, high-DPI scaling and multi-monitor all work. Toolchain/GPU/scaling/frame times not recorded |
| **Not verified** | **Online layer vs. the live JPL server**; STARS on a real GPU / high-DPI / Windows; **everything M2–M7 on Windows** (timers, stopwatch, world, layout editor/themes folder/hot reload on NTFS, focus incl. sleep/resume and local-midnight/DST buckets, `state.toml` on NTFS — TESTING.md §6); MSVC link/release exe; DX12 as active backend; real-GPU frame times (incl. the cost of post-processing); firewall/Procmon no-network check |

## H. Known limitations
- Time zones use jiff with a **bundled** IANA database (ADR-0005). Tz rule updates arrive only via `cargo update -p jiff-tzdb` — do this before each release. The Windows zone lookup (`GetDynamicTimeZoneInformation` inside jiff) is compiled for the Windows target but never run.
- wgpu pinned to 30 because egui-wgpu 0.38 requires it (crates.io has 31).
- Governor lowered the frame cap to 30 FPS under llvmpipe (software rendering is slow) — expected, not a bug.
- `--fullscreen` untestable without a window manager; Windows behaviour is by-design only.
- Windows exe has no embedded icon resource/manifest yet (runtime window icon is procedural). See `docs/WINDOWS_INTEGRATION.md`.
- Timer completion is **visual only** (no sound/toast). A forward clock edit and a sleep are indistinguishable, so both fire overdue timers as "missed" (ADR-0007). The stopwatch does not count sleep time (monotonic clock).
- The world-clock list, timer presets and `[focus]` settings are edited in `config.toml` only (no in-app editor yet).
- A focus phase that ends while the PC sleeps or the app is closed is recorded as *missed* and not counted, even if the user worked until the lid closed (ADR-0009, same trade-off as timers). Focus completion is visual only. `state.toml` has no periodic autosave: it is written ≥ 500 ms after a change and on exit (a crash loses at most the last change; running timers/stopwatch recover from stored deadlines/elapsed).

- Post-processing (M6): off by default; with strong `curvature` the pointer is not un-warped; costs an extra full-frame render + a duplicate font atlas on the GPU; frame cost on real hardware unmeasured.

## I. Next tasks
1. Review/merge M6 (owner's gate; check `git log`/`git status`). Then Windows follow-up (owner):
   TESTING.md §5–6 incl. the M2–**M7** items (SKY page vs. a trusted almanac) (post-processing: high-DPI, resize, run-time toggle, frame cost) (themes folder + hot reload on NTFS, layout editor on high-DPI/multi-monitor, sleep/resume with a
   running timer *and* focus phase, restart recovery, local-midnight/DST buckets), and confirm MSVC + DX12.
2. Implement ADR-0008 option A: `ViewportCommand::RequestUserAttention` when a timer elapses or a focus phase ends while the window is unfocused (no dependency, no unsafe). Sound/toast and native power events are deferred by decision.
3. In-app editor for the world-clock list, timer presets and `[focus]` settings (validation already exists in `focus-config`).
4. M5 leftovers (additive, see ADR-0010): named/per-page layouts, per-theme effect defaults, in-app theme editing.
5. M6 leftovers (additive): per-theme grading defaults, HDR offscreen target, measure real-GPU cost, un-warp pointer under curvature. Then M7 (`docs/DEVELOPMENT_ROADMAP.md`): plan first, new ADR.

## I2. Releases
Tags trigger `.github/workflows/release.yml` (Windows build → GitHub Releases). **Never tag by default**; only when the owner asks. Follow `docs/BUILD_AND_RELEASE.md` §8.
If major vs minor vs patch is not obvious, **stop and ask with `AskUserQuestion`** before tagging. Tag = `v` + `Cargo.toml` version, on `main`.

## J. Prohibited shortcuts
- Don't weaken lints, skip/quarantine tests, or `#[allow]` to get green. Don't add `unsafe`.
- Don't claim Windows/GPU verification that wasn't done. Don't bump wgpu independently of egui-wgpu.
- Don't add network/telemetry/plugin code, or OS calls outside `focus-platform`.
- Don't create, move or delete git tags unless the owner asked for a release (§I2). Don't rewrite history or force-push; don't commit `target/`, config files, logs, or secrets.
