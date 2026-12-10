//! Post-processing of the finished UI frame (M6, ADR-0011).
//!
//! egui-wgpu draws everything in one render pass straight into the swapchain, so the composited UI is never
//! available as a texture. The application therefore intercepts the frame in `eframe::App::output_hook`, tessellates
//! the shapes itself and hands them to [`post_callback`]; this module renders them in
//! `CallbackTrait::prepare` with a private [`egui_wgpu::Renderer`] into an offscreen texture. A bloom chain and a
//! composite pass (CRT curvature, aberration, bloom, grading, transition glitch) then draw that texture into
//! eframe's own pass. Still **one device, one queue, one swapchain**.

use std::num::NonZeroU64;

use egui_wgpu::wgpu;
use egui_wgpu::{
    CallbackResources, CallbackTrait, RenderState, Renderer, RendererOptions, ScreenDescriptor,
};

use crate::POST_WGSL;

/// Size in bytes of the post-processing uniform block (four `vec4<f32>`).
pub const POST_UNIFORM_SIZE: usize = 64;

/// Bloom levels (1/2, 1/4, 1/8 of the frame size).
const LEVELS: usize = 3;

/// Per-frame post-processing parameters. Every field is sanitised by [`PostParams::to_bytes`], so a bad value can
/// neither poison the pipeline with NaNs nor produce an out-of-range effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostParams {
    /// Animation time in seconds.
    pub time_s: f32,
    /// Page-transition progress: `0` = just switched, `1` = finished (no glitch).
    pub transition: f32,
    /// Bloom strength `0..=1`.
    pub bloom: f32,
    /// Bloom luminance threshold `0..=1`.
    pub bloom_threshold: f32,
    /// CRT curvature `0..=1`.
    pub curvature: f32,
    /// Chromatic aberration `0..=1`.
    pub aberration: f32,
    /// Saturation multiplier `0..=2`.
    pub saturation: f32,
    /// Contrast multiplier `0.5..=1.5`.
    pub contrast: f32,
    /// Brightness multiplier `0.5..=1.5`.
    pub brightness: f32,
}

impl Default for PostParams {
    /// The neutral settings: the composite is (almost) a straight copy.
    fn default() -> Self {
        Self {
            time_s: 0.0,
            transition: 1.0,
            bloom: 0.0,
            bloom_threshold: 0.55,
            curvature: 0.0,
            aberration: 0.0,
            saturation: 1.0,
            contrast: 1.0,
            brightness: 1.0,
        }
    }
}

fn clean(v: f32, lo: f32, hi: f32, neutral: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        neutral
    }
}

impl PostParams {
    /// Serialises to the WGSL `Post` layout for a target of `size_px` whose pass source has `src_texel` size.
    #[must_use]
    pub fn to_bytes(&self, size_px: [f32; 2], src_texel: [f32; 2]) -> [u8; POST_UNIFORM_SIZE] {
        let d = Self::default();
        let vec4s: [[f32; 4]; 4] = [
            [
                clean(size_px[0], 1.0, 16_384.0, 1.0),
                clean(size_px[1], 1.0, 16_384.0, 1.0),
                clean(self.time_s, 0.0, 262_144.0, 0.0),
                clean(self.transition, 0.0, 1.0, 1.0),
            ],
            [
                clean(self.bloom, 0.0, 1.0, d.bloom),
                clean(self.bloom_threshold, 0.0, 1.0, d.bloom_threshold),
                clean(self.curvature, 0.0, 1.0, d.curvature),
                clean(self.aberration, 0.0, 1.0, d.aberration),
            ],
            [
                clean(self.saturation, 0.0, 2.0, d.saturation),
                clean(self.contrast, 0.5, 1.5, d.contrast),
                clean(self.brightness, 0.5, 1.5, d.brightness),
                0.0,
            ],
            [
                clean(src_texel[0], 0.0, 1.0, 0.0),
                clean(src_texel[1], 0.0, 1.0, 0.0),
                0.0,
                0.0,
            ],
        ];
        let mut out = [0_u8; POST_UNIFORM_SIZE];
        for (i, v) in vec4s.iter().flatten().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
        }
        out
    }
}

/// Mirrors a frame's texture deltas (font atlas, images) into the private inner renderer so it can draw the same
/// UI as eframe's own renderer. The caller passes a **clone** of the frame's delta; eframe still uploads the
/// original to its own renderer, so switching post-processing on or off at run time never loses a texture.
///
/// Does nothing if [`register_post`] was never called.
pub fn mirror_textures(render_state: &RenderState, mut delta: egui::TexturesDelta) {
    {
        let mut renderer = render_state.renderer.write();
        if let Some(gpu) = renderer.callback_resources.get_mut::<PostGpu>() {
            for (id, deltas) in &delta.set {
                for d in deltas {
                    gpu.inner
                        .update_texture(&render_state.device, &render_state.queue, *id, d);
                }
            }
            for id in &delta.free {
                gpu.inner.free_texture(id);
            }
        }
    }
    delta.clear(); // a TexturesDelta must not be dropped with work left in it
}

