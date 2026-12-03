// SPDX-License-Identifier: MIT
//! The program's icon (`tools/icons/vbwarioland.svg`, our own drawing) drawn in code at any size:
//! the window's icon, the macOS bundle's and the iOS app's. The shapes and colours are the SVG's
//! (a 128-unit square); every pixel is sampled 4 × 4 times for smooth edges.

/// The colours, as in the SVG.
const BG: [u8; 3] = [0x12, 0x00, 0x00];
const FAR: [u8; 3] = [0x5a, 0x00, 0x00];
const MID: [u8; 3] = [0xa0, 0x00, 0x00];
const NEAR: [u8; 3] = [0xff, 0x2a, 0x2a];

fn rounded(x: f32, y: f32, (x0, y0, w, h, r): (f32, f32, f32, f32, f32)) -> bool {
    if x < x0 || y < y0 || x > x0 + w || y > y0 + h {
        return false;
    }
    let cx = x.clamp(x0 + r, x0 + w - r);
    let cy = y.clamp(y0 + r, y0 + h - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn circle(x: f32, y: f32, (cx, cy, r): (f32, f32, f32)) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// The hills' top edge at `x` (quadratic curves whose control points sit midway, so `x` is
/// linear in the curve's parameter), or none outside them.
fn hills_top(x: f32) -> Option<f32> {
    // (from x, to x, start y, control y, end y)
    const SEGMENTS: [(f32, f32, f32, f32, f32); 4] = [
        (14.0, 42.0, 78.0, 56.0, 78.0),
        (42.0, 72.0, 78.0, 52.0, 78.0),
        (72.0, 100.0, 78.0, 58.0, 78.0),
        (100.0, 114.0, 78.0, 68.0, 74.0),
    ];
    SEGMENTS
        .iter()
        .find(|s| x >= s.0 && x <= s.1)
        .map(|&(a, b, y0, c, y1)| {
            let t = (x - a) / (b - a);
            (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * c + t * t * y1
        })
}

/// The colour at a point of the 128-unit drawing, if any (later shapes over earlier ones).
fn sample(x: f32, y: f32) -> Option<[u8; 3]> {
    let mut c = None;
    if rounded(x, y, (6.0, 6.0, 116.0, 116.0, 26.0)) {
        c = Some(BG);
    }
    if hills_top(x).is_some_and(|top| y >= top && y <= 90.0) {
        c = Some(FAR);
    }
    for r in [
        (18.0, 86.0, 92.0, 12.0, 3.0),
        (30.0, 72.0, 14.0, 14.0, 2.0),
        (84.0, 66.0, 14.0, 20.0, 2.0),
    ] {
        if rounded(x, y, r) {
            c = Some(MID);
        }
    }
    if circle(x, y, (58.0, 44.0, 17.0)) {
        c = Some(FAR);
    }
    if circle(x, y, (66.0, 44.0, 17.0)) {
        c = Some(NEAR);
    }
    if rounded(x, y, (62.0, 34.0, 8.0, 20.0, 3.0)) {
        c = Some(MID);
    }
    if rounded(x, y, (40.0, 104.0, 20.0, 5.0, 2.5)) {
        c = Some(NEAR);
    }
    if rounded(x, y, (68.0, 104.0, 20.0, 5.0, 2.5)) {
        c = Some(FAR);
    }
    c
}

/// The icon at `size` × `size`, RGBA (`0xAABBGGRR`), transparent around the rounded square.
pub fn rgba(size: u32) -> Vec<u32> {
    const N: u32 = 4;
    let scale = 128.0 / size as f32;
    let mut out = Vec::with_capacity((size * size) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..N {
                for sx in 0..N {
                    let x = (px as f32 + (sx as f32 + 0.5) / N as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / N as f32) * scale;
                    if let Some([cr, cg, cb]) = sample(x, y) {
                        r += u32::from(cr);
                        g += u32::from(cg);
                        b += u32::from(cb);
                        a += 1;
                    }
                }
            }
            let px = if a == 0 {
                0
            } else {
                let alpha = a * 255 / (N * N);
                (alpha << 24) | (b / a) << 16 | (g / a) << 8 | (r / a)
            };
            out.push(px);
        }
    }
    out
}

/// The icon at `size` as PNG.
pub fn png(size: u32) -> Vec<u8> {
    crate::png::encode_rgba(size as usize, size as usize, &rgba(size))
}

/// A macOS icon file (`.icns`) with the icon as PNGs of 128, 256 and 512 pixels.
pub fn icns() -> Vec<u8> {
    let mut body = Vec::new();
    for (kind, size) in [(*b"ic07", 128u32), (*b"ic08", 256), (*b"ic09", 512)] {
        let p = png(size);
        body.extend_from_slice(&kind);
        body.extend_from_slice(&(p.len() as u32 + 8).to_be_bytes());
        body.extend_from_slice(&p);
    }
    let mut out = b"icns".to_vec();
    out.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    out.extend(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_has_its_shapes() {
        let px = rgba(128);
        let at = |x: usize, y: usize| px[y * 128 + x];
        assert_eq!(at(0, 0), 0, "transparent corner");
        assert_eq!(at(64, 20) & 0xff_ffff, 0x00_0012, "background");
        assert_eq!(at(78, 44), 0xff2a_2aff, "the near coin");
        assert_eq!(at(60, 92) & 0xff_ffff, 0x00_00a0, "the ground");
        assert_eq!(&icns()[..4], b"icns");
        assert_eq!(&png(32)[1..4], b"PNG");
    }
}
