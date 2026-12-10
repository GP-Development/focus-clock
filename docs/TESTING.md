# Testing

## 1. Quality gate (must pass before every commit)

```bash
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release          # when touching dependencies, features, profiles or shaders
```

Security gate (before dependency changes and before releases): `cargo audit`, `cargo deny check`
(config in `deny.toml`). See [SECURITY.md](SECURITY.md).

Windows type-check from Linux (catches `cfg(windows)` mistakes; does not link or run):
`rustup target add x86_64-pc-windows-gnu && cargo check --workspace --target x86_64-pc-windows-gnu`.

## 2. Principles

* **Never read the real clock in a test.** Use `ManualTimeSource`; construct instants explicitly.
* Test pure logic where it lives (`focus-core`, `focus-ascii`, `focus-config`, app `repaint` policy) — no GPU, no window.
* Deterministic: no `rand`, no sleeping, no sensitive dependence on locale or the machine's time zone
  (use `ClockZone::Iana(...)`, never `ClockZone::System`, in assertions).
* Config tests use unique directories under the OS temp dir (`tempfile`), never the real user config dir.
* A bug fix lands with a regression test.

## 3. Coverage map

| Area (brief requirement) | Where | Status |
|---|---|---|
| Clock accuracy / formatting | `focus-core` unit tests (12/24 h, midnight, noon, ms) | [IMPL] |
| Time-zone conversion | `focus-core` (UTC↔Europe/London, Asia/Kolkata +05:30, Australia/Lord_Howe 30-min DST, Europe/Dublin DST flag) | [IMPL] |
| DST transitions | `focus-core` (New York 23 h/25 h days, Havana midnight gap, ambiguity at fall-back, Samoa skipped day) | [IMPL] |
| Time robustness | `focus-core` (unknown/hostile zone names rejected; instants at `Timestamp::MIN/MAX` and before 1970; clock saturation instead of panic) | [IMPL] |
| Next-tick scheduling | `focus-core` | [IMPL] |
| Configuration validation | `focus-config` unit tests (clamp, NaN, enums) | [IMPL] |
| Persistence, corruption recovery, atomic save | `focus-config/tests/store.rs` | [IMPL] |
| Theme parsing, CHRONOS palette equals spec | `focus-config` | [IMPL] |
| ASCII engine determinism, ramps, bars, box drawing | `focus-ascii` | [IMPL] |
| Shader validity (WGSL parse + validate) and uniform layout size | `focus-renderer` (naga, no GPU) | [IMPL] |
| Repaint/performance-profile policy | `app/src/repaint.rs` unit tests | [IMPL] |
| Directory resolution/validation | `focus-platform` unit tests | [IMPL] |
| Timer state machine (deadline maths, pause/resume, repeat, missed, limits, clock-jump policy, restore of hostile records) | `focus-core::timer` unit tests with `ManualTimeSource` | [IMPL] M2 |
| Duration parsing (valid shapes, malformed/hostile/overflow input) | `focus-core::timer` | [IMPL] M2 |
| Stopwatch (monotonic, laps, caps, history ring, restore) | `focus-core::stopwatch` | [IMPL] M2 |
| Wall-clock jump / sleep detection | `focus-core::watch` | [IMPL] M3 |
| World clock (offsets, DST gaps between zones, day shift, day/night, hostile names) | `focus-core::world` | [IMPL] M3 |
| **DST / time-zone properties over every bundled zone** (progress identities, day length 22–26 h, offset range, 1 s steps, world-row consistency; fixed-seed generator, no proptest crate) | `focus-core/tests/dst_properties.rs` | [IMPL] M3 |
| `state.toml` schema, per-entry leniency, clamping, caps | `focus-config::state` unit tests | [IMPL] M2 |
| Generic store for `state.toml` (round trip, quarantine isolation from config, size cap) | `focus-config/tests/store.rs` (`state_store`) | [IMPL] M2 |
| Core ⇄ disk mapping, restart recovery through real TOML text | `app/src/persist.rs` tests | [IMPL] M2 |
| UI pure logic (page cycling, countdown/stopwatch formatting, form validation, selection, best/worst lap, day tags) | `focus-ui` unit tests | [IMPL] M2/M3 |
| Focus state machine | — | [PLAN] M4 |
| Rendering initialisation (real device) | manual §5; automated headless GPU test **[PLAN]** (needs lavapipe/WARP in CI) | [MANUAL] |
| Window lifecycle, display changes, sleep/resume | manual §6 | [MANUAL] |

