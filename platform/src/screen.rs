// SPDX-License-Identifier: MIT
//! What the window shows the scene with. Everywhere but the Nintendo Switch: wgpu on a surface
//! made from SDL's window (`handles`), drawn by `rc-render` (every view, smoothing, the outline
//! font, smooth motion). On the Switch wgpu has no backend: SDL's renderer (OpenGL ES through
//! Mesa, on the GPU) draws the same layers: the atlas as a texture, each quad copied to its place
//! with its parallax, smooth motion included; scaled without filtering unless `smooth` (then
//! bilinear, not OmniScale). Not there: the outline font, Cardboard's lens correction.
//!
//! Both have one interface: [`Screen::open`], [`Screen::prepare`] (a game frame),
//! [`Screen::present`] (as often as the display refreshes), the settings, the size.

use crate::{Options, Scene, View};
use rc_render::{Camera, Circle};
use sdl3_sys::everything::*;

/// The window's size in pixels.
#[cfg(not(target_os = "horizon"))]
pub fn pixel_size(window: *mut SDL_Window) -> (u32, u32) {
    let (mut w, mut h) = (0, 0);
    // SAFETY: the window is alive; SDL writes the two ints.
    unsafe { SDL_GetWindowSizeInPixels(window, &mut w, &mut h) };
    (w.max(1) as u32, h.max(1) as u32)
}

/// The menu's picture (or the frame rate) over the game: its pixels, `menu::W × menu::H`.
pub type Overlay<'a> = Option<&'a [u32]>;

#[cfg(not(target_os = "horizon"))]
pub use gpu::Screen;
#[cfg(target_os = "horizon")]
pub use sdl2d::Screen;

/// Window flags the screen needs (a Metal view on Apple systems).
#[cfg(not(target_os = "horizon"))]
pub const WINDOW_FLAGS: SDL_WindowFlags = crate::handles::WINDOW_FLAGS;
#[cfg(target_os = "horizon")]
pub const WINDOW_FLAGS: SDL_WindowFlags = SDL_WindowFlags(0);

#[cfg(not(target_os = "horizon"))]
mod gpu {
    use super::*;
    use crate::handles::{self, Handles};
    use rc_render::{Renderer, Target};

    pub struct Screen {
        handles: Handles,
        /// Kept to make the surface again (Android takes it away in the background).
        instance: wgpu::Instance,
        /// Dropped before the window ([`Screen::close`]).
        surface: Option<wgpu::Surface<'static>>,
        config: wgpu::SurfaceConfiguration,
        device: wgpu::Device,
        queue: wgpu::Queue,
        renderer: Renderer,
        /// `RC_WINDOW_SHOT`'s renderer of its own, into a texture.
        shot_renderer: Option<Renderer>,
    }

