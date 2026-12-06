// SPDX-License-Identifier: MIT
//! The VIP (docs/RESEARCH.md, "The VIP"; docs/RENDERING.md).
//!
//! **Drawing**: at the start of a game frame the VIP draws worlds 31 down to 0 into the frame
//! buffer pair not on display: normal, H-bias and affine backgrounds and the object groups. Here
//! each world (per eye) is first drawn into an image of its own, which is both composited into the
//! frame buffer (the hardware's picture, the reference) and kept as a layer of the frame's
//! [`Scene`] with its parallax. One code path makes both, so they always agree.
//!
//! **Display**: a display frame lasts 20 ms: frame clock high at 0 ms, the left picture from 3 to
//! 8 ms, the clock low at 10 ms, the right picture from 13 to 18 ms. After the right picture the
//! frame is handed to the host ([`Vip::frame_done`]). A game frame lasts `FRMCYC + 1` display
//! frames. The drawing takes as long as its content makes it ([`Vip::draw_cost`], from published
//! measurements of the hardware), its 28 row groups spread evenly over that time.
//!
//! Layer pixels are kept as *tags* (shade, character, texel) and turned into colours when the
//! frame is shown, so brightness changes and colour packs apply to what is on display.

use crate::colors::{Borrowed, Colors};
use crate::parallel;
use crate::scene::{eyes, Quad, Scene, ViewRect, ATLAS, EYE_H, EYE_W};
use std::sync::Arc;

/// CPU cycles (20 MHz) per display frame (20 ms).
pub const FRAME_CYCLES: u32 = 400_000;
const MS: u32 = 20_000;
/// The drawing's time at most: it ends before the next display frame starts (a longer one would
/// run into it on the hardware, with TIMEERR; not modelled).
const DRAW_MAX: u32 = FRAME_CYCLES - 4 * MS;
/// The drawing's time with nothing to draw (the hardware's measured cost of an empty frame).
#[cfg(test)]
const DRAW_EMPTY: u32 = 54_688 + 308;

/// A view wider than the screen (docs/RENDERING.md, "Wider views"): where it lies, and what a
/// game module knows of the planes beside the screen. The frame buffers stay the hardware's; only
/// the layers reach beyond the screen.
#[derive(Debug, Clone, Default)]
pub struct Wide {
    /// The view ([`ViewRect::SCREEN`]: none).
    pub view: ViewRect,
    /// Planes that go on beside the screen, by the BG map their worlds show (the game may put
    /// other worlds before them while it runs, which renumbers the worlds), drawn across the
    /// whole view.
    pub planes: Vec<Plane>,
    /// A level shows: the other worlds and the objects that cross the screen's edge are drawn on
    /// into the view (else they stop at the screen's edge, where screens keep things unseen).
    pub level: bool,
    /// BG maps that hold their whole plane, as a game module knows (a title's hills and clouds,
    /// written once and scrolled): their worlds are drawn across the whole view from the map as
    /// it wraps, as a screen as wide as the view would show them.
    pub whole: Vec<u8>,
}

impl Wide {
    /// How far pictures that stay in the view's middle (a status bar: [`Vip`] finds them as it
    /// draws) move from the screen's place.
    pub fn fixed_shift(&self) -> i32 {
        let v = self.view;
        i32::from(v.x) + (i32::from(v.w) - EYE_W as i32) / 2
    }
}

/// One plane beside the screen, as a game module builds it (from the level's map).
#[derive(Debug, Clone)]
pub struct Plane {
    /// The BG map its worlds show it in.
    pub map: u8,
    /// The first column of `cells`, in 8-pixel columns of the world's plane (as `MX` counts).
    pub col0: i32,
    /// Per column, the cells of the BG map's 64 rows; [`Plane::NONE`] where there is nothing.
    pub cells: Vec<[u16; 64]>,
}

impl Plane {
    /// No cell: transparent (beyond the level).
    pub const NONE: u16 = 0xffff;

    /// The cell at source pixel (sx, sy), and its place as the BG map would hold it. The VIP's
    /// `MX` has 13 bits, a game's place more: columns are matched modulo 1024 (8192 pixels).
    fn cell(&self, sx: i32, sy: i32) -> Option<(u16, u16)> {
        let col = sx.div_euclid(8);
        let row = (sy.div_euclid(8)).rem_euclid(64) as usize;
        let c = self
            .cells
            .get((col - self.col0).rem_euclid(1024) as usize)?[row];
        let place =
            u16::from(self.map & 15) << 12 | (row * 64 + col.rem_euclid(64) as usize) as u16;
        (c != Plane::NONE).then_some((c, place))
    }
}

/// VRAM: frame buffers, characters, background maps, world attributes, column tables, objects.
pub const VRAM_SIZE: usize = 0x4_0000;

pub mod int {
    pub const TIMEERR: u16 = 0x8000;
    pub const XPEND: u16 = 0x4000;
    pub const SBHIT: u16 = 0x2000;
    pub const FRAMESTART: u16 = 0x0010;
    pub const GAMESTART: u16 = 0x0008;
    pub const RFBEND: u16 = 0x0004;
    pub const LFBEND: u16 = 0x0002;
    pub const SCANERR: u16 = 0x0001;
}

/// A layer pixel: bit 31 set when the pixel is drawn (not transparent), bits 0–1 the frame buffer
/// value, bit 30 set when it comes from a character, then the character (bits 2–12), the texel in
/// it after flipping (bits 13–18) and the colour pack's context set it takes its colours from
/// (bits 19–29, 0 for the character's own; `Colors::context`).
pub mod tag {
    pub const OPAQUE: u32 = 1 << 31;
    pub const CHAR: u32 = 1 << 30;
    pub fn new(shade: u8, ch: u16, texel: u8) -> u32 {
        OPAQUE
            | CHAR
            | u32::from(shade & 3)
            | u32::from(ch & 0x7ff) << 2
            | u32::from(texel & 63) << 13
    }
    pub fn plain(shade: u8) -> u32 {
        OPAQUE | u32::from(shade & 3)
    }
    pub fn shade(t: u32) -> u8 {
        (t & 3) as u8
    }
    pub fn ch(t: u32) -> Option<(u16, u8)> {
        (t & CHAR != 0).then_some((((t >> 2) & 0x7ff) as u16, ((t >> 13) & 63) as u8))
    }
    pub fn set(t: u32) -> u16 {
        ((t >> 19) & 0x7ff) as u16
    }
    pub fn with_set(t: u32, set: u16) -> u32 {
        (t & !(0x7ff << 19)) | u32::from(set & 0x7ff) << 19
    }
}

/// The colours (and keys) of the characters written since they were last looked up.
fn refresh_chars(colors: &mut Colors, written: &mut [bool], vram: &[u8]) {
    if colors.is_loaded() {
        for (ch, w) in written.iter_mut().enumerate() {
            if *w {
                *w = false;
                let a = chr_addr(ch as u16);
                let bytes: [u8; 16] = vram[a..a + 16].try_into().unwrap();
                colors.set_char(ch, &bytes);
            }
        }
    }
}

/// The colour a tag's texel is painted with: its context set's, else its character's, else the
/// mode's colour for its shade where the pack asks for it.
fn paint(colors: &Colors, t: u32) -> Option<[u8; 3]> {
    let (ch, texel) = tag::ch(t)?;
    match tag::set(t) {
        0 => None,
        s => colors.set_color(s, texel),
    }
    .or_else(|| colors.color(ch, texel))
    .or_else(|| colors.auto(ch, texel, tag::shade(t)))
}

/// A letter found in a quad as a [`crate::text::Glyph`], in the colours its pixels have in the
/// atlas: the most used shade (transparency too) is its background, the brightest other shade
/// its ink, shade 2 below shade 3 its shadow, shade 1 around it its outline; each the colour most
/// of its pixels have. None without ink.
fn glyph(
    table: &crate::text::Table,
    f: &Found,
    q: &Quad,
    tags: &[u32],
    atlas: &[u32],
) -> Option<crate::text::Glyph> {
    let entry = &table.entries[usize::from(f.entry)];
    let (w, h) = (usize::from(entry.cols) * 8, usize::from(entry.rows) * 8);
    let (u, v) = (
        usize::from(q.u) + usize::from(f.x),
        usize::from(q.v) + usize::from(f.y),
    );
    let at = |x: usize, y: usize| (v + y) * ATLAS + u + x;
    // Per class (shades 0–3 opaque, 4 transparent): how many pixels, and their colours.
    let class = |t: u32| {
        if t & tag::OPAQUE == 0 {
            4
        } else {
            usize::from(tag::shade(t))
        }
    };
    let mut count = [0usize; 5];
    let mut colours: [Vec<u32>; 5] = Default::default();
    for y in 0..h {
        for x in 0..w {
            let c = class(tags[at(x, y)]);
            count[c] += 1;
            colours[c].push(atlas[at(x, y)]);
        }
    }
    let paper = (0..5).max_by_key(|&c| (count[c], c == 4)).unwrap();
    let ink = (0..4).rev().find(|&c| c != paper && count[c] > 0)?;
    let top = colours.map(|mut v| {
        v.sort_unstable();
        let mut best = (0, 0);
        for run in v.chunk_by(|a, b| a == b) {
            if run.len() > best.0 {
                best = (run.len(), run[0]);
            }
        }
        best.1
    });
    let most = |c: usize| top[c];
    let shadow = (ink == 3 && paper != 2 && count[2] > 0).then_some(2);
    let outline = (ink != 1 && paper != 1 && count[1] > 0).then_some(1);
    // The ink's box (its shadow's column to its right left out).
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    let mut ink_right = 0;
    for y in 0..h {
        for x in 0..w {
            let c = class(tags[at(x, y)]);
            if c == ink || Some(c) == shadow {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
            if c == ink {
                ink_right = ink_right.max(x + 1);
            }
        }
    }
    if shadow.is_some() && ink_right < x1 {
        x1 -= 1;
    }
    let paper_colour = if paper == 4 { 0 } else { most(paper) };
    let g = crate::text::Glyph {
        ch: entry.ch,
        x: q.x + (f.x as i16) + x0 as i16,
        y: q.y + (f.y as i16) + y0 as i16,
        w: (x1 - x0) as u8,
        h: (y1 - y0) as u8,
        u: q.u,
        v: q.v,
        parallax: q.parallax,
        eyes: q.eyes,
        layers_shift: q.layers_shift,
        ink: most(ink),
        shadow: shadow.map_or(0, most),
        outline: outline.map_or(0, most),
        paper: paper_colour,
        cells: [u as u16, v as u16, w as u16, h as u16],
        motion: [0, 1].map(|i| q.motion[i].saturating_sub(q.scroll[i])),
    };
    Some(g)
}

/// A quad's picture in the atlas with its margin: u, v, w, h.
fn padded(q: &Quad) -> [usize; 4] {
    let p = usize::from(q.pad);
    [
        usize::from(q.u) - p,
        usize::from(q.v) - p,
        usize::from(q.w) + 2 * p,
        usize::from(q.h) + 2 * p,
    ]
}

/// A texel's colour as the pack had it when the VIP drew it ([`Layers::snapshot`]): painted and the
/// colour, or 0.
const PAINTED: u32 = 0x0100_0000;

fn painted(code: u32) -> Option<[u8; 3]> {
    (code & PAINTED != 0).then_some([code as u8, (code >> 8) as u8, (code >> 16) as u8])
}

/// The layers of one frame buffer pair: tag images packed in shelves, and the quads.
#[derive(Debug, Clone, Default)]
pub struct Layers {
    tags: Vec<u32>,
    rows: usize,
    quads: Vec<Quad>,
    shelf_x: usize,
    shelf_y: usize,
    shelf_h: usize,
    /// The atlas ran out of room: the frame buffers are shown instead.
    overflow: bool,
    /// Drawn by the VIP (else the frame buffers are shown).
    drawn: bool,
    /// Per quad: an object (a sprite's character), not a world.
    object: Vec<bool>,
    /// Per quad: an object's palette (`JPLT` 0–3), for colours where a pack paints nothing.
    palette: Vec<u8>,
    /// Per atlas texel of the quads, its colour from the pack when drawn ([`PAINTED`]):
    /// the game streams characters (a sprite's poses), so by the time the frame is shown a
    /// character may hold other bytes than the ones drawn.
    paints: Vec<u32>,
    /// The view the layers were drawn for ([`Wide`]): shown with them, a frame after it was set.
    view: ViewRect,
    /// The letters of the glyph table found in the worlds ([`Vip::text`]).
    text: Vec<Found>,
    /// What each quad shows, to find it in the next frame (smooth motion): quad, what.
    track: Vec<(usize, Track)>,
}

/// What a quad shows, for smooth motion: a world's picture (by world and eye) and where its
/// window and content are, or an object (by its index) and where.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Track {
    World(usize, Place),
    Object(usize, ObjectPlace),
}

/// A world's window and content on screen (one eye), its BG map and mode (head bits), its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    map: u16,
    window: [i32; 2],
    content: [i32; 2],
    size: [i32; 2],
}

/// An object's place, its parallax and character, and the step it made to get there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ObjectPlace {
    x: i32,
    y: i32,
    parallax: i32,
    ch: u16,
    step: [i32; 2],
}

