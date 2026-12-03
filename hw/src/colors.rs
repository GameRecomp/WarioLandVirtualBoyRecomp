// SPDX-License-Identifier: MIT
//! Colour from a colour pack (docs/RENDERING.md, "Colour", step 1): each character's colours by its
//! key, looked up when the character changes, not per pixel.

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
}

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
        Colors {
            pack: map,
            chars: vec![None; 2048],
            borrowed: vec![0; 2048 * 64],
            frames: 0,
        }
    }

    pub fn is_loaded(&self) -> bool {
        !self.pack.is_empty()
    }

    /// Character `ch` now holds these bytes.
    pub fn set_char(&mut self, ch: usize, bytes: &[u8; 16]) {
        if let Some(slot) = self.chars.get_mut(ch) {
            *slot = self.pack.get(&rc_colorpack::tile_key(bytes)).cloned();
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

    /// A pack-less set where character `ch` paints every texel `rgb` (tests).
    #[cfg(test)]
    pub fn painting(ch: usize, rgb: [u8; 3]) -> Colors {
        let mut c = Colors {
            pack: HashMap::new(),
            chars: vec![None; 2048],
            borrowed: vec![0; 2048 * 64],
            frames: 0,
        };
        c.chars[ch] = Some(Painted {
            mask: u64::MAX,
            rgb: Box::new([rgb; 64].concat().try_into().unwrap()),
        });
        c
    }
}
