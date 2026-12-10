# CLAUDE.md — Focus Clock

Operating manual for Claude Code sessions in this repo. Keep it short and true; details live in `docs/`.
If this file and the code disagree, the code wins — then fix this file.

## A. Project summary
Focus Clock: offline, GPU-accelerated fullscreen clock for **Windows 11 x64**, Rust, egui/eframe + wgpu/WGSL.
Product spec: `docs/PRODUCT_SPEC.md`. Roadmap: `docs/DEVELOPMENT_ROADMAP.md`.
Non-goals (do not add without an ADR): network, accounts, telemetry, plugins, backend, auto-update.

## B. Security first (owner's top priority — applies to everything)
1. **Say what security step you are taking, and record it** in `docs/SECURITY.md` §6 (the security log).
2. `unsafe` is forbidden (`[workspace.lints] unsafe_code = "forbid"`). Do not add `bytemuck`/derive crates that emit it.
3. No network code, no new I/O surface, no secrets, no telemetry. Anything touching files, env, CLI, parsing or the OS
   needs: size caps, validation/clamping, absolute-path checks, tests, and a SECURITY.md note.
4. OS APIs only in `focus-platform`. Every new dependency: justify in `docs/DEPENDENCIES.md`, run `cargo audit` + `cargo deny check`.
5. Never claim a check passed unless you ran it. Never paste user email/personal details into outside requests.

## C. Architecture (see `docs/ARCHITECTURE.md`, ADRs in `docs/decisions/`)
```
app ──► ui ──► core, ascii, config, renderer
 │  └─► platform, config, renderer, core
renderer: no workspace deps · core/ascii/config: no GUI/GPU deps · platform: only OS-API crate
```
- `focus-core` — time model (`TimeSource`), DST-aware progress, formatting. The **only** crate that may use jiff (ADR-0005).
- `focus-ascii` — ASCII grids/ramps/box drawing/orbit scene. Pure and deterministic.
- `focus-config` — schema, theme, atomic load/save, quarantine of unparseable files.
- `focus-platform` — config dir, system time-zone name.
- `focus-renderer` — WGSL pipelines as `egui_wgpu::CallbackTrait` callbacks (ADR-0001). Uniform = 128 B (8×vec4); size is test-enforced via naga.
- `focus-ui` — layout (pure), widgets, panels, dashboard, settings. No jiff/date-time library, no file I/O.
- `app` — window/event loop, repaint governor (`repaint.rs`), CLI, logging.

## D. Commands
```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit && cargo deny check
cargo build --release -p focus-clock
cargo check --workspace --target x86_64-pc-windows-gnu     # cfg type-check only
```
Linux visual check (no GPU): `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json xvfb-run -a -s "-screen 0 1280x720x24" ./target/debug/focus-clock --windowed`
(needs `mesa-vulkan-drivers libxkbcommon-x11-0 libegl1 xvfb xdotool x11-utils`; use `FOCUS_CLOCK_CONFIG_DIR` to isolate config; Xvfb has no WM so `--fullscreen` is not honoured).

## E. Conventions
- Rust stable, edition 2024. No `unwrap`/`expect`/`println!` outside tests (clippy-enforced).
- Dependency versions only in root `Cargo.toml`. egui/eframe/egui-wgpu/epaint **and wgpu 30** move together.
- Animation is a function of accumulated time, never frame count. Tests use `ManualTimeSource`.
- Docs are part of the change: update the relevant `docs/*.md`, and add an ADR (`docs/decisions/`) for architectural decisions.
- Do not commit/push unless asked. Work branch for the current session: `claude/peaceful-lamport-c8s2h0` (the earlier bootstrap branch is merged). Do not open PRs unless asked.

## F. Current project state
**M0 done. M1 (Visual Foundation) done and merged to the default branch (PR #1).** Works on Linux under software
Vulkan: clock, date, DST-aware progress, CHRONOS theme, bundled font, ASCII panel, shader background, settings overlay
(F1), HUD (F3), profile cycling (P), config persistence. Post-merge, the system zone label now comes from jiff
(`iana-time-zone` removed) — that change is in the working tree, uncommitted. Next milestone: M2.

## G. Verification status (Linux checks re-run 2026-12-10 after the zone-label change)
| Check | Result |
|---|---|
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass — 137 tests (ascii 23, app 16, config 21+11, core 37, platform 6, renderer 6, ui 17) |
| `cargo audit` | 0 vulnerabilities, 0 warnings (351 packages) |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `cargo build --release -p focus-clock` | last run before the zone-label change: pass (Linux; 14.2 MB ELF); not re-run since |
| `cargo check --target x86_64-pc-windows-gnu` | pass (type-check of `cfg(windows)` paths only; no link) |
| Real run (Linux) | Earlier: Xvfb + llvmpipe Vulkan renders, F1/F3/P work, config saved. Not re-run after the zone-label change; the label itself was probed via the core system-zone path (Auckland / London / hostile `TZ`) |
| **Windows 11 (owner-reported, manual)** | Owner confirmed: a successful Rust build runs; fullscreen toggle, high-DPI scaling and multi-monitor all work. Not recorded: toolchain (MSVC vs GNU unconfirmed), GPU/backend, exact scaling factors, frame times — nothing was measured or logged |
| **Not verified** | MSVC link/release exe specifically, DX12 confirmed as the active backend, real-GPU frame times, Windows time-zone lookup path, firewall/Procmon check that no network is used |

## H. Known limitations
- Time zones use jiff with a **bundled** IANA database (ADR-0005). Tz rule updates arrive only via `cargo update -p jiff-tzdb` — do this before each release. The Windows zone lookup (`GetDynamicTimeZoneInformation` inside jiff) is compiled for the Windows target but never run.
- wgpu pinned to 30 because egui-wgpu 0.38 requires it (crates.io has 31).
- Governor lowered the frame cap to 30 FPS under llvmpipe (software rendering is slow) — expected, not a bug.
- `--fullscreen` untestable without a window manager; Windows behaviour is by-design only.
- Windows exe has no embedded icon resource/manifest yet (runtime window icon is procedural). See `docs/WINDOWS_INTEGRATION.md`.

## I. Next tasks
1. Commit the zone-label change (when the owner asks).
2. Windows follow-up: confirm which toolchain/backend the owner's build used (MSVC + DX12), and that the zone label is right on Windows (the jiff `GetDynamicTimeZoneInformation` path has now run only if the owner looked at it — ask).
3. M2 Timers & Stopwatch (`docs/DEVELOPMENT_ROADMAP.md`): plan first; anything persisted needs validation, caps and clamping.

## J. Prohibited shortcuts
- Don't weaken lints, skip/quarantine tests, or `#[allow]` to get green. Don't add `unsafe`.
- Don't claim Windows/GPU verification that wasn't done. Don't bump wgpu independently of egui-wgpu.
- Don't add network/telemetry/plugin code, or OS calls outside `focus-platform`.
- Don't rewrite history or force-push; don't commit `target/`, config files, logs, or secrets.
