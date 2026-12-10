# Dependencies

Every external dependency is declared **once** in the root `Cargo.toml` (`[workspace.dependencies]`) and
referenced by member crates with `dep.workspace = true`. Adding or bumping one requires updating this file
(and, for anything touching I/O, parsing, or the OS, a note in [SECURITY.md](SECURITY.md)).

Versions below are the resolved versions in `Cargo.lock` (351 packages in total, including transitive).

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
| jiff | 1.1.1 | core only | Time zones, DST, calendar maths ([ADR-0005](decisions/0005-use-jiff-for-time-zones.md)). Features: `std`, `tz-system`, `tzdb-bundle-always` only. Transitive: jiff-core, jiff-tzdb 1.0.0 (bundled IANA data), windows-link 0.2.1 (Windows zone lookup), portable-atomic. |
| glam | 0.34.3 | ascii | Small vector maths for the orbit scene. |
| serde | 1.0.230 | config | Config (de)serialisation. |
| toml | 1.2.3 | config | Config file format. |
| tracing / tracing-subscriber | 0.1.44 / 0.3.23 | app | Structured, local-only logging to stderr. |
| vsop87 | 3.0 | cosmos | VSOP87A planetary positions (pure Rust). `default-features = false` drops its only `unsafe` code (an AVX fast path). ADR-0013. |
| serde_json | 1.0.157 | online | Strict JSON parsing of the JPL response (optional crate, only linked with `online`). |
| ureq | 3.6.0 | online (optional, `net`) | Blocking HTTPS client, rustls + bundled roots (`webpki-roots`, licence CDLA-Permissive-2.0). Only compiled with the app's `online` feature; absent from the default build (`cargo tree` shows no ureq/rustls/ring). ADR-0014. Transitive: rustls, ring, ureq-proto, … |
| tempfile | 3.27.0 | config (dev) | Isolated temp dirs in store tests. |

### Deliberately not used
- **M7 (`focus-astro`)**: no external dependency added. Sun/moon maths is ~300 lines of published low-precision series (Meeus / NOAA) and is cheaper to own and test than to audit a crate for. `Cargo.lock` gains only the in-repo crate. (ADR-0012)
- **iana-time-zone**: removed on 2026-12-10. The system zone label now comes from jiff's `TimeZone::system().iana_name()` (one source for label and offset), so `focus-platform` depends on `tracing` only. See ADR-0005 follow-up.
- **chrono / chrono-tz**: replaced by jiff on 2026-12-10 (both flagged unmaintained, RUSTSEC-2026-0543/0555). See ADR-0005.
- **bytemuck**: its derives emit `unsafe`; the workspace forbids `unsafe_code`. The 128-byte uniform is serialised with safe `f32::to_ne_bytes`.
- **windows / windows-rs**: not needed yet. Deferred to the milestone that needs real Win32 calls (see [WINDOWS_INTEGRATION.md](WINDOWS_INTEGRATION.md)); it will be confined to `focus-platform`.
- Any networking, HTTP, telemetry, or auto-update crate (product rule: fully offline).

## Advisory status (cargo-audit / cargo-deny, run 2026-12-10 after the jiff migration)
- `cargo audit`: **0 vulnerabilities, 0 warnings** (351 packages scanned, 2026-12-10).
- `cargo deny check`: advisories ok, bans ok, licenses ok, sources ok. **No advisory ignores** in `deny.toml`
  (duplicate-version warnings are transitive and informational).
- History: before the jiff switch there were 2 informational *unmaintained* warnings (chrono, chrono-tz); see ADR-0005.

## Milestones 2–3: no dependency changes
`Cargo.toml` and `Cargo.lock` are unchanged by M2/M3 (timers, stopwatch, world clock, `state.toml`, DST property tests).
Property testing uses a fixed-seed generator in the test file instead of `proptest`/`quickcheck`; audio (`rodio`/`cpal`)
and `windows` were considered and deferred (ADR-0006, ADR-0007).

## Tz-data freshness (new responsibility)
The IANA database is embedded via `jiff-tzdb`, so rule changes arrive only through new `jiff-tzdb` releases.
Before each release: `cargo update -p jiff-tzdb`, rebuild, run tests. `cargo audit` does not report stale tz data.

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

## M8 data (not crates)

`assets/cosmos/cosmos.fcos` is built by `tools/build_cosmos_data.py` from SHA-256-pinned HYG v4.1 (**CC BY-SA 4.0**) and d3-celestial (BSD-3-Clause). Attribution and licence: `assets/cosmos/NOTICE.md`. **Owner decision:** CC BY-SA is share-alike for the derived data file; the Rust code stays MIT.