/// A world rendered ([`Vip::render_world`]), to be placed ([`Vip::place_world`]).
struct Rendered {
    w: usize,
    head: u16,
    ovr: u16,
    /// Letters are looked for in it (a normal world without a plane).
    text: bool,
    my: i32,
    gy: i32,
    /// The eyes' pictures one after the other; per picture its quad, start, width and height.
    img: Vec<u32>,
    quads: Vec<(Quad, usize, usize, usize)>,
    /// Per picture: its window on screen and its corner (cx0, cx1, cy0, cy1, ix0, iy0).
    windows: Vec<[i32; 6]>,
    sources: Vec<i32>,
    places: Vec<Place>,
}

/// Texels of picture drawn around a world's window for smooth motion: as far as content may move
/// in a frame and still be drawn between (farther is a jump).
const PAD: i32 = 8;

/// A letter of the glyph table in a quad: its cells' box from the quad's top left corner.
#[derive(Debug, Clone, Copy)]
struct Found {
    quad: usize,
    x: u16,
    y: u16,
    entry: u16,
}

impl Layers {
    fn clear(&mut self) {
        self.rows = 0;
        self.quads.clear();
        self.object.clear();
        self.palette.clear();
        self.text.clear();
        self.track.clear();
        self.shelf_x = 0;
        self.shelf_y = 0;
        self.shelf_h = 0;
        self.overflow = false;
    }

    /// Room for a `w × h` image: its top left corner in the atlas.
    fn place(&mut self, w: usize, h: usize) -> Option<(usize, usize)> {
        if w > ATLAS {
            return None;
        }
        if self.shelf_x + w > ATLAS {
            self.shelf_y += self.shelf_h;
            self.shelf_x = 0;
            self.shelf_h = 0;
        }
        if self.shelf_y + h > ATLAS {
            self.overflow = true;
            return None;
        }
        let at = (self.shelf_x, self.shelf_y);
        self.shelf_x += w;
        self.shelf_h = self.shelf_h.max(h);
        let rows = self.shelf_y + self.shelf_h;
        if rows > self.rows {
            self.rows = rows;
            if self.tags.len() < rows * ATLAS {
                self.tags.resize(rows * ATLAS, 0);
            }
        }
        Some(at)
    }

    /// Adds an image (row by row, `w × h` tags) as a quad.
    fn add(&mut self, img: &[u32], w: usize, h: usize, mut q: Quad) {
        if w == 0 || h == 0 || self.overflow {
            return;
        }
        let Some((u, v)) = self.place(w, h) else {
            return;
        };
        for row in 0..h {
            let o = (v + row) * ATLAS + u;
            self.tags[o..o + w].copy_from_slice(&img[row * w..(row + 1) * w]);
        }
        // The quad is the picture within its margin (`q.pad`).
        let pad = usize::from(q.pad);
        q.u = (u + pad) as u16;
        q.v = (v + pad) as u16;
        q.w = (w - 2 * pad) as u16;
        q.h = (h - 2 * pad) as u16;
        self.quads.push(q);
        self.object.push(false);
        self.palette.push(0);
    }

    /// The pack's colours of every texel of the quads, as the characters are now.
    fn snapshot(&mut self, colors: &Colors) {
        self.paints.resize(self.tags.len(), 0);
        let rows = self.rows.min(self.paints.len() / ATLAS);
        let (quads, tags) = (&self.quads, &self.tags);
        // A band of the atlas's rows to a thread.
        let jobs = split_bands(quads, &mut self.paints[..rows * ATLAS]);
        crate::parallel::map(jobs, |(qs, band, paints, base)| {
            for q in &quads[qs] {
                let [u, v, w, h] = padded(q);
                for y in v.max(band.start)..(v + h).min(band.end) {
                    let o = y * ATLAS + u;
                    for (dst, &t) in paints[o - base..o - base + w]
                        .iter_mut()
                        .zip(&tags[o..o + w])
                    {
                        *dst = match paint(colors, t) {
                            Some([r, g, b]) => {
                                PAINTED | u32::from(b) << 16 | u32::from(g) << 8 | u32::from(r)
                            }
                            _ => 0,
                        };
                    }
                }
            }
        });
    }

    fn paint_at(&self, o: usize) -> u32 {
        self.paints.get(o).copied().unwrap_or(0)
    }

    /// Adds an object's 8 × 8 picture drawn with palette `palette`.
    fn add_object(&mut self, img: &[u32], q: Quad, palette: u8) {
        let n = self.quads.len();
        self.add(img, 8, 8, q);
        if self.quads.len() > n {
            self.object[n] = true;
            self.palette[n] = palette;
        }
    }
}

/// A sprite's marker drawn this frame (colour step 4): one of the pack's characters, at an
/// object's place.
#[derive(Debug, Clone, Copy)]
struct Mark {
    character: u16,
    x: i32,
    y: i32,
}

/// How far from a shared tile one of its character's markers counts as nearby (pixels, either
/// direction): about a sprite's size.
const NEARBY: i32 = 32;

/// How far step 5 looks for the same shade painted in the sprite around a texel the pack does not
/// know (pixels).
const AROUND: i32 = 12;

/// One eye.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn sign(self) -> i32 {
        if self == Side::Left {
            -1
        } else {
            1
        }
    }
    fn mask(self) -> u8 {
        if self == Side::Left {
            eyes::LEFT
        } else {
            eyes::RIGHT
        }
    }
}

/// How far beside a pixel step 3 looks for a painted one, nearest first.
const BESIDE: [i32; 13] = [0, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, 6];

/// How far apart (screen pixels) a left-only picture and the right-only pictures over it are
/// looked for.
const DISPARITY: i32 = 16;

/// The layers view shows a picture the game draws for the left eye alone in place of both eyes'
/// pictures. Its right partner (the right-only pictures over it) shows the same thing drawn a few
/// pixels apart: that is its depth. Measured as the horizontal shift that lays the most opaque
/// pixels of the two on one another, and kept as `Quad::layers_shift`, which only the layers view
/// uses (the eyes' views stay as the hardware's).
fn place_per_eye_pictures(tags: &[u32], quads: &mut [Quad]) {
    let opaque = |q: &Quad, x: i32, y: i32| -> bool {
        let (cx, cy) = (x - i32::from(q.x), y - i32::from(q.y));
        if cx < 0 || cy < 0 || cx >= i32::from(q.w) || cy >= i32::from(q.h) {
            return false;
        }
        let o = (usize::from(q.v) + cy as usize) * ATLAS + usize::from(q.u) + cx as usize;
        tags.get(o).is_some_and(|t| t & tag::OPAQUE != 0)
    };
    let rights: Vec<Quad> = quads
        .iter()
        .filter(|q| q.eyes == eyes::RIGHT)
        .copied()
        .collect();
    if rights.is_empty() {
        return;
    }
    for l in quads.iter_mut().filter(|q| q.eyes == eyes::LEFT) {
        // Where each eye sees its picture on screen.
        let lx0 = i32::from(l.x) - i32::from(l.parallax);
        let (ly0, lw, lh) = (i32::from(l.y), i32::from(l.w), i32::from(l.h));
        let partners: Vec<&Quad> = rights
            .iter()
            .filter(|r| {
                let rx0 = i32::from(r.x) + i32::from(r.parallax);
                rx0 < lx0 + lw + DISPARITY
                    && lx0 - DISPARITY < rx0 + i32::from(r.w)
                    && i32::from(r.y) < ly0 + lh
                    && ly0 < i32::from(r.y) + i32::from(r.h)
            })
            .collect();
        if partners.is_empty() || lw * lh > 128 * 128 {
            continue;
        }
        // A twin: a right-only picture of the same world, size and row with the same pixels (an
        // object shown once per eye): its distance is the disparity.
        let same = |r: &Quad| {
            (0..l.h).all(|cy| {
                let a = (usize::from(l.v) + usize::from(cy)) * ATLAS + usize::from(l.u);
                let b = (usize::from(r.v) + usize::from(cy)) * ATLAS + usize::from(r.u);
                tags[a..a + usize::from(l.w)] == tags[b..b + usize::from(l.w)]
            })
        };
        let twin = partners
            .iter()
            .find(|r| r.world == l.world && r.w == l.w && r.h == l.h && r.y == l.y && same(r));
        if let Some(r) = twin {
            let d = i32::from(r.x) + i32::from(r.parallax) - lx0;
            l.layers_shift = (d - 2 * i32::from(l.parallax)) as i16;
            continue;
        }
        // Small pictures without a twin keep the world's depth.
        if lw * lh < 256 {
            continue;
        }
        // Up to 48 of the left picture's opaque pixels, spread over it, score each shift.
        let mut points = Vec::new();
        for cy in 0..lh {
            for cx in 0..lw {
                if opaque(l, i32::from(l.x) + cx, ly0 + cy) {
                    points.push((cx, cy));
                }
            }
        }
        if points.is_empty() {
            continue;
        }
        let step = points.len().div_ceil(48);
        let mut best = (0u32, 0i32);
        for d in -DISPARITY..=DISPARITY {
            let mut hits = 0u32;
            for &(cx, cy) in points.iter().step_by(step) {
                // The same point in the right eye, `d` pixels further right on screen.
                let (sx, sy) = (lx0 + cx + d, ly0 + cy);
                if partners
                    .iter()
                    .any(|r| opaque(r, sx - i32::from(r.parallax), sy))
                {
                    hits += 1;
                }
            }
            if hits > best.0 || (hits == best.0 && d.abs() < best.1.abs()) {
                best = (hits, d);
            }
        }
        if best.0 > 0 {
            // Seen midway between the eyes, at half the disparity: x - p + d/2 instead of x, with
            // d/2 as its parallax (in half pixels: d - 2p).
            l.layers_shift = (best.1 - 2 * i32::from(l.parallax)) as i16;
        }
    }
}

/// A pack colour at a shade's level (`0xAABBGGRR`).
fn shaded(gains: &[f32; 4], shade: u8, [r, g, b]: [u8; 3]) -> u32 {
    let k = gains[usize::from(shade & 3)];
    let c = |x: u8| (f32::from(x) * k) as u32;
    0xff00_0000 | c(b) << 16 | c(g) << 8 | c(r)
}

/// A plain fill the pack paints only where it showed, and leaves to the mode's colours elsewhere,
/// takes its most common colours where no context matches (the save points' panels). Within a
/// picture the pack does not paint (a stage's far background) those are squares of another
/// colour: there, a fill takes the colours by depth as the pixels around it. Decided per
/// character and frame, by its edges: of the pixels beside its texels (of other characters) less
/// than one in nine painted (the panels: about one in three; a far background: none).
/// `fills`: (quad, atlas offset).
fn fills_among_unpainted(
    layers: &Layers,
    atlas: &mut [u32],
    gains: &[f32; 4],
    fills: &[(usize, usize)],
) {
    let ch_of = |o: usize| tag::ch(layers.tags[o]).map_or(u16::MAX, |c| c.0);
    // Per character: pixels beside it painted, unpainted.
    let mut votes: std::collections::HashMap<u16, (u32, u32)> = Default::default();
    for &(qi, o) in fills {
        let q = &layers.quads[qi];
        let (x, y) = ((o % ATLAS) as i32, (o / ATLAS) as i32);
        let ch = ch_of(o);
        let v = votes.entry(ch).or_default();
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (px, py) = (x + dx, y + dy);
            if !(i32::from(q.u)..i32::from(q.u) + i32::from(q.w)).contains(&px)
                || !(i32::from(q.v)..i32::from(q.v) + i32::from(q.h)).contains(&py)
            {
                continue;
            }
            let p = py as usize * ATLAS + px as usize;
            let t = layers.tags[p];
            if t & tag::OPAQUE == 0 || ch_of(p) == ch {
                continue;
            }
            if painted(layers.paint_at(p)).is_some() {
                v.0 += 1;
            } else {
                v.1 += 1;
            }
        }
    }
    for &(qi, o) in fills {
        if votes
            .get(&ch_of(o))
            .is_some_and(|&(painted, unpainted)| painted * 8 < unpainted)
        {
            let ramp =
                &crate::colors::AUTO_WORLDS[crate::colors::auto_world(layers.quads[qi].parallax)];
            let shade = tag::shade(layers.tags[o]);
            atlas[o] = shaded(gains, shade, ramp[usize::from(shade)]);
        }
    }
}

