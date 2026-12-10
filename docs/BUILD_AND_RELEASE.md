# Build and Release

## 1. Prerequisites

| Item | Requirement |
|---|---|
| Rust | stable ≥ 1.90 (workspace `rust-version`); bootstrap used 1.97.0. `rust-toolchain.toml` selects `stable` + rustfmt + clippy. |
| Windows (primary) | Windows 11 x64, `rustup default stable-x86_64-pc-windows-msvc`, **Visual Studio 2022 Build Tools** ("Desktop development with C++" workload: MSVC + Windows 11 SDK). |
| Linux (dev convenience) | `libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libvulkan1 mesa-vulkan-drivers` (runtime libs are `dlopen`ed). Not a supported distribution target. |

No Python, Node.js, Electron or browser runtime is needed to build or run.

## 2. Commands

```powershell
# run (debug-ish, opt-level 1 so egui is usable)
cargo run -p focus-clock
# run windowed regardless of saved config
cargo run -p focus-clock -- --windowed
# optimised build
cargo build --release -p focus-clock        # → target\release\focus-clock.exe
# release, run
cargo run --release -p focus-clock
```

Command-line flags (M1): `--windowed`, `--fullscreen`, `--help`, `--version`. They override the saved `display.fullscreen`
for that run only (not persisted unless the user toggles inside the app).

Environment: `RUST_LOG`, `WGPU_BACKEND` (`dx12|vulkan|gl`), `FOCUS_CLOCK_CONFIG_DIR`.

## 3. Profiles

| Profile | Settings | Purpose |
|---|---|---|
| `dev` | `opt-level = 1`, dependencies at `2` | egui/wgpu unusably slow at 0 |
| `release` | `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"` | shipping |

`panic = "abort"` + `windows_subsystem = "windows"` means a panic ends the process without a console message;
a panic hook logs via `tracing` first (stderr in debug). File logging for release is **[PLAN]**.

## 4. Windows executable

* Single `focus-clock.exe`. Fonts, shaders, themes and ASCII art are embedded with `include_bytes!/include_str!`.
* **Runtime dependency to decide before first public release:** the default MSVC target links the Visual C++ runtime
  dynamically (needs the VC++ Redistributable, present on most Windows 11 systems). To make the exe fully standalone,
  build with `RUSTFLAGS="-C target-feature=+crt-static"` (add to `.cargo/config.toml` under
  `[target.x86_64-pc-windows-msvc]`). **[PLAN]** — not enabled yet because it was not verifiable here.
* Icon/version resources via `winresource` in a `build.rs` — **[PLAN]** (new build-time dependency → ADR).
* Code signing — **[PLAN]** (unsigned executables trigger SmartScreen warnings).

## 5. Reproducibility

* `Cargo.lock` is committed. CI/release builds use `--locked`. Only crates.io is used (no git dependencies).
* Toolchain is `stable`; for byte-reproducible releases pin an exact version in `rust-toolchain.toml` at release time.

## 6. Release checklist

1. `docs/DEVELOPMENT_ROADMAP.md` and CLAUDE.md "Current project state" up to date; version bumped in `[workspace.package]`.
2. Quality gate ([TESTING.md](TESTING.md) §1) green; `cargo audit` and `cargo deny check` green.
3. `cargo build --release --locked --target x86_64-pc-windows-msvc` on Windows; run the Windows manual checklist.
4. Check the binary: size, no unexpected network capability (the app uses none), `strings`-scan for stray paths.
5. Zip `focus-clock.exe` + `LICENSE` + `assets/fonts/JetBrainsMono-OFL.txt` (font licence must accompany distribution)
   + SHA-256 sums file.
6. Tag `vX.Y.Z`.

## 7. Cross-checking from Linux

`cargo check --workspace --target x86_64-pc-windows-gnu` type-checks Windows `cfg` code. A full Windows link requires a
mingw/MSVC cross toolchain and is not part of the routine gate.
