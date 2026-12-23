//! The same picture as in `video.rs`, for iPhones, which have Metal instead of OpenGL.

use crate::video::{Cover, Pool};
use eframe::egui::{PaintCallback, PaintCallbackInfo};
use eframe::egui_wgpu::{Callback, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use eframe::wgpu;

/// What pictures are drawn with.
pub type Gpu = RenderState;

pub fn gpu_at_start<'a>(cc: &'a eframe::CreationContext<'_>) -> Option<&'a Gpu> {
    cc.wgpu_render_state.as_ref()
}

pub fn gpu_of(frame: &eframe::Frame) -> Option<&Gpu> {
    frame.wgpu_render_state()
}

const SHADER: &str = r"
struct Look {
    crop: vec4<f32>,
    size: vec2<f32>,
    pool: vec2<f32>,
    radius: f32,
}
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_: sampler;
@group(0) @binding(2) var<uniform> look: Look;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec2<f32>,
}

@vertex
fn corner(@builtin(vertex_index) i: u32) -> Corner {
    let p = vec2<f32>(f32((i & 1u) * 2u), f32(i & 2u));
    var c: Corner;
    c.at = vec2<f32>(p.x, 1.0 - p.y);
    c.position = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    return c;
}

@fragment
fn light(in: Corner) -> @location(0) vec4<f32> {
    let c = textureSample(picture, smooth_, look.crop.xy + in.at * look.crop.zw).rgb;
    let grey = dot(c, vec3<f32>(0.30, 0.59, 0.11));
    let dim = mix(vec3<f32>(grey), c, 0.45) * vec3<f32>(0.27, 0.31, 0.35);
    let d = length(in.at * look.size - look.pool);
    let lit = 1.0 - smoothstep(look.radius * 0.86, look.radius * 1.05 + 1.0, d);
    // The warm edge a small lens throws.
    let rim = lit * smoothstep(look.radius * 0.60, look.radius * 0.92, d) * step(look.radius, length(look.size));
    return vec4<f32>(mix(dim, c + rim * vec3<f32>(0.055, 0.040, 0.0), lit), 1.0);
}";

/// Bytes of `Look`: nine numbers, filled up to a multiple of 16.
const LOOK: u64 = 48;

/// Kept by egui's renderer, because it draws outside of the app's own code.
struct Tools {
    pipeline: wgpu::RenderPipeline,
    look: wgpu::Buffer,
    /// The current picture together with its sampler and `look`.
    bound: Option<wgpu::BindGroup>,
}

pub struct Picture {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    look: wgpu::Buffer,
    texture: Option<wgpu::Texture>,
    size: (u32, u32),
}

impl Picture {
    pub fn new(gpu: &Gpu) -> Result<Self, String> {
        let device = &gpu.device;
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("picture"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(LOOK),
                    },
                ),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("picture"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("picture"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("picture"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("corner"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("light"),
                targets: &[Some(gpu.target_format.into())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let look = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture"),
            size: LOOK,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let tools = Tools { pipeline, look: look.clone(), bound: None };
        gpu.renderer.write().callback_resources.insert(tools);
        Ok(Self { layout, sampler, look, texture: None, size: (0, 0) })
    }

    pub fn is_empty(&self) -> bool {
        self.size.0 == 0
    }

    pub fn aspect(&self) -> f32 {
        self.size.0 as f32 / self.size.1.max(1) as f32
    }

    pub fn clear(&mut self) {
        self.size = (0, 0);
    }

    pub fn load_rgba(&mut self, gpu: &Gpu, w: u32, h: u32, px: &[u8]) {
        assert!(px.len() >= (w * h * 4) as usize);
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        if self.texture.as_ref().is_none_or(|t| t.size() != size) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("picture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bound = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("picture"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry { binding: 2, resource: self.look.as_entire_binding() },
                ],
            });
            if let Some(tools) = gpu.renderer.write().callback_resources.get_mut::<Tools>() {
                tools.bound = Some(bound);
            }
            self.texture = Some(texture);
        }
        if let Some(texture) = &self.texture {
            gpu.queue.write_texture(
                texture.as_image_copy(),
                &px[..(w * h * 4) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                size,
            );
        }
        self.size = (w, h);
    }

    pub fn paint(&self, cover: &Cover, pool: Pool) -> PaintCallback {
        let (crop, rect) = (cover.crop(), cover.screen);
        let center = pool.center - rect.min;
        let numbers = [
            crop[0],
            crop[1],
            crop[2],
            crop[3],
            rect.width(),
            rect.height(),
            center.x,
            center.y,
            pool.radius.max(0.001),
            0.0,
            0.0,
            0.0,
        ];
        let mut look = [0; LOOK as usize];
        for (to, n) in look.chunks_exact_mut(4).zip(numbers) {
            to.copy_from_slice(&n.to_le_bytes());
        }
        Callback::new_paint_callback(rect, Draw { look })
    }
}

struct Draw {
    look: [u8; LOOK as usize],
}

impl CallbackTrait for Draw {
    fn prepare(
        &self,
        _: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        kept: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(tools) = kept.get::<Tools>() {
            queue.write_buffer(&tools.look, 0, &self.look);
        }
        vec![]
    }

    fn paint(&self, _: PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, kept: &CallbackResources) {
        let Some(tools) = kept.get::<Tools>() else { return };
        let Some(bound) = &tools.bound else { return };
        pass.set_pipeline(&tools.pipeline);
        pass.set_bind_group(0, bound, &[]);
        pass.draw(0..3, 0..1);
    }
}
