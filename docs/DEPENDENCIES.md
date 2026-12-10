# Dependencies

Every external dependency is declared **once** in the root `Cargo.toml` (`[workspace.dependencies]`) and
referenced by member crates with `dep.workspace = true`. Adding or bumping one requires updating this file
(and, for anything touching I/O, parsing, or the OS, a note in [SECURITY.md](SECURITY.md)).

Versions below are the resolved versions in `Cargo.lock` (354 packages in total, including transitive).

## Direct dependencies

| Crate | Locked | Used by | Why |
|---|---|---|---|
| eframe | 0.38.0 | app | Window + event loop + wgpu integration for egui. `default-features = false`; only `wgpu`, `default_fonts`, `wayland`, `x11` enabled. |
| egui | 0.38.0 | ui, app | Immediate-mode UI. Right fit for a HUD-style, mostly-custom-painted dashboard. |
| egui-wgpu | 0.38.0 | renderer | `CallbackTrait` lets our WGSL pass render inside egui's frame on the **same** device. |
| epaint | 0.38.0 | ui | Painter primitives (shapes, text). Moves in lockstep with egui. |
| egui-winit | 0.38.0 | (transitive) | Pulled by eframe; listed because it must match. |
| wgpu | 30.0.2 | renderer | GPU API (DX12 on Windows). **Pinned to 30**: egui-wgpu 0.38 requires `wgpu ^30`, although crates.io's newest wgpu is 31. Do not bump alone. |
| winit | 0.30.13 | (transitive) | Windowing, via eframe. |
| naga | 30.0.2 | renderer (dev) | Validates `background.wgsl` in tests, incl. the uniform struct size, with no GPU. |
| chrono | 0.4.45 | core only | Calendar maths. See advisory note below. |
| chrono-tz | 0.10.4 | core only | IANA zones / DST. See advisory note below. |
| iana-time-zone | 0.1.65 | platform | Reads the OS time zone name. |
| glam | 0.34.3 | ascii | Small vector maths for the orbit scene. |
| serde | 1.0.230 | config | Config (de)serialisation. |
| toml | 1.2.3 | config | Config file format. |
| tracing / tracing-subscriber | 0.1.44 / 0.3.23 | app | Structured, local-only logging to stderr. |
| tempfile | 3.27.0 | config (dev) | Isolated temp dirs in store tests. |

### Deliberately not used
- **bytemuck**: its derives emit `unsafe`; the workspace forbids `unsafe_code`. The 128-byte uniform is serialised with safe `f32::to_ne_bytes`.
- **windows / windows-rs**: not needed yet. Deferred to the milestone that needs real Win32 calls (see [WINDOWS_INTEGRATION.md](WINDOWS_INTEGRATION.md)); it will be confined to `focus-platform`.
- Any networking, HTTP, telemetry, or auto-update crate (product rule: fully offline).

## Advisory status (cargo-audit / cargo-deny, run 2026-12-10)
- 0 vulnerabilities.
- 2 *informational* "unmaintained" warnings: `chrono` (RUSTSEC-2026-0543) and `chrono-tz` (RUSTSEC-2026-0555).
  Accepted for now, contained inside `focus-core` only, ignored in `deny.toml` with reasons. Decision and
  exit plan (jiff as the likely replacement, review before M3): [ADR-0005](decisions/0005-chrono-unmaintained-containment.md).
  **This is a judgement call that the project owner should confirm.**
- `cargo deny check`: advisories ok, bans ok, licenses ok, sources ok (duplicate-version warnings are transitive and informational).

## Bundled assets (not crates)
| File | SHA-256 |
|---|---|
| assets/fonts/JetBrainsMono-Regular.ttf | `a0bf60ef0f83c5ed4d7a75d45838548b1f6873372dfac88f71804491898d138f` |
| assets/fonts/JetBrainsMono-Bold.ttf | `5590990c82e097397517f275f430af4546e1c45cff408bde4255dad142479dcb` |
| assets/fonts/JetBrainsMono-OFL.txt | `30f0c136e3c88e422d0791acd97238870f9054a9729bc34cf2ff0d4ed8cac4ad` |

Source: JetBrains Mono v2.304, official GitHub release, SIL OFL 1.1. Fonts are embedded with `include_bytes!`
(no runtime file loading, no system-font lookup).

## Upgrade procedure
1. Change the version in root `Cargo.toml` only. Keep the egui/eframe/egui-wgpu/epaint set and wgpu aligned.
2. `cargo update -p <crate>` (never a blanket `cargo update` without reviewing the diff).
3. `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
4. `cargo audit && cargo deny check`.
5. Update this file and the SECURITY.md log.
