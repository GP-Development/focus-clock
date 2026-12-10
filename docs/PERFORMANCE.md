# Performance

All figures are **targets**, not guarantees. Nothing here has been measured on real Windows hardware yet (see status).

## 1. Principles

1. Do not render continuously unless something is animating; when static, wake once per displayed clock tick.
2. Clock update frequency ≠ animation frequency. Digits change at 1 Hz (or 1 min); animation runs at the profile rate.
3. Everything animated is a function of monotonic time, so lowering the frame rate never changes speed.
4. No blocking work on the UI thread; no polling loops; no threads in M1.
5. Do not optimise without measurement; keep diagnostics available (F3 HUD, `tracing`).

## 2. Profiles **[IMPL]**

| Profile | Animation target | Quality | Notes |
|---|---|---|---|
| `ambient` | ~15 FPS | reduced (`quality=0`: no haze, 2 star layers, no flicker) | permanent wall display; minimum power |
| `standard` | 60 FPS | full | |
| `high_refresh` | 120 FPS (limited by display/vsync) | full | request interval 8.3 ms; vsync caps real rate |
| `dynamic` | 60 FPS while the user interacted in the last 5 s or settings are open or overlays animate; otherwise 15 FPS. If the EMA frame time exceeds 1.5× the target interval the target steps down (60→30→15) and recovers after 10 s of headroom | adaptive: frame rate falls to 15 FPS at idle; visual quality stays full (only AMBIENT reduces quality) | default |

Repaint interval = `min(1 / target_fps, time_until_next_clock_tick)` when animation is active; when no animated layer is
enabled it is just `time_until_next_clock_tick`. Millisecond display (`clock.show_millis`) forces the animation interval.
Implemented as a pure function in `app/src/repaint.rs` with unit tests.

## 3. Budgets (targets)

| Metric | Budget |
|---|---|
| Frame time, standard profile, 1080p, integrated GPU | ≤ 8 ms CPU+GPU (≥ 60 FPS) |
| Frame time, 4K | ≤ 16.6 ms |
| CPU per frame (UI build + ASCII scene) | ≤ 2 ms |
| ASCII scene | ≤ 0.5 ms for 60×40 cells |
| Idle CPU, ambient, display static | < 1 % of one core; ≈ 1 wake/s (+ one 0.5 Hz theme-folder poll: one directory listing and ≤ 32 `stat` calls, M5 — measured only for correctness, not yet profiled on Windows) |
| Working set | < 150 MB |
| Release exe size | < 25 MB (informational) |
| Startup to first frame | < 1.5 s (informational) |
| Input latency | one frame (egui repaints immediately on input) |

## 4. Known cost centres

* Fragment shader at 4K: haze is 4-octave value noise per pixel (largest cost, disabled in reduced quality); stars and grid are cheap hash lookups.
* `LayoutJob` per ASCII row per frame (≈ 40 rows). If it shows up in profiles: cache galleys keyed by (row hash), or move to a glyph-atlas GPU renderer ([ASCII_ENGINE.md](ASCII_ENGINE.md) §6).
* egui layout is immediate-mode; the dashboard builds a handful of rects and shapes — negligible compared with the shader.

## 5. Profiling methodology

1. **HUD (F3):** FPS, frame time EMA, target FPS, backend/adapter. Compare profiles on the same machine.
2. **Logs:** `RUST_LOG=focus_clock=debug` prints repaint scheduling and profile steps at transitions (not per frame).
3. **CPU:** Windows Performance Analyzer / Visual Studio profiler on a `--release` build (symbols: set `strip = "none"` and `debug = "line-tables-only"` temporarily).
4. **GPU:** PIX for Windows (DX12) or RenderDoc (Vulkan; set `WGPU_BACKEND=vulkan`). Capture one frame; inspect the two paint callbacks.
5. **Idle wake-ups:** Task Manager → CPU / "Power usage"; `perfmon` context switches/sec; or log the number of `update` calls per second at `trace`.
6. Record results in a table in this file with date, hardware, profile, resolution.

## 6. Optimisation strategy (in priority order)

1. Reduce work when nothing changes (already: adaptive repaint).
2. Reduce shader cost via `quality`/layer toggles and half-resolution haze **[PLAN]**.
3. Cache per-frame CPU work (galleys) **[PLAN]**.
4. GPU glyph atlas for ASCII **[PLAN]**.
5. Only then micro-optimise.

## 7. Measurements

| Date | Hardware | Backend | Profile | Resolution | Frame time | Notes |
|---|---|---|---|---|---|---|
| — | — | — | — | — | — | No measurements yet. First task for the Windows verification pass. |
