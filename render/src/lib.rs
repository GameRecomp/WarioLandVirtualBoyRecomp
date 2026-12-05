// SPDX-License-Identifier: MIT
//! The renderer (docs/RENDERING.md): the VIP's worlds as layers, drawn with wgpu.
//!
//! The same code runs natively (Vulkan, Direct3D 12, Metal, OpenGL, on a surface made from SDL's
//! window) and in the browser (WebGPU or WebGL2 on a canvas). It owns no window: the platform
//! gives it a device, a queue and a target each frame.
//!
//! [`Renderer::prepare`] takes a game frame ([`Scene`]): the atlas when it changed, the quads.
//! [`Renderer::draw`] draws it in a [`View`] with a [`Camera`]; the platform may draw one game
//! frame several times (the Virtual Boy runs at 50 Hz, the display often faster), each time with
//! the camera as the gyro reports it then.

pub mod demo;
pub mod glyphs;

use rc_hw::scene::{eyes, Scene, ViewRect, ATLAS, EYE_H, EYE_W};

/// How the two eyes' pictures are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// `2d`: the left eye's picture, exactly as the hardware shows it.
    Left,
    /// The right eye's picture (not offered; settings files of before may name it).
    Right,
    /// Red (left) and cyan (right) glasses.
    Anaglyph,
    /// `cardboard`: left picture on the left, right on the right, each in its half of the screen
    /// (a phone in a Cardboard viewer, parallel viewing).
    SideBySide,
    /// Right picture on the left (cross-eyed viewing; not offered).
    CrossEyed,
    /// `3d`: one picture whose layers move apart by their depth as the camera tilts (gyro, mouse).
    #[default]
    Layers,
}

impl View {
    /// The render modes offered: 2D, anaglyph, Cardboard, 3D (gyro parallax).
    pub const ALL: [View; 4] = [View::Left, View::Anaglyph, View::SideBySide, View::Layers];

    pub fn name(self) -> &'static str {
        match self {
            View::Left => "2d",
            View::Right => "right",
            View::Anaglyph => "anaglyph",
            View::SideBySide => "cardboard",
            View::CrossEyed => "cross-eyed",
            View::Layers => "3d",
        }
    }

    /// A mode by its name, or by the names of before (`left`, `side-by-side`, `layers`).
    pub fn from_name(s: &str) -> Option<View> {
        Some(match s {
            "2d" | "left" => View::Left,
            "right" => View::Right,
            "anaglyph" => View::Anaglyph,
            "cardboard" | "side-by-side" => View::SideBySide,
            "cross-eyed" => View::CrossEyed,
            "3d" | "layers" => View::Layers,
            _ => return None,
        })
    }

    /// The next one (a key cycles through them).
    pub fn next(self) -> View {
        let i = View::ALL.iter().position(|&v| v == self).unwrap_or(0);
        View::ALL[(i + 1) % View::ALL.len()]
    }

    /// The pictures side by side in the output.
    fn columns(self) -> u32 {
        match self {
            View::SideBySide | View::CrossEyed => 2,
            _ => 1,
        }
    }
}

/// The viewpoint for [`View::Layers`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Camera {
    /// -1..1 on each axis: how far the device (or mouse) is tilted.
    pub tilt: [f32; 2],
    /// Screen pixels a layer moves per pixel of its parallax at full tilt.
    pub depth: f32,
}

/// A disc drawn over the picture (touch buttons), in target pixels, colour with alpha.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Circle {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub color: [f32; 4],
}

/// At most this many circles in one overlay.
pub const MAX_CIRCLES: usize = 64;

/// What the renderer draws into.
pub struct Target<'a> {
    pub view: &'a wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

/// Where the pictures go in the target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    /// One picture's size in output pixels.
    pub w: f32,
    pub h: f32,
}

