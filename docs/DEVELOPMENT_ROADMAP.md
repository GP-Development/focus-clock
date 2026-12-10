# Development Roadmap

Legend: ✅ done & verified · 🟡 partly done / verification limited · ⬜ not started.
Current milestone: **M8 (STARS) implemented on Linux** (🟡: Windows/real-GPU unverified; online layer is compile-time opt-in and unverified against the live archives). M7 done on Linux. Toast/audio and native power events deferred.

## M0 — Bootstrap ✅

Workspace, crate boundaries, dependency selection, documentation system, ADRs, quality gates.

## M1 — Visual Foundation 🟡

Completion criteria: [PRODUCT_SPEC.md](PRODUCT_SPEC.md) §4.

| Item | Status | Notes |
|---|---|---|
| Workspace / crates / entry point | ✅ | |
| eframe + wgpu integration, paint callbacks | ✅ builds; ✅ ran on Linux/llvmpipe (Vulkan); ⬜ Windows/DX12 | see CLAUDE.md "Verification status" |
| Fullscreen borderless + windowed fallback + toggle | 🟡 | logic done; Windows runtime unverified |
| CHRONOS theme from TOML | ✅ | |
| Seven-segment clock, date, day & year progress | ✅ | unit-tested logic |
| Bundled monospace typography | ✅ | JetBrains Mono |
| ASCII panel (banner + animated orbit) | ✅ | |
| GPU background + overlay shader | ✅ naga-validated; ✅ screenshot-checked on llvmpipe; ⬜ real GPU | |
| Keyboard + mouse, settings overlay | ✅ F1/F3/P verified via xdotool on Xvfb; mouse double-click untested | |
| Config persistence + corruption recovery | ✅ | |
| Performance profiles + adaptive repaint | ✅ policy unit-tested | |
| Diagnostics HUD (F3) | ✅ | |

## M2 — Timers & Stopwatch 🟡

Decisions: [ADR-0006](decisions/0006-timers-stopwatch-and-state-persistence.md). Verified on Linux only (unit tests + a software-Vulkan run).

| Item | Status | Notes |
|---|---|---|
| `focus-core::timer` deadline state machine (many timers, pause/resume/reset, repeat, missed) | ✅ | tests with `ManualTimeSource` |
| `focus-core::stopwatch` (monotonic, laps, best/worst, bounded history) | ✅ | |
| `parse_duration` for typed durations | ✅ | hostile-input tests |
| `TomlStore<D>` generalisation + `state.toml`, restart recovery, "missed" timers | ✅ | quarantine/size-cap/atomic-write tests; two validation layers |
| Timers / Stopwatch pages, keyboard + mouse, presets (`[timers]` config), clock-page ticker | ✅ | ran under Xvfb/llvmpipe; no real GPU/Windows run |
| Completion notification — visual (banner on every page, until dismissed) | ✅ | |
| Completion notification — OS toast / audio | ⬜ deferred | needs a new dependency or `unsafe` FFI → own ADR + threat review |

## M3 — World clock & time robustness 🟡

Decisions: [ADR-0007](decisions/0007-clock-discontinuity-detection.md).

| Item | Status | Notes |
|---|---|---|
| `focus-core::world` + World page (offsets, difference from local, day shift, day/night strip, DST flag) | ✅ | |
| `[world]` config list (≤ 12, validated; unknown zones reported) | ✅ | editing is by `config.toml` only — in-app editor ⬜ |
| Portable sleep/resume and wall-clock-jump detection (`ClockWatch`) + timer policy | ✅ | |
| DST property tests for every bundled zone | ✅ | `crates/focus-core/tests/dst_properties.rs`, deterministic, no new crate |
| Windows power / time-change events (`focus-platform`, first `windows` crate use) | ⬜ deferred | unsafe FFI, untestable on the dev machine; see ADR-0007 |
| Windows manual verification of sleep/resume and clock changes | ⬜ | checklist in TESTING.md §6 |

## M4 — Focus mode 🟡

Decisions: [ADR-0009](decisions/0009-focus-mode.md). Verified on Linux only (unit tests + software-Vulkan runs).

