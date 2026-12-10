# ADR-0005: Keep chrono/chrono-tz for now, contained inside `focus-core`

* **Status:** Accepted (review no later than milestone M3)
* **Date:** 2026-12-10
* **Deciders:** project bootstrap (lead architect); **requires user confirmation** — see Consequences

## Context

The project brief mandates `chrono` and `chrono-tz`. During the bootstrap security run, `cargo audit` reported
**RUSTSEC-2026-0543** (`chrono` unmaintained) and **RUSTSEC-2026-0555** (`chrono-tz` unmaintained), both dated
2026-09-14 and both *informational* (no known vulnerability, no patched version exists). The advisories recommend
`jiff` or `time`.

Why it matters for *this* app: `chrono-tz` embeds the IANA tz database at build time. If the crate is no longer
updated, future DST/zone rule changes will not reach users until we switch or vendor the data. Correct DST is a core
product requirement.

## Decision

1. Keep `chrono` 0.4 / `chrono-tz` 0.10 for Milestone 1 (they work, are widely deployed, and are mandated by the brief).
2. **Contain them.** Only `focus-core` depends on them. `focus-ui`, `focus-renderer`, `focus-config`, `focus-platform`
   and `app` do not, and consume plain values (`ClockSnapshot::{time_parts, date_parts, utc_time_parts}`, `Progress`).
   This is enforced by the crates' `Cargo.toml` files and listed in CLAUDE.md.
3. Record the two advisories as *explicit, dated ignores* in `deny.toml` (so any **new** advisory still fails the check).
4. Re-evaluate before M3 (world clock makes tz data central). Preferred candidate: `jiff` (actively maintained,
   built-in tz support, can use the OS tz database on Windows via bundled `jiff-tzdb`).

## Alternatives

* **Switch to `jiff` now.** Cleanest long-term, but overrides an explicit product/tech decision and the user has not
  approved it; also postpones the visual milestone. Rejected *for now*.
* **Switch to `time` + `tzdb`/`time-tz`.** Smaller tz ecosystem; not clearly better than jiff.
* **Vendor/regenerate tz data ourselves.** Adds a build step and supply-chain surface; unnecessary yet.

## Consequences

* (+) No behaviour change, no wasted work; migration cost bounded to one crate (`focus-core`, ~600 lines + tests).
* (+) Deterministic DST tests already exist and will validate a future swap.
* (−) The project carries an "unmaintained" advisory until migration. Tracked in docs/SECURITY.md and the roadmap.
* **Action for the project owner:** confirm whether to keep chrono through M2 or schedule the `jiff` migration earlier.