    impl Screen {
        pub fn open(window: *mut SDL_Window, options: &Options) -> Result<Screen, String> {
            let handles = handles::get(window)?;
            let instance = wgpu::Instance::new(
                wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
            );
            // SAFETY: the handles name SDL's window (and its Metal view), which outlive the
            // surface: `close` drops the surface first.
            let surface = unsafe {
                instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(handles.display),
                    raw_window_handle: handles.window,
                })
            }
            .map_err(|e| format!("wgpu surface: {e}"))?;
            let adapter =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    force_fallback_adapter: false,
                    compatible_surface: Some(&surface),
                    ..Default::default()
                }))
                .map_err(|e| format!("no graphics adapter: {e}"))?;
            let (device, queue) = pollster::block_on(
                adapter.request_device(&wgpu::DeviceDescriptor {
                    label: Some("vb"),
                    required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                        .using_resolution(adapter.limits()),
                    ..Default::default()
                }),
            )
            .map_err(|e| format!("wgpu device: {e}"))?;
            let caps = surface.get_capabilities(&adapter);
            // A plain (not sRGB) format: the game's colours reach the display as they are.
            let format = caps
                .formats
                .iter()
                .copied()
                .find(|f| !f.is_srgb())
                .or(caps.formats.first().copied())
                .ok_or("the surface offers no format")?;
            let (w, h) = pixel_size(window);
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                color_space: wgpu::SurfaceColorSpace::Auto,
                width: w,
                height: h,
                present_mode: if options.vsync {
                    wgpu::PresentMode::Fifo
                } else {
                    wgpu::PresentMode::AutoNoVsync
                },
                desired_maximum_frame_latency: 2,
                alpha_mode: caps.alpha_modes[0],
                view_formats: vec![],
            };
            surface.configure(&device, &config);
            let mut renderer = Renderer::new(&device, format);
            renderer.integer_scale = options.integer_scale;
            renderer.smooth = options.smooth;
            renderer.gray = options.palette == crate::Palette::Gray;
            eprintln!(
                "graphics: {} ({:?})",
                adapter.get_info().name,
                adapter.get_info().backend
            );
            Ok(Screen {
                handles,
                instance,
                surface: Some(surface),
                config,
                device,
                queue,
                renderer,
                shot_renderer: None,
            })
        }

        /// The target's size in pixels.
        pub fn size(&self) -> (u32, u32) {
            (self.config.width, self.config.height)
        }

        /// Whole multiples, smoothing, black and white.
        pub fn set_look(&mut self, integer_scale: bool, smooth: bool, gray: bool) {
            self.renderer.integer_scale = integer_scale;
            self.renderer.smooth = smooth;
            self.renderer.gray = gray;
        }

        /// Smooth motion: how far back towards the frame before.
        pub fn set_behind(&mut self, behind: f32) {
            self.renderer.behind = behind;
        }

        /// (The GPU's time is its own: `RC_PROFILE` measures the game's.)
        pub fn set_profile(&mut self, _on: bool) {}

        pub fn set_vsync(&mut self, on: bool) {
            self.config.present_mode = if on {
                wgpu::PresentMode::Fifo
            } else {
                wgpu::PresentMode::AutoNoVsync
            };
            if let Some(surface) = &self.surface {
                surface.configure(&self.device, &self.config);
            }
        }

        /// The window's size changed.
        pub fn resize(&mut self, window: *mut SDL_Window) {
            let (w, h) = pixel_size(window);
            if (w, h) != (self.config.width, self.config.height) {
                self.config.width = w;
                self.config.height = h;
                if let Some(s) = &self.surface {
                    s.configure(&self.device, &self.config);
                }
            }
        }

        /// Android destroys the native window behind the surface in the background: let go.
        pub fn lose(&mut self) {
            self.surface = None;
        }

        /// Back in the foreground: a new surface for the window as it is now (its native
        /// handles may be new), configured as before; none when that fails (tried again at the
        /// next return).
        pub fn regain(&mut self, window: *mut SDL_Window) {
            if self.surface.is_some() {
                return;
            }
            let made = handles::get(window).and_then(|h| {
                // SAFETY: as in `open`: the handles name SDL's window, which outlives the surface.
                let s = unsafe {
                    self.instance
                        .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                            raw_display_handle: Some(h.display),
                            raw_window_handle: h.window,
                        })
                }
                .map_err(|e| e.to_string())?;
                Ok((h, s))
            });
            match made {
                Ok((h, s)) => {
                    // The Metal view (Apple) stays the one made at the start.
                    self.handles.display = h.display;
                    self.handles.window = h.window;
                    let (w, hgt) = pixel_size(window);
                    self.config.width = w;
                    self.config.height = hgt;
                    s.configure(&self.device, &self.config);
                    self.surface = Some(s);
                }
                Err(e) => eprintln!("the surface could not be made again: {e}"),
            }
        }

        /// Takes a game frame.
        pub fn prepare(&mut self, scene: &Scene) {
            self.renderer.prepare(&self.device, &self.queue, scene);
        }

        /// Draws the prepared frame, `overlay` and `circles` over it, and presents it; false when
        /// nothing could be shown (minimised).
        pub fn present(
            &mut self,
            view: View,
            camera: Camera,
            overlay: Overlay<'_>,
            circles: &[Circle],
        ) -> bool {
            let Some(surface) = &self.surface else {
                return false;
            };
            let texture = match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(t)
                | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(&self.device, &self.config);
                    return false;
                }
                _ => return false,
            };
            let target_view = texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let target = Target {
                view: &target_view,
                width: self.config.width,
                height: self.config.height,
            };
            self.renderer.draw(
                &self.device,
                &self.queue,
                &mut encoder,
                &target,
                view,
                camera,
            );
            if let Some(px) = overlay {
                self.renderer.draw_image(
                    &self.device,
                    &self.queue,
                    &mut encoder,
                    &target,
                    view,
                    px,
                    (crate::menu::W as u32, crate::menu::H as u32),
                );
            }
            if !circles.is_empty() {
                self.renderer
                    .draw_overlay(&self.queue, &mut encoder, &target, circles);
            }
            self.queue.submit([encoder.finish()]);
            self.queue.present(texture);
            true
        }

        /// `RC_WINDOW_SHOT`: the frame as the window shows it, drawn again into a texture.
        pub fn shot(
            &mut self,
            scene: &Scene,
            view: View,
            camera: Camera,
            overlay: Overlay<'_>,
            circles: &[Circle],
        ) -> Vec<u32> {
            let (w, h) = (self.config.width, self.config.height);
            let r = self
                .shot_renderer
                .get_or_insert_with(|| Renderer::new(&self.device, crate::offscreen::FORMAT));
            r.integer_scale = self.renderer.integer_scale;
            r.smooth = self.renderer.smooth;
            r.gray = self.renderer.gray;
            let image = overlay.map(|px| (px, crate::menu::W as u32, crate::menu::H as u32));
            crate::offscreen::draw_to_pixels(
                &self.device,
                &self.queue,
                r,
                scene,
                view,
                camera,
                circles,
                image,
                w,
                h,
            )
        }

        /// Before the window goes: the surface first, then the Metal view (Apple).
        pub fn close(&mut self) {
            self.surface = None;
            if !self.handles.metal_view.is_null() {
                // SAFETY: the view SDL made for this window, released once (the surface that
                // used it is gone).
                unsafe { SDL_Metal_DestroyView(self.handles.metal_view) };
                self.handles.metal_view = std::ptr::null_mut();
            }
        }
    }
}

