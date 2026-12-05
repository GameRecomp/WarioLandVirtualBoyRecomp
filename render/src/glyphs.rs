// SPDX-License-Identifier: MIT
//! Letters drawn from an outline font (docs/RENDERING.md, "Outline font"): the scene's
//! [`Glyph`]s, each rasterized once per size into a texture of coverage at the factor the picture
//! is shown at, and drawn by the layers' pipeline right after the quad they lie in (their ink, a
//! shadow and an outline from the same coverage, in the colours the scene gives).

use rc_hw::text::Glyph;
use std::collections::HashMap;

/// The outline font that comes with the program: M PLUS Rounded 1c Bold (SIL Open Font License,
/// `LICENSES/MPLUSRounded1c.txt`), as WarioLand3Recomp cut it down.
pub const FONT: &[u8] = include_bytes!("../../assets/fonts/MPLUSRounded1c-Bold.ttf");

/// Whether the built-in font has the character.
pub fn font_has(ch: char) -> bool {
    use ab_glyph::Font;
    ab_glyph::FontRef::try_from_slice(FONT).is_ok_and(|f| f.glyph_id(ch).0 != 0)
}

/// The coverage texture's side in texels.
pub const TEX: u32 = 2048;
/// The most texels a screen pixel gets (the texture holds `TEX / MAX_SCALE` pixels a side).
const MAX_SCALE: u32 = 16;
/// Pixels around the ink in a glyph's slot (its outline and shadow reach one), and between slots.
pub const MARGIN: u32 = 2;
const GAP: u32 = 1;

/// A glyph's picture: its character and its ink's size in screen pixels.
type Key = (char, u8, u8);

pub struct Glyphs {
    font: ab_glyph::FontVec,
    texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    /// Texels per screen pixel the slots are drawn at (0: none yet).
    scale: u32,
    /// Each picture's slot (its top left corner in screen pixels of the texture) and whether it
    /// is drawn at `scale`.
    slots: HashMap<Key, ([u32; 2], bool)>,
    /// The next free place: shelves of slots, left to right.
    shelf: [u32; 3],
}

impl Glyphs {
    pub fn new(device: &wgpu::Device) -> Glyphs {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyphs"),
            size: wgpu::Extent3d {
                width: TEX,
                height: TEX,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glyphs"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Glyphs {
            font: ab_glyph::FontVec::try_from_vec(FONT.to_vec()).expect("the built-in font"),
            texture,
            view,
            sampler,
            scale: 0,
            slots: HashMap::new(),
            shelf: [0; 3],
        }
    }

    /// Texels per screen pixel the slots are drawn at.
    pub fn scale(&self) -> u32 {
        self.scale.max(1)
    }

    /// Whether the font has the character.
    pub fn has(&self, ch: char) -> bool {
        use ab_glyph::Font;
        self.font.glyph_id(ch).0 != 0
    }

    /// The slot of a glyph's picture (its top left corner, in screen pixels of the texture),
    /// made if new; none if the font lacks the character. When the texture is full every slot is
    /// made again.
    pub fn slot(&mut self, g: &Glyph) -> Option<[u32; 2]> {
        let key = (g.ch, g.w, g.h);
        if let Some(s) = self.slots.get(&key) {
            return Some(s.0);
        }
        if !self.has(g.ch) || g.w == 0 || g.h == 0 {
            return None;
        }
        let (w, h) = (
            u32::from(g.w) + 2 * MARGIN + GAP,
            u32::from(g.h) + 2 * MARGIN + GAP,
        );
        let side = TEX / MAX_SCALE;
        for _ in 0..2 {
            let [x, y, shelf_h] = self.shelf;
            let (x, y, shelf_h) = if x + w > side {
                (0, y + shelf_h, 0)
            } else {
                (x, y, shelf_h)
            };
            if y + h <= side && w <= side {
                self.shelf = [x + w, y, shelf_h.max(h)];
                self.slots.insert(key, ([x, y], false));
                return Some([x, y]);
            }
            // Full: every slot made again, at the next rasterize, over a cleared texture.
            self.slots.clear();
            self.shelf = [0; 3];
            self.scale = 0;
        }
        None
    }

