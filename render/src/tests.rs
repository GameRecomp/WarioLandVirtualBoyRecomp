// SPDX-License-Identifier: MIT
//! The renderer against the reference compositor: at 1× with no tilt each eye's picture must be
//! the hardware's, pixel for pixel. Needs a GPU (or a software adapter); skipped without one.

use super::*;
use rc_hw::scene::{compose, compose_view, Eye, Scene, ViewRect, EYE_W};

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
    render_at(device, queue, scene, view, circles, 1, false)
}

/// The picture at `k` times the view's size, smoothed or not.
fn render_at(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scene: &Scene,
    view: View,
    circles: &[Circle],
    k: u32,
    smooth: bool,
) -> Vec<u32> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut r = Renderer::new(device, format);
    r.smooth = smooth;
    render_by(&mut r, device, queue, scene, view, circles, k)
}

/// The same with a renderer that may have drawn before.
fn render_by(
    r: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scene: &Scene,
    view: View,
    circles: &[Circle],
    k: u32,
) -> Vec<u32> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (w, h) = (u32::from(scene.view.w) * k, EYE_H as u32 * k);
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
    r.prepare(device, queue, scene);
    let mut enc = device.create_command_encoder(&Default::default());
    let target = Target {
        view: &target_view,
        width: w,
        height: h,
    };
    r.draw(device, queue, &mut enc, &target, view, Camera::default());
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
fn a_wider_view_equals_the_reference() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let mut scene = demo::Demo::new().scene(37);
    // 448 pixels (rows of whole 256 bytes), the screen 40 pixels from the left.
    scene.view = ViewRect { x: -40, w: 448 };
    for (view, eye) in [(View::Left, Eye::Left), (View::Right, Eye::Right)] {
        let got = render(&device, &queue, &scene, view);
        let want: Vec<u32> = compose_view(&scene, eye)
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
    let p = place(1920, 1080, 1, false, 384);
    assert_eq!(p.h, 1080.0);
    assert!((p.w - 384.0 * 1080.0 / 224.0).abs() < 0.01);
    let p = place(1920, 1080, 1, true, 384);
    assert_eq!((p.w, p.h, p.x, p.y), (1536.0, 896.0, 192.0, 92.0));
    assert_eq!(place(768, 224, 2, true, 384).w, 384.0);
    // A 16:9 view in a 16:9 window fills it.
    let p = place(1920, 1080, 1, false, 398);
    assert!(p.x.abs() < 1.0 && (p.w - 1920.0).abs() < 6.0);
}

#[test]
fn smoothing_rounds_a_staircase_and_keeps_flat_areas() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    // A 32 × 32 staircase of dark on light at (100, 50).
    let (dark, light) = (0xff10_1014u32, 0xff20_20f0u32);
    let mut atlas = vec![0u32; rc_hw::scene::ATLAS * rc_hw::scene::ATLAS];
    for y in 0..32 {
        for x in 0..32 {
            atlas[y * rc_hw::scene::ATLAS + x] = if x <= y { dark } else { light };
        }
    }
    let scene = Scene {
        atlas: std::sync::Arc::new(atlas),
        atlas_rows: 32,
        quads: vec![rc_hw::scene::Quad {
            x: 100,
            y: 50,
            w: 32,
            h: 32,
            eyes: rc_hw::scene::eyes::BOTH,
            ..Default::default()
        }],
        background: 0xff00_0000,
        atlas_changed: true,
        view: ViewRect::SCREEN,
        glyphs: Vec::new(),
    };
    let k = 4;
    let colours = |px: &[u32]| {
        let w = EYE_W * k as usize;
        let mut c = std::collections::HashSet::new();
        for y in 50 * k as usize..82 * k as usize {
            for x in 100 * k as usize..132 * k as usize {
                c.insert(px[y * w + x]);
            }
        }
        c
    };
    let plain = render_at(&device, &queue, &scene, View::Left, &[], k, false);
    let smooth = render_at(&device, &queue, &scene, View::Left, &[], k, true);
    assert_eq!(colours(&plain).len(), 2);
    assert!(
        colours(&smooth).len() > 2,
        "{} colours",
        colours(&smooth).len()
    );
    let w = EYE_W * k as usize;
    // Far from the edge each side keeps its colour: the bottom left and the top right corners.
    assert_eq!(
        smooth[(81 * k as usize + 2) * w + 100 * k as usize + 1],
        dark
    );
    assert_eq!(
        smooth[(50 * k as usize + 1) * w + 131 * k as usize + 2],
        light
    );
    // And at 1× nothing changes (a texel is a pixel).
    let one = render_at(&device, &queue, &scene, View::Left, &[], 1, true);
    let ref_ = render_at(&device, &queue, &scene, View::Left, &[], 1, false);
    let differ = one.iter().zip(&ref_).filter(|(a, b)| a != b).count();
    assert!(differ < 32 * 32 / 8, "{differ} pixels differ at 1x");
}