#[cfg(target_os = "horizon")]
mod sdl2d {
    use super::*;
    use rc_hw::scene::{eyes, ATLAS};

    pub struct Screen {
        renderer: *mut SDL_Renderer,
        /// The layers' atlas as a texture (its rows in use uploaded when they change).
        atlas: *mut SDL_Texture,
        /// The overlay (menu::W × menu::H) and the two eyes' pictures for anaglyph.
        overlay: *mut SDL_Texture,
        eyes: [*mut SDL_Texture; 2],
        eyes_size: (i32, i32),
        /// The frame taken last; its atlas still to upload.
        scene: Scene,
        upload: bool,
        /// What the atlas texture holds (as uploaded), to send only what changed.
        uploaded: Vec<u32>,
        integer_scale: bool,
        smooth: bool,
        gray: bool,
        behind: f32,
        /// `show_fps`: where a picture's time goes, written to the log every 250 pictures
        /// (uploading the atlas, the drawing calls, presenting).
        profile: bool,
        times: [std::time::Duration; 3],
        pictures: u32,
    }

    /// Vsync, adaptive where the driver offers it: a picture late for the display is shown at
    /// once instead of waiting for the next refresh (a frame of 25 ms took 33 then).
    ///
    /// # Safety
    ///
    /// `renderer` is alive.
    unsafe fn set_vsync(renderer: *mut SDL_Renderer, on: bool) {
        // SAFETY: as the caller promises.
        unsafe {
            if !on {
                SDL_SetRenderVSync(renderer, 0);
            } else if !SDL_SetRenderVSync(renderer, SDL_RENDERER_VSYNC_ADAPTIVE) {
                SDL_SetRenderVSync(renderer, 1);
            }
        }
    }

    /// Where an eye's picture goes and how its quads move: the picture's rectangle, the screen
    /// pixel's size, the eye's mask, the shift a parallax unit causes (x, y), the layers view.
    struct Pass {
        rect: SDL_FRect,
        scale: f32,
        mask: u8,
        shift: [f32; 2],
        layers: bool,
    }