| Item | Status | Notes |
|---|---|---|
| `focus-core::focus` pure state machine (`Idle → Focus → Short/Long break`, pause/resume, skip, stop, auto-advance) | ✅ | deadline-based, `ManualTimeSource` tests |
| Honest outcomes (completed / skipped / stopped / **missed**), clock-jump policy, restart recovery | ✅ | missed is recorded, never counted (ADR-0007/0009) |
| Daily goal, 7-day chart, streak, totals — derived from history, DST/zone-aware | ✅ | |
| History in `state.toml` (≤ 1000, newest kept, sorted on load) + `[focus]` config | ✅ | two validation layers; size-cap headroom test |
| Focus page, cycle dots, ticker + banner integration, distraction-free (zen) view | ✅ | ran under Xvfb/llvmpipe; mouse clicks not exercised |
| In-app editor for `[focus]` settings | ⬜ | edit `config.toml` for now |
| Completion sound / OS toast | ⬜ deferred | ADR-0008 |

## M5 — Layout & theme engine 🟡

Decisions: [ADR-0010](decisions/0010-layout-and-theme-engine.md). Verified on Linux only (unit tests + a software-Vulkan run).

| Item | Status | Notes |
|---|---|---|
| Panel layout engine: move / resize / save (Clock page: clock, telemetry, ASCII) | ✅ | band-relative rectangles in `[layout]`, grid snap, mouse + keyboard editor (`L`), auto/custom modes, reset |
| Layout validation (hostile rectangles, NaN, off-band, too small) | ✅ | `focus-config::layout`, schema tests |
| Theme schema: typography scale, borders, spacing, ASCII ramp/tint, animation multiplier | ✅ | optional sections, clamped; contrast floor 3:1 |
| Built-in themes CHRONOS / AMBER / ICE, `C` to cycle, Settings picker | ✅ | all parse + pass the rules in tests |
| User theme files `themes/*.toml` with caps, symlink refusal, last-valid retention | ✅ | `ThemeCatalog`; 14 tests incl. hostile files |
| Hot reload | ✅ | 2 s poll of name/size/mtime (no new dependency) |
| ASCII palette selection (`[ascii] ramp`, theme default + override) | ✅ | |
| Named / multiple saved layouts, per-page layouts, per-theme effect defaults, in-app theme editor | ⬜ deferred | additive; see ADR-0010 |
| Windows verification (high-DPI drag, `%APPDATA%\FocusClock\themes`, mtime granularity on NTFS) | ⬜ | TESTING.md §6 |

## M6 — Post-processing 🟡

Decisions: [ADR-0011](decisions/0011-post-processing.md). Verified on Linux only (unit tests + software-Vulkan runs).

| Item | Status | Notes |
|---|---|---|
| Offscreen UI target | ✅ | `App::output_hook` + private `egui_wgpu::Renderer` inside a paint callback; no second egui context, no second device |
| Bloom (threshold + 3-level dual-filter chain) | ✅ | skipped entirely when `bloom = 0` |
| CRT curvature + chromatic aberration | ✅ | pointer not un-warped (documented limit) |
| Colour grading (saturation/contrast/brightness) | ✅ | |
| Page transitions (tear + dip, 0.45 s) | ✅ | seen with the duration stretched to 8 s; the real 0.45 s was not captured (screenshot latency) |
| `[post]` config + Settings section | ✅ | opt-in, clamped, off in Ambient |
| Real-GPU frame cost / DX12 / Windows | ⬜ | TESTING.md §6 |
| Per-theme grading defaults, HDR offscreen target, particles | ⬜ deferred | additive |

## M7 — Astronomical mode 🟡

Decisions: [ADR-0012](decisions/0012-astronomical-mode.md). Verified on Linux only (unit tests + a software-Vulkan run).

| Item | Status | Notes |
|---|---|---|
| `focus-astro` crate (zero deps): sun altitude/azimuth, sunrise/sunset, civil twilight, solar noon, polar day/night, moon phase | ✅ | tested against published London/New York times and five known lunations |
| Manual `[location]` (never looked up; off by default; invalid ⇒ reset + disabled) | ✅ | hostile-input tests |
| `focus-core::sky::SkyReport` (DST-aware local day, display-zone times, curve, next-event countdown) | ✅ | |
| SKY page: altitude curve, facts, phase-correct ASCII moon | ✅ | seen on Linux/llvmpipe with a London location and with none |
| Moon position (rise/set/azimuth), sun-altitude-based world-clock day/night, in-app location editor, orbital scene driven by real positions | ⬜ deferred | world rows have no coordinates (ADR-0012) |
| Windows / real GPU | ⬜ | TESTING.md §6 |

