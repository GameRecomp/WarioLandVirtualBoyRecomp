// SPDX-License-Identifier: MIT
//! What the VIP hands to the renderer each frame (docs/RENDERING.md): its worlds as **layers**.
//!
//! The Virtual Boy draws a frame as up to 32 *worlds*, back to front; each is placed on screen
//! with a parallax (left eye at `x - p`, right eye at `x + p`), and objects carry a parallax each.
//! The 3D picture is nothing but those horizontal offsets. So instead of two finished pictures the
//! VIP gives the renderer the layers: each world's (or object's) picture in an atlas, where it goes
//! and its parallax. The renderer can then draw either eye exactly as the hardware does, both
//! (anaglyph, side by side), or one picture whose layers move apart by their depth when the
//! player tilts a phone (gyro) or moves the mouse.
//!
//! [`compose`] is the reference: the picture of one eye, as the hardware shows it. The renderer
//! must give the same pixels at 1× with no tilt (a test in `rc-render`).

/// One eye's picture in pixels.
pub const EYE_W: usize = 384;
pub const EYE_H: usize = 224;
/// The atlas the layers' pictures are packed into (RGBA, `0xAABBGGRR` as bytes `R, G, B, A`).
pub const ATLAS: usize = 2048;

/// Which eyes show a quad.
pub mod eyes {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const BOTH: u8 = 3;
}

/// One rectangle of a layer: a picture in the atlas placed on screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quad {
    /// Where it goes on screen with no parallax (may be partly off screen).
    pub x: i16,
    pub y: i16,
    pub w: u16,
    pub h: u16,
    /// Its picture's top left corner in the atlas.
    pub u: u16,
    pub v: u16,
    /// Horizontal disparity in pixels: the left eye sees it at `x - parallax`, the right eye at
    /// `x + parallax`. Positive is behind the screen.
    pub parallax: i16,
    /// [`eyes`]: a game may give each eye a separate image rather than one image with parallax.
    pub eyes: u8,
    /// The world (0–31) it comes from, for grouping and debugging.
    pub world: u8,
    /// For the layers view only, in half pixels: added to `x` and to the parallax of a picture
    /// the game draws for the left eye alone, so that it sits and moves at the depth its right
    /// partner shows (0 for every other quad; the eyes' views never use it).
    pub layers_shift: i16,
    /// Smooth motion (`interpolate`, not the original): where the quad was a frame before, from
    /// where it is now (screen pixels; 0 when it is new or jumped), and how far its content moved
    /// inside it since (a world's scrolling: texels to add to its `u`, `v` at the frame before).
    pub motion: [i8; 2],
    pub scroll: [i8; 2],
    /// Texels of picture around the quad's in the atlas (a world drawn beyond its window, for its
    /// content to scroll into).
    pub pad: u8,
}

/// The part of the plane a frame shows, in screen pixels: the screen itself, or a wider view
/// around it (docs/RENDERING.md, "Wider views"), always the screen's height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewRect {
    /// The view's left edge (0 or less: the screen lies inside the view).
    pub x: i16,
    /// Its width (at least [`EYE_W`]).
    pub w: u16,
}

impl ViewRect {
    /// The screen alone.
    pub const SCREEN: ViewRect = ViewRect {
        x: 0,
        w: EYE_W as u16,
    };

    /// Whether the view is wider than the screen.
    pub fn is_wide(self) -> bool {
        self != ViewRect::SCREEN
    }

    /// The width of a view `ratio` (width over height) wide at the screen's height: whole
    /// pixels, an even number, from the screen's width to [`MAX_VIEW_W`]. None for the screen's
    /// own shape or narrower.
    pub fn width_for(ratio: f32) -> Option<u16> {
        let w = ((EYE_H as f32 * ratio / 2.0).round() * 2.0) as i32;
        (w > EYE_W as i32).then(|| w.min(MAX_VIEW_W as i32) as u16)
    }
}

/// The widest view drawn (about 2.9:1); a wider window shows it between bars.
pub const MAX_VIEW_W: usize = 640;

impl Default for ViewRect {
    fn default() -> ViewRect {
        ViewRect::SCREEN
    }
}

/// A frame as layers.
#[derive(Debug, Clone)]
pub struct Scene {
    /// `ATLAS × ATLAS` pixels, only the first `atlas_rows` rows in use (shared: a frame that
    /// changes no picture hands on the same atlas).
    pub atlas: std::sync::Arc<Vec<u32>>,
    pub atlas_rows: usize,
    /// Back to front.
    pub quads: Vec<Quad>,
    /// What shows where no layer does.
    pub background: u32,
    /// The atlas changed since the last frame (the renderer uploads its rows in use again).
    pub atlas_changed: bool,
    /// What the frame shows: the screen, or a wider view.
    pub view: ViewRect,
    /// Letters to draw from an outline font, each right after the quad it lies in
    /// ([`crate::text`]; none unless the game gave a glyph table).
    pub glyphs: Vec<crate::text::Glyph>,
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            atlas: std::sync::Arc::new(vec![0; ATLAS * ATLAS]),
            atlas_rows: 0,
            quads: Vec::new(),
            background: 0xff00_0000,
            atlas_changed: true,
            view: ViewRect::SCREEN,
            glyphs: Vec::new(),
        }
    }
}

