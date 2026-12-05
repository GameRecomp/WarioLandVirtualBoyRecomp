// SPDX-License-Identifier: MIT
//! Colour from a colour pack (docs/RENDERING.md, "Colour"): each character's colours by its key,
//! looked up when the character changes, not per pixel (step 1); and colours for narrower
//! contexts, a place in a BG map, a palette, a world (step 2), which the VIP picks while it draws
//! and records in its pixel tags as a set number ([`Colors::context`]); and a sprite tile several
//! characters share, coloured as the character whose markers are drawn nearby (step 4,
//! [`Colors::shared`]); and the pixels a pack leaves to the mode's own colours, which take
//! [`AUTO`] by their shade ([`Colors::auto`]).

use std::collections::HashMap;

/// A character's painted pixels and their colours.
#[derive(Debug, Clone)]
struct Painted {
    mask: u64,
    rgb: Box<[u8; 192]>,
}

#[derive(Debug, Clone, Default)]
pub struct Colors {
    pack: HashMap<u32, Painted>,
    /// For each of the 2048 characters: its colours, as its bytes are now.
    chars: Vec<Option<Painted>>,
    /// Step 3: colours a texel of a right-eye picture took from the left eye's (64 per character:
    /// `0xff` and RGB; `0x01` and the round of a search that found nothing; 0 not searched yet);
    /// forgotten when the character changes.
    borrowed: Vec<u32>,
    /// Frames shown ([`Colors::tick`]); a search that found nothing is tried again every
    /// [`RETRY`] frames.
    frames: u32,
    /// Each character's key as its bytes are now.
    keys: Vec<u32>,
    /// Step 2: the context colour sets (set `n` is `sets[n - 1]`) and how to find them.
    sets: Vec<Painted>,
    by_place: HashMap<(u32, u16), u16>,
    by_palette: HashMap<(u32, u8), u16>,
    by_world: HashMap<(u32, u8), u16>,
    /// A key the pack paints only in contexts: the colour set most of its contexts have, for
    /// places the pack's captures did not see (the game draws a screen at other places).
    elsewhere: HashMap<u32, u16>,
    /// Keys that have context sets, and per character whether its key is one of them.
    with_sets: std::collections::HashSet<u32>,
    has_sets: Vec<bool>,
    /// Step 4: per marker key the characters it marks; per (shared key, character) its set; per
    /// VRAM character whether its key is shared, and the characters it marks.
    markers: HashMap<u32, Vec<u16>>,
    by_character: HashMap<(u32, u16), u16>,
    with_shared: std::collections::HashSet<u32>,
    is_shared: Vec<bool>,
    marks: Vec<Vec<u16>>,
    /// Per key the pixels left to the mode's colours (painted magenta), and per character its
    /// key's.
    auto: HashMap<u32, u64>,
    auto_chars: Vec<u64>,
}

/// The colours of the pixels a pack leaves to the mode's own (painted magenta: "auto colors"),
/// by shade at full brightness. VBoyColor's own are in its code, which we do not read; these
/// are measured on its README's picture of Wario Land, where such pixels are the blocks
/// (teal): each of the original's three reds there became one colour.
pub const AUTO: [[u8; 3]; 4] = [[0, 0, 0], [17, 58, 80], [44, 133, 156], [160, 217, 219]];

/// Colours for what a pack does not paint at all (a room it has no captures of, poses it lacks),
/// by shade at full brightness, rather than the original's red: in the spirit of VBoyColor's Auto
/// mode as its README describes it (backgrounds by their depth, far to near dusk violet, brick,
/// amber and sand; characters by their palette), with colours of our own.
pub const AUTO_WORLDS: [[[u8; 3]; 4]; 4] = [
    [[0, 0, 0], [44, 30, 72], [92, 66, 140], [168, 146, 210]],
    [[0, 0, 0], [84, 34, 26], [158, 68, 48], [220, 132, 98]],
    [[0, 0, 0], [96, 58, 12], [190, 124, 34], [246, 206, 116]],
    [[0, 0, 0], [96, 82, 54], [182, 160, 112], [244, 232, 194]],
];