### Linux visual run for M2/M3 (what was actually exercised)

Under Xvfb + llvmpipe (`VK_ICD_FILENAMES=…/lvp_icd.json`, `--windowed`, isolated `FOCUS_CLOCK_CONFIG_DIR`) with
`xdotool`: Tab through all four pages; `1`/`4` presets; `N` + typed name/duration + Enter; Space start; stopwatch Space/L;
timer elapsing live (banner, Enter dismisses); app quit with a running timer, restarted after it expired → "ELAPSED WHILE
AWAY" banner; `state.toml` inspected. Screenshots were reviewed by eye; there is no automated image comparison.

## 4. Rendering verification

1. **Static:** every WGSL file must pass `naga` parse + validation in unit tests (no GPU needed).
2. **Smoke:** run the app (software Vulkan via lavapipe works on Linux CI/Xvfb: `VK_ICD_FILENAMES=… cargo run`) and capture a screenshot.
3. **Golden images:** **[PLAN]** render the dashboard headlessly at fixed time/size and compare with a tolerance; goldens
   will live in `crates/focus-ui/tests/golden/`. Not implemented in M1 because shader output differs per driver.

## 5. Manual smoke checklist (any OS)

- [ ] Launches to fullscreen (or window) without panic; no console window in release on Windows.
- [ ] Digits advance once per second, in step with the OS clock (compare with the taskbar clock).
- [ ] `F11`, `Alt+Enter`, double-click toggle fullscreen; `Esc` leaves fullscreen; `Ctrl+Q` quits.
- [ ] Settings overlay opens (`F1`/gear), every control reachable via `Tab`, changes apply instantly and persist across restart.
- [ ] Each effect slider at 0 disables the effect; background off → plain `background` colour.
- [ ] Idle CPU in Ambient profile is near zero (Task Manager).
- [ ] Corrupt `config.toml` (write garbage) → app starts, shows recovery notice, `config.toml.corrupt` exists.

## 6. Windows-specific manual checklist (not automatable; **none of it has been run yet**)

- [ ] Borderless fullscreen on primary and secondary monitors; no taskbar flash.
- [ ] Change display resolution / scaling (100 %→150 %) while running: layout adapts, no crash, text crisp.
- [ ] Move window between monitors with different DPI.
- [ ] Sleep and resume: clock shows correct time immediately; animation resumes.
- [ ] Change system time and time zone while running: digits and day-progress follow within 1 s.
- [ ] Cross a DST change (use a test VM or set the clock near the transition): day progress stays continuous.
- [ ] **(M2/M3)** Start a 2-minute timer, sleep the PC for 3 minutes, resume: a pulsing "ELAPSED" banner appears and the timer is marked *missed*; the clock-jump message appears; the stopwatch did **not** count the sleep.
- [ ] **(M2)** Start a timer, set the system clock back 1 hour: the timer's remaining time is unchanged (±1 s). Set it forward past the deadline: the timer fires as *missed*.
- [ ] **(M2)** Close the app with a running timer and a running stopwatch, reopen after the deadline: one "ELAPSED WHILE AWAY" alert, stopwatch advanced by the time away.
- [ ] **(M3)** World page: offsets and day shift match a trusted reference for at least London, New York, Kolkata (+05:30) and Sydney on a date near a DST change.
- [ ] **(M2)** `%APPDATA%\FocusClock\state.toml` is written and replaced atomically (no stray `.tmp` after exit); a hand-corrupted file is moved to `state.toml.corrupt` and the app still starts.
- [ ] GPU backends: `WGPU_BACKEND=dx12` and `=vulkan` both render; remote-desktop (RDP) session starts (falls back to WARP/GL).

## 7. Performance testing

See [PERFORMANCE.md](PERFORMANCE.md): frame-time HUD (F3), idle wake-up counting, and profiling recipes.

## 8. Known limitations of the bootstrap environment

The bootstrap ran in a Linux container. Windows-only paths were *type-checked* for `x86_64-pc-windows-gnu` but not
executed; the MSVC release build, DirectX 12 rendering and all items in §6 are unverified. GPU rendering was verified
only to the extent described in the status section of CLAUDE.md.
