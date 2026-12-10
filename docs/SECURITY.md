# Security

Security is the project's first priority; every other concern ranks below it. This document lists the **threat model,
the controls in place, and a log of the security steps taken** so they are auditable.

## 1. Threat model

Focus Clock is an offline, single-user desktop app. It has **no network code, no server, no accounts, no telemetry and
executes no user-supplied code**. Remaining attack surface:

| Asset / entry point | Threat | Control |
|---|---|---|
| `config.toml`, `state.toml` (and future themes) | malformed/oversized/malicious file → crash, memory exhaustion, bad values, terminal/UI injection through names | size cap 256 KiB, strict serde parse, post-parse validation/clamping, list caps, control characters stripped from every displayed string, quarantine on failure, no `unsafe`, no path fields read from the file |
| User-typed timer name / duration | oversized or odd input → panic, overflow, UI garbage | `char_limit` on fields; `parse_duration` is total, ≤ 32 ASCII bytes, checked arithmetic; names sanitised in UI-facing core |
| `[[world.zones]]` names from config | path-like or hostile zone names (`../../etc/passwd`) | shape check (`[A-Za-z0-9/_+-]`, ≤ 64 bytes, no empty/`.`/`..` segment) in config, then lookup **only** in the bundled tz database (never a filesystem path) |
| Wall-clock changes / sleep | timers gain or lose time; stale state | `ClockWatch` + documented policy (ADR-0007); stopwatch is monotonic |
| Per-user directory path | env-var hijack / relative path → writes in unexpected place | path must be absolute; only fixed file names joined (no user-controlled file names); `FOCUS_CLOCK_CONFIG_DIR` override documented |
| Config writes | partial write on crash, symlink races | write temp in same dir + atomic rename; no following of user-supplied paths |
| Dependencies (supply chain) | malicious/vulnerable crate | minimal set, workspace-pinned, `Cargo.lock` committed, `cargo audit` + `cargo deny` (advisories, licences, bans, sources = crates.io only), `--locked` builds |
| Bundled assets (font) | tampered font | SHA-256 recorded in DEPENDENCIES.md; downloaded from the upstream release, licence file kept |
| Shaders (GPU) | invalid/hostile shader | shaders are first-party, embedded, validated by naga in tests; no runtime shader loading |
| Memory safety | UB | `unsafe_code = "forbid"` workspace-wide (see §3) |
| Release binary | accidental info leak | `strip = "symbols"`, no embedded secrets (none exist), no logs to disk yet |
| Future plugins | arbitrary code | out of scope for v1 — see §5 |

Out of scope: a malicious local user with write access to the user's profile (they can already do anything as that user);
a compromised OS or GPU driver.

## 2. Principles enforced

1. **No network.** No HTTP client, no sockets, no update checker, no crash reporter. Adding any requires an ADR and explicit user approval.
2. **No telemetry or analytics. Ever, by default.**
3. **Least filesystem access:** read/write only the per-user config directory. No directory scanning, no user-chosen paths in M1.
4. **Untrusted input is validated at the boundary** (file load) and nowhere else is trusted blindly; the rest of the code works with already-valid types.
5. **Fail safe:** corrupt or hostile config never prevents startup; it is quarantined and defaults are used.
6. **Do not log personal data** beyond what is needed (paths are logged at `debug` only).
7. **Dependencies are a liability:** each addition is justified in DEPENDENCIES.md; features are minimised (`default-features = false` where possible).

## 3. Unsafe code policy

`[workspace.lints.rust] unsafe_code = "forbid"` applies to every crate; **there is no unsafe code in the repository.**
This is also why `bytemuck`'s derive macros are not used (they expand to `unsafe impl`). Exception process: only
`focus-platform` may relax to `deny` when a Windows API call requires it; each block needs `// SAFETY:` explaining the
invariants, an ADR, and a test or a safe wrapper boundary. Dependencies (wgpu, winit, …) contain unsafe code that we
rely on; that is accepted risk mitigated by choosing widely used, audited crates and keeping them patched.

