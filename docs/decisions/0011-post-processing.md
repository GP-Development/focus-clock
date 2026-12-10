# ADR-0011: Post-processing — offscreen UI via `App::output_hook`, bloom / CRT / grading composite

* **Status:** Accepted — implemented in Milestone 6 (🟡 verified on Linux/llvmpipe only).
* **Date:** 2026-12-10
* **Deciders:** lead architect (implemented), project owner (milestone scope: "Offscreen UI target, bloom, CRT
  curvature/distortion, colour grading, transitions" — `DEVELOPMENT_ROADMAP.md`)

## Context

ADR-0001 draws all custom GPU work *inside* egui's single render pass. That cannot read the composited UI back, so
true bloom, curvature and grading are impossible there; RENDERING.md §7 predicted a "custom egui-wgpu pass driver" or a
second egui context. Constraints (CLAUDE.md): one `wgpu::Device`, no `unsafe`, no new dependency, no new I/O surface,
effects individually switchable, animation a function of time, Ambient profile must stay cheap.

## Decision

1. **Intercept, don't fork the UI.** eframe 0.38 offers `App::output_hook(ctx, &mut FullOutput)`, called after the egui
   pass and before painting. When post-processing is active the app (a) tessellates `output.shapes` itself with
   `ctx.tessellate`, (b) replaces the shapes with **one full-window paint callback** carrying the tessellated UI. No
   second egui context, so input, IME, cursor, clipboard, AccessKit and repaint requests are untouched.
2. **Offscreen render inside `CallbackTrait::prepare`.** A private `egui_wgpu::Renderer` (same device/queue/format,
   `dithering = false`) renders the tessellated UI into an offscreen texture on egui's own command encoder. The
   background/overlay effect pipelines are installed into that renderer's `callback_resources` too, so the existing
   effect callbacks inside the UI keep working unchanged.
3. **Passes** (`assets/shaders/post.wgsl`, naga-validated, uniform = 64 B / four `vec4`, size test-enforced):
   `fs_bright` (threshold, → ½ res) → `fs_down` ×2 (5-tap dual filter, → ¼, ⅛) → `fs_post` (composite inside eframe's
   pass): barrel curvature, radial chromatic aberration, three-level bloom, saturation/contrast/brightness, page-transition
   tearing + brightness dip. Bloom passes are skipped when `bloom = 0`.
4. **Texture mirroring.** The inner renderer needs the font atlas/images. Every frame the app passes a **clone** of
   `output.textures_delta` to `mirror_textures`; eframe still uploads the original. Cost: one duplicate atlas
   (a few MB) — in exchange, toggling post-processing at run time can never lose a texture. The inner renderer is
   therefore built at start-up whether or not post-processing is enabled.
5. **Config `[post]`** (all clamped on load; non-finite → default): `enabled` (**default `false`**), `bloom`,
   `bloom_threshold`, `curvature`, `aberration`, `saturation` (0–2), `contrast`/`brightness` (0.5–1.5), `transitions`.
   Settings overlay has a POST-PROCESSING section. The params are clamped *again* on the CPU before upload.
6. **Gating.** Active only if `register_post` succeeded, `post.enabled`, and the repaint plan is full quality — the
   **Ambient profile never post-processes**. A page switch starts a 0.45 s transition; the governor treats it as
   animation so it gets continuous frames, then returns to the static cadence.
7. **Colour space.** Everything stays in gamma space, as in RENDERING.md §4. Defaults with `curvature = 0`, `bloom = 0`,
   neutral grading are a straight copy.

## Alternatives considered

* **Second `egui::Context` hosting the UI** — works, but must forward input, IME, cursor, clipboard, output commands and
  repaint requests, and drops AccessKit. `output_hook` gives the same texture with none of that.
* **Own swapchain/event loop (drop eframe)** — rejected in ADR-0001; unchanged.
* **Per-effect fake in the overlay shader** — what M1 does; cannot bloom UI text or curve the frame.
* **HDR (`Rgba16Float`) offscreen target** — better bloom headroom, but egui renders to a non-sRGB 8-bit gamma-space
  target; mixing formats would need a conversion pass. Deferred.

## Consequences

* (+) One device, one queue, one swapchain; no new dependency; no `unsafe`; AccessKit/IME/input unchanged.
* (+) Off by default and off in Ambient: zero cost for users who don't want it; one config switch to revert.
* (−) When enabled: +1 full-frame render, 3 small passes and a composite per frame. Not measured on a real GPU.
* (−) With `curvature > 0` the picture is warped but pointer coordinates are not: at the default 0.12 the mismatch is
  ≤ ~2 % of the half-width at the corners, growing with the setting. Documented, not corrected.
* (−) egui callbacks inside the UI run on the inner renderer; any future callback must be installed there too
  (`install_effects` shows how).
* (−) **Not verified on Windows/DX12 or real GPUs.** Offscreen format = swapchain format (usually `Bgra8Unorm`); texture
  size is clamped to the device limit.