/// The same for objects, by their palette (`JPLT0`–`JPLT3`): gold, teal, rose, green.
pub const AUTO_OBJECTS: [[[u8; 3]; 4]; 4] = [
    [[0, 0, 0], [96, 62, 18], [206, 154, 58], [252, 234, 172]],
    [[0, 0, 0], [20, 62, 72], [42, 142, 154], [172, 222, 222]],
    [[0, 0, 0], [92, 30, 52], [192, 82, 112], [250, 184, 202]],
    [[0, 0, 0], [30, 72, 32], [74, 152, 62], [184, 232, 152]],
];

/// Which of [`AUTO_WORLDS`] a world `parallax` pixels deep takes: far behind the screen, behind
/// it, at it, before it.
pub fn auto_world(parallax: i16) -> usize {
    match parallax {
        p if p > 2 => 0,
        1..=2 => 1,
        0 => 2,
        _ => 3,
    }
}

/// Context colour sets at most (a set number fits 11 bits of a pixel tag).
pub const MAX_SETS: usize = 2047;

/// Frames until a texel whose search found nothing is searched again.
pub const RETRY: u32 = 16;

/// What a texel of a right-eye picture borrowed from the left eye's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Borrowed {
    Color([u8; 3]),
    /// Searched lately, nothing found.
    Nothing,
    /// To be searched.
    Unknown,
}