## 4. Dependency security process

* Before adding/updating a crate: check crates.io page, maintainers, recent releases, download counts, licence, transitive count (`cargo tree`).
* After any change: `cargo audit` and `cargo deny check`; record notable advisories/ignores in this file with an expiry.
* `deny.toml` allows only crates.io as a source, restricts licences to a permissive allow-list, and bans wildcard versions.
* Update cadence: monthly `cargo update` review in a dedicated commit; GUI stack (egui/eframe/egui-wgpu/wgpu/winit) is upgraded together.

## 5. Future plugin boundary (design constraint, nothing implemented)

If plugins are ever added they must be **out-of-process or sandboxed (e.g. WASM with a capability list)**, declare
permissions up front (no network/filesystem by default), use a versioned message API, and never share the egui context or wgpu
device directly. A plugin system requires a dedicated threat-model update and ADR before any code is written.

## 6. Security log (steps actually taken during bootstrap)

| Step | Result |
|---|---|
| Verified all crates resolve from crates.io only (`deny.toml` `[sources]` enforces it); `Cargo.lock` is tracked, not gitignored | ✔ |
| Checked egui-wgpu 0.38 dependency metadata → requires `wgpu ^30` (not latest 31); pinned compatible set | ✔ |
| `unsafe_code = forbid` across workspace; no `unsafe` in repo | ✔ (compiler-enforced) |
| Font obtained from upstream JetBrains Mono v2.304 release over HTTPS; licence copied; SHA-256 recorded | ✔ |
| Config loader: size cap, validation, quarantine, atomic save, absolute-path check — unit/integration tested | ✔ |
| No network crates added; `cargo tree` inspected for network-capable direct dependencies | ✔ (none direct; transitive wasm/web crates are target-gated and not compiled on Windows) |
| `cargo audit` (2026-12-10, before jiff switch, 354 packages) | 0 vulnerabilities; 2 informational *unmaintained* warnings (chrono RUSTSEC-2026-0543, chrono-tz RUSTSEC-2026-0555) |
| Migrated chrono/chrono-tz → jiff (ADR-0005) | Owner-requested. Reviewed new deps (jiff, jiff-tzdb, windows-link: licences OK; jiff has `unsafe` incl. one Windows FFI call — noted, our code still `forbid(unsafe_code)`). Hostile zone names return `None`; OS clock out of range saturates instead of panicking (both unit-tested). Removed both advisory ignores from `deny.toml` |
| `cargo audit` (2026-12-10, after jiff switch, 353 packages) | **0 vulnerabilities, 0 warnings** |
| `cargo deny check` (v0.22.3, 2026-12-10, after jiff switch, no advisory ignores) | advisories ok, bans ok, licenses ok, sources ok. First run failed `bans` on path-only workspace deps (false positive); fixed with `allow-wildcard-paths = true`. Duplicate transitive versions are warnings only |
| Removed `iana-time-zone` (ADR-0005 follow-up): zone label now read from jiff's `TimeZone::system().iana_name()` | One fewer dependency and one fewer OS-facing read path (`focus-platform` is now `std` + `tracing` only). The label is shown in the UI, so it is still validated (ASCII alnum and `/ _ - +`, ≤ 64 bytes, else `LOCAL`); validator moved to `focus-core` with a unit test covering empty, whitespace, newline, `../`, over-length, `;` and non-ASCII input. Checked by probing the real system-zone path with `TZ=Pacific/Auckland`, `TZ=Europe/London` and a hostile `TZ=Bad Zone;x` → `Pacific/Auckland`, `Europe/London`, `LOCAL` (probe code reverted, not committed) |
| `cargo audit` / `cargo deny check` (2026-12-10, after removing iana-time-zone, 351 packages; tools freshly installed with `cargo install --locked`) | audit: exit 0, no vulnerabilities, no warnings. deny: advisories ok, bans ok, licenses ok, sources ok (one cosmetic "unmatched license allowance" note for `LicenseRef-UFL-1.0`, not an error) |
| Runtime check (M1) | App ran under Xvfb with software Vulkan; no network sockets are opened by the code (no network crates). Not yet checked with a Windows firewall/Procmon |
| **M6 post-processing review (2026-12-10)** | No new dependency (`Cargo.lock` unchanged), no `unsafe`, no network, no new file/env/CLI surface. New untrusted input = `[post]` numbers in `config.toml`: every field is clamped on load (non-finite → default, correction reported) **and again** in `PostParams::to_bytes` before it reaches the GPU, so a hostile config cannot inject NaN/∞ into the shader; offscreen texture size is clamped to the device limit (and ≥ 1) so a huge/zero window cannot request an invalid allocation; zero-size frames are left unprocessed. Shader is naga-validated, its uniform size is test-enforced, it reads only its own textures (no feedback buffer, no readback to CPU, no screenshots). Poisoned-lock / missing-resource paths degrade to "draw nothing", never panic. Opt-in by default, disabled in the Ambient profile. Residual: extra GPU memory (scene + bloom textures + duplicate font atlas) and a pointer/visual mismatch under strong curvature — availability/UX, not confidentiality |

