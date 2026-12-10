# Focus Clock

A GPU-accelerated, fullscreen desktop clock for **Windows 11 x64**, written in Rust. It looks like a
mission-control instrument panel: a huge seven-segment clock, a live ASCII "orbital view", telemetry, a
day-progression bar, and an animated WGSL shader background. Keyboard- and mouse-driven, fully offline.

> **Status: Milestone 1 (Visual Foundation) implemented.** Verified on Linux (software Vulkan). Not yet
> built or run on Windows — see [Verification status](#verification-status).

## Vision
A calm, beautiful, trustworthy clock you leave running on a second monitor: correct time first, atmosphere
second, and never a drain on the machine. No accounts, no network, no telemetry, no plugins.

## What works today (Milestone 1)
- Large digital clock from the real system time, date, ISO week, day-of-year, UTC offset, DST state.
- **DST-aware day progression** computed from real elapsed time (23 h / 25 h days are handled; see ADR-0002).
- **CHRONOS** theme (`#080D10` background, `#D5F2D6` primary, `#A7D6A0` accent …) from `assets/themes/chronos.toml`.
- Bundled JetBrains Mono (OFL) — no system-font dependency.
- ASCII panel (banner + deterministic orbit scene) from the `focus-ascii` engine.
- Animated GPU background (haze, three star layers, grid, scanlines, vignette) in `assets/shaders/background.wgsl`.
- Settings overlay, diagnostics HUD, fullscreen toggle, windowed fallback.
- Performance profiles: **AMBIENT**, **STANDARD**, **HIGH REFRESH**, **DYNAMIC** (auto step-down when frames are missed).
- TOML config with validation/clamping, atomic saves, quarantine of unparseable files.

### Keys
| Key | Action | Key | Action |
|---|---|---|---|
| `F11` / `Alt+Enter` / `F` | Toggle fullscreen | `P` | Cycle performance profile |
| `F1` / `S` | Settings | `A` | ASCII panel |
| `F3` | Diagnostics HUD | `T` | Telemetry panel |
| `H` | Key hints | `Esc` | Close overlay / leave fullscreen |
| `Ctrl+Q` | Quit | double-click | Toggle fullscreen |

## Tech stack
Rust (stable, edition 2024) · egui/eframe 0.38 · wgpu 30 (DX12 on Windows) · WGSL · jiff (time zones, bundled IANA
database, contained in `focus-core`) · TOML config. Full rationale: [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md).

## Run it
Windows 11 (the target platform), with Rust installed via rustup and the MSVC build tools:

```powershell
cargo run -p focus-clock                  # fullscreen
cargo run -p focus-clock -- --windowed    # windowed fallback
cargo build --release -p focus-clock      # -> target\release\focus-clock.exe (standalone)
```

CLI: `--windowed`, `--fullscreen`, `--help`, `--version`. Environment: `RUST_LOG` (log level),
`FOCUS_CLOCK_CONFIG_DIR` (absolute path override for the config directory).

Config lives at `%APPDATA%\FocusClock\config.toml` (see [docs/CONFIGURATION.md](docs/CONFIGURATION.md)).

### Developing on Linux (no GPU needed)
```bash
sudo apt-get install -y mesa-vulkan-drivers libxkbcommon-x11-0 libegl1 xvfb
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json xvfb-run -a cargo run -p focus-clock -- --windowed
```

## Quality gate
```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit && cargo deny check
cargo build --release -p focus-clock
```

## Repository layout
```
app/                 binary: window, event loop, repaint governor, CLI, logging
crates/focus-core/   time model, DST-aware progress, formatting (pure, no GUI/IO)
crates/focus-ascii/  ASCII grids, ramps, box drawing, banner, orbit scene (pure)
crates/focus-config/ schema, theme, load/save/quarantine
crates/focus-platform/ the only crate that talks to the OS (config dir, time zone)
crates/focus-renderer/ WGSL pipeline + egui paint callbacks
crates/focus-ui/     layout, widgets, panels, dashboard, settings
assets/              fonts, theme, shader, ASCII art
docs/                architecture, specs, ADRs, security, roadmap
```

## Security stance (summary)
Offline by design (no network code), `unsafe` forbidden workspace-wide, input (config, CLI, env) is
size-capped, validated and clamped, config writes are atomic, dependencies are audited with `cargo audit`
and `cargo deny`. Details and the dated security log: [docs/SECURITY.md](docs/SECURITY.md).

## Verification status
Honest summary (details in [CLAUDE.md](CLAUDE.md)):
- **Passed:** fmt, clippy `-D warnings`, 137 tests, cargo-audit (0 vulnerabilities, 0 warnings), cargo-deny, release build on Linux, `cargo check` for `x86_64-pc-windows-gnu`.
- **Run for real** under Xvfb with software Vulkan (lavapipe): rendering, settings overlay, HUD, profile switching.
- **Not verified:** Windows runtime, DX12 backend, MSVC link, real-GPU performance, true fullscreen (needs a window manager).

## Roadmap
See [docs/DEVELOPMENT_ROADMAP.md](docs/DEVELOPMENT_ROADMAP.md). Next: Milestone 2 (timers & stopwatch).

## Documentation
[Architecture](docs/ARCHITECTURE.md) · [Rendering](docs/RENDERING.md) · [Product spec](docs/PRODUCT_SPEC.md) ·
[ASCII engine](docs/ASCII_ENGINE.md) · [UI/UX](docs/UI_UX.md) · [Windows integration](docs/WINDOWS_INTEGRATION.md) ·
[Configuration](docs/CONFIGURATION.md) · [Data model](docs/DATA_MODEL.md) · [Testing](docs/TESTING.md) ·
[Build & release](docs/BUILD_AND_RELEASE.md) · [Security](docs/SECURITY.md) · [Performance](docs/PERFORMANCE.md) ·
[Dependencies](docs/DEPENDENCIES.md) · [Contributing](docs/CONTRIBUTING.md) · [ADRs](docs/decisions/README.md)

## License
MIT (see [LICENSE](LICENSE)). Bundled JetBrains Mono: SIL OFL 1.1.
