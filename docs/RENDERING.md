# Rendering

See [ADR-0001](decisions/0001-hybrid-egui-wgpu-rendering.md) for why the architecture is hybrid.

## 1. Division of labour

| Layer | Owns | Does *not* own |
|---|---|---|
| **egui / eframe** | window, input, layout, text, widgets, settings, the single wgpu device + swapchain | clock state (read-only snapshot only) |
| **focus-renderer** (wgpu + WGSL) | background field, overlay (scanlines/vignette), later: particles, post-processing | any authoritative state; it is a pure function of `BackgroundParams` |
| **focus-ascii** (CPU) | procedural ASCII grids | drawing — the UI paints the grid |

There is exactly **one** `wgpu::Device` (eframe's) and **one** render pass per frame; our work happens inside egui's
pass through `egui_wgpu::CallbackTrait`.

## 2. Frame composition (Milestone 1) **[IMPL]**

Painted back to front inside one egui render pass:

1. `Background` paint callback — full-screen triangle, opaque. Procedural *haze*, *starfield*, *technical grid*.
2. egui shapes: panels, big seven-segment numerals (with CPU-drawn glow), ASCII panel, telemetry, settings.
3. `Overlay` paint callback (foreground layer, alpha-blended) — scanlines, vignette, faint flicker.

Both callbacks use the same WGSL module (`assets/shaders/background.wgsl`, entry points `vs_fullscreen`,
`fs_background`, `fs_overlay`) and the same uniform block.

## 3. Resource lifecycle

* `focus_renderer::register(&RenderState)` is called **once** from `FocusClockApp::new`. It compiles the shader module,
  creates two pipelines (background: opaque; overlay: premultiplied-alpha blend), the uniform buffer and bind group, and
  stores them in `callback_resources` (egui-wgpu's `TypeMap`).
* Per frame: `prepare()` writes the 128-byte uniform (one buffer per pass) with `queue.write_buffer`; `paint()` sets pipeline + bind group and
  draws 3 vertices. No per-frame allocation on the GPU side.
* The target format comes from `RenderState::target_format`; pipelines are created for exactly that format with
  MSAA = 1 and no depth buffer (matching eframe's `NativeOptions` defaults).
* Each pass (background, overlay) owns its own uniform buffer and bind group, so the two callbacks cannot overwrite each
  other's parameters between `prepare` and `paint`; both are filled with the same values each frame. The overlay pass is
  independent of the `effects.background` master switch.
* Device loss / surface loss is handled by eframe/egui-wgpu (surface reconfigure); resources live in the device and are
  recreated only if the app is restarted. Full device-loss recovery is **[PLAN]** (see TESTING.md manual checklist).

## 4. Uniform contract

`BackgroundParams` (Rust, `focus-renderer`) → 8 × `vec4<f32>` (128 bytes, std140/WGSL-uniform compatible, all vec4 so
there is no padding to get wrong):

| vec4 | x | y | z | w |
|---|---|---|---|---|
| `res_time` | width px | height px | time s | day progress 0‥1 |
| `layers_a` | starfield | grid | haze | scanlines |
| `layers_b` | vignette | glow (haze brightness) | flicker | quality (0 reduced, 1 full) |
| `c_bg`, `c_grid`, `c_accent`, `c_secondary`, `c_primary` | rgb in **gamma space** (as authored, `#RRGGBB`/255), a = 1 |

Colours are passed in gamma space and written out unchanged because egui blends in gamma space on a non-sRGB-aware path.
Do **not** convert to linear in the shader.

Post-processing adds `assets/shaders/post.wgsl` with its own uniform (§7).

## 5. Shader organisation

* All shaders live in `assets/shaders/*.wgsl` and are embedded with `include_str!` (single-file distribution).
* One module per visual family; shared helpers (hash, value noise) live at the top of the module until a second module
  needs them, at which point extract `common.wgsl` and concatenate at build time (do not introduce a preprocessor crate
  without an ADR).
* Every shader is **validated in unit tests with naga** (`cargo test -p focus-renderer`) so a typo fails CI without a GPU.
* Shaders must be deterministic functions of `(uv, time, uniforms)`; no feedback buffers in M1.

## 6. Effects system **[PART]**

Effects are individually switchable by config (`effects.*`, 0‥1 intensities; 0 disables the work entirely where
possible). The "effects registry" in M1 is intentionally minimal — a table of layers inside one shader controlled by
uniforms — because there are only two passes. When the first effect needs its own pipeline/target (bloom, particles),
introduce a `RenderPass` trait *then*, with an ADR.

| Effect | Where | Status |
|---|---|---|
| Haze (fbm nebula) | `fs_background` | [IMPL] disabled in reduced quality |
| Starfield (3 parallax layers, twinkle) | `fs_background` | [IMPL] 2 layers in reduced quality |
| Technical grid (minor + major + edge fade) | `fs_background` | [IMPL] |
| Scanlines, vignette, flicker | `fs_overlay` | [IMPL] |
| Glow on numerals | CPU shapes (`focus-ui::widgets::segments`) | [IMPL] approximation |
| True bloom, CRT curvature, chromatic aberration | post-process | [IMPL] §7 (M6) |
| Particles | compute or instanced pass | [PLAN] |
| Colour grading, page transitions | post-process | [IMPL] §7 (M6) |

## 7. Post-processing **[IMPL, M6 — Linux-verified only]**

Decision record: [ADR-0011](decisions/0011-post-processing.md). Opt-in (`[post] enabled = false` by default); never used
by the Ambient profile.

```
App::ui  ──►  egui pass  ──►  App::output_hook ──► shapes → ctx.tessellate → ONE full-window paint callback
                                                   textures_delta (clone) → mirror_textures → inner renderer
eframe render pass:  callback.prepare   (on egui's encoder)
                        1. inner egui_wgpu::Renderer draws the tessellated UI  → scene texture   (full size)
                        2. fs_bright : scene → L1 (½)      threshold
                        3. fs_down   : L1 → L2 (¼) → L3 (⅛)   5-tap dual filter  (2–3 skipped when bloom = 0)
                     callback.paint     (inside eframe's pass)
                        4. fs_post   : curvature → aberration → bloom → grading → transition glitch → swapchain
```

* The background/overlay callbacks that live *inside* the UI are executed by the inner renderer (the effect pipelines are
  installed into both renderers by `install_effects`).
* Uniform `Post` = 4 × `vec4` (64 B, size enforced against the WGSL struct in tests): `res_time` (w, h, time, transition),
  `fx` (bloom, threshold, curvature, aberration), `grade` (saturation, contrast, brightness, –), `src` (source texel size).
  `PostParams::to_bytes` clamps every value again and replaces non-finite ones.
* Offscreen format = swapchain format (gamma space, same as everything else). Texture size is clamped to the device limit;
  scene + bloom textures are recreated only when the window size changes.
* Neutral settings (`bloom = 0`, `curvature = 0`, `aberration = 0`, grading 1/1/1) reproduce the plain frame (checked by
  pixel diff on llvmpipe; the only differences were the ticking clock digits).
* Page switch → 0.45 s glitch (`transition` 0→1): horizontal tearing in 48 bands + brightness dip.
* **Limits:** pointer coordinates are not un-warped, so with large `curvature` clicks land slightly off from what is drawn
  (≈ 2 % of half-width at the corners for the default 0.12). Costs one extra full-frame render and ~4 small passes.

## 8. Animation timing

* Shader time = an accumulator of `dt × effects.animation_speed` (wrapped at 262 144 s to keep f32 precision). Never frame counts. Speed 0 freezes all animation.
* Visuals are smooth at any frame rate because every motion is a continuous function of time.
* When the display is static (no animated layers enabled, ASCII panel hidden) the shell stops requesting continuous
  frames and wakes only for the next clock tick.

## 9. Performance profiles

Defined in [PERFORMANCE.md](PERFORMANCE.md). Ambient additionally sets `quality = 0` (no haze, fewer star layers).

## 10. Diagnostics

* Adapter name/backend/driver logged at start (`tracing::info`).
* On-screen debug HUD (**F3**): FPS, frame time, target FPS, backend, adapter.
* `WGPU_BACKEND=vulkan|dx12|gl` env var is honoured by wgpu for troubleshooting.
* `RUST_LOG=focus_clock=debug,wgpu_core=warn` for logs.