### ADR-0008 (notifications / power events) — security steps taken (decision only, no code)

| Step | Result |
|---|---|
| Threat review of sound, toast and native power-event options **before** writing code | Recorded in ADR-0008. Order of preference by attack surface: taskbar attention (none) < bundled sound (supply chain, audio driver) < toast / native power events (FFI `unsafe`, foreign-thread callbacks) |
| Dependency cost measured, not guessed | Probe project outside the repo: `rodio` with playback adds ~115 crates incl. `cpal` and `windows 0.62`; repo `Cargo.toml`/`Cargo.lock` untouched. Numbers come from `cargo tree` on the Windows target, not from running anything on Windows |
| Unverifiable on this platform | Taskbar flash, audio output and power events cannot be observed on Linux; none is claimed verified |

### M2 / M3 (timers, stopwatch, world clock) — security steps taken

| Step | Result |
|---|---|
| **No new dependencies** (`Cargo.toml`/`Cargo.lock` unchanged), no network code, no `unsafe` | ✔ `git diff` shows no manifest change; `unsafe_code = forbid` still compiler-enforced. No property-testing crate was added either: the DST property tests use a fixed-seed xorshift generator, so they are deterministic and add no supply-chain surface |
| New file surface: `state.toml` | Same controls as `config.toml` via the shared `TomlStore<D>`: absolute directory only, fixed file name (never user-controlled), 256 KiB read cap (reads at most cap+1 bytes), UTF-8 check, quarantine to `state.toml.corrupt`, atomic temp-file + rename. Tests: round trip, quarantine (and that `config.toml` is untouched by state corruption), oversize rejection, relative directory refused |
| `state.toml` content treated as untrusted at **two** layers | `focus-config::state` (per-entry lenient parse, names sanitised, numbers clamped, ≤ 16 timers / 200 laps / 50 history, duplicate ids dropped, ≤ 1000 entries examined) and again in `focus-core` `TimerSet::restore` / `Stopwatch::restore` (clamps durations, repeat counts, drops out-of-range instants, forces lap totals non-decreasing). Hostile-record tests exist at both layers, including `i64::MAX`/`MIN` timestamps, `u64::MAX` durations, 10 000 laps, control characters in names. Verified that TOML integers above `i64::MAX` are a *syntax* error and therefore quarantine the whole file |
| Config surface added: `[world]`, `[timers]` | Zone names shape-checked (rejects `../`, empty segments, control chars, > 64 bytes), labels/preset names cleaned (control characters removed, length-capped), lists capped (12 / 12), preset seconds clamped to 1..=359 999. Existence of a zone is decided against the **bundled** tz database only, so a config value can never cause a filesystem lookup. Tests: hostile zones, label injection (`ESC[31m`), flood of 100 entries |
| Typed input | `parse_duration` tested against 20+ malformed/hostile strings (non-ASCII digits, signs, 500-char input, overflow-sized numbers) |
| Arithmetic | Timer/stopwatch arithmetic is saturating or checked everywhere (`checked_add`, `saturating_*`); `Timestamp::MIN/MAX` and `u64::MAX` inputs are covered by tests; no panics on extreme clocks (also for `ClockWatch`) |
| Panics outside tests | None added: `unwrap`/`expect` remain clippy-denied; `cargo clippy --workspace --all-targets -- -D warnings` passes with no `#[allow]` added to library code |
| Time-zone data | The M3 DST property tests run over **every zone in the bundled database** (≥ 300), around every transition 2024–2028 and at 150 pseudo-random instants per zone; mutation-checked (tightening an assertion made them fail) |
| Deferred on security grounds | Native Windows power/time-change events (needs `windows` crate + `unsafe` FFI — ADR-0007) and audio/toast notifications (new dependencies — ADR-0006) were **not** added; each requires its own ADR and threat review |
| Not verified | See §"Verification" in CLAUDE.md: no Windows firewall/Procmon check yet; `state.toml` permissions inherit the per-user directory's ACLs (not changed) |

