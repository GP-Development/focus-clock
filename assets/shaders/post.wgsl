// Focus Clock post-processing (M6, ADR-0011).
//
// Input: the finished UI frame rendered into an offscreen texture. Passes:
//   fs_bright : half-resolution copy keeping only pixels above the bloom threshold
//   fs_down   : 5-tap "dual filter" downsample (applied twice -> 1/4 and 1/8 resolution)
//   fs_post   : composite into the swapchain: CRT curvature, chromatic aberration, bloom, colour grading,
//               page-transition glitch.
// Every value is a pure function of (uv, uniforms); there is no feedback buffer. Colours stay in gamma space,
// exactly as egui painted them (see RENDERING.md section 4): do not convert to linear here.

struct Post {
    // x,y = target size in px; z = time (s); w = page-transition progress 0 (just switched) .. 1 (finished)
    res_time: vec4<f32>,
    // x = bloom strength; y = bloom threshold; z = curvature; w = chromatic aberration
    fx: vec4<f32>,
    // x = saturation; y = contrast; z = brightness; w = unused
    grade: vec4<f32>,
    // x,y = texel size of the pass's source texture; zw unused
    src: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Post;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var tex_scene: texture_2d<f32>;
@group(0) @binding(3) var tex_b1: texture_2d<f32>;
@group(0) @binding(4) var tex_b2: texture_2d<f32>;
@group(0) @binding(5) var tex_b3: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_fullscreen(@builtin(vertex_index) i: u32) -> VsOut {
    // One oversized triangle covering the viewport.
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var o: VsOut;
    let xy = p[i];
    o.pos = vec4(xy, 0.0, 1.0);
    o.uv = vec2(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return o;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

fn hash11(x: f32) -> f32 {
    return fract(sin(x * 127.1) * 43758.5453);
}

@fragment
fn fs_bright(in: VsOut) -> @location(0) vec4<f32> {
    let d = u.src.xy * 0.5;
    let c = (textureSampleLevel(tex_scene, samp, in.uv + vec2(-d.x, -d.y), 0.0).rgb
        + textureSampleLevel(tex_scene, samp, in.uv + vec2(d.x, -d.y), 0.0).rgb
        + textureSampleLevel(tex_scene, samp, in.uv + vec2(-d.x, d.y), 0.0).rgb
        + textureSampleLevel(tex_scene, samp, in.uv + vec2(d.x, d.y), 0.0).rgb) * 0.25;
    let thr = clamp(u.fx.y, 0.0, 0.99);
    let k = max(luma(c) - thr, 0.0) / (1.0 - thr);
    return vec4(c * k, 1.0);
}

@fragment
fn fs_down(in: VsOut) -> @location(0) vec4<f32> {
    // Source for the downsample passes is bound as `tex_scene` slot (see Rust side).
    let d = u.src.xy;
    var c = textureSampleLevel(tex_scene, samp, in.uv, 0.0).rgb * 4.0;
    c += textureSampleLevel(tex_scene, samp, in.uv + vec2(-d.x, -d.y), 0.0).rgb;
    c += textureSampleLevel(tex_scene, samp, in.uv + vec2(d.x, -d.y), 0.0).rgb;
    c += textureSampleLevel(tex_scene, samp, in.uv + vec2(-d.x, d.y), 0.0).rgb;
    c += textureSampleLevel(tex_scene, samp, in.uv + vec2(d.x, d.y), 0.0).rgb;
    return vec4(c * 0.125, 1.0);
}

// Barrel distortion: k = 0 is the identity.
fn warp(uv: vec2<f32>, k: f32) -> vec2<f32> {
    let c = uv * 2.0 - 1.0;
    let w = c * (1.0 + k * 0.22 * vec2(c.y * c.y, c.x * c.x));
    // Shrink slightly so the bulged edges stay mostly on screen.
    return w / (1.0 + k * 0.06) * 0.5 + 0.5;
}

fn sample_scene(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(tex_scene, samp, uv, 0.0).rgb;
}

@fragment
fn fs_post(in: VsOut) -> @location(0) vec4<f32> {
    let t = clamp(u.res_time.w, 0.0, 1.0);
    let glitch = (1.0 - t) * (1.0 - t);

    var uv = warp(in.uv, u.fx.z);

    // Page-transition glitch: horizontal tearing in bands that fades out as `t` -> 1.
    if (glitch > 0.0) {
        let band = floor(in.uv.y * 48.0);
        let n = hash11(band + floor(u.res_time.z * 24.0));
        uv.x += (n - 0.5) * 0.06 * glitch;
    }

    // Chromatic aberration, growing towards the edges.
    let off = (uv - vec2(0.5)) * u.fx.w * 0.006;
    var col = vec3(
        sample_scene(uv + off).r,
        sample_scene(uv).g,
        sample_scene(uv - off).b,
    );

    // Bloom: three blurred levels, bilinear-upsampled by the sampler.
    let bloom = textureSampleLevel(tex_b1, samp, uv, 0.0).rgb * 0.45
        + textureSampleLevel(tex_b2, samp, uv, 0.0).rgb * 0.35
        + textureSampleLevel(tex_b3, samp, uv, 0.0).rgb * 0.30;
    col += bloom * u.fx.x * 0.9;

    // Colour grading.
    let l = luma(col);
    col = mix(vec3(l), col, u.grade.x);
    col = (col - vec3(0.5)) * u.grade.y + vec3(0.5);
    col *= u.grade.z;

    // Transition: brief dip in brightness while the tear is strong.
    col *= 1.0 - 0.45 * glitch;

    // Outside the bulged screen: black, with a soft edge so the cut is not aliased.
    let inside = step(0.0, uv.x) * step(uv.x, 1.0) * step(0.0, uv.y) * step(uv.y, 1.0);
    let edge = smoothstep(0.0, 0.004, min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)));
    let m = select(1.0, inside * edge, u.fx.z > 0.0);

    return vec4(clamp(col, vec3(0.0), vec3(1.0)) * m, 1.0);
}
