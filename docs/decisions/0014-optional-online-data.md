# ADR-0014: Optional online data (disabled by default, compile-time opt-in)

* **Status:** Accepted — implemented in Milestone 8 (🟡 parser/policy/cache unit-tested; **never run against the live server**).
* **Date:** 2026-12-10
* **Deciders:** project owner ("offline plus optional unauthenticated fetch, disabled by default"); lead architect.

## Context

CLAUDE.md §A lists *network* as a non-goal that needs an ADR. The owner accepts unauthenticated API pulls for extra celestial data
as long as they are off by default. The two sources worth having: authoritative orbital elements for small bodies (replacing the
hand-entered ones). *(The NASA Exoplanet Archive host-star list was considered and dropped from M8: placing hosts needs a
new point layer; it is additive later.)*

## Decision

1. **Two independent switches, both off by default.**
   * Cargo feature **`online`** on the `focus-clock` app (default features: none). Without it **no networking code and no HTTP
     dependency is compiled into the binary** — the default release has the same network surface as before M8 (none).
   * Runtime `[stars.online] enabled = false` in `config.toml`. Only when both are on does anything leave the machine.
2. **Separate crate `focus-online`** — the only crate that may touch the network. `focus-cosmos` stays pure; it only *validates and
   consumes* parsed records (`Elements::new` refuses non-finite/hyperbolic/out-of-range input).
3. **Unauthenticated, read-only, exact hosts only.** A compile-time allow-list of one HTTPS host (`ssd-api.jpl.nasa.gov`); other hosts, `http://`, userinfo, custom ports, fragments,
   and **all redirects** are refused (`max_redirects(0)`). No cookies, no credentials, no API tokens — if a source ever needs one, it is out of scope (owner: "last resort").
4. **Bounded.** 15 s total timeout, ≤ 2 MiB response, ≤ 2 000 records, field-length caps, strict number parsing.
   Failure of any kind ⇒ the offline data stays; nothing is half-applied.
5. **Privacy.** Requests contain only the fixed query for the dataset — no location, no config, no identifiers; the `User-Agent`
   is a fixed generic string. Nothing about the user is sent.
6. **Cached locally** in `<config dir>/online-cache.toml` (size-capped, schema-validated, atomic write via the existing `TomlStore`,
   quarantined on corruption). Refreshed at most once per 7 days (the setting is read at start-up); the cache is re-validated every time it is loaded — it is
   untrusted input like any other file.
7. **Never blocks the UI.** One worker thread, one request at a time, result passed back over a channel.

## Alternatives considered

* **Always-compiled, config-only gating** — a single mis-set flag would enable network I/O in every build; rejected for a clock.
* **A hand-rolled HTTP client over `std::net`** — no TLS; rejected. A TLS stack is the sort of code to reuse, not write.
* **Fetching on every start** — rate-unfriendly and a privacy leak by timing; rejected (7-day cache).

## Consequences

* (+) Default build is provably offline (`cargo tree -p focus-clock` has no HTTP/TLS crate).
* (+) Bad/hostile server data cannot reach the solver or the UI unvalidated.
* (−) `ureq` + a TLS stack are added **only under the feature**; audited separately (`cargo audit`/`deny` run with and without the feature; `deny.toml` gained `CDLA-Permissive-2.0` for `webpki-roots`).
* (−) Not exercised against the live archives from the build sandbox (hosts are not reachable there). The parsers are tested on
  format samples written from the published API documentation; the first real run is an owner checklist item (TESTING.md §6).