### M4 (focus mode) — security steps taken

| Step | Result |
|---|---|
| **No new dependencies** (`Cargo.toml`/`Cargo.lock` unchanged), no network code, no `unsafe`, no OS calls | ✔ `git diff --stat` shows no manifest or lockfile change; `unsafe_code = forbid` still compiler-enforced. Sound/toast remain deferred (ADR-0008) |
| Threat review **before** writing code (ADR-0009) | The only new persistent surface is one more list in `state.toml` that grows for as long as the app is used. Mitigations decided up front: hard cap (1000), newest kept, derived statistics (no stored counters to forge), size-cap headroom test |
| `[focus]` config section | Six scalars, all clamped on load (`focus-config`) **and** again on every use (`FocusSettings` accessors in `focus-core`). Tests: zero, `u32::MAX`-scale, negative (type error → only `[focus]` resets), wrong type for the whole section, round trip |
| `state.toml` focus data treated as untrusted at **two** layers | `focus-config::state`: per-entry lenient parse (one bad history entry is dropped, the rest survive; a bad engine header resets only the engine), durations ≤ 180 min, cycle ≤ 12, `ended ≥ started`, `actual ≤ planned`, ≤ 1000 entries. `FocusEngine::restore` re-validates: unrepresentable instants dropped, state tag without payload → Idle, `started ≤ deadline`, remaining ≤ planned. Hostile tests: `i64::MAX`/`MIN` instants, `u64::MAX` durations, `cycle_done = 4 000 000 000`, 1500-entry history, unknown enum value, end-before-start |
| **Bug found by testing, fixed:** history cap kept the *oldest* entries | The lenient list reader examined only the first 1000 array entries, so an oversized history kept the oldest rather than the newest. Added a newest-first variant (also applied to the stopwatch history, which had the same flaw). Test: 1500 entries → newest kept |
| **Bug found in a real run, fixed:** unordered history | A seeded `state.toml` with entries out of order made "recent sessions" non-chronological, and would have made the 1000-cap drop the wrong entries. `restore` now sorts by end time *before* capping. Two tests; **mutation-checked** (removing the sort makes both fail) |
| Write-what-you-can-read invariant | Worst-case `state.toml` (every list at its cap, 19-digit numbers) is ~190 KB against the 256 KiB read cap; test asserts ≤ 80 %. Otherwise the app could write a file it then quarantines as corrupt |
| Arithmetic | Checked/saturating everywhere (`checked_add`, `saturating_*`, `Timestamp::MIN/MAX` and `u64::MAX` inputs covered by a no-panic test); day bucketing uses the civil date → UTC-midnight index, no hand-rolled calendar maths |
| Honest statistics as a safety property | `Missed` phases are never counted and reset the cycle; counters are derived from the history on demand, so nothing can be inflated by editing a stored number |
| Panics outside tests | None added (`unwrap`/`expect` remain clippy-denied; no `#[allow]` added) |
| Not verified | Windows behaviour (sleep/resume with a running phase, DST day buckets in a real zone, `state.toml` on NTFS); firewall/Procmon no-network check still outstanding |

