# Architectural Decision Records

An ADR records a decision with long-term consequences: *why* it was made, what else was considered, and what it costs.
Write one whenever you change the graphics architecture, threading model, persistence format, crate boundaries, a
core dependency, or any item CLAUDE.md lists as requiring justification. ADRs are immutable once accepted: to change a
decision, write a new ADR that **supersedes** the old one and update the old one's status line only.

File name: `NNNN-short-kebab-title.md` (zero-padded sequence number).

## Template

```markdown
# ADR-NNNN: Title

* **Status:** Proposed | Accepted | Superseded by ADR-XXXX | Deprecated
* **Date:** YYYY-MM-DD
* **Deciders:** who

## Context
What forces are at play? What problem needs a decision?

## Decision
What we will do, stated concretely.

## Alternatives
Each realistic alternative and why it was not chosen.

## Consequences
Positive and negative results, follow-up work, what becomes harder.
```

## Index

| ADR | Title | Status |
|---|---|---|
| [0001](0001-hybrid-egui-wgpu-rendering.md) | Hybrid egui/eframe + custom wgpu/WGSL rendering | Accepted |
| [0002](0002-time-model-and-injectable-clock.md) | Time model: wall clock vs monotonic, injectable `TimeSource` | Accepted |
| [0003](0003-config-format-and-persistence.md) | TOML configuration with atomic writes and corruption recovery | Accepted |
| [0004](0004-ascii-engine-as-separate-crate.md) | ASCII engine as a separate UI-free crate | Accepted |
| [0005](0005-use-jiff-for-time-zones.md) | Use `jiff` (not chrono/chrono-tz) for time zones and calendar maths, contained in `focus-core` | Accepted (implemented) |
| [0006](0006-timers-stopwatch-and-state-persistence.md) | Deadline-based timers, monotonic stopwatch, `state.toml` via generic `TomlStore` | Accepted (implemented) |
| [0007](0007-clock-discontinuity-detection.md) | Portable wall-clock jump / resume detection; native power events deferred | Accepted (portable part implemented) |
| [0008](0008-completion-notifications-and-native-power-events.md) | Timer-completion notifications (attention/sound/toast) and native power events | Accepted (not yet implemented) |
| [0009](0009-focus-mode.md) | Focus mode: pure Pomodoro state machine, honest outcomes, derived statistics, zen view | Accepted (implemented) |
| [0010](0010-layout-and-theme-engine.md) | Layout and theme engine: saved band-relative layouts, validated user themes, polling hot reload | Accepted (implemented) |
| [0011](0011-post-processing.md) | Post-processing: offscreen UI via `App::output_hook`, bloom/CRT/grading composite | Accepted (implemented, Linux-verified only) |
| [0013](0013-stars-universe.md) | STARS page: `focus-cosmos`, provenance-labelled scale ladder, f64 relative-to-eye rendering | Accepted (implemented, Linux-verified only) |
| [0014](0014-optional-online-data.md) | Optional online data: compile-time feature + runtime switch, allow-listed host, bounded and validated | Accepted (implemented; not run against live server) |
| [0012](0012-astronomical-mode.md) | Astronomical mode: dependency-free `focus-astro`, manual location only, SKY page | Accepted (implemented, Linux-verified only) |