/// Which eye.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eye {
    Left,
    Right,
}

/// The reference picture of one eye: every quad for that eye, back to front, shifted by its
/// parallax, a pixel with alpha 0 transparent (the VIP's palettes give no other transparency).
pub fn compose(scene: &Scene, eye: Eye) -> Vec<u32> {
    compose_rect(scene, eye, ViewRect::SCREEN)
}

/// One eye's picture of the whole view ([`Scene::view`]: `view.w × EYE_H` pixels), composed as
/// [`compose`] composes the screen.
pub fn compose_view(scene: &Scene, eye: Eye) -> Vec<u32> {
    compose_rect(scene, eye, scene.view)
}

fn compose_rect(scene: &Scene, eye: Eye, view: ViewRect) -> Vec<u32> {
    let (vx, vw) = (i32::from(view.x), usize::from(view.w));
    let mut out = vec![scene.background; vw * EYE_H];
    let (mask, sign) = match eye {
        Eye::Left => (eyes::LEFT, -1),
        Eye::Right => (eyes::RIGHT, 1),
    };
    for q in scene.quads.iter().filter(|q| q.eyes & mask != 0) {
        let x0 = i32::from(q.x) + sign * i32::from(q.parallax);
        for row in 0..i32::from(q.h) {
            let y = i32::from(q.y) + row;
            if !(0..EYE_H as i32).contains(&y) {
                continue;
            }
            for col in 0..i32::from(q.w) {
                let x = x0 + col - vx;
                if !(0..vw as i32).contains(&x) {
                    continue;
                }
                let (u, v) = (
                    usize::from(q.u) + col as usize,
                    usize::from(q.v) + row as usize,
                );
                let p = scene.atlas[v * ATLAS + u];
                if p >> 24 != 0 {
                    out[y as usize * vw + x as usize] = p;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallax_moves_the_eyes_apart() {
        let mut s = Scene::default();
        std::sync::Arc::make_mut(&mut s.atlas)[0] = 0xff00_00ff;
        s.atlas_rows = 1;
        s.quads.push(Quad {
            x: 10,
            y: 5,
            w: 1,
            h: 1,
            parallax: 3,
            eyes: eyes::BOTH,
            ..Quad::default()
        });
        let l = compose(&s, Eye::Left);
        let r = compose(&s, Eye::Right);
        assert_eq!(l[5 * EYE_W + 7], 0xff00_00ff);
        assert_eq!(r[5 * EYE_W + 13], 0xff00_00ff);
        assert_eq!(l[5 * EYE_W + 13], s.background);
    }

    #[test]
    fn one_eye_quads_and_transparency() {
        let mut s = Scene::default();
        let a = std::sync::Arc::make_mut(&mut s.atlas);
        a[0] = 0xff11_1111;
        a[1] = 0x0022_2222;
        s.quads.push(Quad {
            w: 2,
            h: 1,
            eyes: eyes::RIGHT,
            ..Quad::default()
        });
        assert_eq!(compose(&s, Eye::Left)[0], s.background);
        let r = compose(&s, Eye::Right);
        assert_eq!(r[0], 0xff11_1111);
        assert_eq!(r[1], s.background);
    }

    #[test]
    fn a_wider_view_shows_beside_the_screen() {
        let mut s = Scene::default();
        std::sync::Arc::make_mut(&mut s.atlas)[0] = 0xff00_00ff;
        s.quads.push(Quad {
            x: -5,
            y: 2,
            w: 1,
            h: 1,
            eyes: eyes::BOTH,
            ..Quad::default()
        });
        s.view = ViewRect { x: -8, w: 400 };
        assert!(s.view.is_wide());
        assert_eq!(ViewRect::width_for(16.0 / 9.0), Some(398));
        assert_eq!(ViewRect::width_for(21.0 / 9.0), Some(522));
        assert_eq!(ViewRect::width_for(4.0), Some(MAX_VIEW_W as u16));
        assert_eq!(ViewRect::width_for(384.0 / 224.0), None);
        let v = compose_view(&s, Eye::Left);
        assert_eq!(v.len(), 400 * EYE_H);
        assert_eq!(v[2 * 400 + 3], 0xff00_00ff);
        // The screen alone does not show it.
        assert!(!compose(&s, Eye::Left).contains(&0xff00_00ff));
    }
}