### M5 (layout & theme engine) — security steps taken

| Step | Result |
|---|---|
| **No new dependencies** (`Cargo.toml`/`Cargo.lock` unchanged), no network code, no `unsafe`, no OS-API calls | ✔ `git diff` shows no manifest or lockfile change. Hot reload is a 2-second *poll* instead of adding the `notify` crate (ADR-0010) |
| Threat review **before** writing code (ADR-0010) | New untrusted inputs: (a) `.toml` files in a `themes/` folder, (b) `[layout]`/`[ascii]` in `config.toml`. Risks considered: reading an unintended/huge/endless file, symlink tricks, flooding the folder, id spoofing of built-ins, a theme that makes the UI unreadable (and therefore unfixable), geometry that crashes or hides the UI, theme overriding reduced motion |
| Theme folder reads | Fixed sub-directory of the absolute config dir (never a user-supplied path); names must match `[A-Za-z0-9_-]{1,64}.toml`; `symlink_metadata` so **symlinks, directories and devices are never opened**; ≤ 128 directory entries examined, ≤ 32 themes loaded (name-sorted ⇒ deterministic); each file read through a `take(16 KiB + 1)` reader, rejected if larger, must be UTF-8; the folder is never created or written. Tests: oversize, flood, odd names, symlink-to-file/`/dev/zero`/directory (unix), cap ordering |
| Theme content | `id` 1–32 of `a-z 0-9 _ -`, unique, can never replace a built-in; `name` control-character-stripped and ≤ 32 chars (ESC-sequence test); palette strict `#RRGGBB`; look values clamped (scale 0.8–1.5, width 0.5–4, density 0.6–1.6, speed 0.25–2); NaN/∞ reset; malformed optional sections fall back individually; parse-error text truncated to 120 chars in notices |
| **Readability floor** | `primary` and `accent` must contrast ≥ 3:1 with `background` (WCAG formula, unit-tested incl. 21:1/1:1 extremes) or the theme is rejected — a theme cannot hide the only UI that switches themes. Seen in a real run: an all-black theme was refused with the reason shown in Settings |
| Reduced motion is user-owned | A theme's animation speed *multiplies* the user's; user speed `0` stays `0` (test) |
| Layout geometry | Persisted as band fractions; sanitised on load and on every edit: non-finite → default, minimum size, forced inside the band, 4-decimal rounding; idempotent validation (test). Hostile inputs tested: `NaN`, `±inf`, `1e300`, negative sizes, off-band positions; a 5000-px wild drag; pure-UI frames rendered with minimum and maximum rectangles at 640×400 … 4K without panic |
| Failure modes | Broken theme edit ⇒ last valid version kept + notice (seen in a real run); missing theme ⇒ CHRONOS shown, saved choice **not** overwritten; bad `[layout]` section ⇒ only that section resets |
| Edit mode cannot lose data | Opening the layout editor changes nothing (test); the first edit freezes the current automatic layout so there is no jump; `R`/Settings reset returns to automatic |
| **Bug found by testing, fixed:** resize slid the panel | Growing a panel past the band edge clamped its width and then moved its *position* (the sanitiser's order of operations). Resize now caps the width at the band edge first; test added |
| **Pre-existing bug found by testing, fixed:** `Shift+Tab` paged forward | egui's key matching ignores an extra Shift, so the plain-`Tab` branch (checked first) consumed `Shift+Tab`. Order swapped; regression test. The new `Shift+arrow` resize had the same trap and uses the same ordering |
| Panics outside tests | None added (`unwrap`/`expect` remain clippy-denied; no `#[allow]` added — clippy's `field_reassign_with_default` in new tests was fixed in the tests instead) |
| Not verified | Windows: NTFS mtime granularity for hot reload (size is also compared, so edits that change the size are always seen), junction/reparse-point behaviour in `themes/`, `%APPDATA%` ACLs; a deliberately malicious *binary* theme was only tested through the garbage-bytes/UTF-8 cases |

### CI release workflow — security steps taken

| Step | Result |
|---|---|
| Threat review before writing | Risks: a release built from unreviewed code, a mislabelled version, a leaked write token reaching build scripts, script injection through the tag name, third-party action supply chain, accidental releases |
| Trigger limited to tags | Runs only on pushed `v*.*.*` tags — never on `pull_request`, branch pushes or manual dispatch, so PR code from forks gets no secrets/write token |
| Strict tag validation | Official SemVer 2.0 regex; must equal `Cargo.toml` version; tagged commit must be an ancestor of `main` (releases only from reviewed, merged code) |
| Least privilege | Workflow default `contents: read`; build job read-only with `persist-credentials: false`; only the separate `publish` job has `contents: write`, and it builds/checks out nothing |
| No script injection | Tag/repo names enter shell steps via `env:`, never `${{ }}` inside scripts |
| Minimal supply chain | Only first-party `actions/*` (checkout, upload/download-artifact); no third-party release actions; release created with the preinstalled `gh` CLI; builds use `--locked`; no secrets used |
| Integrity for users | `SHA256SUMS.txt` published beside the zip; font licence and `LICENSE` bundled |
| **Not done / limits** | Actions are referenced by major tag (`@v4`), **not pinned to commit SHAs** — SHAs could not be looked up in this session; pin them (and enable Dependabot for actions) as a follow-up. `cargo audit`/`cargo deny` are not run by the workflow. Artifacts are unsigned and have no build-provenance attestation. The workflow itself has **never been run**. Recommend a tag-protection ruleset on `v*` so only maintainers can create release tags |

### M7 (astronomical mode) — security steps taken

| Step | Result |
|---|---|
| Threat review before writing | The one new risk is **personal data**: a location. Also a new numeric input surface (coordinates, times) feeding trigonometric code, and a new free-text field (location name) drawn on screen |
| No acquisition path for the location | Manual entry in `config.toml` only. No network, no IP lookup, no OS geolocation API, no new dependency; default is **disabled** with 0/0 coordinates, so a fresh install holds no location. The coordinates never leave the machine (no telemetry exists) and are not logged |
| Coordinates validated, not clamped | Non-finite (`NaN`/`inf`) or out-of-range (`|lat| > 90`, `|lon| > 180`) ⇒ location reset to default **and disabled**, with a correction notice; wrongly typed values ⇒ the `[location]` section falls back to defaults. Tests: four hostile TOML bodies + wrong type. `focus_astro::Location::new` re-validates, so the maths can never see an invalid position even if a caller skips the config layer |
| Time inputs hardened | Every `focus-astro` entry point rejects non-finite times and `|t| > 1e11 s` (`None`, no panic); the sun-event scan refuses windows ≤ 0 or > 27 h, which bounds work to ≈ 1.6 k altitude evaluations (≈ 0.1 ms) — no input can make it loop long. Tests cover NaN, ±inf, ±1e12, empty and oversized windows, pre-1970 times |
| Bounded allocation | ASCII moon grid capped at 80×80 whatever the caller passes (test with 100 000 × 100 000 and `NaN`); the altitude curve is a fixed 97 points |
| Name sanitised | Location name goes through `clean_text` (control characters removed, ≤ 32 chars) like all on-screen strings; test with an ANSI escape and a 500-char name |
| Compute only when needed | Sun/moon maths runs only while the SKY page is visible and `location.enabled`; nothing runs in the Ambient/idle path |
| `unsafe` / dependencies / OS calls | None added. `focus-astro` has **zero** dependencies; `Cargo.lock` gains only the in-repo crate. No OS API outside `focus-platform` |
| Rendering robustness | Pure-UI frames rendered for the SKY page at 320×240 … 4K with: no location, location enabled but unavailable, mid-latitude, midnight-sun and south-pole reports — no panic |
| Not verified | `cargo audit` / `cargo deny` were **not re-run** (tools not installed in this container); the dependency set is unchanged in substance. Windows and real GPU unverified |

### M8 (STARS page, optional online layer) — security steps taken

| Step | Result |
|---|---|
| Threat review before writing | New surfaces: (1) a 0.9 MB embedded binary decoded at start-up, (2) numeric camera/time/search inputs, (3) an **optional network client**, (4) third-party data licences |
| Embedded catalogue decoder | `FCOS` container with per-section CRC-32, every length/count bounds-checked **before** allocation, section and total size caps; truncation, bit-flips and hostile counts return `DataError`, never panic (tests). Data is `include_bytes!`, built by a stdlib-only script from SHA-256-pinned sources |
| `unsafe` | None. `vsop87` pulled with `default-features = false` to drop its AVX `unsafe` path; no `bytemuck`. GPU uniform bytes are written with safe `to_ne_bytes` and size-checked via naga |
| Numeric hardening | Cameras clamp zoom (1e-10…1e10 pc), pitch and field of view; non-finite inputs are replaced, not propagated (`star_mag_limit` NaN test). Time travel is limited to ±3 000 years; Kepler `Elements::new` refuses non-finite, hyperbolic or out-of-range orbits; search text is capped and control characters are stripped |
| Network is opt-in twice | Cargo feature `online` (default **off**; default build verified to link no ureq/rustls/ring/serde_json via `cargo tree`) **and** `[stars.online] enabled = false` by default. No telemetry, no accounts, no tokens |
| `focus-online::policy` | One exact allow-listed host (`ssd-api.jpl.nasa.gov`), HTTPS only, no userinfo/port/fragment/whitespace/non-ASCII/backslash; **zero redirects**; 15 s timeout; 2 MiB body cap; ≤ 2 000 rows examined, ≤ 64 kept; fixed generic User-Agent; request carries no location or config. Tests: 16 hostile URLs refused, hostile JSON (deep nesting, NaN, 1e999, wrong shapes), row/name caps |
| Cache | `online-cache.toml` via the generic `TomlStore` (atomic write, 256 KiB cap, quarantine); records are re-validated on every load (cache = untrusted input); stale after 7 days or if dated in the future |
| Never blocks the UI | One worker thread; results through a channel; failures only logged |
| Dependency audit | `cargo audit`: 379 crates, no findings. `cargo deny check` (default and `--all-features`): advisories, bans, licences, sources ok. `deny.toml` gained **`CDLA-Permissive-2.0`** (webpki-roots CA data) — only reachable through the optional feature |
| Provenance honesty | Every object carries a provenance (Catalogue / Computed / Approximate / Schematic / Procedural / Online) shown on its info card; a test fails if a hand-entered or procedural object claims `Catalogue`/`Computed` |
| Licences | HYG v4.1 is CC BY-SA 4.0 (share-alike on the derived data file), d3-celestial BSD-3; notice in `assets/cosmos/NOTICE.md`. Flagged to the owner |
| Not verified | **The online layer has never run against the real JPL server** (host unreachable from the build sandbox; the query URL/response shape come from the public API documentation). Windows, real GPU, high-DPI untested |

### 2026-12-10 — Release preparation for v1.0.0

| Step | Detail |
|---|---|
| Change | Only `[workspace.package] version` `0.1.0 → 1.0.0` (+ the ten workspace entries in `Cargo.lock`); no code, dependency or feature change |
| Checks run (Linux) | `cargo fmt --check`, `clippy --all-targets --locked -D warnings`, `cargo test --workspace --locked` (424 pass), `cargo audit` (379 crates, no findings), `cargo deny check` (advisories/bans/licenses/sources ok) |
| Release path | Tag `v1.0.0` on `main` triggers `release.yml`; build job is read-only, only the separate publish job has write permission. Executable is unsigned; SHA-256 sums published |
| Not verified | Windows MSVC build, GPU, and the workflow itself (first real run) |

## 7. Reporting

Private project: report issues directly to the maintainer. If published, add a `SECURITY` contact here.
