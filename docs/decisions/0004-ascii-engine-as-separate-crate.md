# ADR-0004: ASCII engine as a separate, UI-free crate

* **Status:** Accepted
* **Date:** 2026-12-10
* **Deciders:** project bootstrap (lead architect)

## Context

The original structure had five crates and no home for ASCII logic. ASCII/Unicode art is a major pillar of the
product identity and has substantial pure logic: character ramps, density mapping, cell grids, box drawing, progress
bars, and procedural scenes.

## Decision

Add `crates/focus-ascii`. It depends only on `glam` (vector math). It produces `Grid`s of `Cell { ch, intensity }`;
it never draws. `focus-ui` paints grids with egui text; a future GPU glyph-atlas renderer can consume the same grids.

## Alternatives

* Put ASCII code in `focus-ui` — couples pure logic to egui, harder to test and reuse for the scene engine.
* Put it in `focus-renderer` — wrongly implies GPU involvement; the CPU path is the baseline.
* Do ASCII entirely in shaders — loses exact Unicode/box-drawing control and testability; kept as a later enhancement.

## Consequences

* (+) Fully unit-tested, deterministic procedural scenes (`(w, h, time, params) → Grid`).
* (+) Clear seam for GPU-accelerated ASCII later.
* (−) One more crate to maintain (justified: it has real responsibilities from day one).