    /// Draws the slots not drawn yet at `scale` texels per screen pixel (all of them when the
    /// scale changed).
    pub fn rasterize(&mut self, queue: &wgpu::Queue, scale: u32) {
        let scale = scale.clamp(1, MAX_SCALE);
        if scale != self.scale {
            self.scale = scale;
            for s in self.slots.values_mut() {
                s.1 = false;
            }
            // Nothing of the old size stays (sampling at a slot's edge would read it: a line).
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &vec![0u8; (TEX * TEX) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(TEX),
                    rows_per_image: Some(TEX),
                },
                wgpu::Extent3d {
                    width: TEX,
                    height: TEX,
                    depth_or_array_layers: 1,
                },
            );
        }
        for (&(ch, w, h), slot) in &mut self.slots {
            if slot.1 {
                continue;
            }
            slot.1 = true;
            let (tw, th) = (
                (u32::from(w) + 2 * MARGIN) * scale,
                (u32::from(h) + 2 * MARGIN) * scale,
            );
            let pixels = raster(&self.font, ch, u32::from(w), u32::from(h), scale);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: slot.0[0] * scale,
                        y: slot.0[1] * scale,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(tw),
                    rows_per_image: Some(th),
                },
                wgpu::Extent3d {
                    width: tw,
                    height: th,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
}

/// How far a glyph may be stretched or squeezed beyond its proportions to fill the game's
/// letter's ink box (as WarioLand3Recomp's): its height is the box's, its width the box's within
/// a third of its own; narrower or wider boxes centre it.
const STRETCH: f32 = 4.0 / 3.0;

/// The coverage of `ch` fitted into a `w × h` ink box with [`MARGIN`] around it, at `scale`
/// texels per pixel: `(w + 2·MARGIN)·scale` wide, row by row.
pub fn raster(font: &ab_glyph::FontVec, ch: char, w: u32, h: u32, scale: u32) -> Vec<u8> {
    use ab_glyph::Font;
    let (tw, th) = ((w + 2 * MARGIN) * scale, (h + 2 * MARGIN) * scale);
    let mut pixels = vec![0u8; (tw * th) as usize];
    let id = font.glyph_id(ch);
    // The outline's exact size at a reference scale.
    const REFERENCE: f32 = 200.0;
    let Some(r) = font.outline_glyph(id.with_scale(REFERENCE)) else {
        return pixels;
    };
    let b = r.px_bounds();
    let (gw, gh) = (b.width().max(1.0), b.height().max(1.0));
    let (bw, bh) = ((w * scale) as f32, (h * scale) as f32);
    let natural = gw * bh / gh;
    let width = bw
        .clamp(natural / STRETCH, natural * STRETCH)
        .min(((w + 2 * MARGIN - 1) * scale) as f32);
    // The box's height; its width at that height `natural`, stretched to `width`.
    let y = REFERENCE * bh / gh;
    let glyph = id.with_scale(ab_glyph::PxScale {
        x: y * width / natural,
        y,
    });
    let Some(o) = font.outline_glyph(glyph) else {
        return pixels;
    };
    let ob = o.px_bounds();
    // The ink box's corner, the glyph centred across it.
    let x0 = (MARGIN * scale) as f32 + (bw - ob.width()) / 2.0;
    let y0 = (MARGIN * scale) as f32 + (bh - ob.height()) / 2.0;
    let (x0, y0) = (x0.round() as i32, y0.round() as i32);
    o.draw(|x, y, c| {
        let (px, py) = (x0 + x as i32, y0 + y as i32);
        if (0..tw as i32).contains(&px) && (0..th as i32).contains(&py) {
            let p = &mut pixels[(py as u32 * tw + px as u32) as usize];
            *p = (*p).max((c.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    });
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A digit fills its box: the rows and columns it covers.
    #[test]
    fn a_glyph_fills_the_ink_box() {
        let font = ab_glyph::FontVec::try_from_vec(FONT.to_vec()).unwrap();
        let (w, h, s) = (5u32, 10u32, 8u32);
        let p = raster(&font, '0', w, h, s);
        let tw = (w + 2 * MARGIN) * s;
        let ink = |x: u32, y: u32| p[(y * tw + x) as usize] > 128;
        let th = (h + 2 * MARGIN) * s;
        let rows: Vec<u32> = (0..th).filter(|&y| (0..tw).any(|x| ink(x, y))).collect();
        let cols: Vec<u32> = (0..tw).filter(|&x| (0..th).any(|y| ink(x, y))).collect();
        let (top, bottom) = (rows[0], *rows.last().unwrap() + 1);
        let (left, right) = (cols[0], *cols.last().unwrap() + 1);
        assert!((top as i32 - (MARGIN * s) as i32).abs() <= 2, "{top}");
        assert!(
            (bottom as i32 - ((MARGIN + h) * s) as i32).abs() <= 2,
            "{bottom}"
        );
        // Within a third of its proportions, centred.
        assert!(
            right - left >= w * s * 3 / 4 && right - left <= w * s * 4 / 3,
            "{left}..{right}"
        );
        let middle = (left + right) as i32;
        assert!(
            (middle - ((2 * MARGIN + w) * s) as i32).abs() <= 3,
            "{left}..{right}"
        );
    }
}
