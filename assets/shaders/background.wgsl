// Focus Clock — CHRONOS background and overlay effects.
//
// Two fragment entry points share one vertex stage and one uniform block (see docs/RENDERING.md §4):
//   fs_background : opaque field — haze, starfield, technical grid, soft centre glow
//   fs_overlay    : alpha-blended (premultiplied) — scanlines, vignette, flicker; drawn after all UI
//
// All motion is a continuous function of `time` (seconds, monotonic). Nothing depends on frame count.
// Colours arrive in gamma space and are written out unchanged (egui blends in gamma space).

struct Params {
    res_time:    vec4<f32>, // x = width px, y = height px, z = time s, w = day progress 0..1
    layers_a:    vec4<f32>, // x = starfield, y = grid, z = haze, w = scanlines
    layers_b:    vec4<f32>, // x = vignette, y = glow, z = flicker, w = quality (0 reduced, 1 full)
    c_bg:        vec4<f32>,
    c_grid:      vec4<f32>,
    c_accent:    vec4<f32>,
    c_secondary: vec4<f32>,
    c_primary:   vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Params;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>, // (0,0) top-left .. (1,1) bottom-right of the callback rect
}

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> VsOut {
    // One oversized triangle covers the viewport; no vertex buffer needed.
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let xy = corners[vi];
    var out: VsOut;
    out.pos = vec4<f32>(xy, 0.0, 1.0);
    out.uv = vec2<f32>(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return out;
}

// ---- hashing / noise (integer hash: identical results on every GPU) ---------------------------

fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn hash2(p: vec2<i32>, salt: u32) -> f32 {
    let h = pcg(bitcast<u32>(p.x) * 1973u + bitcast<u32>(p.y) * 9277u + salt * 26699u + 1u);
    return f32(h) / 4294967295.0;
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let ii = vec2<i32>(i);
    let a = hash2(ii, 7u);
    let b = hash2(ii + vec2<i32>(1, 0), 7u);
    let c = hash2(ii + vec2<i32>(0, 1), 7u);
    let d = hash2(ii + vec2<i32>(1, 1), 7u);
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var amp = 0.5;
    var sum = 0.0;
    for (var o = 0; o < 4; o = o + 1) {
        sum = sum + amp * value_noise(p);
        p = p * 2.03 + vec2<f32>(17.1, 9.2);
        amp = amp * 0.5;
    }
    return sum;
}

// ---- layers -----------------------------------------------------------------------------------

// One parallax layer of stars on a jittered grid. `radius_px` is the star's radius in screen pixels, so stars
// stay crisp points at every resolution instead of scaling into blurry discs.
fn star_layer(p: vec2<f32>, density: f32, radius_px: f32, layer: u32, t: f32) -> f32 {
    let cell_px = u.res_time.y / density;
    let radius = radius_px / cell_px;
    let g = p * density;
    let cell = floor(g);
    let local = fract(g) - 0.5;
    let ci = vec2<i32>(cell);
    let present = hash2(ci, 11u + layer);
    if (present < 0.90) {
        return 0.0;
    }
    let jitter = vec2<f32>(hash2(ci, 21u + layer), hash2(ci, 31u + layer)) - 0.5;
    let d = length(local - jitter * 0.7);
    let core = 1.0 - smoothstep(radius * 0.35, radius, d);
    let speed = 0.4 + 1.6 * hash2(ci, 41u + layer);
    let phase = 6.2831853 * hash2(ci, 51u + layer);
    let twinkle = 0.65 + 0.35 * sin(t * speed + phase);
    return core * twinkle * (0.4 + 0.6 * present);
}

fn grid_lines(px: vec2<f32>, spacing: f32, width: f32) -> f32 {
    // Distance in pixels to the nearest grid line, per axis.
    let q = px / spacing;
    let d = abs(fract(q - 0.5) - 0.5) * spacing;
    let m = min(d.x, d.y);
    return 1.0 - smoothstep(0.0, width, m);
}

@fragment
fn fs_background(in: VsOut) -> @location(0) vec4<f32> {
    let res = u.res_time.xy;
    let t = u.res_time.z;
    let day = u.res_time.w;
    let quality = u.layers_b.w;
    let aspect = res.x / max(res.y, 1.0);
    let uv = in.uv;
    let px = uv * res;
    // Aspect-corrected coordinates, y spans 0..1.
    let p = vec2<f32>(uv.x * aspect, uv.y);
    let centre = (uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(aspect, 1.0);

    var col = u.c_bg.rgb;

    // Soft glow behind the clock (centre backlight).
    let backlight = exp(-dot(centre, centre) * 4.5) * u.layers_b.y;
    col = col + u.c_accent.rgb * backlight * 0.07;

    // Haze: slow value-noise nebula, skipped entirely in reduced quality.
    if (u.layers_a.z > 0.001 && quality > 0.5) {
        let n = fbm(p * 1.7 + vec2<f32>(t * 0.012, -t * 0.008));
        let haze = smoothstep(0.38, 0.88, n);
        let fade = 0.35 + 0.65 * (1.0 - uv.y);
        col = col + u.c_secondary.rgb * haze * fade * 0.13 * u.layers_a.z;
    }

    // Stars: three parallax layers (two when reduced). Brighter at night, dimmer around midday.
    if (u.layers_a.x > 0.001) {
        let night = 0.55 + 0.45 * cos(day * 6.2831853);
        var s = 0.0;
        let drift = vec2<f32>(t * 0.0035, 0.0);
        s = s + star_layer(p + drift * 1.0, 64.0, 1.2, 0u, t);
        s = s + 0.85 * star_layer(p + drift * 2.0, 36.0, 1.6, 1u, t);
        if (quality > 0.5) {
            s = s + 0.9 * star_layer(p + drift * 3.2, 17.0, 2.2, 2u, t);
        }
        col = col + mix(u.c_secondary.rgb, u.c_primary.rgb, 0.5) * s * night * u.layers_a.x;
    }

    // Technical grid: fine minor lines + stronger major lines, fading toward the edges.
    if (u.layers_a.y > 0.001) {
        let unit = max(res.y / 22.5, 24.0); // ≈48 px at 1080p
        let minor = grid_lines(px, unit, 1.0);
        let major = grid_lines(px, unit * 5.0, 1.25);
        let edge = 1.0 - smoothstep(0.55, 1.15, length(centre * vec2<f32>(0.9, 1.15)));
        let g = (minor * 0.22 + major * 0.55) * (0.25 + 0.75 * edge);
        col = mix(col, u.c_grid.rgb, clamp(g * u.layers_a.y, 0.0, 1.0));
    }

    return vec4<f32>(col, 1.0);
}

@fragment
fn fs_overlay(in: VsOut) -> @location(0) vec4<f32> {
    let res = u.res_time.xy;
    let t = u.res_time.z;
    let quality = u.layers_b.w;
    let uv = in.uv;
    let px = uv * res;

    var dark = 0.0;

    // Scanlines: period scales with resolution so the look is stable from 720p to 4K.
    if (u.layers_a.w > 0.001) {
        let period = max(res.y / 360.0, 2.0);
        let wave = 0.5 + 0.5 * cos(6.2831853 * px.y / period);
        dark = dark + wave * 0.20 * u.layers_a.w;
    }

    // Vignette.
    if (u.layers_b.x > 0.001) {
        let q = (uv - vec2<f32>(0.5, 0.5)) * 2.0;
        let r = length(q * vec2<f32>(0.85, 1.0));
        dark = dark + smoothstep(0.55, 1.35, r) * 0.60 * u.layers_b.x;
    }

    // Very subtle global flicker (disabled in reduced quality).
    var lift = 0.0;
    if (u.layers_b.z > 0.001 && quality > 0.5) {
        let tick = floor(t * 24.0);
        let n = hash2(vec2<i32>(i32(tick), 3), 5u) - 0.5;
        lift = max(n, 0.0) * 0.05 * u.layers_b.z;
        dark = dark + max(-n, 0.0) * 0.06 * u.layers_b.z;
    }

    let a = clamp(dark, 0.0, 0.85);
    // Premultiplied alpha: black with alpha `a`, plus an additive phosphor lift.
    return vec4<f32>(u.c_primary.rgb * lift, a);
}
