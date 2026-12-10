// STARS page point sprites (M8, ADR-0013).
//
// One instanced quad per vertex of a point cloud. Two sprite models, chosen by `tune.x`:
//   0 = STAR: `param` is the star's ABSOLUTE magnitude. Apparent magnitude is computed here from the distance to the
//       camera (m = M + 5 log10(d / 10 pc)), so brightness is physically correct while flying through the data.
//   1 = GLOW: `param` is a world radius in the cloud's own units; the sprite is a soft additive blob whose flux is
//       conserved when its on-screen size is clamped (so huge near sprites do not blow out and tiny far ones fade).
// Output is additive (blend One/One) in egui's gamma space, drawn over a dark panel.

struct Params {
    mvp: mat4x4<f32>,        // cloud units (relative to the cloud origin) -> clip space
    rel_scale: vec4<f32>,    // xyz = (origin - eye) / unit, w = unit in parsecs
    view: vec4<f32>,         // x,y = viewport size (px), z = focal length (px), w = layer opacity 0..1
    tune: vec4<f32>,         // x = mode (0 star, 1 glow), y = magnitude limit, z = size scale, w = glow gain
    limits: vec4<f32>,       // x = min sprite size (px), y = max sprite size (px), z,w = unused
}

@group(0) @binding(0) var<uniform> p: Params;

struct VsIn {
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) param: f32,
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec3<f32>,
    @location(2) power: f32,
}

const LOG10_2: f32 = 0.30103;
const LOG2_10: f32 = 3.321928;

fn corner(vi: u32) -> vec2<f32> {
    // Two triangles: (-1,-1) (1,-1) (-1,1)  (-1,1) (1,-1) (1,1)
    switch vi {
        case 0u: { return vec2<f32>(-1.0, -1.0); }
        case 1u: { return vec2<f32>(1.0, -1.0); }
        case 2u: { return vec2<f32>(-1.0, 1.0); }
        case 3u: { return vec2<f32>(-1.0, 1.0); }
        case 4u: { return vec2<f32>(1.0, -1.0); }
        default: { return vec2<f32>(1.0, 1.0); }
    }
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.uv = vec2<f32>(0.0);
    out.col = vec3<f32>(0.0);
    out.power = 0.0;
    out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0); // off-screen unless proven visible

    var clip = p.mvp * vec4<f32>(in.pos, 1.0);
    if (clip.w <= 0.0) {
        return out;
    }
    let rel = in.pos + p.rel_scale.xyz;                 // eye-relative, cloud units
    let d_pc = max(length(rel) * p.rel_scale.w, 1.0e-12);

    var size_px: f32;
    var intensity: f32;
    if (p.tune.x < 0.5) {
        // STAR
        let app = in.param + 5.0 * log2(d_pc / 10.0) * LOG10_2;
        let b = exp2(-0.4 * (app - p.tune.y) * LOG2_10);   // 1.0 at the limiting magnitude
        size_px = p.tune.z * (1.2 + 1.7 * log2(1.0 + b));
        intensity = clamp(pow(b, 0.5), 0.0, 1.0);
        out.power = 7.0;
    } else {
        // GLOW
        let raw = 2.0 * in.param * p.rel_scale.w / d_pc * p.view.z;
        size_px = clamp(raw, p.limits.x, p.limits.y);
        let kept = min(raw, p.limits.y) / max(raw, 1.0e-6);
        let squeeze = select(1.0, raw / p.limits.x, raw < p.limits.x);  // fainter when forced larger than real
        intensity = in.color.a * p.tune.w * kept * kept * squeeze * squeeze;
        out.power = 2.5;
    }
    size_px = clamp(size_px, p.limits.x, p.limits.y);
    intensity = intensity * p.view.w;
    if (intensity < 0.002) {
        return out;
    }

    let c = corner(in.vi);
    clip = vec4<f32>(clip.xy + c * size_px / p.view.xy * clip.w, clip.zw);
    out.clip = clip;
    out.uv = c;
    out.col = in.color.rgb * intensity;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let r2 = dot(in.uv, in.uv);
    if (r2 > 1.0) {
        discard;
    }
    let falloff = exp(-r2 * in.power);
    return vec4<f32>(in.col * falloff, 1.0);
}
