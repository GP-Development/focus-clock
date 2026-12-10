# ADR-0013: STARS — an interactive universe (`focus-cosmos`, point-sprite renderer, scale ladder)

* **Status:** Accepted — implemented in Milestone 8 (🟡 verified on Linux/llvmpipe only).
* **Date:** 2026-12-10
* **Deciders:** project owner (scope and data policy, answers recorded in `DEVELOPMENT_ROADMAP.md` M8); lead architect (implemented).

## Context

The owner asked for a STARS tab with an interactive, real-time render of the universe including every celestial body for which
data can be obtained — offline crates preferred, unauthenticated API pulls acceptable, API tokens only as a last resort.
Constraints that stay in force: no `unsafe`; no network in the default build; every new input surface is bounded and validated;
animation is a function of accumulated time; `focus-ui` has no date-time library or file I/O (CLAUDE.md §B/§C/§E).

## Decision

1. **New pure crate `focus-cosmos`** (deps: `glam`, `vsop87`). No GUI/GPU/file/network. World frame: **Sun-centred, J2000
   equatorial, parsecs, `f64`**. Ecliptic, Galactic and horizon frames are rotations of it (`coords`).
2. **Data policy — "real where real exists, honest where not".**
   | Scale | Source | Provenance label |
   |---|---|---|
   | Stars (43 578: every star to mag 7.5 plus all within 100 pc) | HYG v4.1 → embedded binary | `CATALOGUE DATA` |
   | Constellations (88), deep-sky objects (824, mag ≤ 9.5) | d3-celestial → embedded binary | `CATALOGUE DATA` (DSOs have **direction only**) |
   | Planets | VSOP87A via the `vsop87` crate | `COMPUTED EPHEMERIS` |
   | Moon | Meeus ch. 47 truncated (≈ 0.05°) | `COMPUTED EPHEMERIS` |
   | Moons of Mars…Neptune, Charon | real radius + period, **invented starting phase** | `SCHEMATIC PHASE` |
   | Dwarf planets, Sedna, Halley | hand-entered published elements | `APPROXIMATE ELEMENTS` |
   | Local Group galaxies, clusters | hand-entered literature distances (±10 %) | `APPROXIMATE ELEMENTS` |
   | Milky Way disc, belts, Oort cloud, cosmic web | statistical models, fixed seed | `PROCEDURAL — NOT A REAL OBJECT` |
   The info card always shows the label, and unknown distances are said to be unknown (a star with no parallax is drawn on a
   400 pc sphere *and the card says so*). Real catalogues of galaxies/stars beyond ~500 pc are tens of GB; embedding them is not
   viable, so the sampled/procedural rungs are explicit, not disguised.
3. **Embedded container `cosmos.fcos`** built by `tools/build_cosmos_data.py` (stdlib Python; sources pinned by SHA-256 and verified
   *before* parsing). The Rust decoder (`data.rs`) bounds-checks every length, caps counts, CRC-32s each section, requires finite
   in-range floats and printable UTF-8, and has corruption/truncation/hostile-count tests. ~0.9 MB.
4. **Scale ladder (keys 1–6):** Sky · Solar System · Neighbourhood · Milky Way · Local Group · Cosmic web. One orbit camera with
   **logarithmic zoom 3 000 km → 10 Gpc**; layers cross-fade by distance (`scene::layer_alpha`, tested to never leave the screen
   empty). The sky camera is first-person from the observer; with no `[location]` the "horizon" is the celestial equator.
5. **Rendering.** `focus-renderer::stars` draws instanced billboards (`stars.wgsl`): *star* sprites take **absolute magnitude** and
   compute apparent magnitude from the distance to the camera in the vertex shader (so brightness is physically right while flying
   through the data); *glow* sprites are additive soft blobs with flux-conserving clamped size. Each cloud has its own unit (AU, pc,
   kpc, Mpc) and origin; matrices are built in `f64` **relative to the eye** and cast to `f32`, which keeps vertices precise at every
   scale. Bodies, orbits, labels and the horizon are painted on the CPU (a few hundred items) using the same camera maths. The
   pipeline is installed into both the normal renderer and the post-processing inner renderer (ADR-0011).
6. **Time travel.** `SimClock` — live by default; `[`/`]` step ×1…×10⁸ either direction, `Space` pause, `0` back to live, `,`/`.`
   jump ±1 day. Bounded to ±3 000 years where the series stop making sense.
7. **Dependencies.** One new crate: **`vsop87` 3.0** (MIT/Apache-2.0, pure Rust, ~65 k downloads), `default-features = false` — the
   default `simd` feature contains an AVX `unsafe` path which is therefore **not compiled**. Chosen over hand-typing VSOP87's
   thousands of coefficients (error-prone and unreviewable). See `DEPENDENCIES.md`.
8. **Search/pick.** A registry of ~2 000 names (bodies, named stars, Messier/NGC objects, galaxies, clusters) with prefix → word →
   substring ranking and a length cap; clicking picks the nearest projected object within 14 px.
9. **Licensing.** HYG is **CC BY-SA 4.0**; `cosmos.fcos` is an adaptation of it and stays under CC BY-SA 4.0 (attribution in
   `assets/cosmos/NOTICE.md`, shown in About/docs). The application code remains MIT. **Owner decision needed** if redistribution of
   binaries that embed the data is a concern; the build tool can drop HYG distances (sky-only mode) without touching the code.

## Alternatives considered

* **Full Hipparcos/Gaia embed** — tens of MB to GB; the sky dome and neighbourhood need ≤ 100 k stars.
* **`astro`/`satkit`/SOFA-style crates** — either unmaintained, large data files or C bindings; `vsop87` is tiny, pure and
  covers what is needed. Moon is 60 lines of published series.
* **Ray-marched GPU universe** — fancy, but unverifiable here (software Vulkan) and unneeded; sprites are exact and cheap.
* **One continuous camera across all scales without presets** — kept the log zoom *and* the presets; the presets matter because
  the "up" axis (ecliptic vs Galactic) differs by rung.
* **Fetch everything online** — rejected as the default; see ADR-0014.

## Consequences

* (+) Everything works offline, deterministically, with unit tests against published reference values (Meeus examples, Sirius,
  Sun–Galactic-centre distance, planet distance ranges).
* (+) The honest-labelling rule is test-enforced (`info_cards_carry_provenance_honestly`).
* (−) Hand-entered orbital elements for dwarf planets/Halley/Sedna are approximate (positions along the orbit may be off by degrees).
  The online layer exists to replace them with JPL data.
* (−) Binary grows by ~0.9 MB data + `vsop87` tables (~0.7 MB). 250 k sprites/frame is unmeasured on real GPUs (llvmpipe only).
* (−) Deep-sky objects have no distances; they appear only on the sky dome.
