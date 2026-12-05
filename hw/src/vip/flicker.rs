// SPDX-License-Identifier: MIT
//! Pictures a game shows every other frame (`flicker = blend`, docs/RENDERING.md): at the Virtual
//! Boy's 50 Hz such a picture looks half transparent (the intro's beam of light over the
//! waterfall); on a host display at another rate the frames repeat unevenly and it flickers. A
//! picture that was there two frames ago, at the same place, and was nowhere one frame ago, is
//! drawn half transparent; in the frames without it, its copy from the frame before is.
//!
//! A world's picture is known by its world and eyes: blinking when it was there two frames ago at
//! the same place and its world showed nothing for those eyes one frame ago. Objects move while
//! they blink (a hurt Wario walking), so an object's 8 × 8 picture is blinking when its world had
//! objects for those eyes around it two frames ago and none one frame ago; a sprite moving back
//! and forth always has objects there, and is not taken for one.

use std::collections::HashSet;

use super::{Layers, ATLAS};
use crate::scene::Quad;

/// A blinking picture of the last frame: where it was among the quads, and its pixels (colours,
/// half transparent).
#[derive(Debug, Clone)]
struct Kept {
    at: usize,
    quad: Quad,
    object: bool,
    identity: u64,
    pixels: Vec<u32>,
}

/// An 8 × 8 cell of the screen with objects of a world for some eyes.
type Cell = (u8, u8, i16, i16);

#[derive(Debug, Clone, Default)]
pub(super) struct Flicker {
    /// The worlds' quads (identity and place) of the last two frames, and the identities of the
    /// last one.
    placed: [HashSet<u64>; 2],
    identities: HashSet<u64>,
    /// The cells with objects of the last two frames.
    cells: [HashSet<Cell>; 2],
    kept: Vec<Kept>,
}

/// The cells an object's quad covers.
fn cells_of(q: &Quad) -> impl Iterator<Item = Cell> + '_ {
    let (x0, y0) = (q.x.div_euclid(8), q.y.div_euclid(8));
    let (x1, y1) = ((q.x + 7).div_euclid(8), (q.y + 7).div_euclid(8));
    (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (q.world, q.eyes, x, y)))
}

/// Whether a frame had objects of the quad's world and eyes on or next to the cells it covers.
fn near(cells: &HashSet<Cell>, q: &Quad) -> bool {
    cells_of(q).any(|(w, e, x, y)| {
        (-1..=1).any(|dy| (-1..=1).any(|dx| cells.contains(&(w, e, x + dx, y + dy))))
    })
}

fn hash(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x0100_0000_01b3)
}

/// A world's quad's identity: its world and eyes.
fn identity(q: &Quad) -> u64 {
    hash(
        0xcbf2_9ce4_8422_2325,
        u64::from(q.world) << 8 | u64::from(q.eyes),
    )
}

/// Its identity and place.
fn placed(identity: u64, q: &Quad) -> u64 {
    let place = [q.x, q.y, q.w as i16, q.h as i16, q.parallax];
    place
        .iter()
        .fold(identity, |h, &v| hash(h, u64::from(v as u16)))
}

/// Half transparent (atlas pixels are `0xAABBGGRR`, straight alpha).
fn half(p: u32) -> u32 {
    if p >> 24 == 0 {
        p
    } else {
        (p & 0x00ff_ffff) | ((p >> 24) / 2) << 24
    }
}