    impl Screen {
        pub fn open(window: *mut SDL_Window, options: &Options) -> Result<Screen, String> {
            // SAFETY: the window is alive; SDL returns a renderer for it or null.
            let renderer = unsafe { SDL_CreateRenderer(window, std::ptr::null()) };
            if renderer.is_null() {
                return Err(crate::sdl::error("SDL_CreateRenderer"));
            }
            // SAFETY: the renderer just made; the texture is checked below.
            let atlas = unsafe {
                set_vsync(renderer, options.vsync);
                let name = SDL_GetRendererName(renderer);
                if !name.is_null() {
                    eprintln!(
                        "graphics: SDL's {} renderer, the layers on the GPU",
                        std::ffi::CStr::from_ptr(name).to_string_lossy()
                    );
                }
                SDL_CreateTexture(
                    renderer,
                    SDL_PIXELFORMAT_ABGR8888,
                    SDL_TEXTUREACCESS_STREAMING,
                    ATLAS as i32,
                    ATLAS as i32,
                )
            };
            if atlas.is_null() {
                return Err(crate::sdl::error("the atlas texture"));
            }
            // SAFETY: the texture just made.
            unsafe { SDL_SetTextureBlendMode(atlas, SDL_BLENDMODE_BLEND) };
            Ok(Screen {
                renderer,
                atlas,
                overlay: std::ptr::null_mut(),
                eyes: [std::ptr::null_mut(); 2],
                eyes_size: (0, 0),
                scene: Scene::default(),
                upload: false,
                uploaded: Vec::new(),
                integer_scale: options.integer_scale,
                smooth: options.smooth,
                gray: options.palette == crate::Palette::Gray,
                behind: 0.0,
                profile: options.show_fps,
                times: [std::time::Duration::ZERO; 3],
                pictures: 0,
            })
        }

        pub fn size(&self) -> (u32, u32) {
            let (mut w, mut h) = (0, 0);
            // SAFETY: the renderer is alive; SDL writes the two ints.
            unsafe { SDL_GetCurrentRenderOutputSize(self.renderer, &mut w, &mut h) };
            (w.max(1) as u32, h.max(1) as u32)
        }

        pub fn set_look(&mut self, integer_scale: bool, smooth: bool, gray: bool) {
            if gray != self.gray {
                self.upload = true;
            }
            self.integer_scale = integer_scale;
            self.smooth = smooth;
            self.gray = gray;
        }

        pub fn set_behind(&mut self, behind: f32) {
            self.behind = behind.clamp(0.0, 1.0);
        }

        pub fn set_profile(&mut self, on: bool) {
            self.profile = on;
        }

        pub fn set_vsync(&mut self, on: bool) {
            // SAFETY: the renderer is alive.
            unsafe { set_vsync(self.renderer, on) };
        }

        pub fn resize(&mut self, _window: *mut SDL_Window) {}
        pub fn lose(&mut self) {}
        pub fn regain(&mut self, _window: *mut SDL_Window) {}

        pub fn prepare(&mut self, scene: &Scene) {
            self.upload |=
                scene.atlas_changed || !std::sync::Arc::ptr_eq(&scene.atlas, &self.scene.atlas);
            self.scene = scene.clone();
        }

