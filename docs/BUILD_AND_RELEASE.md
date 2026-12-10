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
6. Tag `vX.Y.Z` — only when the owner asks, following §8 (the tag triggers the automated Windows release build).

## 7. Cross-checking from Linux

`cargo check --workspace --target x86_64-pc-windows-gnu` type-checks Windows `cfg` code. A full Windows link requires a
mingw/MSVC cross toolchain and is not part of the routine gate.

## 8. Tagging a release (GitHub Actions) — read before you tag anything

`.github/workflows/release.yml` builds the Windows x64 release and publishes it on the repository's **GitHub Releases** page
when a SemVer tag is pushed. It does **not** run on pull requests, branch pushes or by hand, so merging a PR never builds a release.

### Rules for Claude sessions (and humans)

1. **No tags by default.** Never create or push a tag unless the owner explicitly asks for a release in that session.
   Finishing a feature, merging a PR, or "it feels ready" is not a request.
2. **Decide the SemVer bump, or stop and ask.** Use `AskUserQuestion` (major / minor / patch, with your recommendation first)
   whenever it is not obvious. Do not guess, and do not tag until the owner has answered.
3. Format is `vMAJOR.MINOR.PATCH` (SemVer 2.0). Pre-releases: `v1.2.0-rc.1` (published as a *pre-release*). No build metadata (`+...`).
4. The tag must equal the `[workspace.package] version` in the root `Cargo.toml` (`v0.2.0` ⇒ `version = "0.2.0"`).
   Bump it (and let `Cargo.lock` update) in a normal commit that is **merged to `main` first**; the workflow rejects a mismatch.
5. Tag only a commit that is already on `main` (the workflow rejects anything else). Annotated tag: `git tag -a vX.Y.Z -m "Focus Clock vX.Y.Z"`, then `git push origin vX.Y.Z`.
   A cloud session may be unable to push tags; if so, give the owner the exact two commands rather than working around it.
6. Tags are immutable by convention: never move, delete or re-push a published tag. If a release is bad, ship a new patch version.
7. Before tagging, run the §6 checklist. The workflow re-runs fmt, clippy and tests on Windows, but **not** `cargo audit` / `cargo deny check` — run those yourself and say so honestly.

### What counts as major / minor / patch (the version is the *app's*; the public surface is what a user can see or keep)

| Bump | When | Examples |
|---|---|---|
| **MAJOR** | A user can lose data or must act after upgrading | `config.toml` / `state.toml` schema change that old files can no longer be read under; removing or renaming a CLI flag, key binding or setting; dropping a supported platform |
| **MINOR** | New backwards-compatible capability | New page, theme feature, setting, CLI flag, or optional config section |
| **PATCH** | No new capability | Bug fix, performance, docs-only or dependency/security updates with no behaviour change |

While the version is `0.y.z` SemVer allows anything to change; this project still follows the table, but treats a MAJOR-class change as a **minor** bump
(`0.1.x → 0.2.0`). **Moving to `1.0.0` is always the owner's call — ask.** If a release mixes categories, the highest one wins.
If you cannot tell which category a change falls in, that is exactly the "stop and ask" case.

### What the workflow does

1. Validates the tag (strict SemVer, equals `Cargo.toml`, commit reachable from `main`).
2. On `windows-latest`: `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo build --release --locked -p focus-clock` (all `--locked`).
3. Packages `focus-clock-vX.Y.Z-windows-x86_64.zip` (`focus-clock.exe`, `LICENSE`, `JetBrainsMono-OFL.txt`) and `SHA256SUMS.txt`.
4. A second, separate job (the only one with write permission) creates the release with auto-generated notes via the preinstalled `gh` CLI.

Users verify a download with `Get-FileHash .\focus-clock-vX.Y.Z-windows-x86_64.zip -Algorithm SHA256` against `SHA256SUMS.txt`.
The executable is **unsigned** (SmartScreen will warn) and the VC++ runtime question in §4 is still open.

### Cost

GitHub-hosted standard runners (including Windows) and Releases hosting are free for public repositories; private repositories draw on a monthly
plan allowance, and Windows minutes count at 2×. Check current terms at <https://docs.github.com/en/billing> before relying on this.

### Status

**[IMPL, unverified]** The workflow has been written and YAML-checked, but has not been run on GitHub: the first real tag is its first run.
Prefer first trying a pre-release tag (e.g. `v0.1.1-rc.1`) with the owner's agreement.
