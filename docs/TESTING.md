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
| Focus engine (transitions, pause/resume, cycle/long break, auto-advance without drift, skip/stop/missed outcomes, clock-jump policy, restore of future/past/hostile records, history cap + ordering, DST-aware day buckets, streak, week chart, clamped settings, extreme instants) | `focus-core::focus` unit tests with `ManualTimeSource` | [IMPL] M4 |
| Focus config + state schema (clamps, wrong types, per-entry leniency, newest-kept cap, worst-case file size under the read cap) | `focus-config` unit tests | [IMPL] M4 |
| Focus UI text/logic (headline, sub-line, cycle dots, goal text, button labels, page cycling) | `focus-ui` unit tests | [IMPL] M4 |
| Layout geometry (sanitise/move/resize/snap, hostile floats, idempotent validation), `[layout]`/`[ascii]` config (round trip, hostile rectangles, one bad section resets only itself) | `focus-config` unit tests | [IMPL] M5 |
| Theme parsing (strict identity, lenient look, clamps, contrast floor, hostile ids/names), built-ins all valid | `focus-config::theme` tests | [IMPL] M5 |
| Theme catalogue (caps, odd names, symlinks/dirs never followed, oversize, id clashes, add/edit/remove detection, last-valid retention) | `focus-config::theme_store` tests with `tempfile` | [IMPL] M5 |
| Layout in the UI: custom layout inside the band, scale/density bounds, headless dashboard frames at many sizes for every theme and extreme rectangles, editor keys, mouse drag move/resize/wild drag (egui headless context), theme cycling and fallback, reduced-motion not overridden, `Shift+Tab` | `focus-ui` unit tests | [IMPL] M5 |
| `[post]` defaults (off), clamping, NaN fallback | `focus-config` schema tests | [IMPL] M6 |
| Sun position/events vs published London & New York times, polar day/night, southern hemisphere, moon phase vs five lunations, invalid inputs | `focus-astro` tests | [IMPL] M7 |
| `[location]` default off, round-trip, hostile coordinates reset+disabled, name cleaned | `focus-config` schema tests | [IMPL] M7 |
| `SkyReport`: local-time events, next-event countdown, DST days (23 h/25 h), midnight sun/polar night | `focus-core::sky` tests | [IMPL] M7 |
| ASCII moon: phase side, monotone lit area, hostile sizes | `focus-ascii::moon` tests | [IMPL] M7 |
| SKY page renders at 320×240…4K with/without location, midnight sun, south pole | `focus-ui` dashboard test | [IMPL] M7 |
| Post shader parses/validates with naga, entry points exist, WGSL `Post` struct = 64 B; uniform byte layout, hostile floats neutralised | `focus-renderer` tests | [IMPL] M6 |
| Page-transition progress is total (NaN, future/-inf timestamps) | `app` tests | [IMPL] M6 |
| `state.toml` schema, per-entry leniency, clamping, caps | `focus-config::state` unit tests | [IMPL] M2 |
| Generic store for `state.toml` (round trip, quarantine isolation from config, size cap) | `focus-config/tests/store.rs` (`state_store`) | [IMPL] M2 |
| Core ⇄ disk mapping, restart recovery through real TOML text | `app/src/persist.rs` tests | [IMPL] M2 |
| UI pure logic (page cycling, countdown/stopwatch formatting, form validation, selection, best/worst lap, day tags) | `focus-ui` unit tests | [IMPL] M2/M3 |
| Focus state machine | — | [PLAN] M4 |
| Rendering initialisation (real device) | manual §5; automated headless GPU test **[PLAN]** (needs lavapipe/WARP in CI) | [MANUAL] |
| Window lifecycle, display changes, sleep/resume | manual §6 | [MANUAL] |

### Linux visual run for M4 (what was actually exercised)