        /// The atlas's rows in use into its texture (black and white: their brightness): only
        /// the rows that differ from what the texture holds, and only as wide as the quads reach
        /// (the VIP draws every picture again each frame, mostly the same).
        fn upload_atlas(&mut self) {
            let rows = self.scene.atlas_rows.min(ATLAS);
            if rows == 0 {
                return;
            }
            let width = self
                .scene
                .quads
                .iter()
                .map(|q| usize::from(q.u) + usize::from(q.w) + usize::from(q.pad))
                .max()
                .unwrap_or(0)
                .clamp(1, ATLAS);
            if self.uploaded.len() < ATLAS * ATLAS {
                self.uploaded = vec![1; ATLAS * ATLAS];
            }
            let gray = self.gray;
            let pixel = |p: u32| {
                if gray {
                    let l = (p & 0xff).max((p >> 8) & 0xff).max((p >> 16) & 0xff);
                    (p & 0xff00_0000) | l << 16 | l << 8 | l
                } else {
                    p
                }
            };
            // Only what changed since the last upload, in blocks of columns: of each run of rows
            // that differ in a block, the columns that differ (a sprite's pose: its 8 × 8, not
            // the atlas's width).
            const BLOCK: usize = 128;
            let uploaded = &mut self.uploaded;
            let atlas = &self.scene.atlas;
            // The first and last column of row `y` in `x0..x1` that differ, if any.
            let differs = |uploaded: &[u32], y: usize, x0: usize, x1: usize| {
                let o = y * ATLAS;
                let (a, b) = (&atlas[o + x0..o + x1], &uploaded[o + x0..o + x1]);
                if !gray && a == b {
                    return None;
                }
                let lo = a.iter().zip(b).position(|(&a, &b)| pixel(a) != b)?;
                let hi = a.iter().zip(b).rposition(|(&a, &b)| pixel(a) != b)?;
                Some((x0 + lo, x0 + hi + 1))
            };
            let mut px: Vec<u32> = Vec::new();
            for bx in (0..width).step_by(BLOCK) {
                let bx1 = (bx + BLOCK).min(width);
                let mut y = 0;
                while y < rows {
                    let Some((mut lo, mut hi)) = differs(uploaded, y, bx, bx1) else {
                        y += 1;
                        continue;
                    };
                    let first = y;
                    y += 1;
                    while y < rows {
                        let Some((l, h)) = differs(uploaded, y, bx, bx1) else {
                            break;
                        };
                        (lo, hi) = (lo.min(l), hi.max(h));
                        y += 1;
                    }
                    px.clear();
                    for r in first..y {
                        let o = r * ATLAS;
                        for (&a, u) in atlas[o + lo..o + hi]
                            .iter()
                            .zip(&mut uploaded[o + lo..o + hi])
                        {
                            *u = pixel(a);
                            px.push(*u);
                        }
                    }
                    let rect = SDL_Rect {
                        x: lo as i32,
                        y: first as i32,
                        w: (hi - lo) as i32,
                        h: (y - first) as i32,
                    };
                    // SAFETY: `y - first` rows of `hi - lo` ABGR8888 pixels into that rectangle.
                    unsafe {
                        SDL_UpdateTexture(
                            self.atlas,
                            &rect,
                            px.as_ptr().cast(),
                            ((hi - lo) * 4) as i32,
                        );
                    }
                }
            }
        }

        /// One eye's picture: its background, then every quad it shows, back to front, at its
        /// place (its parallax, its motion a frame back by `behind`), clipped to the picture.
        fn draw_eye(&self, pass: &Pass) {
            let s = &self.scene;
            let b = self.behind;
            let bg = s.background;
            let view_x = f32::from(s.view.x);
            // SAFETY: the renderer and the atlas are alive; the rectangles are on the stack.
            unsafe {
                SDL_SetRenderDrawColor(
                    self.renderer,
                    (bg & 0xff) as u8,
                    ((bg >> 8) & 0xff) as u8,
                    ((bg >> 16) & 0xff) as u8,
                    255,
                );
                SDL_RenderFillRect(self.renderer, &pass.rect);
                let clip = SDL_Rect {
                    x: pass.rect.x.round() as i32,
                    y: pass.rect.y.round() as i32,
                    w: pass.rect.w.round() as i32,
                    h: pass.rect.h.round() as i32,
                };
                SDL_SetRenderClipRect(self.renderer, &clip);
                SDL_SetTextureScaleMode(
                    self.atlas,
                    if self.smooth {
                        SDL_SCALEMODE_LINEAR
                    } else {
                        SDL_SCALEMODE_NEAREST
                    },
                );
                for q in s.quads.iter().filter(|q| q.eyes & pass.mask != 0) {
                    let par = f32::from(q.parallax);
                    let e = if pass.layers {
                        f32::from(q.layers_shift) * 0.5
                    } else {
                        0.0
                    };
                    let x =
                        f32::from(q.x) + f32::from(q.motion[0]) * b + e + pass.shift[0] * (par + e);
                    let y = f32::from(q.y) + f32::from(q.motion[1]) * b + pass.shift[1] * (par + e);
                    let src = SDL_FRect {
                        x: f32::from(q.u) + f32::from(q.scroll[0]) * b,
                        y: f32::from(q.v) + f32::from(q.scroll[1]) * b,
                        w: f32::from(q.w),
                        h: f32::from(q.h),
                    };
                    // Its edges on whole output pixels: quads side by side meet without a seam at a
                    // scale that is no whole number (a 720p screen: 3.2 pixels a game pixel).
                    let x0 = (pass.rect.x + (x - view_x) * pass.scale).round();
                    let x1 = (pass.rect.x + (x + f32::from(q.w) - view_x) * pass.scale).round();
                    let y0 = (pass.rect.y + y * pass.scale).round();
                    let y1 = (pass.rect.y + (y + f32::from(q.h)) * pass.scale).round();
                    let dst = SDL_FRect {
                        x: x0,
                        y: y0,
                        w: x1 - x0,
                        h: y1 - y0,
                    };
                    SDL_RenderTexture(self.renderer, self.atlas, &src, &dst);
                }
                SDL_SetRenderClipRect(self.renderer, std::ptr::null());
            }
        }

