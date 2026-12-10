# ADR-0002: Time model — wall clock vs monotonic, injectable `TimeSource`

* **Status:** Accepted
* **Date:** 2026-12-10
* **Deciders:** project bootstrap (lead architect)

## Context

A clock app must be right across DST transitions, manual clock changes and sleep/resume, and its logic must be
testable without depending on the real date. Frame counts and frame deltas are unreliable (vsync, throttling, hidden windows).

## Decision

* All time-dependent logic receives time through the `focus_core::TimeSource` trait: `now_utc()` (wall clock, may jump)
  and `monotonic()` (never goes backwards, not affected by clock changes).
* Production uses `SystemTimeSource`; tests use `ManualTimeSource` that can be set/advanced deterministically.
* Display values (digits, date, day/year progress) derive from **wall-clock UTC** converted through a `ClockZone`
  (system-local via `jiff::tz::TimeZone::system()`, or an IANA zone via the bundled tz database; originally chrono, see ADR-0005).
* Day/year progress is `elapsed / length` where both are measured in **real elapsed time between local midnights**
  (so a DST day is 23 h or 25 h long, and the bar still goes 0 → 100 %).
* Elapsed durations (stopwatch) use `monotonic()`; countdown timers store an absolute **deadline** (UTC instant +
  monotonic anchor) and recompute remaining time on every read — never decrementing a counter per frame.
* Frames/FPS never feed timekeeping.

## Alternatives

1. Call the system clock directly everywhere — untestable, rejected.
2. Use `std::time::SystemTime` and handle zones manually — reinvents a tz library.
3. A global mockable clock (static) — hidden state, parallel-test hazards; dependency injection chosen instead.

## Consequences

* (+) Deterministic tests for DST (e.g. America/New_York 2026-03-08 = 23 h, 2026-11-01 = 25 h).
* (+) Sleep/resume and clock-change handling can be added by comparing wall delta to monotonic delta ("discontinuity").
* (−) Slight indirection (`Arc<dyn TimeSource>`), accepted.
* Follow-up: resume/clock-jump detection (roadmap M3) builds on this trait.
