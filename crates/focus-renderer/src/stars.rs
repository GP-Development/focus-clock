//! GPU point-sprite clouds for the STARS page (M8, ADR-0013).
//!
//! The UI hands over, per layer, an `Arc` of vertices (uploaded once and cached by key/revision) plus a small
//! uniform block (matrix, exposure…). Uniforms are serialised with safe `f32::to_ne_bytes` — no `bytemuck`, no
//! `unsafe` (workspace policy). The shader lives in `assets/shaders/stars.wgsl`.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::Arc;

use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};

use crate::STARS_WGSL;

/// Size in bytes of the uniform block (mat4 + 4 × vec4).
pub const STARS_UNIFORM_SIZE: usize = 128;
/// Size in bytes of one vertex: `vec3<f32>` + `rgba8` + `f32`.
pub const STARS_VERTEX_SIZE: usize = 20;
/// Most vertices accepted per cloud (a guard against an absurd upload).
pub const MAX_CLOUD_VERTICES: usize = 2_000_000;

/// One vertex of a point cloud.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StarVertex {
    /// Position in the cloud's units.
    pub pos: [f32; 3],
    /// Straight RGBA.
    pub rgba: [u8; 4],
    /// Absolute magnitude (star mode) or radius (glow mode).
    pub param: f32,
}

/// An immutable, shareable cloud. `key` identifies the GPU buffer; bump `revision` to force a re-upload.
#[derive(Debug)]
pub struct CloudData {
    /// Stable identifier of the layer.
    pub key: u32,
    /// Content version.
    pub revision: u64,
    /// The vertices.
    pub vertices: Vec<StarVertex>,
}

/// Per-draw parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudParams {
    /// Column-major matrix: cloud units → clip space.
    pub mvp: [f32; 16],
    /// `(origin − eye) / unit`.
    pub rel: [f32; 3],
    /// Parsecs per cloud unit.
    pub unit_pc: f32,
    /// Viewport size, pixels.
    pub viewport: [f32; 2],
    /// Focal length, pixels.
    pub focal_px: f32,
    /// Layer opacity `0..=1`.
    pub opacity: f32,
    /// `true` = glow sprites, `false` = magnitude-based stars.
    pub glow: bool,
    /// Magnitude that maps to full brightness (stars).
    pub mag_limit: f32,
    /// Star size multiplier.
    pub size_scale: f32,
    /// Glow gain.
    pub glow_gain: f32,
    /// Smallest sprite, pixels.
    pub min_px: f32,
    /// Largest sprite, pixels.
    pub max_px: f32,
}

impl CloudParams {
    /// Serialises to the WGSL `Params` layout. Non-finite values become `0.0` so a bad number can't reach the GPU.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; STARS_UNIFORM_SIZE] {
        let mut f = [0.0f32; 32];
        f[..16].copy_from_slice(&self.mvp);
        f[16..19].copy_from_slice(&self.rel);
        f[19] = self.unit_pc;
        f[20] = self.viewport[0];
        f[21] = self.viewport[1];
        f[22] = self.focal_px;
        f[23] = self.opacity.clamp(0.0, 1.0);
        f[24] = if self.glow { 1.0 } else { 0.0 };
        f[25] = self.mag_limit;
        f[26] = self.size_scale;
        f[27] = self.glow_gain;
        f[28] = self.min_px.max(0.5);
        f[29] = self.max_px.clamp(1.0, 256.0);
        let mut out = [0u8; STARS_UNIFORM_SIZE];
        for (chunk, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(f) {
            chunk.copy_from_slice(&(if v.is_finite() { v } else { 0.0 }).to_ne_bytes());
        }
        out
    }
}

/// One layer to draw this frame.
#[derive(Debug, Clone)]
pub struct LayerDraw {
    /// The vertices.
    pub cloud: Arc<CloudData>,
    /// Uniforms.
    pub params: CloudParams,
}

fn vertex_bytes(v: &[StarVertex]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * STARS_VERTEX_SIZE);
    for p in v {
        for c in p.pos {
            out.extend_from_slice(&(if c.is_finite() { c } else { 0.0 }).to_ne_bytes());
        }
        out.extend_from_slice(&p.rgba);
        out.extend_from_slice(&(if p.param.is_finite() { p.param } else { 0.0 }).to_ne_bytes());
    }
    out
}

struct LayerGpu {
    revision: u64,
    count: u32,
    vertices: wgpu::Buffer,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

struct StarsGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    layers: HashMap<u32, LayerGpu>,
}

/// Builds the pipeline for `format` and stores it in `resources` (eframe's renderer and the post-processing one).
pub(crate) fn install_stars(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    resources: &mut CallbackResources,
) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("focus_stars_shader"),
        source: wgpu::ShaderSource::Wgsl(STARS_WGSL.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("focus_stars_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: NonZeroU64::new(STARS_UNIFORM_SIZE as u64),
            },
            count: None,
        }],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("focus_stars_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let additive = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32];
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("focus_stars_pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: STARS_VERTEX_SIZE as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState {
                    color: additive,
                    alpha: additive,
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });
    resources.insert(StarsGpu {
        pipeline,
        layout,
        layers: HashMap::new(),
    });
}