/// One frame of the inner UI, ready to be rendered offscreen.
pub struct PostFrame {
    /// Tessellated inner UI.
    pub jobs: Vec<egui::ClippedPrimitive>,
    /// Pixels per point the inner context tessellated with.
    pub pixels_per_point: f32,
    /// Clear colour of the offscreen target (theme background, gamma space).
    pub clear: [f32; 4],
}

impl std::fmt::Debug for PostFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PostFrame")
            .field("primitives", &self.jobs.len())
            .field("pixels_per_point", &self.pixels_per_point)
            .finish_non_exhaustive()
    }
}

struct Targets {
    size: [u32; 2],
    scene: wgpu::TextureView,
    levels: Vec<wgpu::TextureView>,
    /// bright, down1, down2 (each renders into `levels[i]`), then the composite.
    groups: [wgpu::BindGroup; LEVELS + 1],
    texel: [[f32; 2]; LEVELS + 1],
}

/// Everything created by [`register_post`]; lives in egui-wgpu's `callback_resources`.
struct PostGpu {
    inner: Renderer,
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bright: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    uniforms: [wgpu::Buffer; LEVELS + 1],
    targets: Option<Targets>,
}

/// Creates the post pipelines and the private inner egui renderer. Call once, after [`crate::register`].
///
/// Returns `false` (and logs why) if anything is missing; the caller must then keep post-processing off.
pub fn register_post(render_state: &RenderState) -> bool {
    let device = &render_state.device;
    let format = render_state.target_format;
    let max_dim = device.limits().max_texture_dimension_2d;
    if max_dim < 1024 {
        tracing::warn!(max_dim, "GPU texture limit too small for post-processing");
        return false;
    }

    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("focus_post_shader"),
        source: wgpu::ShaderSource::Wgsl(POST_WGSL.into()),
    });
    let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("focus_post_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(POST_UNIFORM_SIZE as u64),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            tex_entry(2),
            tex_entry(3),
            tex_entry(4),
            tex_entry(5),
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("focus_post_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let make = |label: &str, entry: &str| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_fullscreen"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let uniform = |label: &str| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: POST_UNIFORM_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("focus_post_sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    // The inner renderer draws the UI (and the background/overlay effect callbacks inside it) offscreen.
    let options = RendererOptions {
        dithering: false,
        ..RendererOptions::default()
    };
    let mut inner = Renderer::new(device, format, options);
    crate::gpu::install_effects(device, format, &mut inner.callback_resources);

    let gpu = PostGpu {
        inner,
        format,
        layout,
        sampler,
        bright: make("focus_post_bright", "fs_bright"),
        down: make("focus_post_down", "fs_down"),
        composite: make("focus_post_composite", "fs_post"),
        uniforms: [
            uniform("focus_post_u0"),
            uniform("focus_post_u1"),
            uniform("focus_post_u2"),
            uniform("focus_post_u3"),
        ],
        targets: None,
    };
    render_state.renderer.write().callback_resources.insert(gpu);
    tracing::info!(?format, "focus-renderer post-processing registered");
    true
}

fn make_texture(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    size: [u32; 2],
    label: &str,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size[0].max(1),
                height: size[1].max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

impl PostGpu {
    /// (Re)creates the scene texture, the bloom chain and the bind groups when the frame size changed.
    fn ensure_targets(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let scene = make_texture(device, self.format, size, "focus_post_scene");
        let mut dims = [size; LEVELS];
        let mut levels = Vec::with_capacity(LEVELS);
        let mut cur = size;
        for (i, d) in dims.iter_mut().enumerate() {
            cur = [(cur[0] / 2).max(1), (cur[1] / 2).max(1)];
            *d = cur;
            levels.push(make_texture(
                device,
                self.format,
                cur,
                &format!("focus_post_l{i}"),
            ));
        }
        let group = |label: &str, uniform: &wgpu::Buffer, views: [&wgpu::TextureView; 4]| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(views[1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(views[2]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(views[3]),
                    },
                ],
            })
        };
        // A pass's source fills every slot so no slot ever aliases the pass's own render target.
        let groups = [
            group("focus_post_g0", &self.uniforms[0], [&scene; 4]),
            group("focus_post_g1", &self.uniforms[1], [&levels[0]; 4]),
            group("focus_post_g2", &self.uniforms[2], [&levels[1]; 4]),
            group(
                "focus_post_g3",
                &self.uniforms[3],
                [&scene, &levels[0], &levels[1], &levels[2]],
            ),
        ];
        let texel = |s: [u32; 2]| [1.0 / s[0].max(1) as f32, 1.0 / s[1].max(1) as f32];
        let texels = [texel(size), texel(dims[0]), texel(dims[1]), texel(size)];
        self.targets = Some(Targets {
            size,
            scene,
            levels,
            groups,
            texel: texels,
        });
    }
}

struct PostCallback {
    frame: PostFrame,
    params: PostParams,
}

fn pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    label: &str,
    view: &'a wgpu::TextureView,
    clear: wgpu::Color,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl CallbackTrait for PostCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<PostGpu>() else {
            return Vec::new();
        };
        let max_dim = device.limits().max_texture_dimension_2d;
        let size = [
            screen.size_in_pixels[0].clamp(1, max_dim),
            screen.size_in_pixels[1].clamp(1, max_dim),
        ];
        gpu.ensure_targets(device, size);

        let inner_screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: if self.frame.pixels_per_point.is_finite()
                && self.frame.pixels_per_point > 0.0
            {
                self.frame.pixels_per_point
            } else {
                screen.pixels_per_point
            },
        };
        let user_buffers =
            gpu.inner
                .update_buffers(device, queue, encoder, &self.frame.jobs, &inner_screen);

        let Some(t) = gpu.targets.as_ref() else {
            return user_buffers;
        };
        let clear = wgpu::Color {
            r: f64::from(self.frame.clear[0]),
            g: f64::from(self.frame.clear[1]),
            b: f64::from(self.frame.clear[2]),
            a: 1.0,
        };
        {
            let mut p = pass(encoder, "focus_post_ui", &t.scene, clear).forget_lifetime();
            gpu.inner.render(&mut p, &self.frame.jobs, &inner_screen);
        }
        // Uniforms (one buffer per pass: bright, down1, down2, composite).
        let size_f = [size[0] as f32, size[1] as f32];
        for (i, buf) in gpu.uniforms.iter().enumerate() {
            queue.write_buffer(buf, 0, &self.params.to_bytes(size_f, t.texel[i]));
        }
        // Bloom chain: only when it can be seen.
        if self.params.bloom > 0.0 {
            for (i, (pipeline, level)) in [&gpu.bright, &gpu.down, &gpu.down]
                .into_iter()
                .zip(&t.levels)
                .enumerate()
            {
                let mut p = pass(encoder, "focus_post_bloom", level, wgpu::Color::BLACK);
                p.set_pipeline(pipeline);
                p.set_bind_group(0, &t.groups[i], &[]);
                p.draw(0..3, 0..1);
            }
        }
        user_buffers
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<PostGpu>() else {
            return;
        };
        let Some(t) = gpu.targets.as_ref() else {
            return;
        };
        render_pass.set_pipeline(&gpu.composite);
        render_pass.set_bind_group(0, &t.groups[LEVELS], &[]);
        render_pass.draw(0..3, 0..1);
    }
}

