# ADR-0009: Focus mode — a pure Pomodoro state machine with a derived-statistics history

* **Status:** Accepted — implemented in Milestone 4.
* **Date:** 2026-12-10
* **Deciders:** lead architect (implemented), project owner (milestone scope: "Pomodoro state machine, daily goals,
  history, derived statistics, distraction-free presentation mode" — `DEVELOPMENT_ROADMAP.md`)

## Context

M4 adds a focus/break cycle with a daily goal, a persistent history and statistics. It must (a) stay exact regardless
of frame rate, (b) survive a restart and clock changes the same way timers do (ADR-0006/0007), (c) never overstate
what the user achieved, and (d) enlarge the untrusted-input surface as little as possible: it adds the first
*unbounded-in-principle* persisted list (a history that grows for as long as the app is used).

## Decision

1. **`focus-core::focus::FocusEngine`** is a pure state machine: `Idle`, `Active { phase, planned, started, run }`
   (`run` = `Running { deadline }` | `Paused { remaining }`) and `Waiting { next }` (a phase ended; the next one awaits
   the user). Every transition takes `now` explicitly; the engine never reads a clock. Commands: `Toggle`
   (start/pause/resume/begin-next), `Skip`, `Stop`, `ClearHistory`. `tick(now, settings)` ends an expired phase.
2. **Deadline-based, like timers.** The time left is `deadline − now`. With *auto-advance* the next phase is anchored at
   the previous **deadline**, not at `now`, so chained phases never accumulate drift.
3. **Settings are passed per call, not stored in the engine.** A config change therefore applies from the next phase;
   it never rewrites a running one. Every setting is clamped on use (focus 1–180 min, short break 1–60, long break
   1–120, 2–12 sessions per cycle, goal 0–24), independently of the clamping `focus-config` already did.
4. **Honest outcomes.** A phase ends as `Completed` (deadline reached while the app was watching), `Skipped`,
   `Stopped` (both record the time that really ran) or **`Missed`** — noticed more than 5 s after its deadline, which
   means the app was closed or the PC slept (same 5 s grace as timers). `Missed` is recorded but **never counted**, and
   it resets the cycle counter (a stale "3 of 4" must not carry into tomorrow). Only `Completed` *focus* phases count
   toward the goal, streak and totals; focus *time* additionally includes the partial time of skipped/stopped sessions.
   A skipped focus session earns no cycle credit. Entries with < 1 s of actual time are not recorded.
5. **Clock changes follow ADR-0007**: a backward jump shifts the running deadline (and start) later by the same amount;
   a forward jump leaves the deadline absolute, so an overdue phase becomes `Missed`.
6. **Statistics are derived, never stored.** `FocusEngine::stats(now, zone, settings)` recomputes today's sessions/time,
   the 7-day chart, the streak and totals from the history on demand (≤ 1000 entries; only while the page is visible).
   Days are **local calendar days in the display zone** (DST-safe: a day index from the civil date, not 24-hour
   buckets). *Streak* = consecutive local days, ending today — or yesterday while today is still empty — with at least
   one completed focus session.
7. **History lives in `state.toml`** (`[focus]` + `[[focus.history]]`, ADR-0006 store): ≤ 1000 entries, newest kept.
   On restore the history is **sorted by end time before the cap is applied**, so a hand-edited/merged file cannot
   make "newest" mean "last in the file". Worst-case file size (every list at its cap, 19-digit numbers) is ~190 KB; a
   test asserts it stays ≤ 80 % of the 256 KiB read cap, because an app that writes a file it then refuses to read
   would quarantine the user's own state.
8. **Restart:** a `Running` phase whose deadline passed while closed becomes `Missed` (back to idle, flash message);
   one still in the future keeps counting down; `Paused` and `Waiting` are restored as they were.
9. **Manual advance is the default** (`auto_advance = false`): a finished phase shows a pulsing alert and waits for the
   user (Space/Enter/click) — a break should not start silently while someone is away.
10. **Distraction-free ("zen") view** is UI-only state (never persisted): on the Focus page `Z` hides the status bar,
    side columns and key hints and shows only phase, countdown, progress and cycle dots. `Esc`, `Z`, or `Tab` leave it.
    A finished phase is still announced (headline + pulse), so zen cannot hide an alert.
11. **No new dependencies, no `unsafe`, no OS calls, no sound/toast** (still deferred by ADR-0008). The completion
    cue is visual: a banner on every page except the Focus page (where the page itself is the cue), and a ticker entry on
    the clock page.

## Bounds (security-relevant; enforced and tested)

| Item | Bound |
|---|---|
| History | ≤ 1000 entries (core and config layers), sorted by end time, newest kept; each entry's instants must be representable, `ended ≥ started`, `planned ≤ 180 min`, `actual ≤ planned` |
| Engine state on disk | planned ≤ 180 min; remaining ≤ planned; cycle counter ≤ 12; a state tag without its payload degrades to Idle |
| `[focus]` config | minutes/cycles/goal clamped (see CONFIGURATION.md); wrong types reset only the `[focus]` section |
| `state.toml` | unchanged 256 KiB read cap; worst-case write ≈ 190 KB (tested); newest 1000 history entries examined |

## Alternatives

* *Build phases on `TimerSet`:* timers have repeat/acknowledge semantics and no concept of cycles, outcomes or history.
  Reused instead: the deadline convention, the 5 s missed grace, the `add`/`until` helpers, `ClockJump` handling,
  `TomlStore` and the two-layer validation pattern.
* *Store counters (`sessions_today`, `streak`):* can drift, break at midnight/zone changes and be forged by editing the
  file. Rejected; derive from the history.
* *Aggregate per-day rows instead of a history:* loses the "recent sessions" view and the ability to change what
  counts later. Rejected for now; the 1000-entry cap bounds growth.
* *Count `Missed` phases as completed:* flatters the numbers when the user was away. Rejected.
* *Auto-advance by default:* rejected (see 9); it is one config key away.

## Consequences

* (+) Exact, restart-safe, clock-change-safe phases; statistics that cannot overstate; no new attack surface beyond
  one more bounded list in an already-validated file.
* (+) All logic is table-/time-driven in `focus-core` and tested without sleeping.
* (−) A focus session that finishes while the PC sleeps is `Missed` (not counted), even if the user worked
  until the lid closed; the same trade-off as timers (ADR-0007) until native power events exist.
* (−) Focus settings are edited in `config.toml` only (no in-app editor yet).
* (−) Completion is visual only; no sound/toast.