Same setup, with a `config.toml` of 1-minute phases. Run 1: Tab to the Focus page, Space (running), `Z` (zen) and back,
a real 1-minute phase completing → "FOCUS COMPLETE" state, `Enter` starting the break, quit while the break ran,
`state.toml` inspected (running break + history entry). Run 2: a hand-seeded `state.toml` (waiting phase, four days of
history incl. a missed and a skipped entry and one corrupt entry): banner + ticker on the clock page, statistics/streak/
chart values checked against the seed by hand, corrupt entry dropped with a logged warning. That run exposed the
unordered-history bug (fixed, tested). Screenshots reviewed by eye. Not exercised: mouse clicks on the new buttons,
`--fullscreen`, paused-state restore in a real restart (unit-tested only), long-break path in a real run (unit-tested only).

### Linux visual run for M2/M3 (what was actually exercised)

Under Xvfb + llvmpipe (`VK_ICD_FILENAMES=…/lvp_icd.json`, `--windowed`, isolated `FOCUS_CLOCK_CONFIG_DIR`) with
`xdotool`: Tab through all four pages; `1`/`4` presets; `N` + typed name/duration + Enter; Space start; stopwatch Space/L;
timer elapsing live (banner, Enter dismisses); app quit with a running timer, restarted after it expired → "ELAPSED WHILE
AWAY" banner; `state.toml` inspected. Screenshots were reviewed by eye; there is no automated image comparison.

### Linux visual run for M5 (what was actually exercised)

Xvfb + llvmpipe Vulkan, `--windowed`, xdotool, isolated `FOCUS_CLOCK_CONFIG_DIR`. `C` cycled CHRONOS → AMBER (block ramp,
double border) → ICE (rounded borders, larger text); a `neon.toml` written *while the app ran* appeared within the 2 s poll
and was selectable; overwriting it with broken TOML kept the last valid NEON (notice logged). `L` opened the editor, a real
mouse drag moved the clock panel, `2` + `Shift+Right` resized telemetry; quitting saved `mode = "custom"` with the new
rectangles and `theme = "neon"` in `config.toml`. A second run with an all-black theme and a symlink to `/etc/passwd` in
`themes/`: the theme was rejected with a contrast message shown in Settings, the symlink was skipped without being opened.
Not exercised: `--fullscreen`, ICE/AMBER at high DPI, touch input, the Timers/Focus pages with a custom layout saved
(by design they ignore it — covered by code, not by a screenshot).

### Linux visual run for M6 (what was actually exercised)

Xvfb + llvmpipe Vulkan (`mesa-vulkan-drivers`), `--windowed`, isolated `FOCUS_CLOCK_CONFIG_DIR`, `import -window root`.
Post off vs. on with strong settings (curvature 0.35, bloom 0.8, aberration 0.5): curved screen, edge fringes, glowing
digits. Neutral post settings vs. post off: pixel diff only in the ticking clock digits. Aberration 0.5 smeared thin ASCII
glyphs at the screen edge, so the shader gain was halved and the bloom gain lowered after that run. A real `Tab` (xdotool)
switched pages; the 0.45 s glitch was too short for `import` (~1 s per capture), so it was inspected once with
`TRANSITION_S` temporarily set to 8 s (tearing + dim, then clean) and the constant restored. **Not exercised:** `--fullscreen`,
high-DPI, toggling the setting at run time from the overlay (code path only), resize while enabled, any real GPU.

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

