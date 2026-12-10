# Development Roadmap

Legend: ✅ done & verified · 🟡 partly done / verification limited · ⬜ not started.
Current milestone: **M1 Visual Foundation** (see §M1 for what is verified and what is not).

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

## M2 — Timers & Stopwatch ⬜

* `focus-core::{timer, stopwatch}` deadline/monotonic state machines + tests with `ManualTimeSource`.
* `state.toml` store (generalise `ConfigStore` → `TomlStore<T>`), restart recovery, "missed" timers.
* Panels + keyboard control; completion notification (visual first, then toast/audio via `focus-platform`).
* Depends on: nothing new for logic; audio dependency decision (ADR).

## M3 — World clock & time robustness ⬜

* World-clock panel (IANA list in config, offsets, day/night by local hour, delta from local).
* Sleep/resume + wall-clock-jump detection (`focus-core`), Windows power/time-change events (`focus-platform`, first `windows` crate use).
* Property tests around DST for all configured zones.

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

Run the app on real Windows 11 hardware, tick the manual checklists in [TESTING.md](TESTING.md) §5–6, and record results
in CLAUDE.md. Then begin **M2** with the `TimeSource`-driven `Timer` state machine (pure logic first, UI second).
