# ADR-0008: Timer-completion notifications and native Windows power events

* **Status:** Accepted (owner chose A and deferral of D on 2026-12-10) — **decision only; not yet implemented**.
* **Date:** 2026-12-10
* **Deciders:** owner (decision), lead architect (proposal)

## Context

ADR-0006 and ADR-0007 deferred two things because each needs either a new dependency or `unsafe`:

1. **Completion notification.** Timer completion is visual only (pulsing banner). If the window is minimised, on another
   monitor or behind other windows, the user may miss it.
2. **Native power / time-change events.** Sleep/resume and clock changes are currently inferred portably by `ClockWatch`
   (wall-vs-monotonic drift > 2 s). Native events (`WM_POWERBROADCAST`, `WM_TIMECHANGE`,
   `PowerRegisterSuspendResumeNotification`) would be exact rather than inferred.

Constraints: `unsafe_code = "forbid"` workspace-wide; OS APIs only in `focus-platform`; no network, telemetry or new I/O
surface without caps/validation/tests; every dependency justified and audited; Windows behaviour cannot be verified from
the Linux development container.

## Facts gathered (2026-12-10, measured in a throw-away probe project, not in this repo)

| Option | Direct deps | Unsafe in *our* code | Added crates (Windows target) | Licence |
|---|---|---|---|---|
| `ViewportCommand::RequestUserAttention` (egui/winit, already in tree) | none | none | 0 | n/a |
| `rodio 0.23` with `playback` (pulls `cpal 0.18`) | 1 | none (unsafe lives inside deps) | ~115 unique lines in `cargo tree` vs ~213 for the whole workspace today; includes `cpal` and a second `windows 0.62` tree | MIT/Apache-2.0 |
| `winrt-notification` / `tauri-winrt-notification` (toast) | 1 | none (inside dep) | not measured; WinRT bindings via `windows` | MIT / MIT-or-Apache |
| `windows` / `windows-sys` called directly for power events | 1 (already transitive: windows-sys 0.52/0.61) | **yes** — FFI is `unsafe` | ~0 new | MIT/Apache-2.0 |

Note: a sound needs an asset. A bundled WAV/OGG is a new embedded blob (integrity hash recorded in `DEPENDENCIES.md`)
and an audio-device open at runtime (a new OS surface; failure must degrade silently to visual-only).

## Options

**A. Visual only + taskbar attention (recommended first step).**
When a timer elapses and the window is not focused, send `ViewportCommand::RequestUserAttention(Informational)`
(taskbar flash on Windows); clear it on focus/dismiss. No dependency, no `unsafe`, no new I/O. Unit-testable as a pure
"should request attention" decision in `focus-ui`; the actual flash is untestable here (Windows-only observable).

**B. A + bundled sound via `rodio`.** Real audible alert, but ~100 more crates to audit/track, a new audio-device
surface, and an embedded asset. Defer until A proves insufficient.

**C. A + native toast.** Needs WinRT via a crate; toasts require an AppUserModelID / shortcut registration on Windows,
i.e. installer/registry-adjacent work not in scope for a portable exe. Not recommended now.

**D. Native power events.** Requires relaxing `unsafe_code` in `focus-platform` only (ADR + `// SAFETY:` on each
block + threat review), a hidden message window or callback registration (callback runs on an OS thread ⇒ cross-thread
channel), and cannot be run or tested in this environment. Benefit over `ClockWatch`: distinguishes sleep from a manual
clock change. The behavioural policy for the two cases is currently the same ("fire overdue as missed"), so the benefit
is cosmetic (a better message), not correctness.

## Threat review (summary)

* **A:** no new input, no parsing, no files, no network. Risk: notification spam — rate-limit to once per elapse event.
* **B:** untrusted-input risk is nil if the asset is compile-time embedded; risk is supply chain (more crates) and
  native audio driver code in-process. Mitigate with `cargo audit`/`cargo deny`, pinned lockfile, hash of asset.
* **C/D:** FFI memory-safety risk is the new class of bug; callbacks on foreign threads; cannot be validated on Windows
  by the agent. Highest risk per unit of benefit.

## Decision

1. Adopt **A** now.
2. **Defer B**, revisit after owner feedback on A. If chosen later: separate ADR amendment, `[notifications] sound = false`
   default-off config key, silent fallback on device error.
3. **Reject C** for now (installer-dependent, extra WinRT surface).
4. **Defer D**: keep portable `ClockWatch` (ADR-0007). Revisit only if sleep-vs-clock-change distinction becomes a
   requirement; then use the smallest `focus-platform`-only unsafe island.

## Consequences

* No dependency or lint changes; `Cargo.lock` unchanged.
* Alert is still silent; users who need audio must wait for B.
* Windows verification needed for A: taskbar flash on a minimised/unfocused window (owner, manual; add to TESTING.md §6
  when implemented).