- [ ] **STARS page (M8):** every scale (keys 1–6) on a real GPU; drag/wheel/keys; search; time travel; frame time with ~250 k sprites; high-DPI; small windows; with post-processing on.
- [ ] **Online layer (M8, never run live):** build with `--features online`, set `[stars.online] enabled = true`, confirm a single HTTPS request to `ssd-api.jpl.nasa.gov` (Procmon/firewall log), `online-cache.toml` written, ONLINE-labelled comets appear in search, and that nothing is contacted with the feature off or `enabled = false`. Check the query URL in `focus-online/src/sbdb.rs` still returns the expected `fields`/`data` shape.
- [ ] Borderless fullscreen on primary and secondary monitors; no taskbar flash.
- [ ] Change display resolution / scaling (100 %→150 %) while running: layout adapts, no crash, text crisp.
- [ ] Move window between monitors with different DPI.
- [ ] Sleep and resume: clock shows correct time immediately; animation resumes.
- [ ] Change system time and time zone while running: digits and day-progress follow within 1 s.
- [ ] Cross a DST change (use a test VM or set the clock near the transition): day progress stays continuous.
- [ ] **(M2/M3)** Start a 2-minute timer, sleep the PC for 3 minutes, resume: a pulsing "ELAPSED" banner appears and the timer is marked *missed*; the clock-jump message appears; the stopwatch did **not** count the sleep.
- [ ] **(M2)** Start a timer, set the system clock back 1 hour: the timer's remaining time is unchanged (±1 s). Set it forward past the deadline: the timer fires as *missed*.
- [ ] **(M2)** Close the app with a running timer and a running stopwatch, reopen after the deadline: one "ELAPSED WHILE AWAY" alert, stopwatch advanced by the time away.
- [ ] **(M4)** Start a short focus phase (e.g. `focus_minutes = 2` in `config.toml`), sleep the PC for 3 minutes, resume: the phase is recorded as *missed* (shown in RECENT, not counted toward sessions/streak) and the flash message appears.
- [ ] **(M4)** Close the app during a running break and reopen before its deadline: the countdown continues; reopen after it: *missed*, back to idle.
- [ ] **(M4)** Sessions completed just before and after local midnight land on the right days (today / −1 in the chart); near a DST change the streak is unbroken.
- [ ] **(M4)** `Z` zen view on a high-DPI and a secondary monitor: only the countdown shows; `Esc` leaves it before it leaves fullscreen.
- [ ] **(M5)** Layout editor on a high-DPI display and on a secondary monitor: dragging and the corner handle follow the pointer exactly; the saved layout survives a restart and a window resize (rectangles scale).
- [ ] **(M5)** Create `%APPDATA%\FocusClock\themes\mytheme.toml` (copy of `assets/themes/amber.toml` with a new `id`) while the app runs: it appears in Settings/`C` within ~2 s; saving an edit re-themes live (check NTFS timestamp granularity); a half-saved file keeps the previous look.
- [ ] **(M5)** A junction/symlink named `evil.toml` inside `themes\` is ignored (no notice, nothing loaded).
- [ ] **(M3)** World page: offsets and day shift match a trusted reference for at least London, New York, Kolkata (+05:30) and Sydney on a date near a DST change.
- [ ] **(M2)** `%APPDATA%\FocusClock\state.toml` is written and replaced atomically (no stray `.tmp` after exit); a hand-corrupted file is moved to `state.toml.corrupt` and the app still starts.
- [ ] **(M7)** Set `[location]` for your city: SKY page sunrise/sunset/civil dawn match a trusted almanac within ~2 min, across a DST change, and when the OS time zone differs from the location's (times are shown in the OS zone); moon phase matches a calendar; with `enabled = false` the page shows the "NO LOCATION SET" message; high-DPI and small-window layout of the SKY page.
- [ ] **(M6)** Enable `[post]` (Settings → POST-PROCESSING): text stays crisp at 100 %/150 %/200 % scaling, no black bars or stretched image after resizing and after fullscreen toggle, on a secondary monitor and after an RDP reconnect; flip the switch several times at run time (no missing text); frame time (F3) with post on vs. off on real hardware; Ambient profile shows no post-processing; Narrator/IME still work with post on.
- [ ] GPU backends: `WGPU_BACKEND=dx12` and `=vulkan` both render; remote-desktop (RDP) session starts (falls back to WARP/GL).

## 7. Performance testing

See [PERFORMANCE.md](PERFORMANCE.md): frame-time HUD (F3), idle wake-up counting, and profiling recipes.

## 8. Known limitations of the bootstrap environment

The bootstrap ran in a Linux container. Windows-only paths were *type-checked* for `x86_64-pc-windows-gnu` but not
executed; the MSVC release build, DirectX 12 rendering and all items in §6 are unverified. GPU rendering was verified
only to the extent described in the status section of CLAUDE.md.
