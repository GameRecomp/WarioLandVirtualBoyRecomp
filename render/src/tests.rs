// SPDX-License-Identifier: MIT
//! The renderer against the reference compositor: at 1× with no tilt each eye's picture must be
//! the hardware's, pixel for pixel. Needs a GPU (or a software adapter); skipped without one.

use super::*;
use rc_hw::scene::{compose, Eye};

fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: None,
        ..Default::default()
    }))
    .ok()?;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
}

fn render(device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene, view: View) -> Vec<u32> {
    render_with(device, queue, scene, view, &[])
}

fn render_with(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scene: &Scene,
    view: View,
    circles: &[Circle],
) -> Vec<u32> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (w, h) = (EYE_W as u32, EYE_H as u32);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = texture.create_view(&Default::default());
    let mut r = Renderer::new(device, format);
    r.prepare(device, queue, scene);
    let mut enc = device.create_command_encoder(&Default::default());
    let target = Target {
        view: &target_view,
        width: w,
        height: h,
    };
    r.draw(queue, &mut enc, &target, view, Camera::default());
    r.draw_overlay(queue, &mut enc, &target, circles);
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(w * h * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &out,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    out.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let view = out.slice(..).get_mapped_range().unwrap();
    bytemuck::cast_slice::<u8, u32>(&view).to_vec()
}

#[test]
fn each_eye_equals_the_reference() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let scene = demo::Demo::new().scene(37);
    for (view, eye) in [(View::Left, Eye::Left), (View::Right, Eye::Right)] {
        let got = render(&device, &queue, &scene, view);
        let want: Vec<u32> = compose(&scene, eye)
            .iter()
            .map(|p| p | 0xff00_0000)
            .collect();
        let diff = got.iter().zip(&want).filter(|(a, b)| a != b).count();
        assert_eq!(diff, 0, "{view:?}: {diff} pixels differ");
    }
}

#[test]
fn the_overlay_blends_circles_over_the_picture() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let scene = demo::Demo::new().scene(37);
    let plain = render(&device, &queue, &scene, View::Left);
    let circle = Circle {
        x: 100.0,
        y: 100.0,
        r: 20.0,
        color: [1.0, 1.0, 1.0, 0.5],
    };
    let got = render_with(&device, &queue, &scene, View::Left, &[circle]);
    let at = |x: usize, y: usize| y * EYE_W + x;
    // Outside the circle nothing changes; inside, each channel is halfway to white.
    assert_eq!(got[at(10, 10)], plain[at(10, 10)]);
    assert_eq!(got[at(100, 130)], plain[at(100, 130)]);
    let (g, p) = (got[at(100, 100)], plain[at(100, 100)]);
    for shift in [0, 8, 16] {
        let (gc, pc) = ((g >> shift) & 0xff, (p >> shift) & 0xff);
        let want = (pc + 255) / 2;
        assert!(gc.abs_diff(want) <= 1, "{g:08x} over {p:08x}");
    }
}

#[test]
fn placement_keeps_the_proportions() {
    let p = place(1920, 1080, 1, false);
    assert_eq!(p.h, 1080.0);
    assert!((p.w - 384.0 * 1080.0 / 224.0).abs() < 0.01);
    let p = place(1920, 1080, 1, true);
    assert_eq!((p.w, p.h, p.x, p.y), (1536.0, 896.0, 192.0, 92.0));
    assert_eq!(place(768, 224, 2, true).w, 384.0);
}
