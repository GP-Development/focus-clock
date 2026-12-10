# ADR-0006: Deadline-based timers, monotonic stopwatch, and `state.toml` via a generic `TomlStore`

* **Status:** Accepted — implemented in Milestone 2.
* **Date:** 2026-12-10
* **Deciders:** lead architect (implemented), project owner (milestone scope)

## Context

M2 adds countdown timers and a stopwatch that must (a) stay accurate regardless of frame rate, (b) survive an
application restart, (c) behave sensibly when the user changes the system clock, and (d) be testable without waiting.
It also introduces the first *runtime state* that is not a preference, and the first persisted data whose content
is partly derived from user typing (timer names) — so it enlarges the untrusted-input surface.

## Decision

1. **Timers are deadline-based.** A running timer stores an absolute UTC deadline; the remaining time is always
   `deadline - now` (never decremented per frame). All state-machine functions take `now` explicitly and live in
   `focus-core::timer`; tests drive them with `ManualTimeSource`. Commands (`TimerCommand`) are the vocabulary
   between UI and engine; the UI never mutates timers directly.
2. **The stopwatch uses the monotonic clock** (`accumulated + (mono_now - since)`), so wall-clock changes can never
   alter a measurement. It records laps (≤ 200) and a bounded session history (≤ 50).
3. **Restart recovery.** Persisted state stores deadlines. On load, a running timer whose deadline has passed becomes
   *Elapsed, missed* and raises one alert (repeating timers skip the missed cycles rather than replaying them). A
   stopwatch that was running continues, advanced by the wall-clock time since it was saved (clamped to 0..=99:59:59).
4. **`state.toml` is a separate file** from `config.toml` (corruption of one must not cost the other), handled by a
   generalised `TomlStore<D: Document>`; `ConfigStore` is now `TomlStore<AppConfig>`. Same guarantees for both:
   absolute directory only, fixed file names, size cap, quarantine to `<file>.corrupt`, atomic temp-file + rename.
5. **Two independent validation layers.** `focus-config` parses `state.toml` leniently *per entry* (one bad timer is
   dropped, the rest survive), sanitises names, clamps numbers and caps list lengths. `focus-core` re-validates
   everything again in `TimerSet::restore` / `Stopwatch::restore`. `focus-config` cannot depend on `focus-core`
   (architecture rule), so the on-disk types are plain primitives and `app/src/persist.rs` maps between them; that
   glue is tested by round-tripping real TOML text.
6. **Completion notification is visual** (a pulsing banner on every page until dismissed, plus the row state). **No
   audio and no OS toast in M2**: both need either a new dependency or `unsafe` Win32 calls, which deserve their own
   ADR and threat review (see Consequences).
7. **No new dependencies.** (`jiff` is already in `focus-core`; `serde`/`toml` already in `focus-config`.)
8. `focus_core::Timestamp` re-exports `jiff::Timestamp` so `app` can name the instant type without a jiff dependency
   (ADR-0005 stays intact: only `focus-core` depends on jiff).

## Bounds (security-relevant; all enforced and tested)

| Item | Bound |
|---|---|
| Timers | ≤ 16; duration 1 s ..= 99:59:59; name ≤ 32 chars, control characters removed; repeat count ≤ 99 |
| Stopwatch | elapsed ≤ 99:59:59.99; laps ≤ 200; history ≤ 50 |
| `state.toml` | ≤ 256 KiB read; ≤ 1000 array entries examined; ids unique; out-of-range instants discarded |
| Typed duration | ≤ 32 ASCII bytes, checked arithmetic, accepted shapes only (`25:00`, `1:30:00`, `90s`, `1h30m`, bare minutes) |

## Alternatives

* *Per-frame decrement:* drifts with frame rate and stalls. Rejected.
* *Store timers inside `config.toml`:* one corrupt/edited preference file would lose timers (and vice versa). Rejected.
* *Copy-paste a second store:* the roadmap and DATA_MODEL said to generalise at the second file type; done.
* *Persist the stopwatch's monotonic origin:* meaningless across processes. Rejected in favour of elapsed + saved wall time.
* *Add `rodio`/`cpal` for sound now:* large transitive surface for a cosmetic feature; deferred.

## Consequences

* (+) Timers are exact to the millisecond independent of rendering; restarts are safe; tests need no sleeping.
* (+) A hostile or corrupt `state.toml` cannot crash the app or exhaust memory.
* (−) A timer that expires while the machine sleeps fires on resume (see ADR-0007).
* (−) Audio and toast notifications remain **[PLAN]**; the alert is visual only.
* (−) The stopwatch does not count time the PC spends asleep (the monotonic clock pauses on Windows/Linux). If
  "wall elapsed" is wanted later it needs a separate mode.
