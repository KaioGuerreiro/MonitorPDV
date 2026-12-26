use bytes::Bytes;
use monitor_core::{CameraFit, VideoFrame};
use monitor_gpu::{wgpu, VideoGpuRegistry};

fn render_offscreen(frame: &VideoFrame, slot_id: &str) -> [u8; 4] {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .or_else(|| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
        }))
    })
    .expect("Nenhum adaptador GPU/software disponível");

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
        .expect("Falha ao criar device wgpu");

    let target_fmt = wgpu::TextureFormat::Rgba8Unorm;
    let out_w = 16u32;
    let out_h = 16u32;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen-target"),
        size: wgpu::Extent3d {
            width: out_w,
            height: out_h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: target_fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let mut registry = VideoGpuRegistry::new(&device, target_fmt);
    registry.upload_frame(&device, &queue, slot_id, frame);
    registry.update_uniforms(&queue, slot_id, out_w as f32, out_h as f32, CameraFit::Fill);

    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (256 * out_h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        registry.render_slot(&mut pass, slot_id);
    }

    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &readback_buf,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(out_h),
            },
        },
        wgpu::Extent3d {
            width: out_w,
            height: out_h,
            depth_or_array_layers: 1,
        },
    );

    queue.submit(Some(encoder.finish()));
    let slice = readback_buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::Maintain::Wait);
    let data = slice.get_mapped_range();
    // Sample center pixel (8, 8)
    let off = 8 * 256 + 8 * 4;
    let px = [data[off], data[off + 1], data[off + 2], data[off + 3]];
    drop(data);
    readback_buf.unmap();
    px
}

#[test]
fn test_gpu_shaders_yv12_nv12_rgba() {
    let w = 16u32;
    let h = 16u32;

    // 1. RGBA solid green (20, 200, 40)
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&[20, 200, 40, 255]);
    }
    let px_rgba = render_offscreen(&VideoFrame::rgba(w, h, Bytes::from(rgba), 1), "rgba");
    assert!((px_rgba[0] as i32 - 20).abs() <= 2, "RGBA R={:?}", px_rgba);
    assert!((px_rgba[1] as i32 - 200).abs() <= 2, "RGBA G={:?}", px_rgba);
    assert!((px_rgba[2] as i32 - 40).abs() <= 2, "RGBA B={:?}", px_rgba);

    // 2. YV12 pure red (BT.601 studio range: Y=81, U=90, V=240; order Y, V, U)
    let mut yv12 = vec![81u8; (w * h) as usize];
    yv12.extend(std::iter::repeat_n(240u8, ((w / 2) * (h / 2)) as usize)); // V
    yv12.extend(std::iter::repeat_n(90u8, ((w / 2) * (h / 2)) as usize)); // U
    let px_yv12 = render_offscreen(&VideoFrame::yv12(w, h, Bytes::from(yv12), 1), "yv12");
    assert!(px_yv12[0] > 235 && px_yv12[1] < 20 && px_yv12[2] < 20, "YV12 red={:?}", px_yv12);

    // 3. NV12 pure blue (BT.601 studio range: Y=41, U=240, V=110; interleaved UV)
    let mut nv12 = vec![41u8; (w * h) as usize];
    for _ in 0..((w / 2) * (h / 2)) {
        nv12.push(240); // U
        nv12.push(110); // V
    }
    let px_nv12 = render_offscreen(&VideoFrame::nv12(w, h, w, Bytes::from(nv12), 1), "nv12");
    assert!(px_nv12[2] > 235 && px_nv12[0] < 20 && px_nv12[1] < 20, "NV12 blue={:?}", px_nv12);
}