/// Builds the paint callback that renders `frame` offscreen, post-processes it and draws the result over `rect`
/// (which must be the whole window).
#[must_use]
pub fn post_callback(
    rect: egui::Rect,
    frame: PostFrame,
    params: PostParams,
) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(rect, PostCallback { frame, params })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32_at(b: &[u8], i: usize) -> f32 {
        f32::from_ne_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    }

    #[test]
    fn layout_matches_the_documented_vec4_order() {
        let p = PostParams {
            time_s: 3.0,
            transition: 0.25,
            bloom: 0.5,
            bloom_threshold: 0.6,
            curvature: 0.1,
            aberration: 0.2,
            saturation: 1.2,
            contrast: 1.1,
            brightness: 0.9,
        };
        let b = p.to_bytes([1920.0, 1080.0], [0.5, 0.25]);
        assert_eq!(b.len(), POST_UNIFORM_SIZE);
        assert_eq!(f32_at(&b, 0), 1920.0);
        assert_eq!(f32_at(&b, 2), 3.0);
        assert_eq!(f32_at(&b, 3), 0.25);
        assert_eq!(f32_at(&b, 4), 0.5);
        assert_eq!(f32_at(&b, 6), 0.1);
        assert_eq!(f32_at(&b, 7), 0.2);
        assert_eq!(f32_at(&b, 8), 1.2);
        assert_eq!(f32_at(&b, 10), 0.9);
        assert_eq!(f32_at(&b, 12), 0.5);
        assert_eq!(f32_at(&b, 13), 0.25);
    }

    #[test]
    fn hostile_values_are_neutralised_or_clamped() {
        let p = PostParams {
            time_s: f32::NAN,
            transition: f32::INFINITY,
            bloom: 99.0,
            bloom_threshold: -5.0,
            curvature: f32::NEG_INFINITY,
            aberration: f32::NAN,
            saturation: 1e30,
            contrast: 0.0,
            brightness: f32::NAN,
        };
        let b = p.to_bytes([f32::NAN, 1e9], [f32::NAN, -1.0]);
        for i in 0..16 {
            assert!(f32_at(&b, i).is_finite(), "slot {i}");
        }
        assert_eq!(f32_at(&b, 0), 1.0, "NaN size falls back to 1 px");
        assert_eq!(f32_at(&b, 1), 16_384.0);
        assert_eq!(f32_at(&b, 3), 1.0, "bad transition = finished");
        assert_eq!(f32_at(&b, 4), 1.0);
        assert_eq!(f32_at(&b, 5), 0.0);
        assert_eq!(f32_at(&b, 6), 0.0);
        assert_eq!(f32_at(&b, 8), 2.0);
        assert_eq!(f32_at(&b, 9), 0.5);
        assert_eq!(f32_at(&b, 10), 1.0, "NaN brightness = neutral");
    }
}