/// Letters from the outline font: their cells take their background, the glyph its ink; and a
/// renderer that drew them at another size before gives the same picture as a new one (nothing
/// of the old size stays in the glyphs' texture: it showed as thin lines beside the digits).
#[test]
fn glyphs_replace_their_cells_at_any_size() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU: skipped");
        return;
    };
    // Three 8 × 16 cells of green: the game's letters, to be replaced.
    let green = 0xff00_ff00;
    let mut atlas = vec![0u32; rc_hw::scene::ATLAS * 16];
    for y in 0..16 {
        atlas[y * rc_hw::scene::ATLAS..y * rc_hw::scene::ATLAS + 24].fill(green);
    }
    let glyph = |ch, i: u16, w| rc_hw::text::Glyph {
        ch,
        x: 100 + 8 * i as i16 + 1,
        y: 53,
        w,
        h: 10,
        u: 0,
        v: 0,
        parallax: 0,
        eyes: rc_hw::scene::eyes::BOTH,
        layers_shift: 0,
        ink: 0xffff_ffff,
        shadow: 0xff80_8080,
        outline: 0,
        paper: 0xff40_0000,
        cells: [8 * i, 0, 8, 16],
        motion: [0; 2],
    };
    let scene = Scene {
        atlas: std::sync::Arc::new(atlas),
        atlas_rows: 16,
        quads: vec![rc_hw::scene::Quad {
            x: 100,
            y: 50,
            w: 24,
            h: 16,
            eyes: rc_hw::scene::eyes::BOTH,
            ..Default::default()
        }],
        background: 0xff00_0000,
        atlas_changed: true,
        view: ViewRect::SCREEN,
        glyphs: vec![glyph('0', 0, 5), glyph('1', 1, 2), glyph('7', 2, 5)],
    };
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut fresh = Renderer::new(&device, format);
    let a = render_by(&mut fresh, &device, &queue, &scene, View::Left, &[], 5);
    let mut used = Renderer::new(&device, format);
    render_by(&mut used, &device, &queue, &scene, View::Left, &[], 8);
    let b = render_by(&mut used, &device, &queue, &scene, View::Left, &[], 5);
    assert!(a.iter().all(|&p| p != green), "the game's letters replaced");
    assert!(a.contains(&0xffff_ffff), "the glyphs' ink");
    assert!(a.contains(&0xff40_0000), "their background");
    let differ = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    assert_eq!(differ, 0, "pixels that differ after another size");
}

/// Smooth motion: a frame behind (`behind = 1`) a quad stands where it was (`motion`) and shows
/// its content where it was (`scroll`, into its margin): the same as a quad placed there.
#[test]
fn a_frame_behind_shows_the_frame_before() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU: skipped");
        return;
    };
    // A 48 × 48 picture: a 32 × 32 window with a margin of 8, every texel its own colour.
    let mut atlas = vec![0u32; rc_hw::scene::ATLAS * 48];
    for y in 0..48u32 {
        for x in 0..48u32 {
            atlas[y as usize * rc_hw::scene::ATLAS + x as usize] =
                0xff00_0000 | (x * 5) << 16 | (y * 5) << 8 | 0x40;
        }
    }
    let quad = |q: rc_hw::scene::Quad| Scene {
        atlas: std::sync::Arc::new(atlas.clone()),
        atlas_rows: 48,
        quads: vec![q],
        background: 0xff00_0000,
        atlas_changed: true,
        view: ViewRect::SCREEN,
        glyphs: Vec::new(),
    };
    let moving = quad(rc_hw::scene::Quad {
        x: 100,
        y: 50,
        w: 32,
        h: 32,
        u: 8,
        v: 8,
        eyes: rc_hw::scene::eyes::BOTH,
        motion: [2, -1],
        scroll: [3, -2],
        pad: 8,
        ..Default::default()
    });
    let there = quad(rc_hw::scene::Quad {
        x: 102,
        y: 49,
        w: 32,
        h: 32,
        u: 11,
        v: 6,
        eyes: rc_hw::scene::eyes::BOTH,
        ..Default::default()
    });
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut r = Renderer::new(&device, format);
    r.behind = 1.0;
    let back = render_by(&mut r, &device, &queue, &moving, View::Left, &[], 1);
    let mut r = Renderer::new(&device, format);
    let reference = render_by(&mut r, &device, &queue, &there, View::Left, &[], 1);
    let differ = back.iter().zip(&reference).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "pixels that differ a frame behind");
    // And as it is now: the window at its place.
    let mut r = Renderer::new(&device, format);
    let now = render_by(&mut r, &device, &queue, &moving, View::Left, &[], 1);
    let w = EYE_W;
    // (Texel 8, 8 of the picture: the window's corner.)
    assert_eq!(now[50 * w + 100], 0xff28_2840, "{:08x}", now[50 * w + 100]);
}
