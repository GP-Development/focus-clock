# ADR-0012: Astronomical mode — `focus-astro`, manual location, SKY page

* **Status:** Accepted — implemented in Milestone 7 (🟡 verified on Linux/llvmpipe only).
* **Date:** 2026-12-10
* **Deciders:** lead architect (implemented); project owner (milestone scope in `DEVELOPMENT_ROADMAP.md`: sun/moon, sunrise/sunset,
  lunar phase, **manual location only — never network or geolocation**)

## Context

M7 needs astronomy (where the sun is, when it rises/sets, moon phase) and a location. A location is personal data and
the project's non-goals forbid network, telemetry and accounts (CLAUDE.md §A/§B). Constraints: no `unsafe`, no new
external dependency, animation/time injectable and testable, `focus-ui` must not know about jiff (ADR-0005).

## Decision

1. **New crate `focus-astro`** — pure `f64` maths on Unix seconds, **zero dependencies**. Sun position (NOAA/Meeus
   low-precision series), horizon crossings by 60 s scan + bisection (so polar day/night falls out naturally instead of
   being a special case of a closed-form equation that has no solution), solar noon by golden-section search, moon phase
   from Meeus ch. 48 elongation. `Location::new` is the only way to build a position and rejects non-finite or
   out-of-range coordinates; every time input is range-checked (`None`, never a panic).
2. **Location is manual only.** `[location]` in `config.toml`: `enabled` (default **false**), `name`, `latitude`,
   `longitude`. No lookup, no OS geolocation API, no IP guess — the app has no code path that could. Invalid
   coordinates are **not clamped**: the location is reset and disabled with a notice, because a silently shifted place
   yields plausible but wrong sunrise times. The name is sanitised like every other on-screen string.
3. **`focus-core::sky`** turns astronomy into display data: it takes the local day's *real* start/end from
   `ClockSnapshot::day` (so 23 h/25 h DST days are correct), formats event times in the display zone, builds a
   97-point altitude curve and a "next event" countdown. It re-exports the astro types so `focus-ui` depends on neither
   `focus-astro` nor jiff.
4. **`focus-ascii::moon_disc`** — phase-correct ASCII moon (pure, size-capped at 80×80 cells).
5. **SKY page** (`Page::Sky`, last tab): altitude curve for the local day with horizon, sunrise/sunset ticks and a "now"
   marker; state (day/twilight/night/midnight sun/polar night), next event countdown, altitude/azimuth, sunrise/sunset,
   civil dawn/dusk, solar noon, day length, moon phase. Computed **only while the page is visible** and a location is
   enabled. Without a location the page says so and explains that entry is manual.
6. **Editing** the location is by `config.toml` only (same as `[world]`/`[timers]`/`[focus]`); an in-app editor is a
   follow-up.

## Alternatives considered

* **Closed-form sunrise equation (hour-angle)** — fails for polar latitudes and needs iteration for accuracy anyway.
  The scan is ~1.6 k cheap evaluations, run only on the SKY page.
* **An astronomy crate (e.g. `sunrise`, `astro`)** — a new dependency for ~300 lines of well-known maths; rejected under
  the "justify every dependency" rule.
* **OS location services / IP geolocation** — directly contradicts the privacy and no-network constraints. Rejected.
* **Clamping bad coordinates** (the convention for other numeric settings) — rejected for the reason in 2.

## Consequences

* (+) No new external dependency (`Cargo.lock` gains only the in-repo crate), no `unsafe`, no I/O surface beyond the
  existing `config.toml` load.
* (+) Fully deterministic and unit-tested against published sunrise/sunset times and five known lunations.
* (−) Accuracy is that of low-precision series: sun altitude ≈ 0.01°, sunrise/sunset within about a minute at mid
  latitudes and worse near the poles; no atmospheric-condition modelling (standard −0.833° refraction); UT is treated as TT
  (≈ 1 min). Moon age/phase matches known lunations within ~0.03 day; **moon position (rise/set, azimuth) is not
  implemented**.
* (−) The world-clock day/night strip still uses local hour (06–18): world entries are IANA zones without coordinates,
  so sun altitude per row is not possible without inventing coordinates. Deferred.
* (−) Not verified on Windows or a real GPU.
