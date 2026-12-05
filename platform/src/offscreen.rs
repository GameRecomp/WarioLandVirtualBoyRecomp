// SPDX-License-Identifier: MIT
//! The renderer without a window: a frame drawn into a texture and read back (`RC_RENDER_SHOT`),
//! to look at the views and the tilt on any machine with a GPU or a software adapter.

use rc_hw::scene::Scene;
use rc_render::{Camera, Renderer, Target, View};

/// A GPU device for drawing offscreen.
pub struct Offscreen {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Offscreen {
    pub fn new() -> Result<Offscreen, String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|e| format!("no graphics adapter: {e}"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("wgpu device: {e}"))?;
        let renderer = Renderer::new(&device, FORMAT);
        Ok(Offscreen {
            device,
            queue,
            renderer,
        })
    }

    /// The pixels smoothed by OmniScale (`smooth`).
    pub fn set_smooth(&mut self, on: bool) {
        self.renderer.smooth = on;
    }

    /// Black and white (`palette = gray`).
    pub fn set_gray(&mut self, on: bool) {
        self.renderer.gray = on;
    }

    /// Smooth motion: how far back towards the frame before (0 to 1; `rc_render::Renderer::behind`).
    pub fn set_behind(&mut self, behind: f32) {
        self.renderer.behind = behind;
    }

    /// The scene drawn at `w × h` in `view` with `camera`, `circles` over it, as `0xAABBGGRR`
    /// pixels.
    pub fn render(
        &mut self,
        scene: &Scene,
        view: View,
        camera: Camera,
        circles: &[rc_render::Circle],
        w: u32,
        h: u32,
    ) -> Vec<u32> {
        let r = &mut self.renderer;
        draw_to_pixels(
            &self.device,
            &self.queue,
            r,
            scene,
            view,
            camera,
            circles,
            None,
            w,
            h,
        )
    }
}

/// A frame drawn by `renderer` (made for [`FORMAT`]) into a texture of `w × h` and read back as
/// `0xAABBGGRR` pixels (`RC_RENDER_SHOT`, and the window's `RC_WINDOW_SHOT`).
#[allow(clippy::too_many_arguments)]
pub fn draw_to_pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut Renderer,
    scene: &Scene,
    view: View,
    camera: Camera,
    circles: &[rc_render::Circle],
    image: Option<(&[u32], u32, u32)>,
    w: u32,
    h: u32,
) -> Vec<u32> {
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
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = texture.create_view(&Default::default());
    renderer.prepare(device, queue, scene);
    let mut enc = device.create_command_encoder(&Default::default());
    let target = Target {
        view: &target_view,
        width: w,
        height: h,
    };
    renderer.draw(device, queue, &mut enc, &target, view, camera);
    renderer.draw_overlay(queue, &mut enc, &target, circles);
    if let Some((px, iw, ih)) = image {
        renderer.draw_image(device, queue, &mut enc, &target, view, px, (iw, ih));
    }
    let row = (w * 4).div_ceil(256) * 256;
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &out,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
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
    out.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let Ok(mapped) = out.slice(..).get_mapped_range() else {
        return Vec::new();
    };
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h as usize {
        let line = &mapped[y * row as usize..y * row as usize + w as usize * 4];
        px.extend(
            line.as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c)),
        );
    }
    px
}