/// Colour step 3 (docs/RENDERING.md): a picture the game draws for the right eye alone uses
/// characters of its own, which the pack may not paint. Such a quad takes its colours from what
/// the left eye's own pictures show over it: an unpainted texel takes the colour of the frontmost
/// left-only picture's pixel at the same place if painted, else of the nearest painted one beside
/// it (the eyes' pictures differ by a few pixels sideways), of the same shade. The colour a
/// texel took is kept for that character until it changes: the colours stay put while pictures
/// move, and later frames only look it up (in `scene`). `open`: the texels without a colour yet
/// (quad, atlas offset), by quad.
fn right_from_left(
    layers: &Layers,
    atlas: &mut [u32],
    colors: &mut Colors,
    gains: &[f32; 4],
    open: &[(usize, usize)],
) {
    let pad = BESIDE[BESIDE.len() - 1];
    // The left eye's pictures over the quad, composed (tags; 0 where none).
    let mut left: Vec<(u32, u32)> = Vec::new();
    for group in open.chunk_by(|a, b| a.0 == b.0) {
        let q = &layers.quads[group[0].0];
        let (qx0, qy0) = (i32::from(q.x), i32::from(q.y));
        let (qx1, qy1) = (qx0 + i32::from(q.w), qy0 + i32::from(q.h));
        let (x0, x1) = (qx0 - pad, qx1 + pad);
        let w = (x1 - x0) as usize;
        left.clear();
        left.resize(w * usize::from(q.h), (0, 0));
        let mut any_partner = false;
        for p in layers.quads.iter().filter(|p| p.eyes == eyes::LEFT) {
            let (px0, py0) = (i32::from(p.x), i32::from(p.y));
            let (cx0, cx1) = (px0.max(x0), (px0 + i32::from(p.w)).min(x1));
            let (cy0, cy1) = (py0.max(qy0), (py0 + i32::from(p.h)).min(qy1));
            if cx0 >= cx1 || cy0 >= cy1 {
                continue;
            }
            any_partner = true;
            for y in cy0..cy1 {
                let src = (usize::from(p.v) + (y - py0) as usize) * ATLAS + usize::from(p.u);
                let dst = (y - qy0) as usize * w;
                for x in cx0..cx1 {
                    let t = layers.tags[src + (x - px0) as usize];
                    if t & tag::OPAQUE != 0 {
                        left[dst + (x - x0) as usize] =
                            (t, layers.paint_at(src + (x - px0) as usize));
                    }
                }
            }
        }
        if !any_partner {
            for &(_, o) in group {
                if let Some((ch, texel)) = tag::ch(layers.tags[o]) {
                    colors.borrow(ch, texel, None);
                }
            }
            continue;
        }
        for &(_, o) in group {
            let t = layers.tags[o];
            let Some((ch, texel)) = tag::ch(t) else {
                continue;
            };
            let shade = tag::shade(t);
            // Another pixel of this quad may have searched it already.
            match colors.borrowed(ch, texel) {
                Borrowed::Color(rgb) => {
                    atlas[o] = shaded(gains, shade, rgb);
                    continue;
                }
                Borrowed::Nothing => continue,
                Borrowed::Unknown => {}
            }
            let (row, col) = (o / ATLAS - usize::from(q.v), o % ATLAS - usize::from(q.u));
            let base = row * w + col + pad as usize;
            let found = BESIDE.iter().find_map(|&d| {
                let (pt, code) = left[(base as i32 + d) as usize];
                (tag::shade(pt) == shade).then(|| painted(code)).flatten()
            });
            colors.borrow(ch, texel, found);
            if let Some(rgb) = found {
                atlas[o] = shaded(gains, shade, rgb);
            }
        }
    }
}

