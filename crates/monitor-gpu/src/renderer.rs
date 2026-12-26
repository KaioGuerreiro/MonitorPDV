use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use egui_wgpu::wgpu;
use monitor_core::{CameraFit, PixelFormat, VideoFrame};
use parking_lot::Mutex;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct QuadUniforms {
    pub uv_scale: [f32; 2],
    pub uv_offset: [f32; 2],
    pub mode: u32,
    pub _pad0: u32,
    pub _pad1: u32,
    pub _pad2: u32,
}

pub fn compute_fit_uniforms(
    src_w: u32,
    src_h: u32,
    dst_w: f32,
    dst_h: f32,
    fit: CameraFit,
) -> QuadUniforms {
    if src_w == 0 || src_h == 0 || dst_w <= 0.0 || dst_h <= 0.0 || fit == CameraFit::Fill {
        return QuadUniforms {
            uv_scale: [1.0, 1.0],
            uv_offset: [0.0, 0.0],
            mode: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }

    let src_aspect = (src_w as f32) / (src_h as f32);
    let dst_aspect = dst_w / dst_h;

    match fit {
        CameraFit::Cover => {
            if src_aspect > dst_aspect {
                let scale_x = dst_aspect / src_aspect;
                QuadUniforms {
                    uv_scale: [scale_x, 1.0],
                    uv_offset: [(1.0 - scale_x) * 0.5, 0.0],
                    mode: 0,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                }
            } else {
                let scale_y = src_aspect / dst_aspect;
                QuadUniforms {
                    uv_scale: [1.0, scale_y],
                    uv_offset: [0.0, (1.0 - scale_y) * 0.5],
                    mode: 0,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                }
            }
        }
        CameraFit::Contain => {
            if src_aspect > dst_aspect {
                let scale_y = src_aspect / dst_aspect;
                QuadUniforms {
                    uv_scale: [1.0, scale_y],
                    uv_offset: [0.0, (1.0 - scale_y) * 0.5],
                    mode: 1,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                }
            } else {
                let scale_x = dst_aspect / src_aspect;
                QuadUniforms {
                    uv_scale: [scale_x, 1.0],
                    uv_offset: [(1.0 - scale_x) * 0.5, 0.0],
                    mode: 1,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                }
            }
        }
        CameraFit::Fill => unreachable!(),
    }
}

struct SlotGpuState {
    format: PixelFormat,
    width: u32,
    height: u32,
    last_seq: u64,
    plane0: wgpu::Texture,
    plane1: Option<wgpu::Texture>,
    plane2: Option<wgpu::Texture>,
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub struct VideoGpuRegistry {
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline_yv12: wgpu::RenderPipeline,
    pipeline_nv12: wgpu::RenderPipeline,
    pipeline_rgba: wgpu::RenderPipeline,
    dummy_tex: wgpu::Texture,
    slots: HashMap<String, SlotGpuState>,
    target_format: wgpu::TextureFormat,
}

impl VideoGpuRegistry {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("monitor-video-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/video.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("monitor-video-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("monitor-video-pipeline-layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let make_pipeline = |entry: &str, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("monitor-video-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let dummy_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("monitor-dummy-tex"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        Self {
            pipeline_yv12: make_pipeline("fs_yv12", "monitor-pipeline-yv12"),
            pipeline_nv12: make_pipeline("fs_nv12", "monitor-pipeline-nv12"),
            pipeline_rgba: make_pipeline("fs_rgba", "monitor-pipeline-rgba"),
            bind_group_layout,
            sampler,
            dummy_tex,
            slots: HashMap::new(),
            target_format,
        }
    }

    pub fn target_format(&self) -> wgpu::TextureFormat {
        self.target_format
    }

    pub fn remove_slot(&mut self, slot_id: &str) {
        self.slots.remove(slot_id);
    }

    pub fn retain_slots(&mut self, keep: &std::collections::HashSet<String>) {
        self.slots.retain(|k, _| keep.contains(k));
    }

    pub fn upload_frame(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot_id: &str, frame: &VideoFrame) {
        if frame.width == 0 || frame.height == 0 {
            return;
        }
        let needs_recreate = match self.slots.get(slot_id) {
            Some(s) => s.format != frame.format || s.width != frame.width || s.height != frame.height,
            None => true,
        };

        if needs_recreate {
            let new_state = self.create_slot_state(device, frame.format, frame.width, frame.height);
            self.slots.insert(slot_id.to_string(), new_state);
        }

        let state = self.slots.get_mut(slot_id).unwrap();
        if state.last_seq == frame.seq && !needs_recreate {
            return;
        }

        let w = frame.width;
        let h = frame.height;
        match frame.format {
            PixelFormat::Yv12 => {
                let cw = (w / 2).max(1);
                let ch = (h / 2).max(1);
                let y_size = (w * h) as usize;
                let uv_size = (cw * ch) as usize;
                if frame.data.len() >= y_size + uv_size * 2 {
                    write_tex_plane(queue, &state.plane0, w, h, w, &frame.data[..y_size]);
                    // PlayCtrl T_YV12: plane1 = V, plane2 = U
                    if let Some(p1) = &state.plane1 {
                        write_tex_plane(
                            queue,
                            p1,
                            cw,
                            ch,
                            cw,
                            &frame.data[y_size..y_size + uv_size],
                        );
                    }
                    if let Some(p2) = &state.plane2 {
                        write_tex_plane(
                            queue,
                            p2,
                            cw,
                            ch,
                            cw,
                            &frame.data[y_size + uv_size..y_size + uv_size * 2],
                        );
                    }
                }
            }
            PixelFormat::Nv12 => {
                let stride = frame.stride.max(w);
                let cw = (w / 2).max(1);
                let ch = (h / 2).max(1);
                let y_size = (stride * h) as usize;
                let uv_bytes = (stride * ch) as usize;
                if frame.data.len() >= y_size + uv_bytes {
                    write_tex_plane(queue, &state.plane0, w, h, stride, &frame.data[..y_size]);
                    if let Some(p1) = &state.plane1 {
                        write_tex_plane(
                            queue,
                            p1,
                            cw,
                            ch,
                            stride,
                            &frame.data[y_size..y_size + uv_bytes],
                        );
                    }
                }
            }
            PixelFormat::Rgba => {
                let stride = w * 4;
                let total = (stride * h) as usize;
                if frame.data.len() >= total {
                    write_tex_plane(queue, &state.plane0, w, h, stride, &frame.data[..total]);
                }
            }
        }
        state.last_seq = frame.seq;
    }

    pub fn update_uniforms(&self, queue: &wgpu::Queue, slot_id: &str, dst_w: f32, dst_h: f32, fit: CameraFit) {
        if let Some(state) = self.slots.get(slot_id) {
            let uniforms = compute_fit_uniforms(state.width, state.height, dst_w, dst_h, fit);
            queue.write_buffer(&state.uniform_buf, 0, bytemuck::bytes_of(&uniforms));
        }
    }

    pub fn render_slot(&self, pass: &mut wgpu::RenderPass<'_>, slot_id: &str) {
        let Some(state) = self.slots.get(slot_id) else {
            return;
        };
        let pipeline = match state.format {
            PixelFormat::Yv12 => &self.pipeline_yv12,
            PixelFormat::Nv12 => &self.pipeline_nv12,
            PixelFormat::Rgba => &self.pipeline_rgba,
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &state.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }

    fn create_slot_state(
        &self,
        device: &wgpu::Device,
        format: PixelFormat,
        width: u32,
        height: u32,
    ) -> SlotGpuState {
        let mk_tex = |w: u32, h: u32, fmt: wgpu::TextureFormat, label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w.max(1),
                    height: h.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };

        let cw = (width / 2).max(1);
        let ch = (height / 2).max(1);
        let (plane0, plane1, plane2) = match format {
            PixelFormat::Yv12 => (
                mk_tex(width, height, wgpu::TextureFormat::R8Unorm, "yv12-y"),
                Some(mk_tex(cw, ch, wgpu::TextureFormat::R8Unorm, "yv12-v")),
                Some(mk_tex(cw, ch, wgpu::TextureFormat::R8Unorm, "yv12-u")),
            ),
            PixelFormat::Nv12 => (
                mk_tex(width, height, wgpu::TextureFormat::R8Unorm, "nv12-y"),
                Some(mk_tex(cw, ch, wgpu::TextureFormat::Rg8Unorm, "nv12-uv")),
                None,
            ),
            PixelFormat::Rgba => (
                mk_tex(width, height, wgpu::TextureFormat::Rgba8Unorm, "rgba-tex"),
                None,
                None,
            ),
        };

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("monitor-quad-uniform"),
            size: std::mem::size_of::<QuadUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let v0 = plane0.create_view(&wgpu::TextureViewDescriptor::default());
        let v1 = plane1
            .as_ref()
            .unwrap_or(&self.dummy_tex)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let v2 = plane2
            .as_ref()
            .unwrap_or(&self.dummy_tex)
            .create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("monitor-video-bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&v0),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&v1),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&v2),
                },
            ],
        });

        SlotGpuState {
            format,
            width,
            height,
            last_seq: u64::MAX,
            plane0,
            plane1,
            plane2,
            uniform_buf,
            bind_group,
        }
    }
}

fn write_tex_plane(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    bytes_per_row: u32,
    data: &[u8],
) {
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: NonZeroU32::new(bytes_per_row).map(|v| v.get()),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

/// Shared handle stored inside `egui_wgpu::Renderer::callback_resources`.
pub type SharedVideoRegistry = Arc<Mutex<VideoGpuRegistry>>;

/// `egui_wgpu::CallbackTrait` implementation for rendering a single video/VNC pane directly on GPU.
pub struct VideoPaintCallback {
    pub slot_id: String,
    pub frame: Option<VideoFrame>,
    pub fit: CameraFit,
    pub dst_width: f32,
    pub dst_height: f32,
}

impl egui_wgpu::CallbackTrait for VideoPaintCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(shared) = callback_resources.get::<SharedVideoRegistry>() {
            let mut reg = shared.lock();
            if let Some(frame) = &self.frame {
                reg.upload_frame(device, queue, &self.slot_id, frame);
            }
            reg.update_uniforms(queue, &self.slot_id, self.dst_width, self.dst_height, self.fit);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(shared) = callback_resources.get::<SharedVideoRegistry>() {
            let reg = shared.lock();
            reg.render_slot(render_pass, &self.slot_id);
        }
    }
}