## M8 — STARS: an interactive, real-time universe 🟡

Decisions: [ADR-0013](decisions/0013-stars-universe.md) (data, scale ladder, rendering, provenance), [ADR-0014](decisions/0014-optional-online-data.md) (optional, off-by-default fetch layer).
Owner decisions (2026-12-10): offline-first with an **optional, disabled-by-default, unauthenticated** online layer; full scale ladder
(sky → Solar System → neighbourhood → Milky Way → Local Group → cosmic web) with **real catalogues where they exist, procedural/sampled data
beyond, every object labelled by provenance**; one pure-Rust astronomy crate allowed; interaction = mouse drag + wheel, keyboard, time travel, search.

| Item | Status | Notes |
|---|---|---|
| Plan + ADR-0013/0014, DEPENDENCIES/SECURITY/ARCHITECTURE/DATA docs | ✅ | |
| `tools/build_cosmos_data.py` → `assets/cosmos/cosmos.fcos` (pinned SHA-256 sources, 43 578 stars, 88 constellations, 824 deep-sky objects) | ✅ | HYG v4.1 (CC BY-SA 4.0 — see NOTICE) + d3-celestial (BSD-3) |
| `focus-cosmos` crate: bounds-checked catalogue decoder, frames, sidereal time, VSOP87 planets, Meeus Moon, major moons, Kepler small bodies | ✅ | Moon checked against Meeus ex. 47.a; GMST against ex. 12.a |
| Procedural Milky Way / belts / cosmic web; curated Local Group + clusters | ✅ | labelled `PROCEDURAL` / `APPROXIMATE` on the info card |
| Orbit + sky cameras, log zoom 3 000 km → 10 Gpc, fly-to, time-travel clock (±3 000 y) | ✅ | |
| `focus-renderer::stars` point-sprite pipeline (stars by apparent magnitude, additive glow clouds), naga-validated | ✅ | also installed into the post-processing inner renderer |
| STARS page: sky dome (horizon, grid, constellations, labels), Solar System (orbits, moons), search, picking, info card, HUD | ✅ | seen on Linux/llvmpipe |
| `[stars]` config (layer toggles, brightness; clamped) | ✅ | |
| Optional online layer (JPL SBDB comets → Kepler bodies, labelled ONLINE) | 🟡 | cargo feature `online` (default **off**) + `[stars.online] enabled = false`; `focus-online` policy/parser/cache unit-tested on format samples; **never run against the live server** (host unreachable from the build sandbox). Exoplanet hosts: deferred |
| Windows / real GPU / high-DPI / frame cost of 250 k sprites | ⬜ | TESTING.md §6 |
| Moon-phase-correct shading, planet textures, rise/set times for any object, exoplanet 3-D placement, deep-sky distances | ⬜ deferred | additive |

## Cross-cutting backlog

| Item | Notes |
|---|---|
| Release hardening | crt-static, icon/version resources, signing, `cargo audit/deny` in CI |
| CI | GitHub Actions: fmt, clippy, test on Linux + `windows-latest` build |
| File logging | rolling log in config dir, size-capped |
| Headless GPU golden-image tests | lavapipe/WARP |
| Accessibility audit | AccessKit/Narrator check |
| Reduced-motion setting | |

## Next recommended task

1. Run the app on real Windows 11 hardware, tick the manual checklists in [TESTING.md](TESTING.md) §5–6 (including the new
   M2/M3 items: sleep/resume with a running timer, clock changes, restart recovery) and record results in CLAUDE.md.
2. Decide on completion sound / toast (ADR + threat review) and on native Windows power events (ADR-0007).
3. In-app editors for the world list, timer presets and `[focus]` settings (validation already exists in `focus-config`), then **M5** (layout & theme engine).
