//! wgpu pipelines and egui-wgpu paint callbacks.

use std::num::NonZeroU64;

use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};

use crate::BACKGROUND_WGSL;
use crate::params::{EffectParams, UNIFORM_SIZE};

/// Which effect pass a callback draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// Opaque procedural background (paint *before* UI shapes).
    Background,
    /// Alpha-blended scanlines/vignette/flicker (paint *after* UI shapes).
    Overlay,
}

/// One pass's GPU objects. Each pass has its own uniform buffer so the two callbacks in a frame can carry
/// different parameters without overwriting each other.
struct PassResources {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Everything created by [`register`], stored in egui-wgpu's `callback_resources`.
struct GpuResources {
    background: PassResources,
    overlay: PassResources,
}

impl GpuResources {
    fn pass(&self, pass: Pass) -> &PassResources {
        match pass {
            Pass::Background => &self.background,
            Pass::Overlay => &self.overlay,
        }
    }
}

/// Compiles the shader and creates both pipelines on eframe's device. Call exactly once at start-up.
///
/// The pipelines target `render_state.target_format` with 1 sample and no depth buffer, matching eframe's defaults
/// (`NativeOptions::multisampling = 0`, `depth_buffer = 0`).
pub fn register(render_state: &RenderState) {
    install_effects(
        &render_state.device,
        render_state.target_format,
        &mut render_state.renderer.write().callback_resources,
    );
    tracing::info!(format = ?render_state.target_format, "focus-renderer pipelines registered");
}

/// Builds the background/overlay pipelines for `format` and stores them in `resources`. Used for eframe's own
/// renderer and, with post-processing, for the private inner renderer too.
pub(crate) fn install_effects(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    resources: &mut CallbackResources,
) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("focus_background_shader"),
        source: wgpu::ShaderSource::Wgsl(BACKGROUND_WGSL.into()),
    });

    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("focus_effect_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: NonZeroU64::new(UNIFORM_SIZE as u64),
            },
            count: None,
        }],
    });

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("focus_effect_layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });

    let make =
        |label: &str, fragment_entry: &str, blend: Option<wgpu::BlendState>| -> PassResources {
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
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
                    entry_point: Some(fragment_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            });
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: UNIFORM_SIZE as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &bind_group_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                }],
            });
            PassResources {
                pipeline,
                uniform,
                bind_group,
            }
        };

    let premultiplied = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    };

    let resources_value = GpuResources {
        background: make("focus_background_pass", "fs_background", None),
        overlay: make("focus_overlay_pass", "fs_overlay", Some(premultiplied)),
    };

    resources.insert(resources_value);
    crate::stars::install_stars(device, format, resources);
}

struct EffectCallback {
    pass: Pass,
    params: EffectParams,
}

impl CallbackTrait for EffectCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(gpu) = resources.get::<GpuResources>() {
            queue.write_buffer(&gpu.pass(self.pass).uniform, 0, &self.params.to_bytes());
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        // If `register` was never called we silently draw nothing: the UI must still work.
        let Some(gpu) = resources.get::<GpuResources>() else {
            return;
        };
        let p = gpu.pass(self.pass);
        render_pass.set_pipeline(&p.pipeline);
        render_pass.set_bind_group(0, &p.bind_group, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

/// Builds an egui paint callback that draws `pass` over `rect` with `params`.
///
/// egui-wgpu sets the viewport to `rect` before calling `paint`, so the shader's UV spans exactly the rectangle.
#[must_use]
pub fn paint_callback(rect: egui::Rect, pass: Pass, params: EffectParams) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(rect, EffectCallback { pass, params })
}
