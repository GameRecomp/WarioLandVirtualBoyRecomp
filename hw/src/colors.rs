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
        }
    }

    pub fn is_loaded(&self) -> bool {
        !self.pack.is_empty()
    }

    /// Character `ch` now holds these bytes.
    pub fn set_char(&mut self, ch: usize, bytes: &[u8; 16]) {
        if let Some(slot) = self.chars.get_mut(ch) {
            *slot = self.pack.get(&rc_colorpack::tile_key(bytes)).cloned();
        }
    }

    /// The painted colour of a character's texel (`y * 8 + x`), if any.
    pub fn color(&self, ch: u16, texel: u8) -> Option<[u8; 3]> {
        let p = self.chars.get(usize::from(ch))?.as_ref()?;
        let i = usize::from(texel);
        (p.mask >> i & 1 != 0).then(|| [p.rgb[i * 3], p.rgb[i * 3 + 1], p.rgb[i * 3 + 2]])
    }
}