impl Flicker {
    /// The frame's quads (`quads`, drawn from `layers`, their colours in `atlas` up to row
    /// `rows`): blinking ones made half transparent, and the last frame's blinking ones that this
    /// frame lacks added (below `rows`). Returns the rows in use.
    pub(super) fn apply(
        &mut self,
        layers: &Layers,
        atlas: &mut [u32],
        rows: usize,
        quads: &mut Vec<Quad>,
    ) -> usize {
        let ids: Vec<u64> = layers.quads.iter().map(identity).collect();
        let worlds = || {
            ids.iter()
                .zip(&layers.quads)
                .zip(&layers.object)
                .filter(|(_, &o)| !o)
                .map(|(p, _)| p)
        };
        let now_ids: HashSet<u64> = worlds().map(|(&id, _)| id).collect();
        let now_placed: HashSet<u64> = worlds().map(|(&id, q)| placed(id, q)).collect();
        let now_cells: HashSet<Cell> = layers
            .quads
            .iter()
            .zip(&layers.object)
            .filter(|(_, &o)| o)
            .flat_map(|(q, _)| cells_of(q))
            .collect();
        // Blinking now: here two frames ago, not in the last.
        let mut kept = Vec::new();
        for (i, (&id, q)) in ids.iter().zip(&layers.quads).enumerate() {
            let object = layers.object[i];
            let blinking = if object {
                near(&self.cells[1], q) && !near(&self.cells[0], q)
            } else {
                !self.identities.contains(&id) && self.placed[1].contains(&placed(id, q))
            };
            if !blinking {
                continue;
            }
            // Its picture half transparent, the margin around its window too (smooth motion
            // scrolls into it); the window's pixels kept.
            let [pu, pv, pw, ph] = super::padded(q);
            for y in pv..pv + ph {
                for p in &mut atlas[y * ATLAS + pu..y * ATLAS + pu + pw] {
                    *p = half(*p);
                }
            }
            let mut pixels = Vec::with_capacity(usize::from(q.w) * usize::from(q.h));
            for y in 0..usize::from(q.h) {
                let o = (usize::from(q.v) + y) * ATLAS + usize::from(q.u);
                pixels.extend_from_slice(&atlas[o..o + usize::from(q.w)]);
            }
            kept.push(Kept {
                at: i,
                quad: *q,
                object,
                identity: id,
                pixels,
            });
        }
        // The last frame's blinking pictures this one lacks, at their place among the quads.
        let mut rows = rows;
        let mut added = 0;
        for k in &self.kept {
            let here = if k.object {
                near(&now_cells, &k.quad)
            } else {
                now_ids.contains(&k.identity)
            };
            if here {
                continue;
            }
            let (w, h) = (usize::from(k.quad.w), usize::from(k.quad.h));
            if w > ATLAS || rows + h > ATLAS {
                continue;
            }
            for y in 0..h {
                let o = (rows + y) * ATLAS;
                atlas[o..o + w].copy_from_slice(&k.pixels[y * w..(y + 1) * w]);
            }
            let mut q = k.quad;
            q.u = 0;
            q.v = rows as u16;
            // Its window's picture only, where it was.
            q.pad = 0;
            q.motion = [0; 2];
            q.scroll = [0; 2];
            rows += h;
            quads.insert((k.at + added).min(quads.len()), q);
            added += 1;
        }
        self.placed = [now_placed, std::mem::take(&mut self.placed[0])];
        self.identities = now_ids;
        self.cells = [now_cells, std::mem::take(&mut self.cells[0])];
        self.kept = kept;
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::eyes;

    /// A frame with a world's picture (world 5) or without, and an object that stays (world 3).
    fn frame(with: bool) -> Layers {
        let mut l = Layers::default();
        let pic = vec![super::super::tag::plain(3); 64];
        let q = |world, x| Quad {
            x,
            y: 20,
            eyes: eyes::BOTH,
            world,
            ..Quad::default()
        };
        l.add_object(&pic, q(3, 100), 0);
        if with {
            l.add(&pic, 8, 8, q(5, 40));
        }
        l
    }

    #[test]
    fn a_picture_every_other_frame_is_half_transparent_in_every_frame() {
        let mut f = Flicker::default();
        let mut atlas = vec![0u32; ATLAS * 64];
        let mut shown = Vec::new();
        for n in 0..6 {
            let l = frame(n % 2 == 0);
            for q in &l.quads {
                for y in 0..8 {
                    let o = (usize::from(q.v) + y) * ATLAS + usize::from(q.u);
                    atlas[o..o + 8].fill(0xff11_2233);
                }
            }
            let mut quads = l.quads.clone();
            let rows = f.apply(&l, &mut atlas, l.rows, &mut quads);
            let beam = quads.iter().find(|q| q.world == 5).copied();
            let alpha = beam.map(|q| atlas[usize::from(q.v) * ATLAS + usize::from(q.u)] >> 24);
            shown.push((alpha, rows));
            // The object that stays is never touched.
            let obj = quads.iter().find(|q| q.world == 3).unwrap();
            assert_eq!(
                atlas[usize::from(obj.v) * ATLAS + usize::from(obj.u)] >> 24,
                0xff
            );
        }
        let alphas: Vec<_> = shown.iter().map(|s| s.0).collect();
        // Seen whole twice, missing once, then half transparent in every frame.
        assert_eq!(
            alphas,
            [
                Some(0xff),
                None,
                Some(0x7f),
                Some(0x7f),
                Some(0x7f),
                Some(0x7f)
            ]
        );
    }
}