struct StarsCallback {
    layers: Vec<LayerDraw>,
}

impl CallbackTrait for StarsCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<StarsGpu>() else {
            return Vec::new();
        };
        for layer in &self.layers {
            let cloud = &layer.cloud;
            if cloud.vertices.is_empty() || cloud.vertices.len() > MAX_CLOUD_VERTICES {
                continue;
            }
            let stale = gpu.layers.get(&cloud.key).is_none_or(|g| {
                g.revision != cloud.revision || g.count as usize != cloud.vertices.len()
            });
            if stale {
                let bytes = vertex_bytes(&cloud.vertices);
                let vertices = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("focus_stars_vertices"),
                    size: bytes.len() as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&vertices, 0, &bytes);
                let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("focus_stars_uniform"),
                    size: STARS_UNIFORM_SIZE as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("focus_stars_bind"),
                    layout: &gpu.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    }],
                });
                gpu.layers.insert(
                    cloud.key,
                    LayerGpu {
                        revision: cloud.revision,
                        count: cloud.vertices.len() as u32,
                        vertices,
                        uniform,
                        bind_group,
                    },
                );
            }
            if let Some(g) = gpu.layers.get(&cloud.key) {
                queue.write_buffer(&g.uniform, 0, &layer.params.to_bytes());
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<StarsGpu>() else {
            return;
        };
        render_pass.set_pipeline(&gpu.pipeline);
        for layer in &self.layers {
            if layer.params.opacity <= 0.0 {
                continue;
            }
            let Some(g) = gpu.layers.get(&layer.cloud.key) else {
                continue;
            };
            render_pass.set_bind_group(0, &g.bind_group, &[]);
            render_pass.set_vertex_buffer(0, g.vertices.slice(..));
            render_pass.draw(0..6, 0..g.count);
        }
    }
}

/// Builds the paint callback drawing `layers` over `rect` (egui-wgpu sets the viewport to `rect`).
#[must_use]
pub fn stars_callback(rect: egui::Rect, layers: Vec<LayerDraw>) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(rect, StarsCallback { layers })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> CloudParams {
        CloudParams {
            mvp: [1.0; 16],
            rel: [2.0, 3.0, 4.0],
            unit_pc: 5.0,
            viewport: [800.0, 600.0],
            focal_px: 700.0,
            opacity: 0.5,
            glow: true,
            mag_limit: 6.5,
            size_scale: 1.5,
            glow_gain: 2.0,
            min_px: 1.5,
            max_px: 40.0,
        }
    }

    fn f32_at(b: &[u8], i: usize) -> f32 {
        f32::from_ne_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    }

    #[test]
    fn uniform_layout_matches_the_wgsl_struct() {
        let b = params().to_bytes();
        assert_eq!(b.len(), STARS_UNIFORM_SIZE);
        assert_eq!(f32_at(&b, 15), 1.0, "last matrix element");
        assert_eq!(
            [
                f32_at(&b, 16),
                f32_at(&b, 17),
                f32_at(&b, 18),
                f32_at(&b, 19)
            ],
            [2.0, 3.0, 4.0, 5.0]
        );
        assert_eq!(
            [
                f32_at(&b, 20),
                f32_at(&b, 21),
                f32_at(&b, 22),
                f32_at(&b, 23)
            ],
            [800.0, 600.0, 700.0, 0.5]
        );
        assert_eq!(
            [
                f32_at(&b, 24),
                f32_at(&b, 25),
                f32_at(&b, 26),
                f32_at(&b, 27)
            ],
            [1.0, 6.5, 1.5, 2.0]
        );
        assert_eq!([f32_at(&b, 28), f32_at(&b, 29)], [1.5, 40.0]);
    }

    #[test]
    fn non_finite_values_never_reach_the_gpu() {
        let mut p = params();
        p.mvp[3] = f32::NAN;
        p.rel[0] = f32::INFINITY;
        p.mag_limit = f32::NEG_INFINITY;
        p.opacity = f32::NAN;
        let b = p.to_bytes();
        for i in 0..32 {
            assert!(f32_at(&b, i).is_finite(), "float {i}");
        }
        let v = [StarVertex {
            pos: [f32::NAN, 1.0, f32::INFINITY],
            rgba: [1, 2, 3, 4],
            param: f32::NAN,
        }];
        let bytes = vertex_bytes(&v);
        assert_eq!(bytes.len(), STARS_VERTEX_SIZE);
        assert!((0..3).all(|i| f32_at(&bytes, i).is_finite()) && f32_at(&bytes, 4).is_finite());
        assert_eq!(&bytes[12..16], &[1, 2, 3, 4]);
    }

    #[test]
    fn sprite_size_limits_are_clamped() {
        let mut p = params();
        p.min_px = -5.0;
        p.max_px = 1.0e9;
        let b = p.to_bytes();
        assert_eq!(f32_at(&b, 28), 0.5);
        assert_eq!(f32_at(&b, 29), 256.0);
    }
}