impl Colors {
    /// The tile colours of a parsed pack.
    pub fn from_pack(pack: &rc_colorpack::Pack<'_>) -> Colors {
        let mut map = HashMap::with_capacity(pack.len());
        for t in pack.tiles() {
            let mut rgb = Box::new([0u8; 192]);
            for i in 0..64 {
                if let Some(c) = t.color(i % 8, i / 8) {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&c);
                }
            }
            map.insert(
                t.key,
                Painted {
                    mask: t.painted,
                    rgb,
                },
            );
        }
        let mut c = Colors {
            pack: map,
            chars: vec![None; 2048],
            borrowed: vec![0; 2048 * 64],
            frames: 0,
            keys: vec![0; 2048],
            ..Colors::default()
        };
        // Step 2: the narrower contexts, map cells first (the most specific), as many as fit.
        let ctx = &pack.contexts;
        let painted = |t: &rc_colorpack::TileColors<'_>| {
            let mut rgb = Box::new([0u8; 192]);
            for i in 0..64 {
                if let Some(col) = t.color(i % 8, i / 8) {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&col);
                }
            }
            Painted {
                mask: t.painted,
                rgb,
            }
        };
        // Per key without colours of its own: how often each painting occurs (by content), and
        // the first set with it.
        let mut votes: HashMap<u32, HashMap<u64, (u32, u16)>> = HashMap::new();
        for (kind, list) in [(0, &ctx.cells), (1, &ctx.palettes), (2, &ctx.layers)] {
            for e in list.iter() {
                if c.sets.len() >= MAX_SETS {
                    break;
                }
                let p = painted(&e.colors);
                let id = c.sets.len() as u16 + 1;
                let key = e.colors.key;
                if !c.pack.contains_key(&key) {
                    let content = p.rgb.iter().fold(p.mask, |h, &b| {
                        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
                    });
                    let v = votes
                        .entry(key)
                        .or_default()
                        .entry(content)
                        .or_insert((0, id));
                    v.0 += 1;
                }
                c.sets.push(p);
                c.with_sets.insert(key);
                match kind {
                    0 => c.by_place.insert((key, e.context as u16), id),
                    1 => c.by_palette.insert((key, e.context as u8), id),
                    _ => c.by_world.insert((key, e.context as u8), id),
                };
            }
        }
        for (key, v) in votes {
            if let Some(&(_, id)) = v
                .values()
                .max_by_key(|&&(n, id)| (n, std::cmp::Reverse(id)))
            {
                c.elsewhere.insert(key, id);
            }
        }
        // Step 4: the characters' markers and their shared tiles.
        for (character, keys) in ctx.markers.iter().enumerate() {
            for &k in keys {
                c.markers.entry(k).or_default().push(character as u16);
            }
        }
        for e in &ctx.shared {
            if c.sets.len() >= MAX_SETS {
                break;
            }
            c.sets.push(painted(&e.colors));
            let id = c.sets.len() as u16;
            c.with_shared.insert(e.colors.key);
            c.by_character.insert((e.colors.key, e.context as u16), id);
        }
        c.auto = ctx.auto.iter().copied().collect();
        c
    }

    /// The characters (sprites) character `ch` is a marker of: a tile only they have.
    pub fn marks(&self, ch: u16) -> &[u16] {
        self.marks.get(usize::from(ch & 0x7ff)).map_or(&[], |m| m)
    }

    /// Whether character `ch` is a tile several characters share, coloured as each of them.
    pub fn is_shared(&self, ch: u16) -> bool {
        self.is_shared
            .get(usize::from(ch & 0x7ff))
            .copied()
            .unwrap_or(false)
    }

    /// The colour set of shared tile `ch` as `character`'s, if the pack has one.
    pub fn shared(&self, ch: u16, character: u16) -> Option<u16> {
        let key = self.keys.get(usize::from(ch & 0x7ff))?;
        self.by_character.get(&(*key, character)).copied()
    }

    /// Whether the pack has sprite tiles shared between characters (step 4).
    pub fn has_markers(&self) -> bool {
        !self.by_character.is_empty()
    }

    /// The colour set for character `ch` drawn at `place` (a BG map cell: map << 12 | cell; none
    /// for objects) with `palette` (0–3) in world `world`: the most specific the pack has (place,
    /// then palette, then world; a tile painted only in contexts, its most common colours
    /// elsewhere), 0 for the tile's own colours.
    pub fn context(&self, ch: u16, place: Option<u16>, palette: u8, world: u8) -> u16 {
        let ch = usize::from(ch & 0x7ff);
        if !self.has_sets.get(ch).copied().unwrap_or(false) {
            return 0;
        }
        let key = self.keys[ch];
        place
            .and_then(|p| self.by_place.get(&(key, p)))
            .or_else(|| self.by_palette.get(&(key, palette)))
            .or_else(|| self.by_world.get(&(key, world)))
            .or_else(|| self.elsewhere.get(&key))
            .copied()
            .unwrap_or(0)
    }

    /// The painted colour of a texel in context set `set` (1-based), if any.
    pub fn set_color(&self, set: u16, texel: u8) -> Option<[u8; 3]> {
        let p = self.sets.get(usize::from(set).checked_sub(1)?)?;
        let i = usize::from(texel);
        (p.mask >> i & 1 != 0).then(|| [p.rgb[i * 3], p.rgb[i * 3 + 1], p.rgb[i * 3 + 2]])
    }

    /// Whether the pack has colours for narrower contexts.
    pub fn has_contexts(&self) -> bool {
        !self.sets.is_empty()
    }

    pub fn is_loaded(&self) -> bool {
        !self.pack.is_empty()
    }

    /// Character `ch` now holds these bytes.
    pub fn set_char(&mut self, ch: usize, bytes: &[u8; 16]) {
        if let Some(slot) = self.chars.get_mut(ch) {
            let key = rc_colorpack::tile_key(bytes);
            self.keys[ch] = key;
            if self.has_sets.len() < 2048 {
                self.has_sets.resize(2048, false);
            }
            self.has_sets[ch] = self.with_sets.contains(&key);
            if self.is_shared.len() < 2048 {
                self.is_shared.resize(2048, false);
                self.marks.resize(2048, Vec::new());
            }
            self.is_shared[ch] = self.with_shared.contains(&key);
            self.marks[ch] = self.markers.get(&key).cloned().unwrap_or_default();
            *slot = self.pack.get(&key).cloned();
            if self.auto_chars.len() < 2048 {
                self.auto_chars.resize(2048, 0);
            }
            self.auto_chars[ch] = self.auto.get(&key).copied().unwrap_or(0);
            self.borrowed[ch * 64..ch * 64 + 64].fill(0);
        }
    }

    /// A frame is shown.
    pub fn tick(&mut self) {
        self.frames = self.frames.wrapping_add(1);
    }

    fn round(&self) -> u32 {
        (self.frames / RETRY) & 0xff_ffff
    }

    /// What a texel of a right-eye picture took from the left eye's.
    pub fn borrowed(&self, ch: u16, texel: u8) -> Borrowed {
        match self.borrowed.get(usize::from(ch) * 64 + usize::from(texel)) {
            Some(&v) if v >> 24 == 0xff => {
                Borrowed::Color([(v >> 16) as u8, (v >> 8) as u8, v as u8])
            }
            Some(&v) if v >> 24 == 0x01 && v & 0xff_ffff == self.round() => Borrowed::Nothing,
            _ => Borrowed::Unknown,
        }
    }

    /// Keeps what a texel of a right-eye picture took from the left eye's (none: nothing found
    /// this time).
    pub fn borrow(&mut self, ch: u16, texel: u8, rgb: Option<[u8; 3]>) {
        let round = self.round();
        if let Some(v) = self
            .borrowed
            .get_mut(usize::from(ch) * 64 + usize::from(texel))
        {
            *v = match rgb {
                Some([r, g, b]) => {
                    0xff00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
                }
                None => 0x0100_0000 | round,
            };
        }
    }

    /// The painted colour of a character's texel (`y * 8 + x`), if any.
    pub fn color(&self, ch: u16, texel: u8) -> Option<[u8; 3]> {
        let p = self.chars.get(usize::from(ch))?.as_ref()?;
        let i = usize::from(texel);
        (p.mask >> i & 1 != 0).then(|| [p.rgb[i * 3], p.rgb[i * 3 + 1], p.rgb[i * 3 + 2]])
    }

    /// The set a tile painted only in contexts takes where none matches (its most common colours)
    /// when the pack also leaves pixels of it to the mode's colours (a plain fill painted where it
    /// showed): such a tile's colours there depend on the picture around it. 0 for any other.
    pub fn fallback_fill(&self, ch: u16) -> u16 {
        let c = usize::from(ch & 0x7ff);
        if !self.has_sets.get(c).copied().unwrap_or(false)
            || self.chars.get(c).is_none_or(|p| p.is_some())
            || self.auto_chars.get(c).is_none_or(|&p| p == 0)
        {
            return 0;
        }
        self.elsewhere.get(&self.keys[c]).copied().unwrap_or(0)
    }

    /// The colour of a character's texel the pack leaves to the mode's colours, by its shade.
    pub fn auto(&self, ch: u16, texel: u8, shade: u8) -> Option<[u8; 3]> {
        let pixels = self.auto_chars.get(usize::from(ch & 0x7ff)).copied()?;
        (pixels >> (texel & 63) & 1 != 0).then(|| AUTO[usize::from(shade & 3)])
    }

    /// A pack-less set where character `ch` paints every texel `rgb` (tests).
    #[cfg(test)]
    pub fn painting(ch: usize, rgb: [u8; 3]) -> Colors {
        let mut c = Colors {
            pack: HashMap::new(),
            chars: vec![None; 2048],
            borrowed: vec![0; 2048 * 64],
            frames: 0,
            keys: vec![0; 2048],
            ..Colors::default()
        };
        c.chars[ch] = Some(Painted {
            mask: u64::MAX,
            rgb: Box::new([rgb; 64].concat().try_into().unwrap()),
        });
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpainted_worlds_by_depth() {
        assert_eq!(auto_world(6), 0);
        assert_eq!(auto_world(2), 1);
        assert_eq!(auto_world(0), 2);
        assert_eq!(auto_world(-3), 3);
        for ramp in AUTO_WORLDS.iter().chain(&AUTO_OBJECTS) {
            assert_eq!(ramp[0], [0, 0, 0]);
            // Brighter with each shade.
            let sum = |c: [u8; 3]| c.iter().map(|&x| u32::from(x)).sum::<u32>();
            assert!((1..4).all(|s| sum(ramp[s]) > sum(ramp[s - 1])));
        }
    }

    #[test]
    fn auto_pixels_take_the_colour_of_their_shade() {
        let mut c = Colors {
            chars: vec![None; 2048],
            borrowed: vec![0; 2048 * 64],
            keys: vec![0; 2048],
            ..Colors::default()
        };
        let bytes = [0x5a; 16];
        c.auto.insert(rc_colorpack::tile_key(&bytes), 1 << 9);
        c.set_char(3, &bytes);
        assert_eq!(c.auto(3, 9, 2), Some(AUTO[2]));
        assert_eq!(c.auto(3, 9, 3), Some(AUTO[3]));
        assert_eq!(c.auto(3, 8, 2), None);
        assert_eq!(c.auto(4, 9, 2), None);
        // Other bytes, other key: no longer auto.
        c.set_char(3, &[0; 16]);
        assert_eq!(c.auto(3, 9, 2), None);
    }
}