/// The largest placement of `columns` pictures `view_w` pixels wide (the screen's, or a wider
/// view's) side by side that keeps their proportions, or whole multiples.
pub fn place(width: u32, height: u32, columns: u32, integer: bool, view_w: u32) -> Placement {
    let (cw, ch) = ((view_w * columns) as f32, EYE_H as f32);
    let mut s = (width as f32 / cw).min(height as f32 / ch);
    if integer && s >= 1.0 {
        s = s.floor();
    }
    let (w, h) = (cw * s, ch * s);
    Placement {
        x: ((width as f32 - w) / 2.0).floor(),
        y: ((height as f32 - h) / 2.0).floor(),
        w: view_w as f32 * s,
        h,
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    rect: [f32; 4],
    uv: [f32; 2],
    parallax: f32,
    eyes: u32,
    solid: u32,
    /// `Quad::layers_shift` in pixels.
    layers_shift: f32,
    /// 1: a letter from the outline font (`uv` its slot in the glyphs' texture, in pixels).
    glyph: u32,
    /// A letter's ink, shadow and outline colours.
    colors: [u32; 3],
    /// Smooth motion: where it was a frame before (added times `Pass::behind`), how far its
    /// content scrolled (added to the texels times `behind`), and its margin of texels.
    motion: [f32; 2],
    scroll: [f32; 2],
    pad: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Pass {
    /// The view in screen pixels: left, top, width, height.
    view: [f32; 4],
    shift: [f32; 2],
    eye_mask: u32,
    mono: u32,
    /// 1 in the layers view (it adds `layers_shift`), else 0.
    layers: f32,
    /// 1: the texels smoothed by OmniScale (layers.wgsl).
    smooth: u32,
    /// Texels of the glyphs' texture per screen pixel.
    glyph_scale: f32,
    /// Smooth motion: how far the picture is from the frame before's (0: the frame as it is).
    behind: f32,
}

/// Uniforms of one pass, at an offset dynamic uniform buffers allow everywhere.
const PASS_STRIDE: u64 = 256;
const MAX_PASSES: u64 = 2;

pub struct Renderer {
    /// Write masks: every channel, red (left eye), green and blue (right eye).
    pipelines: [wgpu::RenderPipeline; 3],
    bind_group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    atlas: wgpu::Texture,
    instances: wgpu::Buffer,
    count: u32,
    /// The view of the frame prepared last.
    view: ViewRect,
    pub integer_scale: bool,
    /// Pixel art enlarged by OmniScale rather than drawn as squares (not the original).
    pub smooth: bool,
    /// Black and white: every pass draws the brightness (as the anaglyph's passes do).
    pub gray: bool,
    /// Smooth motion (not the original): how far back towards the frame before the next draw
    /// shows each quad's motion and scrolling (`Quad::motion`, `Quad::scroll`), 0 to 1; the host
    /// sets it from the time between the game's frames. 0: the frame as it is.
    pub behind: f32,
    overlay: Overlay,
    image: Picture,
    lens: Lens,
    glyphs: glyphs::Glyphs,
}

/// The Cardboard view's lens correction (`lens.wgsl`): its pipeline, and the texture the two
/// halves are drawn into first (made for the size last drawn).
struct Lens {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    format: wgpu::TextureFormat,
    texture: Option<(u32, u32, wgpu::TextureView, wgpu::BindGroup)>,
}

/// Cardboard (first generation) lenses' distortion coefficients.
const LENS_K: [f32; 2] = [0.441, 0.156];
/// The lens's r at a half's left and right edges (its field of view's tangent there).
const LENS_REACH: f32 = 0.8;

impl Lens {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Lens {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lens"),
            source: wgpu::ShaderSource::Wgsl(include_str!("lens.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lens"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lens"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lens"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lens"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lens"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Lens {
            pipeline,
            layout,
            sampler,
            uniform,
            format,
            texture: None,
        }
    }

    /// The texture to draw the halves into, `width × height`.
    fn view(&mut self, device: &wgpu::Device, width: u32, height: u32) -> &wgpu::TextureView {
        if !matches!(&self.texture, Some((w, h, ..)) if (*w, *h) == (width, height)) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("lens"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("lens"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.uniform.as_entire_binding(),
                    },
                ],
            });
            self.texture = Some((width, height, view, bind_group));
        }
        &self.texture.as_ref().unwrap().2
    }

    /// The halves drawn into the texture, bent into `target`.
    fn apply(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &Target<'_>) {
        let Some((_, _, _, bind_group)) = &self.texture else {
            return;
        };
        let aspect = target.width as f32 / 2.0 / target.height.max(1) as f32;
        let u = [aspect, LENS_K[0], LENS_K[1], LENS_REACH];
        queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&u));
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("lens"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&self.pipeline);
        rp.set_bind_group(0, bind_group, &[]);
        rp.draw(0..3, 0..1);
    }
}

