# Development Roadmap

Legend: ✅ done & verified · 🟡 partly done / verification limited · ⬜ not started.
Current milestone: **M2/M3 done on Linux** (🟡: Windows unverified; toast/audio and native power events deferred). Next: M4.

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

## M4 — Focus mode ⬜

Pomodoro state machine, daily goals, history, derived statistics, distraction-free presentation mode.

## M5 — Layout & theme engine ⬜

Panel layout engine (move/resize/save), user theme files + hot reload, typography/border/spacing in themes, ASCII palette selection.

## M6 — Post-processing ⬜

Offscreen UI target, bloom, CRT curvature/distortion, colour grading, transitions (new ADR; may require a custom egui-wgpu pass driver).

## M7 — Astronomical mode ⬜

`focus-astro` (sun/moon position, sunrise/sunset, lunar phase) — requires location setting (privacy: manual entry only,
never network/geolocation). Orbital scenes, day/night visualisation.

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
3. Then begin **M4** (Focus mode) with the pure `Idle → Focus → Break` state machine, reusing the timer/state infrastructure.
