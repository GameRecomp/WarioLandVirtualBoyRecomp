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
#[cfg(not(target_os = "horizon"))]
pub mod glyphs;
#[cfg(not(target_os = "horizon"))]
mod gpu;
#[cfg(not(target_os = "horizon"))]
pub use gpu::*;

use rc_hw::scene::EYE_H;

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
    pub fn columns(self) -> u32 {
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

#[cfg(all(test, not(target_os = "horizon")))]
mod tests;