/// Colour step 5 (docs/RENDERING.md): the game streams sprites' poses into characters, and the
/// pack has not every pose, nor every pixel of the ones it has. An unpainted texel of an object
/// takes the colour the same shade is painted with nearest around it in the objects drawn there
/// (its own character, the rest of the sprite), up to [`AROUND`] pixels away; else it keeps the
/// red. `unknown`: (quad, atlas offset), by quad.
fn from_the_sprite(
    layers: &Layers,
    atlas: &mut [u32],
    gains: &[f32; 4],
    peak: &[u32; 4],
    unknown: &[(usize, usize)],
    cache: &mut SpriteCache,
) {
    // Offsets around a texel, nearest first.
    static AROUND_OFFSETS: std::sync::OnceLock<Vec<(i32, i32)>> = std::sync::OnceLock::new();
    let around = AROUND_OFFSETS.get_or_init(|| {
        let mut v: Vec<(i32, i32)> = (-AROUND..=AROUND)
            .flat_map(|y| (-AROUND..=AROUND).map(move |x| (x, y)))
            .filter(|&(x, y)| x * x + y * y <= AROUND * AROUND && (x, y) != (0, 0))
            .collect();
        v.sort_by_key(|&(x, y)| (x * x + y * y, y, x));
        v
    });
    let objects: Vec<&Quad> = layers
        .quads
        .iter()
        .zip(&layers.object)
        .filter_map(|(q, &o)| o.then_some(q))
        .collect();
    let side = (8 + 2 * AROUND) as usize;
    cache.frame = cache.frame.wrapping_add(1);
    // What the search sees, and its answer: the key (the painted pixels around, the texels
    // asked for, the shades' peaks), per texel its colour before shading.
    let mut key: Vec<u32> = Vec::with_capacity(side * side + 64 + 4);
    let mut found_all: Vec<Option<[u8; 3]>> = Vec::new();
    for group in unknown.chunk_by(|a, b| a.0 == b.0) {
        let q = &layers.quads[group[0].0];
        let (x0, y0) = (i32::from(q.x) - AROUND, i32::from(q.y) - AROUND);
        // The painted pixels of the objects around the quad, the frontmost on top (a cell: the
        // pack's colour code with the shade in bits 26–27 and bit 31, or 0); and which shades
        // they have.
        key.clear();
        key.resize(side * side, 0);
        let mut shades = 0u8;
        for p in objects.iter().filter(|p| p.eyes & q.eyes != 0) {
            let (px, py) = (i32::from(p.x), i32::from(p.y));
            if px + 8 <= x0 || py + 8 <= y0 || px >= x0 + side as i32 || py >= y0 + side as i32 {
                continue;
            }
            for y in 0..8 {
                for x in 0..8 {
                    let (gx, gy) = (px + x - x0, py + y - y0);
                    if !(0..side as i32).contains(&gx) || !(0..side as i32).contains(&gy) {
                        continue;
                    }
                    let o = (usize::from(p.v) + y as usize) * ATLAS + usize::from(p.u) + x as usize;
                    let (t, code) = (layers.tags[o], layers.paint_at(o));
                    if t & tag::OPAQUE != 0 && code & PAINTED != 0 {
                        key[gy as usize * side + gx as usize] =
                            1 << 31 | u32::from(tag::shade(t)) << 26 | code;
                        shades |= 1 << tag::shade(t);
                    }
                }
            }
        }
        if shades == 0 {
            continue;
        }
        let texel = |o: usize| {
            let (row, col) = (o / ATLAS - usize::from(q.v), o % ATLAS - usize::from(q.u));
            (row as i32, col as i32, tag::shade(layers.tags[o]))
        };
        for &(_, o) in group {
            let (row, col, shade) = texel(o);
            key.push((row as u32) << 16 | (col as u32) << 2 | u32::from(shade));
        }
        key.extend_from_slice(peak);
        // The same pixels around the same texels give the same answer (a sprite standing,
        // walking, scrolled: its parts keep their places among each other).
        let hash = key.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &k| {
            (h ^ u64::from(k)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        let hit = cache.entries.get_mut(&hash).filter(|e| e.0 == key);
        let found: &[Option<[u8; 3]>] = if let Some(e) = hit {
            e.2 = cache.frame;
            &e.1
        } else {
            found_all.clear();
            let near = &key[..side * side];
            for &(_, o) in group {
                let (row, col, shade) = texel(o);
                // The nearest painted pixel of the same shade; else, where the sprite has none
                // of it nearby (a part the pack did not paint, of a shade the rest lacks), the
                // nearest painted pixel's colour made as bright as this shade is to its own.
                let near_at = |dx: i32, dy: i32| {
                    let (gx, gy) = (col + AROUND + dx, row + AROUND + dy);
                    ((0..side as i32).contains(&gx) && (0..side as i32).contains(&gy))
                        .then(|| near[gy as usize * side + gx as usize])
                        .filter(|&c| c != 0)
                };
                let same = shades & 1 << shade != 0;
                found_all.push(around.iter().find_map(|&(dx, dy)| {
                    let c = near_at(dx, dy)?;
                    let (s, rgb) = ((c >> 26 & 3) as u8, painted(c & 0x01ff_ffff)?);
                    if same {
                        return (s == shade).then_some(rgb);
                    }
                    let [r, g, b] = rgb;
                    let from = peak[usize::from(s)].max(1) as f32;
                    let k = peak[usize::from(shade)] as f32 / from;
                    let c = |x: u8| (f32::from(x) * k).min(255.0) as u8;
                    Some([c(r), c(g), c(b)])
                }));
            }
            if cache.entries.len() >= SpriteCache::MOST {
                // The answers not asked for lately go.
                let frame = cache.frame;
                cache.entries.retain(|_, e| frame.wrapping_sub(e.2) < 50);
                if cache.entries.len() >= SpriteCache::MOST {
                    cache.entries.clear();
                }
            }
            let e = cache
                .entries
                .entry(hash)
                .or_insert_with(|| (Vec::new(), Vec::new(), 0));
            *e = (key.clone(), found_all.clone(), cache.frame);
            &e.1
        };
        for (&(_, o), &rgb) in group.iter().zip(found) {
            if let Some(rgb) = rgb {
                atlas[o] = shaded(gains, tag::shade(layers.tags[o]), rgb);
            }
        }
    }
}

/// Step 5's answers kept from frame to frame, by what the search saw ([`from_the_sprite`]).
#[derive(Default)]
struct SpriteCache {
    /// By the key's hash: the key, the colours found, the frame last asked for.
    #[allow(clippy::type_complexity)]
    entries: std::collections::HashMap<u64, (Vec<u32>, Vec<Option<[u8; 3]>>, u32)>,
    frame: u32,
}

impl SpriteCache {
    const MOST: usize = 512;
}

/// Rows of the atlas per piece of work in [`split_bands`].
const BAND: usize = 16;

/// Work for threads of their own: the quads in runs that share no row of the atlas with another
/// (the shelves they lie on), each run's rows cut in pieces of [`BAND`] rows; per piece its quads,
/// its rows, those rows of `rows` (the atlas or a picture of the same layout) and the offset
/// they start at. One piece if the quads do not lie so.
#[allow(clippy::type_complexity)]
fn split_bands<'a, T>(
    quads: &[Quad],
    rows: &'a mut [T],
) -> Vec<(
    std::ops::Range<usize>,
    std::ops::Range<usize>,
    &'a mut [T],
    usize,
)> {
    let mut runs: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> = Vec::new();
    for (i, q) in quads.iter().enumerate() {
        let [_, v, _, h] = padded(q);
        match runs.last_mut() {
            Some((qs, r)) if v < r.end => {
                qs.end = i + 1;
                r.start = r.start.min(v);
                r.end = r.end.max(v + h);
            }
            _ => runs.push((i..i + 1, v..v + h)),
        }
    }
    let total = rows.len() / ATLAS;
    let ordered = runs.windows(2).all(|p| p[0].1.end <= p[1].1.start)
        && runs.last().is_none_or(|r| r.1.end <= total);
    if !ordered {
        return vec![(0..quads.len(), 0..total, rows, 0)];
    }
    let mut out = Vec::new();
    let mut rest = rows;
    let mut at = 0;
    for (qs, r) in runs {
        let (_, tail) = std::mem::take(&mut rest).split_at_mut((r.start - at) * ATLAS);
        rest = tail;
        at = r.start;
        while at < r.end {
            let end = (at + BAND).min(r.end);
            let (piece, tail) = std::mem::take(&mut rest).split_at_mut((end - at) * ATLAS);
            out.push((qs.clone(), at..end, piece, at * ATLAS));
            rest = tail;
            at = end;
        }
    }
    out
}

fn sext(v: u16, bits: u32) -> i32 {
    let s = 32 - bits;
    ((u32::from(v) << s) as i32) >> s
}

pub struct Vip {
    pub vram: Vec<u8>,
    intpnd: u16,
    intenb: u16,
    disp: bool,
    re: bool,
    synce: bool,
    lock: bool,
    pub brt: [u8; 3],
    rest: u8,
    frmcyc: u8,
    xpen: bool,
    sbcmp: u8,
    spt: [u16; 4],
    gplt: [u8; 4],
    jplt: [u8; 4],
    bkcol: u8,
    /// Cycles into the display frame.
    pos: u32,
    game_count: u8,
    /// The pair drawn last (or being drawn).
    draw_buf: usize,
    drawing: bool,
    /// How long the drawing under way takes (cycles).
    draw_cycles: u32,
    sbcount: u8,
    /// The pair on display.
    disp_buf: usize,
    fclk: bool,
    dpbsy: u8,
    layers: [Layers; 2],
    /// The CPU wrote into a frame buffer pair since the VIP last drew it.
    cpu_wrote: [bool; 2],
    /// Each pair's frame buffers as the VIP drew them (both eyes' `0x6000` bytes): what the CPU
    /// changed afterwards is laid over the layers.
    drawn_fb: [Vec<u8>; 2],
    /// A display frame ended: the host shows it.
    pub frame_done: bool,
    pub colors: Colors,
    /// Characters written since the colour cache last saw them.
    chr_written: Vec<bool>,
    /// The brightest level each shade was shown at (colour packs are painted at full brightness).
    peak: [u32; 4],
    /// Each world's picture buffer, kept from frame to frame.
    world_imgs: Vec<Vec<u32>>,
    /// The markers drawn in the frame being drawn (colour step 4).
    marks: Vec<Mark>,
    /// Colour step 5's answers, from frame to frame.
    sprite_cache: SpriteCache,
    /// Pictures shown every other frame drawn half transparent in every frame (`flicker = blend`;
    /// not the original).
    pub blend_flicker: bool,
    flicker: flicker::Flicker,
    /// Time spent drawing (`RC_PROFILE`).
    pub draw_time: std::time::Duration,
    /// A view wider than the screen, set by the host before each frame (not the original).
    pub wide: Wide,
    /// In a wider view, the pictures that stay in its middle in the frame being drawn: BG map and
    /// rows ([`Vip::fixed_pictures`]). Objects do not move with them (in a level the status bar
    /// has none); what reaches into their rows is the level's below its ground (Wario stuck in
    /// it), which the bar hides where it happens to have a glyph on the screen: in the view those
    /// rows show no objects.
    fixed: Vec<(u8, i32, i32)>,
    /// Letters drawn again from an outline font: the game's glyph table (none: the original).
    pub text: Option<std::sync::Arc<crate::text::Table>>,
    /// The characters' keys in the frame being drawn (with `text`).
    chr_keys: Vec<u32>,
    /// Smooth motion (`interpolate`, not the original): worlds drawn with a margin around their
    /// window, and each quad told where it was a frame before ([`Quad::motion`]).
    pub motion: bool,
    /// VRAM bytes a game stores into that are no picture (a value written through a null pointer
    /// lands in the left frame buffer's first byte: four pixels in its top left corner). With a
    /// colour pack they are not laid over the layers as the CPU's drawing (not the original: in
    /// red they show as on the hardware).
    pub stray_stores: Vec<u32>,
    /// The eyes the display shows ([`eyes`]): the layers (and the frame buffers) of an eye it
    /// does not show are not drawn (a view of one eye needs half the work). Both by default, as
    /// the hardware draws them (their frame buffers, the frame hashes).
    pub eyes_shown: u8,
    /// The places of the frame drawn before: worlds (by world and eye), objects (by index).
    before_worlds: Vec<Option<Place>>,
    before_objects: Vec<Option<ObjectPlace>>,
}

crate::state_of! {
    /// The VIP's state for a rewind: its registers and timing, not its memory (the caller keeps
    /// VRAM) nor what it drew from it (the layers, their colours, the flicker's memory: the next
    /// frames draw them again).
    pub struct VipState of Vip {
        intpnd: u16,
        intenb: u16,
        disp: bool,
        re: bool,
        synce: bool,
        lock: bool,
        brt: [u8; 3],
        rest: u8,
        frmcyc: u8,
        xpen: bool,
        sbcmp: u8,
        spt: [u16; 4],
        gplt: [u8; 4],
        jplt: [u8; 4],
        bkcol: u8,
        pos: u32,
        game_count: u8,
        draw_buf: usize,
        drawing: bool,
        draw_cycles: u32,
        sbcount: u8,
        disp_buf: usize,
        fclk: bool,
        dpbsy: u8,
        cpu_wrote: [bool; 2],
        frame_done: bool,
        peak: [u32; 4],
    }
}

impl Vip {
    /// Its state for a rewind ([`VipState`]).
    pub fn state(&self) -> VipState {
        VipState::save(self)
    }

    /// Back to a state [`Vip::state`] took, with VRAM as it was then put back by the caller:
    /// every character is looked at again for its colours.
    pub fn set_state(&mut self, s: &VipState) {
        s.load(self);
        self.chr_written.fill(true);
    }
}

impl Default for Vip {
    fn default() -> Vip {
        Vip {
            vram: vec![0; VRAM_SIZE],
            intpnd: 0,
            intenb: 0,
            disp: false,
            re: false,
            synce: false,
            lock: false,
            brt: [0; 3],
            rest: 0,
            frmcyc: 0,
            xpen: false,
            sbcmp: 0,
            spt: [0; 4],
            gplt: [0; 4],
            jplt: [0; 4],
            bkcol: 0,
            pos: 0,
            game_count: 0,
            draw_buf: 1,
            drawing: false,
            draw_cycles: 56_000,
            sbcount: 0,
            disp_buf: 0,
            fclk: false,
            dpbsy: 0,
            layers: Default::default(),
            cpu_wrote: [false; 2],
            drawn_fb: [Vec::new(), Vec::new()],
            frame_done: false,
            colors: Colors::default(),
            chr_written: vec![true; 2048],
            peak: [1; 4],
            world_imgs: vec![Vec::new(); 32],
            marks: Vec::new(),
            sprite_cache: SpriteCache::default(),
            blend_flicker: false,
            flicker: flicker::Flicker::default(),
            draw_time: std::time::Duration::ZERO,
            wide: Wide::default(),
            fixed: Vec::new(),
            text: None,
            chr_keys: Vec::new(),
            motion: false,
            stray_stores: Vec::new(),
            eyes_shown: eyes::BOTH,
            before_worlds: vec![None; 64],
            before_objects: vec![None; 1024],
        }
    }
}

/// Where character `n`'s 16 bytes are in VRAM.
pub fn chr_addr(n: u16) -> usize {
    let n = usize::from(n & 0x7ff);
    [0x6000, 0xe000, 0x1_6000, 0x1_e000][n >> 9] + (n & 511) * 16
}

impl Vip {
    fn hw(&self, a: usize) -> u16 {
        let a = a & (VRAM_SIZE - 1) & !1;
        u16::from_le_bytes([self.vram[a], self.vram[a + 1]])
    }

    /// Interrupt level 4 requested.
    pub fn irq(&self) -> bool {
        self.intpnd & self.intenb != 0
    }

    /// Cycles until the next timed event.
    pub fn until_event(&self) -> u32 {
        let p = self.pos;
        let mut next = FRAME_CYCLES;
        let mut consider = |t: u32| {
            if t > p && t < next {
                next = t;
            }
        };
        if self.drawing {
            // The next row group's start (group g at g/28 of the drawing), or the end.
            let g = self.group_at(p) + 1;
            consider(self.group_time(g.min(28)));
        }
        for t in [3 * MS, 8 * MS, 10 * MS, 13 * MS, 18 * MS] {
            consider(t);
        }
        next - p
    }

    /// Runs the VIP for `cycles` CPU cycles.
    pub fn advance(&mut self, mut cycles: u32) {
        while cycles > 0 {
            let d = self.until_event();
            if cycles < d {
                self.pos += cycles;
                return;
            }
            cycles -= d;
            self.pos += d;
            self.event();
        }
    }

    fn event(&mut self) {
        let p = self.pos;
        if p >= FRAME_CYCLES {
            self.pos = 0;
            self.frame_start();
            return;
        }
        if self.drawing {
            if p == self.draw_cycles {
                self.drawing = false;
                self.intpnd |= int::XPEND;
            } else {
                let g = self.group_at(p);
                if g > 0 && self.group_time(g) == p {
                    self.group(g as u8);
                }
            }
        }
        let shown = self.disp && self.synce;
        match p {
            x if x == 3 * MS && shown => self.dpbsy = 1 << (self.disp_buf * 2),
            x if x == 8 * MS => {
                self.dpbsy = 0;
                self.intpnd |= int::LFBEND;
            }
            x if x == 10 * MS => self.fclk = false,
            x if x == 13 * MS && shown => self.dpbsy = 2 << (self.disp_buf * 2),
            x if x == 18 * MS => {
                self.dpbsy = 0;
                self.intpnd |= int::RFBEND;
                self.frame_done = true;
            }
            _ => {}
        }
    }

    /// When row group `g` (0–28; 28: the end) of the drawing starts.
    fn group_time(&self, g: u32) -> u32 {
        (u64::from(self.draw_cycles) * u64::from(g) / 28) as u32
    }

    /// The row group under way at `p`.
    fn group_at(&self, p: u32) -> u32 {
        (0..28)
            .rev()
            .find(|&g| self.group_time(g) <= p)
            .unwrap_or(0)
    }

    /// How long drawing the current worlds takes, in CPU cycles, by the costs measured on the
    /// hardware (published by the Virtual Boy community, skyfloogle's "VIP timing"): a base for
    /// the frame, then per world by its kind: normal backgrounds by the 8-row strips and tiles
    /// they cover, H-bias by rows and the tiles their spread covers, affine by rows and pixels,
    /// object groups by object and strip. The small corrections per strip are left out.
    pub fn draw_cost(&self) -> u32 {
        let mut c: u64 = 54_688;
        let mut object_worlds = 0u32;
        let mut group = 3usize;
        for w in (0..32usize).rev() {
            let a = 0x3_d800 + w * 32;
            let head = self.hw(a);
            if head & 0x40 != 0 {
                c += 308;
                break;
            }
            if head & 0xc000 == 0 {
                c += 561;
                continue;
            }
            let field = |i: usize| self.hw(a + i * 2);
            let mode = (head >> 12) & 3;
            if mode == 3 {
                object_worlds += 1;
                c += 757;
                // Every fourth object world from the fifth costs much more.
                if object_worlds >= 5 && (object_worlds - 5).is_multiple_of(4) {
                    c += 28_896;
                }
                c += u64::from(self.objects_cost(group));
                group = (group + 3) & 3;
                continue;
            }
            let gy = sext(field(3), 16);
            let w_px = if mode == 2 {
                i32::from(field(7) & 0x3ff)
            } else {
                sext(field(7), 13)
            } + 1;
            let mut h = sext(field(8), 16) + 1;
            if mode != 2 && (1..8).contains(&h) {
                h = 8;
            }
            if w_px <= 0 || h <= 0 {
                c += 561;
                continue;
            }
            let (top, bottom) = (gy.max(0), (gy + h).min(EYE_H as i32));
            let rows = (bottom - top).max(0) as u64;
            let w_px = w_px.min(EYE_W as i32 * 4) as u64;
            match mode {
                2 => c += 908 + 80 * rows + 4 * w_px.min(EYE_W as u64) * rows,
                1 => {
                    let mp = u64::from(sext(field(5), 15).unsigned_abs());
                    let tiles = (w_px + 2 * mp).div_ceil(8);
                    c += 880 + 98 * rows + 4 * tiles * rows;
                }
                _ => {
                    c += 880;
                    let tiles = w_px.div_ceil(8);
                    if rows > 0 {
                        // Every strip the world reaches, below GY to the strip's end.
                        let (s0, s1) = (top / 8, (bottom - 1) / 8);
                        for s in s0..=s1 {
                            let r0 = (s * 8).max(top);
                            let r1 = (s * 8 + 8).min(EYE_H as i32);
                            c += 91 + 2 * tiles + 2 * (r1 - r0) as u64;
                        }
                    }
                }
            }
        }
        c.min(u64::from(DRAW_MAX)) as u32
    }

    /// The cost of an object group: per object and strip, 1 off it, else 42, 5 more when its top
    /// row is above the strip, and 2 per row of it in the strip.
    fn objects_cost(&self, group: usize) -> u32 {
        let end = usize::from(self.spt[group]);
        let start = if group == 0 {
            0
        } else {
            (usize::from(self.spt[group - 1]) + 1) & 1023
        };
        let count = (end.wrapping_sub(start) & 1023) + 1;
        let mut c = 0u32;
        for k in 0..count {
            let i = (end + 1024 - k) & 1023;
            let jy = i32::from(self.hw(0x3_e000 + i * 8 + 4) as u8);
            let jy = if jy >= 0xe0 { jy - 256 } else { jy };
            for s in 0..28 {
                let (r0, r1) = ((s * 8).max(jy), (s * 8 + 8).min(jy + 8));
                if r0 >= r1 {
                    c += 1;
                } else {
                    c += 42 + if jy < s * 8 { 5 } else { 0 } + 2 * (r1 - r0) as u32;
                }
            }
        }
        c
    }

    fn group(&mut self, g: u8) {
        self.sbcount = g;
        if g == self.sbcmp {
            self.intpnd |= int::SBHIT;
        }
    }

    fn frame_start(&mut self) {
        self.fclk = true;
        self.intpnd |= int::FRAMESTART;
        if self.game_count == 0 {
            self.game_count = self.frmcyc;
            if self.xpen {
                if self.drawing {
                    self.intpnd |= int::TIMEERR;
                }
                self.disp_buf = self.draw_buf;
                self.draw_buf ^= 1;
                // (No clock in the browser's WebAssembly: there the time is not measured.)
                #[cfg(not(target_family = "wasm"))]
                let t = std::time::Instant::now();
                self.draw_cycles = self.draw_cost();
                self.draw(self.draw_buf);
                #[cfg(not(target_family = "wasm"))]
                {
                    self.draw_time += t.elapsed();
                }
                self.drawing = true;
                self.intpnd |= int::GAMESTART;
                self.group(0);
            }
        } else {
            self.game_count -= 1;
        }
    }

    // ---- registers ----

    pub fn read16(&self, addr: u32) -> u16 {
        let a = (addr & 0x7_ffff) as usize;
        match a {
            0..=0x3_ffff => self.hw(a),
            0x5_f800..=0x5_f87f => self.reg_read(a & 0x7e),
            0x7_8000..=0x7_ffff => self.hw(chr_addr(((a - 0x7_8000) / 16) as u16) + (a & 15)),
            _ => 0,
        }
    }

    pub fn read8(&self, addr: u32) -> u8 {
        let h = self.read16(addr & !1);
        if addr & 1 == 0 {
            h as u8
        } else {
            (h >> 8) as u8
        }
    }

    fn reg_read(&self, r: usize) -> u16 {
        match r {
            0x00 => self.intpnd,
            0x02 => self.intenb,
            0x20 => {
                u16::from(self.lock) << 10
                    | u16::from(self.synce) << 9
                    | u16::from(self.re) << 8
                    | u16::from(self.fclk) << 7
                    | 1 << 6
                    | u16::from(self.dpbsy) << 2
                    | u16::from(self.disp) << 1
            }
            0x24 => u16::from(self.brt[0]),
            0x26 => u16::from(self.brt[1]),
            0x28 => u16::from(self.brt[2]),
            0x2a => u16::from(self.rest),
            0x2e => u16::from(self.frmcyc),
            0x30 => 0x0000,
            0x40 => {
                let busy = if self.drawing { 1 << self.draw_buf } else { 0 };
                u16::from(self.sbcount) << 8 | busy << 2 | u16::from(self.xpen) << 1
            }
            0x44 => 2,
            0x48..=0x4e => self.spt[(r - 0x48) / 2],
            0x60..=0x66 => u16::from(self.gplt[(r - 0x60) / 2]),
            0x68..=0x6e => u16::from(self.jplt[(r - 0x68) / 2]),
            0x70 => u16::from(self.bkcol),
            _ => 0,
        }
    }

    pub fn write16(&mut self, addr: u32, v: u16) {
        let a = (addr & 0x7_ffff) as usize & !1;
        match a {
            0..=0x3_ffff => self.vram_write(a, v),
            0x5_f800..=0x5_f87f => self.reg_write(a & 0x7e, v),
            0x7_8000..=0x7_ffff => {
                self.vram_write(chr_addr(((a - 0x7_8000) / 16) as u16) + (a & 15), v)
            }
            _ => {}
        }
    }

    /// Byte writes: plain in VRAM; to the registers a halfword write (odd addresses shifted up).
    pub fn write8(&mut self, addr: u32, v: u8) {
        let a = (addr & 0x7_ffff) as usize;
        if (0x5_e000..0x6_0000).contains(&a) {
            let h = if a & 1 == 0 {
                u16::from(v)
            } else {
                u16::from(v) << 8
            };
            self.write16(addr & !1, h);
            return;
        }
        let h = self.read16(addr & !1);
        let h = if addr & 1 == 0 {
            (h & 0xff00) | u16::from(v)
        } else {
            (h & 0x00ff) | u16::from(v) << 8
        };
        self.write16(addr & !1, h);
    }

    fn vram_write(&mut self, a: usize, v: u16) {
        self.vram[a..a + 2].copy_from_slice(&v.to_le_bytes());
        if a < 0x2_0000 {
            if a & 0x7fff < 0x6000 {
                self.cpu_wrote[(a >> 15) & 1] = true;
            } else {
                let t = match a >> 13 {
                    0x3 => 0,
                    0x7 => 1,
                    0xb => 2,
                    _ => 3,
                };
                self.chr_written[t * 512 + ((a & 0x1fff) >> 4)] = true;
            }
        }
    }

    fn reg_write(&mut self, r: usize, v: u16) {
        match r {
            0x02 => self.intenb = v & 0xe01f,
            0x04 => self.intpnd &= !v,
            0x22 => {
                if v & 1 != 0 {
                    let m = int::TIMEERR
                        | int::FRAMESTART
                        | int::GAMESTART
                        | int::RFBEND
                        | int::LFBEND
                        | int::SCANERR;
                    self.intpnd &= !m;
                    self.intenb &= !m;
                }
                self.disp = v & 2 != 0;
                self.re = v & 0x100 != 0;
                self.synce = v & 0x200 != 0;
                self.lock = v & 0x400 != 0;
            }
            0x24 => self.brt[0] = v as u8,
            0x26 => self.brt[1] = v as u8,
            0x28 => self.brt[2] = v as u8,
            0x2a => self.rest = v as u8,
            0x2e => self.frmcyc = (v & 15) as u8,
            0x42 => {
                if v & 1 != 0 {
                    self.xpen = false;
                    let m = int::TIMEERR | int::XPEND | int::SBHIT;
                    self.intpnd &= !m;
                    self.intenb &= !m;
                } else {
                    self.xpen = v & 2 != 0;
                }
                self.sbcmp = ((v >> 8) & 31) as u8;
            }
            0x48..=0x4e => self.spt[(r - 0x48) / 2] = v & 0x3ff,
            0x60..=0x66 => self.gplt[(r - 0x60) / 2] = v as u8,
            0x68..=0x6e => self.jplt[(r - 0x68) / 2] = v as u8,
            0x70 => self.bkcol = (v & 3) as u8,
            _ => {}
        }
    }

    // ---- drawing ----

    /// A character's pixel (0–3) at (x, y) in it.
    fn chr_pixel(&self, ch: u16, x: usize, y: usize) -> u8 {
        let row = self.hw(chr_addr(ch) + y * 2);
        ((row >> (x * 2)) & 3) as u8
    }

    /// The tag of a background cell's pixel at (x, y) in it (0 when transparent).
    fn cell_pixel(&self, cell: u16, x: usize, y: usize, palettes: &[u8; 4]) -> u32 {
        let ch = cell & 0x7ff;
        let x = if cell & 0x2000 != 0 { 7 - x } else { x };
        let y = if cell & 0x1000 != 0 { 7 - y } else { y };
        let p = self.chr_pixel(ch, x, y);
        if p == 0 {
            return 0;
        }
        let shade = (palettes[usize::from(cell >> 14)] >> (p * 2)) & 3;
        tag::new(shade, ch, (y * 8 + x) as u8)
    }

    /// The background of world `w` at source pixel (sx, sy).
    fn bg_pixel(&self, head: u16, ovr: u16, sx: i32, sy: i32, world: u8) -> u32 {
        let (cell, place) = self.bg_cell(head, ovr, sx, sy);
        let t = self.cell_pixel(cell, (sx & 7) as usize, (sy & 7) as usize, &self.gplt);
        if t == 0 || !self.colors.has_contexts() {
            return t;
        }
        let set = self
            .colors
            .context(cell & 0x7ff, Some(place), (cell >> 14) as u8, world);
        tag::with_set(t, set)
    }

    /// A row of a background from source pixel (sx, sy) into `out`, a cell at a time.
    fn bg_row(&self, head: u16, ovr: u16, sx: i32, sy: i32, out: &mut [u32], world: u8) {
        self.cells_row(sx, sy, out, world, |x, y| {
            Some(self.bg_cell(head, ovr, x, y))
        });
    }

    /// A row from source pixel (sx, sy) into `out`, a cell at a time, the cells (and their places)
    /// from `cell_at` (none: transparent).
    fn cells_row(
        &self,
        mut sx: i32,
        sy: i32,
        out: &mut [u32],
        world: u8,
        cell_at: impl Fn(i32, i32) -> Option<(u16, u16)>,
    ) {
        let contexts = self.colors.has_contexts();
        let mut k = 0;
        while k < out.len() {
            let first = (sx & 7) as usize;
            let run = (8 - first).min(out.len() - k);
            let Some((cell, place)) = cell_at(sx, sy) else {
                out[k..k + run].fill(0);
                k += run;
                sx += run as i32;
                continue;
            };
            let set = if contexts {
                self.colors
                    .context(cell & 0x7ff, Some(place), (cell >> 14) as u8, world)
            } else {
                0
            };
            let ch = cell & 0x7ff;
            let ty = if cell & 0x1000 != 0 {
                7 - (sy & 7)
            } else {
                sy & 7
            } as usize;
            let row = self.hw(chr_addr(ch) + ty * 2);
            let pal = self.gplt[usize::from(cell >> 14)];
            for (n, slot) in out[k..k + run].iter_mut().enumerate() {
                let x = first + n;
                let tx = if cell & 0x2000 != 0 { 7 - x } else { x };
                let p = ((row >> (tx * 2)) & 3) as u8;
                *slot = if p == 0 {
                    0
                } else {
                    tag::with_set(tag::new((pal >> (p * 2)) & 3, ch, (ty * 8 + tx) as u8), set)
                };
            }
            k += run;
            sx += run as i32;
        }
    }

    /// The background cell at source pixel (sx, sy) (the overplane cell outside it when set).
    /// The BG cell at (sx, sy) of a world's map, and its place (BG map << 12 | cell).
    fn bg_cell(&self, head: u16, ovr: u16, sx: i32, sy: i32) -> (u16, u16) {
        let scx = u32::from((head >> 10) & 3);
        let scy = u32::from((head >> 8) & 3);
        let (bw, bh) = (512i32 << scx, 512i32 << scy);
        if head & 0x80 != 0 && (sx < 0 || sy < 0 || sx >= bw || sy >= bh) {
            (self.hw(0x2_0000 + usize::from(ovr) * 2), ovr)
        } else {
            let (sx, sy) = (sx.rem_euclid(bw), sy.rem_euclid(bh));
            let maps = 1usize << (scx + scy);
            let mut base = usize::from(head & 15);
            let (mx, my) = ((sx >> 9) as usize, (sy >> 9) as usize);
            let map = if maps > 8 {
                let wide = (8usize >> scy).max(1);
                base &= 8;
                base + my * wide + mx % wide
            } else {
                base &= !(maps - 1);
                base + my * (1 << scx) + mx
            };
            let cell = ((sy as usize & 511) >> 3) * 64 + ((sx as usize & 511) >> 3);
            let a = 0x2_0000 + (map & 15) * 0x2000 + cell * 2;
            (self.hw(a), ((map & 15) << 12 | cell) as u16)
        }
    }

    fn param(&self, base: u16, offset: usize) -> u16 {
        self.hw(0x2_0000 | ((usize::from(base) * 2 + offset) & 0x1_ffff))
    }

    /// The colours (and keys) of the characters written since they were last looked up.
    fn refresh_chars(&mut self) {
        refresh_chars(&mut self.colors, &mut self.chr_written, &self.vram);
    }

    fn draw(&mut self, buf: usize) {
        // The colours are taken while drawing, by the characters' bytes drawn.
        self.refresh_chars();
        let mut fb = [
            vec![self.bkcol; EYE_W * EYE_H],
            vec![self.bkcol; EYE_W * EYE_H],
        ];
        let mut layers = std::mem::take(&mut self.layers[buf]);
        layers.clear();
        self.collect_marks();
        self.fixed = self.fixed_pictures();
        if self.text.is_some() {
            let mut keys = std::mem::take(&mut self.chr_keys);
            keys.clear();
            keys.extend((0..2048u16).map(|c| {
                let a = chr_addr(c);
                rc_colorpack::tile_key(self.vram[a..a + 16].try_into().unwrap())
            }));
            self.chr_keys = keys;
        }
        // The worlds shown, back to front; the backgrounds' pictures rendered in parallel, then
        // each world placed in order (the frame buffers are drawn back to front).
        let mut shown: Vec<(usize, u16)> = Vec::new();
        for w in (0..32usize).rev() {
            let head = self.hw(0x3_d800 + w * 32);
            if head & 0x40 != 0 {
                break;
            }
            if head & 0xc000 != 0 {
                shown.push((w, head));
            }
        }
        let backgrounds: Vec<(usize, u16)> = shown
            .iter()
            .copied()
            .filter(|&(_, head)| (head >> 12) & 3 != 3)
            .collect();
        // Each world's picture in its buffer, kept from frame to frame.
        let jobs: Vec<(usize, u16, Vec<u32>)> = backgrounds
            .iter()
            .map(|&(w, head)| (w, head, std::mem::take(&mut self.world_imgs[w])))
            .collect();
        let mut rendered =
            parallel::map(jobs, |(w, head, img)| self.render_world(w, head, img)).into_iter();
        let mut group = 3usize;
        for &(w, head) in &shown {
            if (head >> 12) & 3 == 3 {
                self.draw_objects(group, w as u8, &mut fb, &mut layers);
                group = (group + 3) & 3;
            } else if let Some(r) = rendered.next().flatten() {
                let w = r.w;
                self.world_imgs[w] = self.place_world(r, &mut fb, &mut layers);
            }
        }
        self.track_motion(&mut layers);
        // The frame buffers, column by column, 8 rows to a halfword.
        for (e, pic) in fb.iter().enumerate() {
            let base = e * 0x1_0000 + buf * 0x8000;
            for x in 0..EYE_W {
                for g in 0..EYE_H / 8 {
                    let mut h = 0u16;
                    for k in 0..8 {
                        h |= u16::from(pic[(g * 8 + k) * EYE_W + x]) << (k * 2);
                    }
                    let o = base + (x * 32 + g) * 2;
                    self.vram[o..o + 2].copy_from_slice(&h.to_le_bytes());
                }
            }
        }
        layers.snapshot(&self.colors);
        layers.drawn = true;
        layers.view = self.wide.view;
        self.layers[buf] = layers;
        self.cpu_wrote[buf] = false;
        let kept = &mut self.drawn_fb[buf];
        kept.clear();
        for e in 0..2 {
            let base = e * 0x1_0000 + buf * 0x8000;
            kept.extend_from_slice(&self.vram[base..base + 0x6000]);
        }
    }

    /// World `w`'s pictures, one per eye that shows it (only reading VRAM: worlds are rendered in
    /// parallel, [`Vip::place_world`] puts them into the frame buffers and the layers in order).
    fn render_world(&self, w: usize, head: u16, mut img: Vec<u32>) -> Option<Rendered> {
        let a = 0x3_d800 + w * 32;
        let field = |i: usize| self.hw(a + i * 2);
        let mode = (head >> 12) & 3;
        let gx = sext(field(1), 10);
        let gp = sext(field(2), 10);
        let gy = sext(field(3), 16);
        let mx = sext(field(4), 13);
        let mp = sext(field(5), 15);
        let my = sext(field(6), 13);
        let width = if mode == 2 {
            i32::from(field(7) & 0x3ff)
        } else {
            sext(field(7), 13)
        } + 1;
        let mut height = sext(field(8), 16) + 1;
        let param = field(9);
        let ovr = field(10);
        if mode != 2 && (1..8).contains(&height) {
            height = 8;
        }
        if width <= 0 || height <= 0 {
            return None;
        }
        // A wider view: the view's edges, and the plane beside the screen if a game module gave one.
        let (v0, v1) = (
            i32::from(self.wide.view.x),
            i32::from(self.wide.view.x) + i32::from(self.wide.view.w),
        );
        let plane = self
            .wide
            .planes
            .iter()
            .find(|p| u16::from(p.map) == head & 15)
            .filter(|_| mode < 2 && self.wide.view.is_wide());
        let whole = plane.is_none()
            && mode < 2
            && self.wide.view.is_wide()
            && self.wide.whole.iter().any(|&m| u16::from(m) == head & 15);
        // Each eye's picture, then one quad for both when they are the same.
        // Quad, start in img, the image's w, h (with the margin).
        let mut quads: Vec<(Quad, usize, usize, usize)> = Vec::new();
        // Per quad: the source pixel at its left edge (letters are looked for in normal worlds),
        // and where its window and content are (smooth motion).
        let mut sources: Vec<i32> = Vec::new();
        let mut places: Vec<Place> = Vec::new();
        // Smooth motion: a margin of picture around the window for its content to scroll into.
        let pad = if self.motion && mode < 2 { PAD } else { 0 };
        img.clear();
        // Per quad: its window on screen and its image's corner (cx0, cx1, cy0, cy1, ix0, iy0).
        let mut windows: Vec<[i32; 6]> = Vec::new();
        for side in [Side::Left, Side::Right] {
            let on = if side == Side::Left {
                head & 0x8000 != 0
            } else {
                head & 0x4000 != 0
            };
            // (An eye the display does not show: no picture for it, nor its frame buffer.)
            if !on || self.eyes_shown & side.mask() == 0 {
                continue;
            }
            let s = side.sign();
            let x0 = gx + s * gp;
            // Clipped to the screen, or to a wider view; a plane that goes on beside the screen
            // (a game module's, or a whole map's) fills the whole view.
            let (cx0, cx1) = match plane {
                Some(_) => (v0, v1),
                None if whole => (v0, v1),
                None if self.wide.level => (x0.max(v0), (x0 + width).min(v1)),
                None => (x0.max(0), (x0 + width).min(EYE_W as i32)),
            };
            let (cy0, cy1) = (gy.max(0), (gy + height).min(EYE_H as i32));
            if cx0 >= cx1 || cy0 >= cy1 {
                continue;
            }
            // The image: the window and the margin around it.
            let (ix0, ix1, iy0, iy1) = (cx0 - pad, cx1 + pad, cy0 - pad, cy1 + pad);
            let (iw, ih) = ((ix1 - ix0) as usize, (iy1 - iy0) as usize);
            let start = img.len();
            img.resize(start + iw * ih, 0);
            for y in iy0..iy1 {
                let j = y - gy;
                let row = start + (y - iy0) as usize * iw;
                match mode {
                    0 | 1 => {
                        let mut sx0 = mx + s * mp;
                        if mode == 1 {
                            let off = usize::try_from(j.min(height - 1)).unwrap_or(0) * 4;
                            let l = self.param(param, off);
                            let r =
                                self.hw(0x2_0000 | ((usize::from(param) * 2 + off) & 0x1_ffff) | 2);
                            sx0 += sext(if side == Side::Left { l } else { r }, 13);
                        }
                        let out = &mut img[row..row + iw];
                        match plane {
                            None => self.bg_row(head, ovr, sx0 + (ix0 - x0), my + j, out, w as u8),
                            Some(p) => {
                                // The hardware's picture on the screen, the plane beside it.
                                let a = x0.max(0).clamp(ix0, ix1);
                                let b = (x0 + width).min(EYE_W as i32).clamp(a, ix1);
                                let (left, rest) = out.split_at_mut((a - ix0) as usize);
                                let (mid, right) = rest.split_at_mut((b - a) as usize);
                                let at = |x: i32| sx0 + (x - x0);
                                let from_plane = |x, y| p.cell(x, y);
                                self.cells_row(at(ix0), my + j, left, w as u8, from_plane);
                                self.bg_row(head, ovr, at(a), my + j, mid, w as u8);
                                self.cells_row(at(b), my + j, right, w as u8, from_plane);
                            }
                        }
                    }
                    _ => {
                        let off = usize::try_from(j).unwrap_or(0) * 16;
                        let amx = i32::from(self.param(param, off) as i16);
                        let amp = i32::from(self.param(param, off + 2) as i16);
                        let amy = i32::from(self.param(param, off + 4) as i16);
                        let dx = i32::from(self.param(param, off + 6) as i16);
                        let dy = i32::from(self.param(param, off + 8) as i16);
                        for x in cx0..cx1 {
                            let i = x - x0;
                            let i = match (side, amp < 0) {
                                (Side::Left, true) => i - amp,
                                (Side::Right, false) => i + amp,
                                _ => i,
                            };
                            let sx = ((amx << 6) + dx * i) >> 9;
                            let sy = ((amy << 6) + dy * i) >> 9;
                            img[row + (x - cx0) as usize] =
                                self.bg_pixel(head, ovr, sx, sy, w as u8);
                        }
                    }
                }
            }
            // The quad sits where the picture's content is from the middle: content parallax
            // GP − MP for backgrounds (the source moves by MP), GP for affine worlds.
            let parallax = if mode == 2 { gp } else { gp - mp };
            sources.push(mx + s * mp + (cx0 - x0));
            // The window's place and its content's (where source pixel 0 lies) on screen.
            places.push(Place {
                map: head & 0x3f0f,
                window: [x0, gy],
                content: [x0 - (mx + s * mp), gy - my],
                size: [width, height],
            });
            let q = Quad {
                x: (cx0 - s * parallax) as i16,
                y: cy0 as i16,
                parallax: parallax as i16,
                eyes: side.mask(),
                world: w as u8,
                pad: pad as u8,
                ..Quad::default()
            };
            quads.push((q, start, iw, ih));
            windows.push([cx0, cx1, cy0, cy1, ix0, iy0]);
        }
        if mode < 2 && self.fixed.iter().any(|f| u16::from(f.0) == head & 15) {
            let dx = self.wide.fixed_shift() as i16;
            for q in &mut quads {
                q.0.x += dx;
            }
        }
        Some(Rendered {
            w,
            head,
            ovr,
            text: mode == 0 && plane.is_none(),
            my,
            gy,
            img,
            quads,
            windows,
            sources,
            places,
        })
    }

    /// A rendered world into the frame buffers (its windows on the screen) and the layers: one
    /// quad for both eyes when their pictures are the same.
    /// Gives the picture's buffer back, for the next frame.
    fn place_world(&self, r: Rendered, fb: &mut [Vec<u8>; 2], layers: &mut Layers) -> Vec<u32> {
        let Rendered {
            w,
            head,
            ovr,
            text,
            my,
            gy,
            img,
            quads,
            windows,
            sources,
            places,
        } = r;
        for ((q, start, iw, _), &[cx0, cx1, cy0, cy1, ix0, iy0]) in quads.iter().zip(&windows) {
            let pic = &mut fb[usize::from(q.eyes == eyes::RIGHT)];
            for y in cy0..cy1 {
                let row = start + (y - iy0) as usize * iw;
                for x in cx0.max(0)..cx1.min(EYE_W as i32) {
                    let t = img[row + (x - ix0) as usize];
                    if t & tag::OPAQUE != 0 {
                        pic[y as usize * EYE_W + x as usize] = tag::shade(t);
                    }
                }
            }
        }
        if quads.len() == 2 {
            let (a, b) = (&quads[0], &quads[1]);
            if a.0.x == b.0.x
                && a.0.y == b.0.y
                && a.2 == b.2
                && a.3 == b.3
                && img[a.1..a.1 + a.2 * a.3] == img[b.1..b.1 + b.2 * b.3]
            {
                let mut q = a.0;
                q.eyes = eyes::BOTH;
                let n = layers.quads.len();
                layers.add(&img[a.1..a.1 + a.2 * a.3], a.2, a.3, q);
                if layers.quads.len() > n {
                    layers.track.push((n, Track::World(w * 2, places[0])));
                    if text {
                        self.find_text(head, ovr, layers, n, sources[0], my + (q.y as i32 - gy));
                    }
                }
                return img;
            }
        }
        for (((q, start, iw, ih), sx), place) in quads.into_iter().zip(sources).zip(places) {
            let n = layers.quads.len();
            layers.add(&img[start..start + iw * ih], iw, ih, q);
            if layers.quads.len() > n {
                let side = usize::from(q.eyes == eyes::RIGHT);
                layers.track.push((n, Track::World(w * 2 + side, place)));
                if text {
                    self.find_text(head, ovr, layers, n, sx, my + (q.y as i32 - gy));
                }
            }
        }
        img
    }

    /// Smooth motion: each quad of the frame just drawn told where it was in the frame before
    /// ([`Quad::motion`], [`Quad::scroll`]), and the places kept for the next. A world's window
    /// and content are found by world and eye (the same BG map, mode and size); an object by its
    /// character (at its index, else the nearest of the frame before: games move a sprite's
    /// objects between indices, or alternate two sprites in them), and the objects that touch
    /// move as one, by the step more than half of its parts made (else, a pose changing, none).
    /// A step farther than [`PAD`] (a world) or 16 pixels (an object) is a jump: none.
    fn track_motion(&mut self, layers: &mut Layers) {
        let mut worlds = vec![None; 64];
        // Quad, place, step from the frame before.
        let mut objects: Vec<(usize, ObjectPlace, Option<[i32; 2]>)> = Vec::new();
        let mut seen = vec![None; 1024];
        for &(qi, t) in &layers.track {
            match t {
                Track::World(k, now) => {
                    worlds[k] = Some(now);
                    if !self.motion {
                        continue;
                    }
                    let Some(was) = self.before_worlds[k] else {
                        continue;
                    };
                    if was.map != now.map || was.size != now.size {
                        continue;
                    }
                    let moved = [0, 1].map(|i| was.window[i] - now.window[i]);
                    let scrolled = [0, 1].map(|i| {
                        (now.content[i] - was.content[i]) - (now.window[i] - was.window[i])
                    });
                    if moved.iter().chain(&scrolled).all(|d| d.abs() <= PAD) {
                        let q = &mut layers.quads[qi];
                        q.motion = moved.map(|d| d as i8);
                        q.scroll = scrolled.map(|d| d as i8);
                    }
                }
                Track::Object(i, mut now) => {
                    // The same character at the same index, else the nearest one of the frame
                    // before (games move a sprite's objects between indices, or alternate two
                    // sprites in them frame by frame).
                    let near = |was: &ObjectPlace| {
                        let d = [was.x - now.x, was.y - now.y];
                        (was.ch == now.ch
                            && was.parallax == now.parallax
                            && d[0].abs() <= 16
                            && d[1].abs() <= 16)
                            .then_some((d, was.step))
                    };
                    let step = self.before_objects[i]
                        .as_ref()
                        .and_then(near)
                        .or_else(|| {
                            self.before_objects
                                .iter()
                                .flatten()
                                .filter_map(near)
                                .min_by_key(|(d, _)| d[0].abs() + d[1].abs())
                        })
                        .map(|(d, before)| {
                            now.step = [-d[0], -d[1]];
                            // Back where it was two frames ago: a sprite bobbing or shaking in
                            // place, not going anywhere. Drawn between, at a display's other rate
                            // it would beat (a slow wobble): as it is.
                            let back = d != [0; 2] && before == d;
                            if back {
                                [0; 2]
                            } else {
                                d
                            }
                        });
                    objects.push((qi, now, step));
                    seen[i] = Some(now);
                }
            }
        }
        self.before_worlds = worlds;
        self.before_objects = seen;
        if !self.motion || objects.is_empty() {
            return;
        }
        // Objects that touch (within a pixel, at the same parallax) as groups.
        let n = objects.len();
        let mut group: Vec<usize> = (0..n).collect();
        fn root(g: &mut [usize], mut i: usize) -> usize {
            while g[i] != i {
                g[i] = g[g[i]];
                i = g[i];
            }
            i
        }
        for a in 0..n {
            for b in a + 1..n {
                let (p, q) = (objects[a].1, objects[b].1);
                if p.parallax == q.parallax && (p.x - q.x).abs() <= 9 && (p.y - q.y).abs() <= 9 {
                    let (ra, rb) = (root(&mut group, a), root(&mut group, b));
                    group[ra] = rb;
                }
            }
        }
        // Each group's step: the one most of its parts made, if more than half of them made it
        // (a sprite that moves; one that changes its pose, its parts' characters found here and
        // there, does not move).
        let mut members: std::collections::HashMap<usize, usize> = Default::default();
        let mut counts: std::collections::HashMap<(usize, [i32; 2]), usize> = Default::default();
        for (k, &(_, _, step)) in objects.iter().enumerate() {
            let r = root(&mut group, k);
            *members.entry(r).or_default() += 1;
            if let Some(d) = step {
                *counts.entry((r, d)).or_default() += 1;
            }
        }
        let mut best: std::collections::HashMap<usize, ([i32; 2], usize)> = Default::default();
        for (&(r, d), &c) in &counts {
            let b = best.entry(r).or_insert((d, 0));
            let nearer = (c, std::cmp::Reverse(d[0].abs() + d[1].abs()))
                > (b.1, std::cmp::Reverse(b.0[0].abs() + b.0[1].abs()));
            if nearer {
                *b = (d, c);
            }
        }
        for k in 0..n {
            let r = root(&mut group, k);
            if let Some(&(d, c)) = best.get(&r) {
                if c * 2 > members[&r] {
                    layers.quads[objects[k].0].motion = d.map(|v| v as i8);
                }
            }
        }
    }

    /// The glyph table's letters in quad `qi` of a normal world, whose top left texel shows source
    /// pixel (`sx`, `sy`) of its BG map: those whose every cell lies whole in the quad.
    fn find_text(&self, head: u16, ovr: u16, layers: &mut Layers, qi: usize, sx: i32, sy: i32) {
        let Some(table) = self.text.as_deref() else {
            return;
        };
        let q = layers.quads[qi];
        let (w, h) = (i32::from(q.w), i32::from(q.h));
        let (c0, r0) = (sx.div_euclid(8), sy.div_euclid(8));
        let (c1, r1) = ((sx + w - 1).div_euclid(8), (sy + h - 1).div_euclid(8));
        let (cols, rows) = ((c1 - c0 + 1) as usize, (r1 - r0 + 1) as usize);
        // The cells of the quad that belong to letters: key and flip.
        let mut cells: Vec<Option<(u32, u8)>> = vec![None; cols * rows];
        let mut any = false;
        for r in 0..rows {
            for c in 0..cols {
                let (cell, _) = self.bg_cell(head, ovr, (c0 + c as i32) * 8, (r0 + r as i32) * 8);
                let key = self.chr_keys[usize::from(cell & 0x7ff)];
                if table.has(key) {
                    cells[r * cols + c] = Some((key, ((cell >> 12) & 3) as u8));
                    any = true;
                }
            }
        }
        if !any {
            return;
        }
        for r in 0..rows {
            for c in 0..cols {
                let Some((key, flip)) = cells[r * cols + c] else {
                    continue;
                };
                for &e in table.starting(key, flip) {
                    let entry = &table.entries[usize::from(e)];
                    let (ec, er) = (usize::from(entry.cols), usize::from(entry.rows));
                    // Whole in the quad.
                    let (x, y) = ((c0 + c as i32) * 8 - sx, (r0 + r as i32) * 8 - sy);
                    if x < 0 || y < 0 || x + ec as i32 * 8 > w || y + er as i32 * 8 > h {
                        continue;
                    }
                    let fits = (0..er).all(|j| {
                        (0..ec)
                            .all(|i| cells[(r + j) * cols + c + i] == Some(entry.cells[j * ec + i]))
                    });
                    if fits {
                        layers.text.push(Found {
                            quad: qi,
                            x: x as u16,
                            y: y as u16,
                            entry: e,
                        });
                        break;
                    }
                }
            }
        }
    }

    /// The objects of group `group` (0–3), in drawing order (back to front).
    fn objects(&self, group: usize) -> impl Iterator<Item = usize> {
        let end = usize::from(self.spt[group]);
        let start = if group == 0 {
            0
        } else {
            (usize::from(self.spt[group - 1]) + 1) & 1023
        };
        let count = (end.wrapping_sub(start) & 1023) + 1;
        (0..count).map(move |k| (end + 1024 - k) & 1023)
    }

    /// Colour step 4: the markers among the objects this frame draws (none when the pack has no
    /// shared tiles).
    fn collect_marks(&mut self) {
        let mut marks = std::mem::take(&mut self.marks);
        marks.clear();
        if self.colors.has_markers() {
            let mut group = 3usize;
            for w in (0..32usize).rev() {
                let head = self.hw(0x3_d800 + w * 32);
                if head & 0x40 != 0 {
                    break;
                }
                if head & 0xc000 == 0 || (head >> 12) & 3 != 3 {
                    continue;
                }
                for i in self.objects(group) {
                    let a = 0x3_e000 + i * 8;
                    if self.hw(a + 2) & 0xc000 == 0 {
                        continue;
                    }
                    let jy = i32::from(self.hw(a + 4) as u8);
                    let (x, y) = (sext(self.hw(a), 10), if jy >= 0xe0 { jy - 256 } else { jy });
                    for &character in self.colors.marks(self.hw(a + 6) & 0x7ff) {
                        marks.push(Mark { character, x, y });
                    }
                }
                group = (group + 3) & 3;
            }
        }
        self.marks = marks;
    }

    /// The colour set of shared tile `ch` drawn at (x, y): as the character whose marker is
    /// drawn nearest, within [`NEARBY`].
    fn marked(&self, ch: u16, x: i32, y: i32) -> Option<u16> {
        self.marks
            .iter()
            .filter(|m| (m.x - x).abs() <= NEARBY && (m.y - y).abs() <= NEARBY)
            .filter_map(|m| {
                let d = (m.x - x).pow(2) + (m.y - y).pow(2);
                self.colors.shared(ch, m.character).map(|s| (d, s))
            })
            .min_by_key(|&(d, _)| d)
            .map(|(_, s)| s)
    }

    /// In a wider view of a level, the pictures that stay in the view's middle while the screen
    /// moves off it at the level's sides (a status bar): backgrounds across the screen without a
    /// plane that do not scroll (their source is where they are shown) and lie beside the rows of
    /// the worlds that have one.
    fn fixed_pictures(&self) -> Vec<(u8, i32, i32)> {
        if !self.wide.level || !self.wide.view.is_wide() {
            return Vec::new();
        }
        let mut level_rows = Vec::new();
        let mut candidates = Vec::new();
        for w in (0..32usize).rev() {
            let a = 0x3_d800 + w * 32;
            let head = self.hw(a);
            if head & 0x40 != 0 {
                break;
            }
            if head & 0xc000 == 0 || (head >> 12) & 3 >= 2 {
                continue;
            }
            let field = |i: usize| self.hw(a + i * 2);
            let (gx, gy, mx, my) = (
                sext(field(1), 10),
                sext(field(3), 16),
                sext(field(4), 13),
                sext(field(6), 13),
            );
            let (width, rows) = (sext(field(7), 13) + 1, (gy, gy + sext(field(8), 16) + 1));
            let map = (head & 15) as u8;
            if self.wide.planes.iter().any(|p| p.map == map) {
                level_rows.push(rows);
            } else if gx <= 0 && gx + width >= EYE_W as i32 && mx == gx && my == gy {
                candidates.push((map, rows.0, rows.1));
            }
        }
        if level_rows.is_empty() {
            return Vec::new();
        }
        candidates
            .retain(|&(_, top, bottom)| level_rows.iter().all(|&(t, b)| b <= top || bottom <= t));
        candidates
    }

    fn draw_objects(&self, group: usize, world: u8, fb: &mut [Vec<u8>; 2], layers: &mut Layers) {
        let mut tile = [0u32; 64];
        for i in self.objects(group) {
            let a = 0x3_e000 + i * 8;
            let jx = sext(self.hw(a), 10);
            let h1 = self.hw(a + 2);
            let jp = sext(h1, 10);
            let jy = i32::from(self.hw(a + 4) as u8);
            let jy = if jy >= 0xe0 { jy - 256 } else { jy };
            let attr = self.hw(a + 6);
            let (lon, ron) = (h1 & 0x8000 != 0, h1 & 0x4000 != 0);
            if !lon && !ron {
                continue;
            }
            let ch = attr & 0x7ff;
            let pal = self.jplt[usize::from(attr >> 14)];
            let set = self
                .colors
                .is_shared(ch)
                .then(|| self.marked(ch, jx, jy))
                .flatten()
                .unwrap_or_else(|| self.colors.context(ch, None, (attr >> 14) as u8, world));
            let mut any = false;
            for y in 0..8 {
                for x in 0..8 {
                    let tx = if attr & 0x2000 != 0 { 7 - x } else { x };
                    let ty = if attr & 0x1000 != 0 { 7 - y } else { y };
                    let p = self.chr_pixel(ch, tx, ty);
                    tile[y * 8 + x] = if p == 0 {
                        0
                    } else {
                        any = true;
                        tag::with_set(tag::new((pal >> (p * 2)) & 3, ch, (ty * 8 + tx) as u8), set)
                    };
                }
            }
            if !any {
                continue;
            }
            // The layer's copy without the rows of pictures that stay in the view's middle.
            let mut shown = tile;
            for (y, row) in shown.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let sy = jy + y as i32;
                if self.fixed.iter().any(|f| (f.1..f.2).contains(&sy)) {
                    row.fill(0);
                }
            }
            for (side, on) in [(Side::Left, lon), (Side::Right, ron)] {
                if !on {
                    continue;
                }
                let x0 = jx + side.sign() * jp;
                let pic = &mut fb[if side == Side::Left { 0 } else { 1 }];
                for y in 0..8 {
                    let sy = jy + y as i32;
                    if !(0..EYE_H as i32).contains(&sy) {
                        continue;
                    }
                    for x in 0..8 {
                        let sx = x0 + x as i32;
                        let t = tile[y * 8 + x];
                        if t != 0 && (0..EYE_W as i32).contains(&sx) {
                            pic[sy as usize * EYE_W + sx as usize] = tag::shade(t);
                        }
                    }
                }
            }
            let (v0, v1) = if self.wide.level {
                let v = self.wide.view;
                (i32::from(v.x), i32::from(v.x) + i32::from(v.w))
            } else {
                (0, EYE_W as i32)
            };
            // Seen by an eye: within the view, an eye's parallax away.
            let reach = 8 + jp.abs();
            let onscreen =
                (v0 - reach..v1 + reach).contains(&jx) && (-8..EYE_H as i32).contains(&jy);
            if onscreen && (u8::from(lon) | u8::from(ron) << 1) & self.eyes_shown != 0 {
                let mask = if lon && ron {
                    eyes::BOTH
                } else if lon {
                    eyes::LEFT
                } else {
                    eyes::RIGHT
                };
                let q = Quad {
                    x: jx as i16,
                    y: jy as i16,
                    parallax: jp as i16,
                    eyes: mask,
                    world,
                    ..Quad::default()
                };
                if shown.iter().any(|&t| t != 0) {
                    let n = layers.quads.len();
                    layers.add_object(&shown, q, (attr >> 14) as u8);
                    if layers.quads.len() > n {
                        let place = ObjectPlace {
                            x: jx,
                            y: jy,
                            parallax: jp,
                            ch,
                            step: [0; 2],
                        };
                        layers.track.push((n, Track::Object(i, place)));
                    }
                }
            }
        }
    }

    // ---- display ----

    /// The frame buffer pair `buf` as one layer per eye (when the CPU drew it, or the atlas was
    /// full).
    fn frame_buffer_layers(&self, buf: usize) -> Layers {
        let mut l = Layers::default();
        for (e, side) in [Side::Left, Side::Right].into_iter().enumerate() {
            let base = e * 0x1_0000 + buf * 0x8000;
            let mut img = vec![0u32; EYE_W * EYE_H];
            for x in 0..EYE_W {
                for g in 0..EYE_H / 8 {
                    let h = self.hw(base + (x * 32 + g) * 2);
                    for k in 0..8 {
                        img[(g * 8 + k) * EYE_W + x] = tag::plain(((h >> (k * 2)) & 3) as u8);
                    }
                }
            }
            l.add(
                &img,
                EYE_W,
                EYE_H,
                Quad {
                    eyes: side.mask(),
                    ..Quad::default()
                },
            );
        }
        l
    }

    /// The light level of a frame buffer value (0 black, A, B, A+B+C).
    fn level(&self, v: u8) -> u32 {
        let [a, b, c] = self.brt.map(u32::from);
        match v & 3 {
            0 => 0,
            1 => a,
            2 => b,
            _ => a + b + c,
        }
    }

    /// The picture on display as layers, in colour (`frame_done` is cleared).
    pub fn scene(&mut self, out: &mut Scene) {
        self.frame_done = false;
        out.quads.clear();
        out.glyphs.clear();
        out.view = self.wide.view;
        out.background = 0xff00_0000;
        if !(self.disp && self.synce) {
            out.atlas_rows = 0;
            out.atlas_changed = true;
            return;
        }
        let buf = self.disp_buf;
        let fallback;
        // What the CPU drew into the frame buffers after the VIP (none if it did not), laid over
        // the layers; or the frame buffers alone when the VIP did not draw them.
        let over = if self.cpu_wrote[buf] && self.layers[buf].drawn && !self.layers[buf].overflow {
            self.cpu_drawn(buf)
        } else {
            None
        };
        let layers = if self.layers[buf].drawn
            && !self.layers[buf].overflow
            && (!self.cpu_wrote[buf] || over.is_some())
        {
            &self.layers[buf]
        } else {
            fallback = self.frame_buffer_layers(buf);
            &fallback
        };
        // The view the pictures were drawn for (the frame buffers: the one asked for now).
        if layers.drawn && std::ptr::eq(layers, &self.layers[buf]) {
            out.view = layers.view;
        }
        // Colours by frame buffer value, red unless a colour pack paints the texel.
        let levels = [0, 1, 2, 3].map(|v| self.level(v));
        for (p, l) in self.peak.iter_mut().zip(levels) {
            *p = (*p).max(l);
        }
        let peak = self.peak;
        let red = levels.map(|l| 0xff00_0000 | (l * 2).min(255));
        let gains =
            [0, 1, 2, 3].map(|v| levels[v].min(self.peak[v]) as f32 / self.peak[v].max(1) as f32);
        refresh_chars(&mut self.colors, &mut self.chr_written, &self.vram);
        if self.colors.is_loaded() {
            self.colors.tick();
        }
        let rows = layers.rows;
        let atlas = Arc::make_mut(&mut out.atlas);
        let colors = &self.colors;
        // Gains of 1 (full brightness, most frames): the pack's colour is the code's bytes.
        let unit = gains.map(|g| g == 1.0);
        let loaded = colors.is_loaded();
        // Only the quads' pictures (nothing else of the atlas is ever sampled), a band of the
        // atlas's rows to a thread. In right-only quads an unpainted texel takes the colour it
        // borrowed from the left eye before, or waits for step 3 (`open`: quad, atlas offset).
        // Unpainted texels of objects wait for step 5 (`unknown`), texels of fills coloured by
        // their fallback set for [`fills_among_unpainted`] (`fills`); each in the quads' order.
        let color_band = |quads: std::ops::Range<usize>,
                          band: std::ops::Range<usize>,
                          atlas: &mut [u32],
                          base: usize| {
            let (mut open, mut unknown, mut fills) = (Vec::new(), Vec::new(), Vec::new());
            // A character's fallback fill set, looked up once (`u16::MAX`: not yet).
            let mut fill_sets = [u16::MAX; 0x800];
            static NONE: [u32; ATLAS] = [0; ATLAS];
            for qi in quads {
                let q = &layers.quads[qi];
                // The picture with its margin (smooth motion scrolls the content into it).
                let [u, v, w, h] = padded(q);
                let inside = |o: usize| {
                    (usize::from(q.u)..usize::from(q.u) + usize::from(q.w)).contains(&(o % ATLAS))
                        && (usize::from(q.v)..usize::from(q.v) + usize::from(q.h))
                            .contains(&(o / ATLAS))
                };
                let right = loaded && q.eyes == eyes::RIGHT;
                let sprite = loaded && !right && layers.object[qi];
                let world = loaded && !layers.object[qi];
                // A texel's colour: the pack's, else (with a pack) its quad's colours for what
                // the pack does not paint (`auto`), else the original's red.
                let auto = loaded.then(|| {
                    if layers.object[qi] {
                        &crate::colors::AUTO_OBJECTS[usize::from(layers.palette[qi] & 3)]
                    } else {
                        &crate::colors::AUTO_WORLDS[crate::colors::auto_world(q.parallax)]
                    }
                });
                for y in v.max(band.start)..(v + h).min(band.end) {
                    let o = y * ATLAS + u;
                    let codes = layers.paints.get(o..o + w).unwrap_or(&NONE[..w]);
                    for (k, ((dst, &t), &code)) in atlas[o - base..o - base + w]
                        .iter_mut()
                        .zip(&layers.tags[o..o + w])
                        .zip(codes)
                        .enumerate()
                    {
                        if t & tag::OPAQUE == 0 {
                            *dst = 0;
                            continue;
                        }
                        let shade = tag::shade(t);
                        let sv = usize::from(shade);
                        let is_char = t & tag::CHAR != 0;
                        if code & PAINTED != 0 {
                            *dst = if unit[sv] {
                                0xff00_0000 | (code & 0x00ff_ffff)
                            } else {
                                let rgb = [code as u8, (code >> 8) as u8, (code >> 16) as u8];
                                shaded(&gains, shade, rgb)
                            };
                        } else {
                            *dst = match auto {
                                Some(ramp) if is_char => shaded(&gains, shade, ramp[sv]),
                                _ => red[sv],
                            };
                            if is_char && right {
                                let ch = ((t >> 2) & 0x7ff) as u16;
                                match colors.borrowed(ch, ((t >> 13) & 63) as u8) {
                                    Borrowed::Color(rgb) => *dst = shaded(&gains, shade, rgb),
                                    Borrowed::Nothing => {}
                                    // (The margin around a window: looked up only.)
                                    Borrowed::Unknown if inside(o + k) => open.push((qi, o + k)),
                                    Borrowed::Unknown => {}
                                }
                            }
                            if is_char && sprite {
                                unknown.push((qi, o + k));
                            }
                        }
                        if world && is_char {
                            let set = tag::set(t);
                            if set != 0 {
                                let ch = ((t >> 2) & 0x7ff) as usize;
                                if fill_sets[ch] == u16::MAX {
                                    fill_sets[ch] = colors.fallback_fill(ch as u16);
                                }
                                if fill_sets[ch] == set {
                                    fills.push((qi, o + k));
                                }
                            }
                        }
                    }
                }
            }
            (open, unknown, fills)
        };
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut unknown: Vec<(usize, usize)> = Vec::new();
        let mut fills: Vec<(usize, usize)> = Vec::new();
        let jobs = split_bands(&layers.quads, &mut atlas[..rows.min(ATLAS) * ATLAS]);
        for (o, u, f) in crate::parallel::map(jobs, |(quads, band, atlas, base)| {
            color_band(quads, band, atlas, base)
        }) {
            open.extend(o);
            unknown.extend(u);
            fills.extend(f);
        }
        // In the quads' order, row after row, as one thread finds them.
        open.sort_unstable();
        unknown.sort_unstable();
        fills.sort_unstable();
        if !open.is_empty() {
            right_from_left(layers, atlas, &mut self.colors, &gains, &open);
        }
        if !unknown.is_empty() {
            from_the_sprite(
                layers,
                atlas,
                &gains,
                &peak,
                &unknown,
                &mut self.sprite_cache,
            );
        }
        if !fills.is_empty() {
            fills_among_unpainted(layers, atlas, &gains, &fills);
        }
        out.atlas_rows = rows;
        out.atlas_changed = true;
        out.quads.extend_from_slice(&layers.quads);
        place_per_eye_pictures(&layers.tags, &mut out.quads);
        if let Some(table) = self.text.as_deref() {
            for f in &layers.text {
                if let Some(g) = glyph(table, f, &out.quads[f.quad], &layers.tags, atlas) {
                    out.glyphs.push(g);
                }
            }
        }
        if self.blend_flicker {
            if std::ptr::eq(layers, &self.layers[buf]) {
                out.atlas_rows = self.flicker.apply(layers, atlas, rows, &mut out.quads);
            } else {
                // Frame buffers, not pictures: nothing to compare with.
                self.flicker = flicker::Flicker::default();
            }
        }
        for (img, q) in over.into_iter().flatten() {
            let (w, h) = (usize::from(q.w), usize::from(q.h));
            let v = out.atlas_rows;
            if v + h > ATLAS {
                continue;
            }
            for y in 0..h {
                for x in 0..w {
                    let t = img[y * w + x];
                    atlas[(v + y) * ATLAS + x] = if t == 0 {
                        0
                    } else {
                        red[usize::from(tag::shade(t))]
                    };
                }
            }
            out.quads.push(Quad {
                u: 0,
                v: v as u16,
                ..q
            });
            out.atlas_rows = v + h;
        }
        out.background = red[usize::from(self.bkcol)];
    }

    /// The pixels the CPU changed in pair `buf` after the VIP drew it, per eye: a picture (tags,
    /// 0 where unchanged) and its quad. None when it changed more than half the picture (then
    /// the frame buffers are shown as they are).
    #[allow(clippy::type_complexity)]
    fn cpu_drawn(&self, buf: usize) -> Option<Vec<(Vec<u32>, Quad)>> {
        let kept = &self.drawn_fb[buf];
        if kept.len() != 0xc000 {
            return None;
        }
        let mut out = Vec::new();
        let mut changed = 0;
        for (e, side) in [Side::Left, Side::Right].into_iter().enumerate() {
            let base = e * 0x1_0000 + buf * 0x8000;
            let was = &kept[e * 0x6000..(e + 1) * 0x6000];
            // Bytes a game stores that are no picture ([`Vip::stray_stores`]): as the VIP drew them.
            let mended: Vec<u8>;
            let now = if self.colors.is_loaded()
                && self
                    .stray_stores
                    .iter()
                    .any(|&a| (base..base + 0x6000).contains(&(a as usize)))
            {
                let mut v = self.vram[base..base + 0x6000].to_vec();
                for &a in &self.stray_stores {
                    if let Some(o) = (a as usize).checked_sub(base).filter(|&o| o < 0x6000) {
                        v[o] = was[o];
                    }
                }
                mended = v;
                &mended[..]
            } else {
                &self.vram[base..base + 0x6000]
            };
            if now == was {
                continue;
            }
            let mut pix = vec![0u32; EYE_W * EYE_H];
            let (mut x0, mut y0, mut x1, mut y1) = (EYE_W, EYE_H, 0, 0);
            for x in 0..EYE_W {
                for g in 0..EYE_H / 8 {
                    let o = (x * 32 + g) * 2;
                    let (n, w) = (
                        u16::from_le_bytes([now[o], now[o + 1]]),
                        u16::from_le_bytes([was[o], was[o + 1]]),
                    );
                    if n == w {
                        continue;
                    }
                    for k in 0..8 {
                        let v = (n >> (k * 2)) & 3;
                        if v != (w >> (k * 2)) & 3 {
                            let y = g * 8 + k;
                            pix[y * EYE_W + x] = tag::plain(v as u8);
                            changed += 1;
                            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                        }
                    }
                }
            }
            if x0 >= x1 {
                continue;
            }
            let (w, h) = (x1 - x0, y1 - y0);
            let img: Vec<u32> = (y0..y1)
                .flat_map(|y| pix[y * EYE_W + x0..y * EYE_W + x1].iter().copied())
                .collect();
            out.push((
                img,
                Quad {
                    x: x0 as i16,
                    y: y0 as i16,
                    w: w as u16,
                    h: h as u16,
                    eyes: side.mask(),
                    ..Quad::default()
                },
            ));
        }
        (changed <= EYE_W * EYE_H).then_some(out)
    }

    /// One eye's frame buffer on display, as frame buffer values (tests, screenshots).
    pub fn frame_buffer(&self, right: bool) -> Vec<u8> {
        let base = usize::from(right) * 0x1_0000 + self.disp_buf * 0x8000;
        let mut out = vec![0u8; EYE_W * EYE_H];
        for x in 0..EYE_W {
            for g in 0..EYE_H / 8 {
                let h = self.hw(base + (x * 32 + g) * 2);
                for k in 0..8 {
                    out[(g * 8 + k) * EYE_W + x] = ((h >> (k * 2)) & 3) as u8;
                }
            }
        }
        out
    }

    /// The registers in one line (`RC_TRACE=state`).
    pub fn status(&self) -> String {
        format!(
            "disp={} synce={} xpen={} intpnd={:04x} intenb={:04x} brt={:?} frmcyc={} bkcol={} spt={:?} gplt={:02x?} quads={}",
            self.disp, self.synce, self.xpen, self.intpnd, self.intenb, self.brt, self.frmcyc,
            self.bkcol, self.spt, self.gplt, self.layers[self.disp_buf].quads.len()
        )
    }

    /// The display is on: the frame buffers on display are what the eyes see.
    pub fn showing(&self) -> bool {
        self.disp && self.synce
    }

    /// The colours the shown frame buffer values have now (for screenshots of the reference).
    pub fn red(&self, v: u8) -> u32 {
        0xff00_0000 | (self.level(v) * 2).min(255)
    }
}

mod flicker;
#[cfg(test)]
mod tests;