        /// The two eyes' target textures, `w × h` (anaglyph).
        fn eye_targets(&mut self, w: i32, h: i32) -> bool {
            if self.eyes_size != (w, h) || self.eyes.iter().any(|t| t.is_null()) {
                // SAFETY: the renderer is alive; old targets are released once.
                unsafe {
                    for t in &mut self.eyes {
                        if !t.is_null() {
                            SDL_DestroyTexture(*t);
                        }
                        *t = SDL_CreateTexture(
                            self.renderer,
                            SDL_PIXELFORMAT_ABGR8888,
                            SDL_TEXTUREACCESS_TARGET,
                            w.max(1),
                            h.max(1),
                        );
                    }
                }
                self.eyes_size = (w, h);
            }
            self.eyes.iter().all(|t| !t.is_null())
        }

        pub fn present(
            &mut self,
            view: View,
            camera: Camera,
            overlay: Overlay<'_>,
            _circles: &[Circle],
        ) -> bool {
            let t0 = std::time::Instant::now();
            if self.upload {
                self.upload = false;
                self.upload_atlas();
            }
            let t1 = std::time::Instant::now();
            let (ow, oh) = self.size();
            let view_w = u32::from(self.scene.view.w).max(1);
            let columns = view.columns();
            let p = rc_render::place(ow, oh, columns, self.integer_scale, view_w);
            let scale = p.w / view_w as f32;
            let rect = |column: u32| SDL_FRect {
                x: p.x + column as f32 * p.w,
                y: p.y,
                w: p.w,
                h: p.h,
            };
            let eye = |mask, sign: f32, column| Pass {
                rect: rect(column),
                scale,
                mask,
                shift: [sign, 0.0],
                layers: false,
            };
            // SAFETY: the renderer and its textures are alive; rectangles on the stack.
            unsafe {
                SDL_SetRenderDrawColor(self.renderer, 0, 0, 0, 255);
                SDL_RenderClear(self.renderer);
            }
            match view {
                View::Left => self.draw_eye(&eye(eyes::LEFT, -1.0, 0)),
                View::Right => self.draw_eye(&eye(eyes::RIGHT, 1.0, 0)),
                View::SideBySide => {
                    self.draw_eye(&eye(eyes::LEFT, -1.0, 0));
                    self.draw_eye(&eye(eyes::RIGHT, 1.0, 1));
                }
                View::CrossEyed => {
                    self.draw_eye(&eye(eyes::RIGHT, 1.0, 0));
                    self.draw_eye(&eye(eyes::LEFT, -1.0, 1));
                }
                View::Layers => {
                    // One picture from the middle, each layer moved by its depth and the tilt.
                    let d = camera.depth;
                    self.draw_eye(&Pass {
                        rect: rect(0),
                        scale,
                        mask: eyes::LEFT,
                        shift: [camera.tilt[0] * d, camera.tilt[1] * d],
                        layers: true,
                    });
                }
                View::Anaglyph => {
                    // Each eye into a picture of its own, then the left one's red and the right
                    // one's green and blue added together.
                    let (w, h) = (p.w.round() as i32, p.h.round() as i32);
                    if self.eye_targets(w, h) {
                        let local = SDL_FRect {
                            x: 0.0,
                            y: 0.0,
                            w: p.w,
                            h: p.h,
                        };
                        for (k, (mask, sign)) in [(eyes::LEFT, -1.0), (eyes::RIGHT, 1.0)]
                            .into_iter()
                            .enumerate()
                        {
                            // SAFETY: a target texture of this renderer.
                            unsafe { SDL_SetRenderTarget(self.renderer, self.eyes[k]) };
                            self.draw_eye(&Pass {
                                rect: local,
                                scale,
                                mask,
                                shift: [sign, 0.0],
                                layers: false,
                            });
                        }
                        let dst = rect(0);
                        // SAFETY: back to the window; the eyes' textures are alive.
                        unsafe {
                            SDL_SetRenderTarget(self.renderer, std::ptr::null_mut());
                            SDL_SetTextureBlendMode(self.eyes[0], SDL_BLENDMODE_NONE);
                            SDL_SetTextureColorMod(self.eyes[0], 255, 0, 0);
                            SDL_RenderTexture(self.renderer, self.eyes[0], std::ptr::null(), &dst);
                            SDL_SetTextureBlendMode(self.eyes[1], SDL_BLENDMODE_ADD);
                            SDL_SetTextureColorMod(self.eyes[1], 0, 255, 255);
                            SDL_RenderTexture(self.renderer, self.eyes[1], std::ptr::null(), &dst);
                        }
                    }
                }
            }
            // SAFETY: as above; the overlay texture is made once and checked.
            unsafe {
                if let Some(px) = overlay {
                    let (mw, mh) = (crate::menu::W as i32, crate::menu::H as i32);
                    if self.overlay.is_null() {
                        self.overlay = SDL_CreateTexture(
                            self.renderer,
                            SDL_PIXELFORMAT_ABGR8888,
                            SDL_TEXTUREACCESS_STREAMING,
                            mw,
                            mh,
                        );
                        SDL_SetTextureBlendMode(self.overlay, SDL_BLENDMODE_BLEND);
                        SDL_SetTextureScaleMode(self.overlay, SDL_SCALEMODE_NEAREST);
                    }
                    if !self.overlay.is_null() {
                        SDL_UpdateTexture(
                            self.overlay,
                            std::ptr::null(),
                            px.as_ptr().cast(),
                            mw * 4,
                        );
                        // Over the first picture, as the GPU's renderer draws it.
                        let r = rect(0);
                        SDL_RenderTexture(self.renderer, self.overlay, std::ptr::null(), &r);
                    }
                }
            }
            let t2 = std::time::Instant::now();
            // SAFETY: the renderer is alive.
            let shown = unsafe { SDL_RenderPresent(self.renderer) };
            if self.profile {
                let t3 = std::time::Instant::now();
                self.times[0] += t1 - t0;
                self.times[1] += t2 - t1;
                self.times[2] += t3 - t2;
                self.pictures += 1;
                if self.pictures >= 250 {
                    let per = |d: std::time::Duration| d.as_secs_f64() * 1e3 / 250.0;
                    eprintln!(
                        "screen: upload {:.2} ms, drawing {:.2} ms, present {:.2} ms a picture",
                        per(self.times[0]),
                        per(self.times[1]),
                        per(self.times[2])
                    );
                    self.times = [std::time::Duration::ZERO; 3];
                    self.pictures = 0;
                }
            }
            shown
        }

        /// (`RC_WINDOW_SHOT` is wgpu's.)
        pub fn shot(
            &mut self,
            _scene: &Scene,
            _view: View,
            _camera: Camera,
            _overlay: Overlay<'_>,
            _circles: &[Circle],
        ) -> Vec<u32> {
            Vec::new()
        }

        pub fn close(&mut self) {
            // SAFETY: made by SDL in this screen, each released once.
            unsafe {
                for t in [&mut self.overlay, &mut self.atlas]
                    .into_iter()
                    .chain(self.eyes.iter_mut())
                {
                    if !t.is_null() {
                        SDL_DestroyTexture(*t);
                        *t = std::ptr::null_mut();
                    }
                }
                if !self.renderer.is_null() {
                    SDL_DestroyRenderer(self.renderer);
                    self.renderer = std::ptr::null_mut();
                }
            }
        }
    }
}
