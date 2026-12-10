# Windows Integration

Target: **Windows 11 x64**. Windowing is provided by winit (via eframe); GPU by wgpu (DirectX 12 preferred, Vulkan
fallback, GL last). `focus-platform` is the only crate allowed to call OS APIs directly.

## 1. Implemented **[IMPL]**

| Area | How |
|---|---|
| Borderless fullscreen | `ViewportBuilder::with_fullscreen(true)` → winit `Fullscreen::Borderless(None)` on the current monitor (no mode switch, instant Alt-Tab). Toggle at runtime with `ViewportCommand::Fullscreen`. |
| Windowed fallback | Decorated, resizable window (default 1280×720, min 640×400) when `display.fullscreen = false` or after `F11`/`Esc`. |
| DPI scaling | winit per-monitor DPI v2; egui `pixels_per_point`. Layout units are points. Resolution/DPI/monitor changes arrive as egui screen-size events and re-layout automatically (the shader receives pixel size every frame). |
| Per-user config path | `%APPDATA%\FocusClock\config.toml` (`focus_platform::config_dir`), absolute-path validated; `FOCUS_CLOCK_CONFIG_DIR` env var overrides (absolute paths only). |
| No console window | `#![windows_subsystem = "windows"]` in release builds only (debug keeps console for logs). |
| Cursor auto-hide | `ViewportCommand::CursorVisible(false)` after inactivity in fullscreen. |

## 2. Planned **[PLAN]** (with intended API)

| Area | Intended approach | Crate feature |
|---|---|---|
| Sleep/resume & clock change | `WM_POWERBROADCAST` (`PBT_APMRESUMEAUTOMATIC`) and `WM_TIMECHANGE` via winit raw hook, or `PowerRegisterSuspendResumeNotification`; plus portable detection of wall-vs-monotonic discontinuity in `focus-core` (**[IMPL]** M3, `ClockWatch`, ADR-0007 — works everywhere, authoritative). The native events themselves are **not implemented** (they need the `windows` crate and `unsafe` FFI; deferred, ADR-0007) | `windows` crate in `focus-platform` |
| Keep display awake | `SetThreadExecutionState(ES_CONTINUOUS \| ES_DISPLAY_REQUIRED)` behind a setting, default **off** | `windows` |
| Toast notifications | `Windows.UI.Notifications` via `windows` crate; must degrade silently if unavailable | `windows` |
| Audio cues | Bundled WAV/OGG in `assets/audio/` via `rodio` (evaluate vs. `windows` WASAPI), played off the UI thread | new dep → ADR |
| Start with Windows | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (per-user, opt-in, reversible) | `windows` |
| Window icon / dark title bar / DWM | `with_icon`, `DwmSetWindowAttribute` | `windows` |
| Multi-monitor selection | winit monitor enumeration + `display.monitor` setting | winit |
| Single instance | Named mutex | `windows` |

All `windows` crate calls will be wrapped in safe functions inside `focus-platform` with `#![deny(unsafe_op_in_unsafe_fn)]`;
the crate will *relax* the workspace `forbid(unsafe_code)` to `deny` + narrowly scoped `#[allow]` with a `// SAFETY:`
comment per block (see CLAUDE.md "Unsafe policy").

## 3. Runtime requirements

* Windows 11 x64 with a DirectX 12 or Vulkan capable GPU/driver (WARP software DX12 is a last resort).
* **No** extra runtimes required: the Rust std runtime is statically linked on MSVC target; consider `+crt-static`
  (see [BUILD_AND_RELEASE.md](BUILD_AND_RELEASE.md)) to avoid the VC++ redistributable.

## 4. Behaviour notes / known limitations

* On multi-monitor systems borderless fullscreen uses the monitor containing most of the window.
* Exclusive fullscreen is intentionally not used (slow mode switches, Alt-Tab flicker).
* When the window is minimised winit stops frame callbacks; the app idles (no CPU spin).
* Not verified in the bootstrap environment (Linux CI container): all Windows behaviours above are untested on real
  Windows. See [TESTING.md](TESTING.md) §6 for the manual Windows checklist.
