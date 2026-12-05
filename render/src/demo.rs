// SPDX-License-Identifier: MIT
//! A test scene of our own (no game graphics): layers at several depths in the Virtual Boy's four
//! shades of red, for the window before the VIP exists and for the renderer's tests. Far layers
//! are wider than the screen so their parallax never shows an edge.

use rc_hw::scene::{eyes, Quad, Scene, ATLAS, EYE_H, EYE_W};

/// The four shades as RGBA (shade 0 is transparent in characters).
pub const SHADES: [u32; 4] = [0x0000_0000, 0xff00_0055, 0xff00_00aa, 0xff00_00ff];

/// A layer's picture in the atlas.
#[derive(Clone, Copy)]
struct Image {
    u: u16,
    v: u16,
    w: u16,
    h: u16,
}

pub struct Demo {
    atlas: std::sync::Arc<Vec<u32>>,
    rows: usize,
    sky: Image,
    hills: Image,
    ground: Image,
    gem: Image,
    first: bool,
}

impl Default for Demo {
    fn default() -> Demo {
        Demo::new()
    }
}

impl Demo {
    pub fn new() -> Demo {
        let mut d = Demo {
            atlas: std::sync::Arc::new(vec![0; ATLAS * ATLAS]),
            rows: 0,
            sky: Image {
                u: 0,
                v: 0,
                w: 0,
                h: 0,
            },
            hills: Image {
                u: 0,
                v: 0,
                w: 0,
                h: 0,
            },
            ground: Image {
                u: 0,
                v: 0,
                w: 0,
                h: 0,
            },
            gem: Image {
                u: 0,
                v: 0,
                w: 0,
                h: 0,
            },
            first: true,
        };
        let wide = EYE_W as u16 + 64;
        d.sky = d.image(wide, EYE_H as u16, |x, y| {
            // Stars on a pattern of dots, and a band of dither near the horizon.
            let h = (x.wrapping_mul(73) ^ y.wrapping_mul(151)) % 97;
            if h == 0 {
                3
            } else if y > 140 && (x + y) % 2 == 0 {
                1
            } else {
                0
            }
        });
        d.hills = d.image(wide, 96, |x, y| {
            let top = 40.0 + 24.0 * ((x as f32) / 37.0).sin() + 10.0 * ((x as f32) / 13.0).cos();
            if (y as f32) < top {
                0
            } else if (y as f32) < top + 3.0 {
                3
            } else {
                1 + ((x / 4 + y / 4) % 2) as u8
            }
        });
        d.ground = d.image(EYE_W as u16, 40, |x, y| {
            if y < 2 {
                3
            } else if (x / 16 + y / 8) % 2 == 0 {
                2
            } else {
                1
            }
        });
        d.gem = d.image(16, 16, |x, y| {
            let (dx, dy) = ((x as i32 - 8).abs(), (y as i32 - 8).abs());
            match dx + dy {
                0..=3 => 3,
                4..=5 => 2,
                6..=7 => 1,
                _ => 0,
            }
        });
        d
    }

    /// Draws a picture of shades into the atlas, row by row below the previous ones.
    fn image(&mut self, w: u16, h: u16, shade: impl Fn(u32, u32) -> u8) -> Image {
        let v = self.rows as u16;
        let atlas = std::sync::Arc::make_mut(&mut self.atlas);
        for y in 0..u32::from(h) {
            for x in 0..u32::from(w) {
                atlas[(self.rows + y as usize) * ATLAS + x as usize] =
                    SHADES[usize::from(shade(x, y) & 3)];
            }
        }
        self.rows += usize::from(h);
        Image { u: 0, v, w, h }
    }

    /// The scene of frame `n`: the gems circle in front of the screen.
    pub fn scene(&mut self, n: u64) -> Scene {
        let quad = |i: Image, x: i16, y: i16, parallax: i16, world: u8| Quad {
            x,
            y,
            w: i.w,
            h: i.h,
            u: i.u,
            v: i.v,
            parallax,
            eyes: eyes::BOTH,
            world,
            ..Quad::default()
        };
        let mut quads = vec![
            quad(self.sky, -32, 0, 12, 31),
            quad(self.hills, -32, 104, 6, 30),
            quad(self.ground, 0, EYE_H as i16 - 40, 0, 29),
        ];
        for k in 0..6u64 {
            let a = (n as f32) / 50.0 + k as f32 * std::f32::consts::TAU / 6.0;
            let x = 184.0 + 120.0 * a.cos();
            let y = 100.0 + 40.0 * a.sin();
            quads.push(quad(self.gem, x as i16, y as i16, -2 - (k as i16), 28));
        }
        let changed = std::mem::replace(&mut self.first, false);
        Scene {
            atlas: self.atlas.clone(),
            atlas_rows: self.rows,
            quads,
            background: 0xff00_0000,
            atlas_changed: changed,
            view: rc_hw::scene::ViewRect::SCREEN,
            glyphs: Vec::new(),
        }
    }
}
