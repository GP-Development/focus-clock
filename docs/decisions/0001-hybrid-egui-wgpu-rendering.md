# ADR-0001: Hybrid egui/eframe + custom wgpu/WGSL rendering

* **Status:** Accepted
* **Date:** 2026-12-10
* **Deciders:** project bootstrap (lead architect)

## Context

Focus Clock needs a conventional interactive UI (panels, settings, keyboard/mouse, text, DPI handling) *and* an
"extreme" custom GPU visual layer (procedural backgrounds, shader effects, later particles and post-processing). It
must ship as a single native Windows 11 executable with no web runtime.

## Decision

Use **eframe** (winit + egui) as the application shell with its **wgpu** renderer. Implement all custom GPU work as
**`egui_wgpu::CallbackTrait` paint callbacks** drawn inside egui's own render pass, using eframe's single device and
queue. Shaders are **WGSL**, embedded in the binary and validated with naga in tests. Pipeline objects live in
egui-wgpu's `callback_resources`. State flows one way: app → `BackgroundParams` → callback.

Version set (verified compatible on 2026-12-10, see [DEPENDENCIES.md](../DEPENDENCIES.md)):
`eframe/egui/egui-wgpu 0.38` ↔ `wgpu 30` (note: wgpu 31 exists but egui-wgpu 0.38 requires `^30`).

## Alternatives considered

1. **Pure egui painter (no custom GPU).** Simple, but cannot deliver shader fields, particles or post-processing.
2. **Custom winit + wgpu engine with egui only for settings.** Maximum control, but we would own the swapchain, input,
   DPI, IME and text rendering — a large maintenance burden for no near-term benefit.
3. **Bevy / other engine.** Heavy dependency surface; ECS and asset pipeline are unnecessary; weaker control over
   UI aesthetics and binary size.
4. **Glow (OpenGL) backend.** Rejected: the project mandates wgpu/WGSL; DX12/Vulkan are first-class on Windows 11.
5. **Separate wgpu device for effects, composited as a texture.** Rejected: extra device, synchronisation and memory,
   and the brief explicitly forbids unnecessary independent GPU devices/loops.

## Consequences

* (+) One device, one loop, minimal glue; egui handles DPI, input, text, accessibility hooks.
* (+) Custom shader work is isolated in `focus-renderer`, testable (naga) and replaceable.
* (−) Effects that need the *composited UI* as input (true bloom, CRT curvature) are not possible inside a single egui
  pass. They require an offscreen UI target and a post pass — scheduled as a dedicated future milestone (RENDERING.md §7)
  and will need a new ADR.
* (−) We are coupled to egui-wgpu's wgpu version; upgrades of the GUI stack must move `wgpu` in lockstep.
* (−) egui is immediate-mode: layout is recomputed each frame; mitigated by cheap panels and by not repainting when static.
