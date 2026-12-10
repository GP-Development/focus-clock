# Plans

Implementation plans for non-trivial changes live here, one file per effort: `YYYY-MM-DD-short-title.md`.

A plan states: goal, affected crates/modules, design, step list, test plan, documentation to update, risks.
Write the plan **before** implementing anything that touches more than one crate or changes a public type.
When the work lands, mark the plan `Status: Done` and link the commit; do not delete it. Decisions with lasting
consequences belong in an ADR ([../decisions/](../decisions/README.md)), not here.

## Standing plans for upcoming milestones

These are the *intended designs* (not implemented). Details for each are in the referenced documents.

| Milestone | Plan summary | Where specified |
|---|---|---|
| M2 Timers & Stopwatch | Deadline-based `Timer` state machine, `Stopwatch` with laps; `state.toml`; panels and keyboard control; completion notification | [DATA_MODEL.md](../DATA_MODEL.md) §3–4, [PRODUCT_SPEC.md](../PRODUCT_SPEC.md) |
| M3 World clock & robustness | World clock panel from config; sleep/resume + clock-jump detection; DST edge tests | [DEVELOPMENT_ROADMAP.md](../DEVELOPMENT_ROADMAP.md) |
| M4 Focus mode | Pomodoro state machine with explicit transitions, daily goals, history, statistics | [DATA_MODEL.md](../DATA_MODEL.md) §5 |
| M5 Layout & themes | Panel layout engine, saved layouts, user themes, theme hot-reload | [CONFIGURATION.md](../CONFIGURATION.md) |
| M6 Post-processing ✅ (Linux) | Offscreen UI target, bloom, CRT resolve — landed as designed in [ADR-0011](../decisions/0011-post-processing.md) | [RENDERING.md](../RENDERING.md) §7 |
| M7 Astronomy | `focus-astro` crate: sun/moon position, sunrise/sunset, lunar phase, orbital scene | [PRODUCT_SPEC.md](../PRODUCT_SPEC.md) |
