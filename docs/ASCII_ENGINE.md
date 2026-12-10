# ASCII Engine

Crate: `focus-ascii` (pure CPU; depends only on `glam`). Rationale: [ADR-0004](decisions/0004-ascii-engine-as-separate-crate.md).
The engine produces data; **`focus-ui` paints it**. Nothing in this crate knows about egui, wgpu or time sources.

## 1. Core types **[IMPL]**

```text
Cell  { ch: char, intensity: f32 }          intensity 0‥1, drives per-cell brightness/colour in the UI
Grid  { width, height, cells: Vec<Cell> }   row-major; Grid::new(w,h), get/set with bounds checks
Ramp  { chars: &[char] }                    ordered dark → light
```

All coordinates are in character cells. The UI is responsible for the physical aspect ratio of a cell
(JetBrains Mono is ≈ 0.6 as wide as it is tall); scenes take a `cell_aspect` parameter so circles stay round.

## 2. Luminance → character

`Ramp::map(l: f32) -> char` clamps `l` to 0‥1 and indexes the ramp. `Ramp::map_with(l, Density)` applies
`gamma` and `contrast` first, which are the "character density controls":

* `gamma < 1` brightens mid-tones (denser look); `gamma > 1` darkens (sparser).
* `contrast` expands around 0.5.

Built-in ramps (`ramps::*`):

| Name | Characters (dark → light) | Use |
|---|---|---|
| `STANDARD` | ` .:-=+*#%@` | classic ASCII shading |
| `FINE` | ` .'`^",:;Il!i><~+_-?][}{1)(|/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$` | high-detail (70-level) |
| `BLOCKS` | ` ░▒▓█` | Unicode shade blocks |
| `DOTS` | ` ·∙•●` | soft, instrument-like |

Palettes are **data**: adding one is a constant plus a test that it is non-empty and has ≥ 2 distinct characters.
User-defined palettes in config are [PLAN] (CONFIGURATION.md).

## 3. Box drawing and bars **[IMPL]**

* `BoxStyle::{Light, Heavy, Double, Rounded}` → `BoxChars` (corners, h, v, tees).
* `draw_box(&mut Grid, rect, style)`, `put_str(&mut Grid, x, y, &str, intensity)`.
* `progress_bar(fraction, width) -> String` renders with eighth-block partials (`▏▎▍▌▋▊▉█`) over `░` track; exactly
  `width` characters for any fraction (property-tested: clamps NaN/negative/>1).
* Static composition: `assets/ascii/chronos_banner.txt` embedded as `banner::CHRONOS` (Calvin-S style figlet
  letters in box-drawing characters). Every line is verified to have equal char count.

## 4. Procedural scenes **[IMPL: orbit]**

Scene contract (convention, not yet a trait — add `trait AsciiScene` when a *second* scene exists):

```rust
fn render(params: &OrbitParams, width: usize, height: usize, time_s: f32) -> Grid
```

Must be **deterministic** (same inputs → identical grid; hashes are integer-based, not `rand`) and **allocation-light**
(one `Vec` per call).

`OrbitScene` renders: twinkling hash-based starfield; a Lambert-shaded planet (sphere normal · light direction, mapped
through a `Ramp`); a tilted orbit ellipse with a moon that occludes/is occluded by the planet; the light direction
follows `sun_angle` supplied by the caller (M1 passes day progression so the terminator sweeps once per day — a
*visual metaphor*, not astronomical accuracy).

## 5. Rendering the grid (in `focus-ui`) **[IMPL]**

`widgets::ascii_view` quantises intensity into 8 brightness levels between the theme's `grid` and `primary`
colours, coalesces runs of equal level into a single `LayoutJob` section per row, and paints with the bundled
monospace font. Cell size is measured from the font, so the grid is sized to the available rect:
`cols = rect.width / glyph_width`, `rows = rect.height / row_height`, capped by `ASCII_MAX_CELLS`.
Rendering cost scales with cell count; Ambient profile lowers the animation rate (not the grid size).

## 6. Planned **[PLAN]**

* Image/shader → ASCII conversion of GPU output (read-back or compute) for "advanced ASCII visualisation".
* GPU glyph-atlas renderer consuming the same `Grid` (lets the grid be post-processed by bloom/CRT).
* More scenes (starfield tunnel, radar sweep, wave field, lunar phase disc) and a scene registry in config.
* Configurable render resolution (cells) independent of panel size, with nearest/bilinear upscaling.
* Animated art from asset files (frame sequences in `assets/ascii/`).
