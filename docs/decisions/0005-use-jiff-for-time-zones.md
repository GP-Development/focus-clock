# ADR-0005: Use `jiff` (not `chrono`/`chrono-tz`) for time zones and calendar maths

* **Status:** Accepted — implemented 2026-12-10. Supersedes the Milestone-1 interim decision "keep chrono/chrono-tz,
  contained in `focus-core`" (recorded under *History* below).
* **Deciders:** project owner (requested the switch), lead architect (implemented it)

## Context

The original brief named `chrono` and `chrono-tz`. The bootstrap security run (`cargo audit`) reported
**RUSTSEC-2026-0543** (`chrono` unmaintained) and **RUSTSEC-2026-0555** (`chrono-tz` unmaintained) — informational,
no vulnerability, but also no future fixes. For a clock, tz-rule updates (governments change DST rules) are core
correctness, so an unmaintained tz stack is a real long-term risk. The advisories recommended `jiff` or `time`.

The interim decision (keep chrono, contain it in `focus-core`) paid off: the migration touched **one crate**
(`focus-core`, four files) plus manifests. No UI, renderer, config or app code changed.

## Decision

Use **`jiff` 1.1** in `focus-core` only, configured as:

```toml
jiff = { version = "1.1", default-features = false, features = ["std", "tz-system", "tzdb-bundle-always"] }
```

* `tzdb-bundle-always` embeds the IANA database (`jiff-tzdb`, ≈ 207 KB of TZif data) in the executable. Behaviour is
  identical on every machine and in CI; the app never reads host zoneinfo files for named zones, and Windows (which has
  no system tz database) needs nothing extra.
* `tz-system` resolves the OS zone: `TZ`/`/etc/localtime` on Unix; on Windows `GetDynamicTimeZoneInformation`, mapped to an
  IANA name with jiff's bundled CLDR table. jiff caches the result for 5 minutes, so a zone change made while the app
  runs shows up within 5 minutes.
* Default features (`tzdb-zoneinfo`, `tzdb-concatenated`, `tz-fat`, …) are **off** — fewer code paths that touch the file system.
* Containment is unchanged: only `focus-core` depends on jiff; `ClockSnapshot` exposes `time_parts()/date_parts()/…`.

### Type mapping
| Before (chrono) | After (jiff) |
|---|---|
| `DateTime<Utc>` | `Timestamp` |
| `DateTime<FixedOffset>` | `ZonedDateTime` (carries its zone; display uses `civil::Time` / `civil::Date`) |
| `chrono_tz::Tz` (`Copy`) | `tz::TimeZone` (`Clone`); `ClockZone` is therefore `Clone`, not `Copy` |
| `Local` | `TimeZone::system()` |
| 15-minute-step search for first valid time of a date | `Date::to_zoned_datetime()` (start of day, gap/overlap rules built in) |

## Behaviour changes (all deliberate, all tested)

1. **DST flag now comes from the tz database**, not from a January/July offset heuristic. Ireland ("negative DST")
   was previously reported inverted; it is now correct (`ireland_is_not_reported_inverted`).
2. **`ClockZone::iana(name) -> Option<ClockZone>`** — unknown or hostile names (`""`, `../../etc/passwd`) return `None`; nothing
   is guessed (`unknown_zone_names_are_rejected_not_guessed`).
3. **No panic on a wild OS clock.** `Timestamp::now()` panics outside years ±9999; `SystemTimeSource` instead saturates to
   the nearest representable instant. Likewise arithmetic overflow in `ManualTimeSource` leaves the wall clock unchanged.
4. **Pre-1970 instants** use `rem_euclid` for second/minute boundaries (jiff's sub-second part is negative there).
5. `ClockEngine::zone()` returns `&ClockZone`.
6. Tests: 28 → 36 in `focus-core` (new: skipped calendar day (Samoa 2011-12-30), extreme instants, pre-1970, Ireland,
   unknown zone names, clock saturation).

## Security & supply-chain assessment (performed 2026-12-10)

* New direct dependency: `jiff` (Unlicense OR MIT, BurntSushi). Transitive additions: `jiff-core`, `jiff-tzdb`
  (data only), `windows-link` (Microsoft, MIT/Apache-2.0; link shim used by the Windows zone lookup),
  `portable-atomic(-util)`. `jiff-static` and `syn 3` appear in the graph as **compile-time proc-macro only**.
* **`unsafe`**: our own crates still forbid it (compiler-enforced). The dependency does contain `unsafe`
  (≈ 80 occurrences in jiff; the notable one is the single Windows FFI call `GetDynamicTimeZoneInformation`).
  chrono also contained `unsafe`; this is not a regression, but it is stated here so it is not a surprise.
* `cargo audit`: **0 vulnerabilities, 0 warnings** (was 2 unmaintained warnings). `cargo deny check`: advisories, bans,
  licenses, sources all ok, **with no advisory ignores** (the two chrono ignores were removed from `deny.toml`).
* No network capability added. The only new OS interaction is reading the zone name (`TZ`, `/etc/localtime`, or the
  Windows API), all read-only.
* **Tz-data freshness is now our responsibility to notice.** Rule changes ship in new `jiff-tzdb` releases. Before each
  release run `cargo update -p jiff-tzdb`, rebuild, run the tests. `cargo audit` will *not* warn about stale tz data.
* Binary size: release build 15.80 MB → 14.23 MB (−1.57 MB, −9.9 %, Linux build).

## Alternatives considered

* **Keep chrono/chrono-tz** — rejected now: unmaintained tz stack for a clock.
* **`time` + a tz crate** — smaller tz ecosystem, not clearly better than jiff.
* **jiff with the host tz database** (`tzdb-zoneinfo`) — rejected: Windows has none, and host data differs per machine.
* **Vendoring our own tz data** — extra build step and supply-chain surface for no benefit over `jiff-tzdb`.

## Known follow-ups

* ~~The *label* for `ClockZone::System` came from `iana-time-zone` while the *offset* came from jiff, so they could
  disagree (label `Etc/UTC` with offset `UTC+13:00` under `TZ=Pacific/Auckland`).~~ **Done 2026-12-10:** the label is now
  `TimeZone::system().iana_name()` from the same `TimeZone` value as the offset, validated for display, falling back to
  `LOCAL`. `iana-time-zone` and the engine's `set_system_zone_name` setter and the app's 30 s re-poll were removed
  (jiff already refreshes the system zone itself).
* Not verified on Windows: the `GetDynamicTimeZoneInformation` path (compiled for `x86_64-pc-windows-gnu`, never run).

## History

* 2026-12-10 (M1): *Keep chrono/chrono-tz, contained in `focus-core`*, awaiting owner confirmation, review by M3.
* 2026-12-10: owner asked to switch to jiff → this decision.
* 2026-12-10: follow-up done — zone label from jiff, `iana-time-zone` removed.