/// The pipeline for a picture over the game's place ([`Renderer::draw_image`]), and its texture
/// (made for the size last drawn).
struct Picture {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    place: wgpu::Buffer,
    texture: Option<(wgpu::Texture, wgpu::BindGroup, u32, u32)>,
}

impl Picture {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Picture {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image"),
            source: wgpu::ShaderSource::Wgsl(include_str!("image.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("image place"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("image"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("image"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Picture {
            pipeline,
            layout,
            place,
            texture: None,
        }
    }
}

/// The overlay's pipeline and buffers.
struct Overlay {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    screen: wgpu::Buffer,
    circles: wgpu::Buffer,
}

impl Overlay {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Overlay {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay"),
            source: wgpu::ShaderSource::Wgsl(include_str!("overlay.wgsl").into()),
        });
        // A vec2 padded to 16 bytes (WebGL2's uniform rules).
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let circles = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("circles"),
            size: (MAX_CIRCLES * size_of::<Circle>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Circle>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Overlay {
            pipeline,
            bind_group,
            screen,
            circles,
        }
    }
}

impl Renderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Renderer {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("layers"),
            source: wgpu::ShaderSource::Wgsl(include_str!("layers.wgsl").into()),
        });
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d {
                width: ATLAS as u32,
                height: ATLAS as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("passes"),
            size: PASS_STRIDE * MAX_PASSES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("layers"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(size_of::<Pass>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let glyphs = glyphs::Glyphs::new(device);
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("layers"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &uniforms,
                        offset: 0,
                        size: wgpu::BufferSize::new(size_of::<Pass>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&glyphs.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&glyphs.sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("layers"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32, 3 => Uint32, 4 => Uint32, 5 => Float32,
            6 => Uint32, 7 => Uint32x3, 8 => Float32x2, 9 => Float32x2, 10 => Float32
        ];
        let pipeline = |mask: wgpu::ColorWrites| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("layers"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        // Premultiplied: smoothed edges blend over what is behind; a whole texel
                        // (alpha 1) replaces it, as without blending.
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: mask,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipelines = [
            pipeline(wgpu::ColorWrites::ALL),
            pipeline(wgpu::ColorWrites::RED),
            pipeline(wgpu::ColorWrites::GREEN | wgpu::ColorWrites::BLUE),
        ];
        let instances = Renderer::instance_buffer(device, 1024);
        Renderer {
            pipelines,
            bind_group,
            uniforms,
            atlas,
            instances,
            count: 0,
            view: ViewRect::SCREEN,
            integer_scale: false,
            smooth: false,
            gray: false,
            behind: 0.0,
            overlay: Overlay::new(device, format),
            lens: Lens::new(device, format),
            image: Picture::new(device, format),
            glyphs,
        }
    }

    fn instance_buffer(device: &wgpu::Device, n: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("quads"),
            size: n * size_of::<Instance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Takes a game frame: uploads the atlas if it changed and the quads.
    /// The view of the frame prepared last (where the screen lies in the pictures).
    pub fn view_rect(&self) -> ViewRect {
        self.view
    }

    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) {
        if scene.atlas_changed && scene.atlas_rows > 0 {
            let rows = scene.atlas_rows.min(ATLAS);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&scene.atlas[..rows * ATLAS]),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS as u32 * 4),
                    rows_per_image: Some(rows as u32),
                },
                wgpu::Extent3d {
                    width: ATLAS as u32,
                    height: rows as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.view = scene.view;
        // The background first: a solid quad over the whole view, for both eyes.
        let mut list = Vec::with_capacity(scene.quads.len() + 1);
        list.push(Instance {
            rect: [
                f32::from(scene.view.x) - 64.0,
                -64.0,
                f32::from(scene.view.w) + 128.0,
                EYE_H as f32 + 128.0,
            ],
            uv: [0.0; 2],
            parallax: 0.0,
            eyes: u32::from(eyes::BOTH),
            solid: scene.background | 0xff00_0000,
            layers_shift: 0.0,
            glyph: 0,
            colors: [0; 3],
            motion: [0.0; 2],
            scroll: [0.0; 2],
            pad: 0.0,
        });
        for q in &scene.quads {
            list.push(Instance {
                rect: [
                    f32::from(q.x),
                    f32::from(q.y),
                    f32::from(q.w),
                    f32::from(q.h),
                ],
                uv: [f32::from(q.u), f32::from(q.v)],
                parallax: f32::from(q.parallax),
                eyes: u32::from(q.eyes),
                solid: 0,
                layers_shift: f32::from(q.layers_shift) * 0.5,
                glyph: 0,
                colors: [0; 3],
                motion: q.motion.map(f32::from),
                scroll: q.scroll.map(f32::from),
                pad: f32::from(q.pad),
            });
            // The letters in it, from the outline font.
            for g in scene.glyphs.iter().filter(|g| (g.u, g.v) == (q.u, q.v)) {
                let Some([x, y]) = self.glyphs.slot(g) else {
                    continue;
                };
                // Its cells in the atlas take its background (the font draws the letter).
                let [cu, cv, cw, ch] = g.cells.map(u32::from);
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.atlas,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: cu, y: cv, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&vec![g.paper; (cw * ch) as usize]),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(cw * 4),
                        rows_per_image: Some(ch),
                    },
                    wgpu::Extent3d {
                        width: cw,
                        height: ch,
                        depth_or_array_layers: 1,
                    },
                );
                let m = glyphs::MARGIN as f32;
                list.push(Instance {
                    rect: [
                        f32::from(g.x) - m,
                        f32::from(g.y) - m,
                        f32::from(g.w) + 2.0 * m,
                        f32::from(g.h) + 2.0 * m,
                    ],
                    uv: [x as f32, y as f32],
                    parallax: f32::from(g.parallax),
                    eyes: u32::from(g.eyes),
                    solid: 0,
                    layers_shift: f32::from(g.layers_shift) * 0.5,
                    glyph: 1,
                    colors: [g.ink, g.shadow, g.outline],
                    motion: g.motion.map(f32::from),
                    scroll: [0.0; 2],
                    pad: 0.0,
                });
            }
        }
        let bytes = (list.len() * size_of::<Instance>()) as u64;
        if bytes > self.instances.size() {
            self.instances =
                Renderer::instance_buffer(device, list.len().next_power_of_two() as u64);
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&list));
        self.count = list.len() as u32;
    }

    /// Draws the prepared frame into the target (cleared to black around the pictures).
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &Target<'_>,
        view: View,
        camera: Camera,
    ) {
        let p = place(
            target.width,
            target.height,
            view.columns(),
            self.integer_scale,
            u32::from(self.view.w),
        );
        // The letters at the size the picture is shown at.
        let glyph_scale = (p.w / f32::from(self.view.w)).ceil().max(1.0) as u32;
        self.glyphs.rasterize(queue, glyph_scale);
        let glyph_scale = self.glyphs.scale() as f32;
        // (pipeline, eye mask, horizontal eye shift, mono, column)
        let left = (0, eyes::LEFT, -1.0, false, 0.0);
        let right = (0, eyes::RIGHT, 1.0, false, 0.0);
        let passes: Vec<(usize, u8, f32, bool, f32)> = match view {
            View::Left => vec![left],
            View::Right => vec![right],
            View::Anaglyph => vec![
                (1, eyes::LEFT, -1.0, true, 0.0),
                (2, eyes::RIGHT, 1.0, true, 0.0),
            ],
            View::SideBySide => vec![left, (0, eyes::RIGHT, 1.0, false, 1.0)],
            View::CrossEyed => vec![
                (0, eyes::RIGHT, 1.0, false, 0.0),
                (0, eyes::LEFT, -1.0, false, 1.0),
            ],
            View::Layers => vec![left],
        };
        for (i, &(_, mask, eye, mono, _)) in passes.iter().enumerate() {
            let shift = if view == View::Layers {
                // The centre picture, layers moved by depth: a layer at parallax p moves p·depth.
                [camera.tilt[0] * camera.depth, camera.tilt[1] * camera.depth]
            } else {
                [eye, 0.0]
            };
            let pass = Pass {
                view: [
                    f32::from(self.view.x),
                    0.0,
                    f32::from(self.view.w),
                    EYE_H as f32,
                ],
                shift,
                eye_mask: u32::from(if view == View::Layers {
                    eyes::LEFT
                } else {
                    mask
                }),
                mono: u32::from(mono || self.gray),
                layers: if view == View::Layers { 1.0 } else { 0.0 },
                smooth: u32::from(self.smooth),
                glyph_scale,
                behind: self.behind.clamp(0.0, 1.0),
            };
            queue.write_buffer(
                &self.uniforms,
                i as u64 * PASS_STRIDE,
                bytemuck::bytes_of(&pass),
            );
        }
        // Cardboard: the halves into the lens's texture first, then bent into the target.
        let cardboard = view == View::SideBySide;
        let into = if cardboard {
            self.lens.view(device, target.width, target.height).clone()
        } else {
            target.view.clone()
        };
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("layers"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &into,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_vertex_buffer(0, self.instances.slice(..));
        for (i, &(pipeline, _, _, _, column)) in passes.iter().enumerate() {
            rp.set_pipeline(&self.pipelines[pipeline]);
            rp.set_bind_group(0, &self.bind_group, &[(i as u64 * PASS_STRIDE) as u32]);
            rp.set_viewport(p.x + column * p.w, p.y, p.w, p.h, 0.0, 1.0);
            rp.draw(0..6, 0..self.count);
        }
        drop(rp);
        if cardboard {
            self.lens.apply(queue, encoder, target);
        }
    }

    /// Draws `rgba` (`w × h` pixels, `0xAABBGGRR`) over the game's place in the target, as large
    /// as the picture (the first one in the side-by-side views), blended by its alpha.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &Target<'_>,
        view: View,
        rgba: &[u32],
        (w, h): (u32, u32),
    ) {
        let pic = &mut self.image;
        if pic.texture.as_ref().is_none_or(|t| (t.2, t.3) != (w, h)) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("image"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let tv = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("image"),
                layout: &pic.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: pic.place.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&tv),
                    },
                ],
            });
            pic.texture = Some((texture, bind, w, h));
        }
        let (texture, bind, _, _) = pic.texture.as_ref().unwrap();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(rgba),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        // Over the screen's part of the (first) picture.
        let mut p = place(
            target.width,
            target.height,
            view.columns(),
            self.integer_scale,
            u32::from(self.view.w),
        );
        let scale = p.h / EYE_H as f32;
        p.x -= f32::from(self.view.x) * scale;
        p.w = EYE_W as f32 * scale;
        let (tw, th) = (target.width as f32, target.height as f32);
        let to_clip = |x: f32, y: f32| [x / tw * 2.0 - 1.0, 1.0 - y / th * 2.0];
        let [l, t] = to_clip(p.x, p.y);
        let [r, b] = to_clip(p.x + p.w, p.y + p.h);
        let uniform = [l, t, r, b, w as f32, h as f32, 0.0, 0.0];
        queue.write_buffer(&pic.place, 0, bytemuck::cast_slice(&uniform));
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("image"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&pic.pipeline);
        rp.set_bind_group(0, bind, &[]);
        rp.draw(0..6, 0..1);
    }

    /// Draws circles over what [`Renderer::draw`] drew (at most [`MAX_CIRCLES`]).
    pub fn draw_overlay(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &Target<'_>,
        circles: &[Circle],
    ) {
        let circles = &circles[..circles.len().min(MAX_CIRCLES)];
        if circles.is_empty() {
            return;
        }
        let o = &self.overlay;
        let size = [target.width as f32, target.height as f32, 0.0, 0.0];
        queue.write_buffer(&o.screen, 0, bytemuck::cast_slice(&size));
        queue.write_buffer(&o.circles, 0, bytemuck::cast_slice(circles));
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&o.pipeline);
        rp.set_bind_group(0, &o.bind_group, &[]);
        rp.set_vertex_buffer(0, o.circles.slice(..));
        rp.draw(0..6, 0..circles.len() as u32);
    }
}

#[cfg(test)]
mod tests;
