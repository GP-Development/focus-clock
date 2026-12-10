# ADR-0007: Detecting wall-clock jumps and resume-from-sleep portably; native power events deferred

* **Status:** Accepted — implemented in Milestone 3 (portable part). Native Windows events: **not implemented**.
* **Date:** 2026-12-10
* **Deciders:** lead architect

## Context

The wall clock can jump (NTP step, manual change, resume from sleep). Anything that mixes "an absolute moment" (timer
deadlines) with "elapsed time" (stopwatch) needs a policy. The roadmap suggested Windows power/time-change events in
`focus-platform` using the `windows` crate.

## Decision

1. **Detect jumps portably in `focus-core::watch::ClockWatch`.** Each frame it compares how far the wall clock moved
   against how far the monotonic clock moved; a difference above 2 s is a `ClockJump { Forward | Backward, magnitude }`.
   No OS API is involved, so it works (and is unit-tested) on every platform. Because the monotonic clock does not
   advance during sleep on Windows and Linux, resume-from-sleep appears as a *forward* jump of the sleep length.
2. **Timer policy** (`TimerSet::on_clock_jump`):
   * *Backward* jump: running deadlines move later by the same amount, so the remaining time is preserved (otherwise
     setting the clock back would silently give the user extra time).
   * *Forward* jump: deadlines stay absolute. A timer is an alarm for a real moment, so one that is now overdue fires
     on the next tick and is marked **missed**.
3. **Stopwatch** ignores wall-clock changes entirely (monotonic).
4. The shell shows a transient message ("CLOCK JUMPED FORWARD 00:30:00 (SLEEP OR TIME CHANGE)") and logs a warning.
5. **Native power/time-change notifications are deferred.** They need the `windows` crate, and its Win32 calls are
   `unsafe`, which the workspace forbids (only `focus-platform` may relax this, with an ADR, `// SAFETY:` comments and a
   threat review). They cannot be tested on the Linux development machine. The portable detector already covers the
   user-visible behaviour; native events would only add (a) telling a clock *edit* apart from *sleep* and (b) earlier
   notification. Revisit when Windows hardware testing is available.

## Alternatives

* *Monotonic wins for timers always* (the original DATA_MODEL sketch): a timer set for 30 min would not fire if the PC
  slept for an hour — surprising for an alarm. Rejected for forward jumps; kept for backward jumps.
* *Wall clock always:* setting the clock back would extend timers. Rejected.
* *`windows` crate now:* unsafe FFI that cannot be verified here. Deferred.

## Consequences

* (+) Deterministic, fully tested policy; no new dependency; no `unsafe`.
* (−) A forward *clock edit* and a *sleep* are indistinguishable, so both fire overdue timers as "missed".
* (−) The 2 s threshold means jumps smaller than that are not reported (and do not matter at second resolution).
* Follow-up: Windows manual test of sleep/resume with a running timer (TESTING.md §6).
