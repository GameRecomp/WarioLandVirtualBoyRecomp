// SPDX-License-Identifier: MIT
//! Colour packs in VBoyColor's `.vbcp` format (docs/RENDERING.md, "Colour"; the format as far as
//! it is known in docs/RESEARCH.md, "Colour packs").
//!
//! Written from the format's public description (its `docs/COLOR_PACKS.md`, "Formats") and from
//! measuring pack files, not from VBoyColor's code, which is GPL-3.0 (this project is MIT). A
//! pack is someone else's work: it is never part of this repository or of our downloads, the
//! player fetches it (docs/PLAN.md, decision log).
//!
//! Layout of version 3, all little-endian:
//!
//! | Part | Bytes |
//! |------|-------|
//! | magic | `VBGOCP03` |
//! | tile count `n` | `u32` |
//! | `n` tile records, by key ascending | [`TILE_RECORD`] each: key `u32`, painted mask `u64`, 64 × RGB |
//! | layer colours: count `u32`, then key `u32`, world `u32`, mask `u64`, 64 × RGB each | measured |
//! | auto pixels: count `u32`, then key `u32`, 8 × 8 bitmap `u64` each: the pixels painted magenta, which keep the mode's colours | measured |
//! | palette colours: count `u32`, then key `u32`, palette `u32` (0–3), mask `u64`, 64 × RGB each | measured |
//! | map cell colours: count `u32`, then place `u32` (bits 12–15 the BG map, 0–11 the cell; the upper half **(open)**), key `u32`, mask `u64`, 8 bytes (zero), 64 × RGB each | measured |
//! | the reference brightness `u32` | measured (63 in the pinned pack), its scale **(open)** |
//! | `VBGOCTX1`: count `u32`, then per character (a sprite) a count `u32` and the keys of its markers (tiles only it has); then count `u32` and records key `u32`, character `u32`, mask `u64`, 64 × RGB: a tile several characters share, coloured as that character | measured |
//! | `VBGOCTXL`, `VBGOAMB1` (background figures' markers, tiles painted two ways) | not in the pinned pack **(open)** |
//! | ROM record, always the last 16 bytes | `VBGOROM1`, CRC-32 `u32`, size `u32` |
//!
//! A tile's key is the 32-bit FNV-1a hash of the character's 16 bytes as they are in VRAM
//! ([`tile_key`]); pixel `i` of a record is row `i / 8`, column `i % 8`.

/// The magic of the only version read so far.
pub const MAGIC_V3: &[u8; 8] = b"VBGOCP03";
/// The ROM record's marker.
pub const ROM_MARKER: &[u8; 8] = b"VBGOROM1";
/// Bytes per tile record: key, mask, 64 colours.
pub const TILE_RECORD: usize = 4 + 8 + 64 * 3;

/// The ROM a pack was made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RomId {
    pub crc32: u32,
    pub size: u32,
}

/// One character's colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileColors<'a> {
    pub key: u32,
    /// Bit `y * 8 + x`: the pixel was painted (others keep the mode's colours).
    pub painted: u64,
    rgb: &'a [u8],
}

impl TileColors<'_> {
    /// The colour of pixel (x, y), when painted.
    pub fn color(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        let i = y * 8 + x;
        (self.painted >> i & 1 != 0)
            .then(|| [self.rgb[i * 3], self.rgb[i * 3 + 1], self.rgb[i * 3 + 2]])
    }
}

/// Colours a character takes in a narrower context (a world, a palette, a place in a BG map).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextColors<'a> {
    /// The world (layer colours), the palette (0–3), or the place (BG map << 12 | cell).
    pub context: u32,
    pub colors: TileColors<'a>,
}

/// The sections after the tile records, as measured (docs/RESEARCH.md); empty when a pack does
/// not follow that layout.
#[derive(Debug, Clone, Default)]
pub struct Contexts<'a> {
    pub layers: Vec<ContextColors<'a>>,
    pub palettes: Vec<ContextColors<'a>>,
    pub cells: Vec<ContextColors<'a>>,
    /// Per key, the pixels the paintings left to the mode's own colours (painted magenta, the
    /// public description's "auto colors"): never among the tile's painted pixels.
    pub auto: Vec<(u32, u64)>,
    pub reference_brightness: Option<u32>,
    /// `VBGOCTX1`: per character (a sprite), its markers, the keys of tiles only it has.
    pub markers: Vec<Vec<u32>>,
    /// `VBGOCTX1`: a shared sprite tile's colours as one character's (context: the character,
    /// an index into `markers`), taken where one of its markers is drawn nearby.
    pub shared: Vec<ContextColors<'a>>,
}

/// A record's colours: its mask at `mask_at`, its 64 colours at `rgb_at`.
fn colors(r: &[u8], key: u32, mask_at: usize, rgb_at: usize) -> TileColors<'_> {
    TileColors {
        key,
        painted: u64::from_le_bytes(r[mask_at..mask_at + 8].try_into().unwrap()),
        rgb: &r[rgb_at..rgb_at + 192],
    }
}

/// Reads the measured sections from the start of `rest`; none when they do not fit.
fn contexts(rest: &[u8]) -> Option<Contexts<'_>> {
    let mut p = 0usize;
    let take_u32 = |p: &mut usize| -> Option<u32> {
        let v = rest.get(*p..*p + 4)?;
        *p += 4;
        Some(u32::from_le_bytes(v.try_into().ok()?))
    };
    let mut c = Contexts::default();
    // Layers and palettes: key, context, mask, colours (208 bytes).
    let records = |p: &mut usize, size: usize| -> Option<Vec<&[u8]>> {
        let n = take_u32(p)? as usize;
        let all = rest.get(*p..*p + n.checked_mul(size)?)?;
        *p += n * size;
        Some(all.chunks_exact(size).collect())
    };
    for r in records(&mut p, 208)? {
        c.layers.push(ContextColors {
            context: u32_at(r, 4),
            colors: colors(r, u32_at(r, 0), 8, 16),
        });
    }
    for r in records(&mut p, 12)? {
        c.auto
            .push((u32_at(r, 0), u64::from_le_bytes(r[4..12].try_into().ok()?)));
    }
    for r in records(&mut p, 208)? {
        let palette = u32_at(r, 4);
        if palette > 3 {
            return None;
        }
        c.palettes.push(ContextColors {
            context: palette,
            colors: colors(r, u32_at(r, 0), 8, 16),
        });
    }
    for r in records(&mut p, 216)? {
        c.cells.push(ContextColors {
            context: u32_at(r, 0) & 0xffff,
            colors: colors(r, u32_at(r, 4), 8, 24),
        });
    }
    c.reference_brightness = rest.get(p..p + 4).map(|b| u32_at(b, 0));
    // The per-character contexts follow, under their marker (or nothing).
    let next = rest.get(p + 4..p + 12);
    if next == Some(b"VBGOCTX1") {
        if let Some((markers, shared)) = characters(&rest[p + 12..]) {
            c.markers = markers;
            c.shared = shared;
        }
    }
    (next.is_none() || next == Some(b"VBGOCTX1") || rest.len() == p + 4).then_some(c)
}

/// The `VBGOCTX1` section after its marker: the characters' markers, then the shared tiles'
/// colours per character; none when it does not fit.
#[allow(clippy::type_complexity)]
fn characters(b: &[u8]) -> Option<(Vec<Vec<u32>>, Vec<ContextColors<'_>>)> {
    let mut p = 0usize;
    let mut take_u32 = || -> Option<u32> {
        let v = b.get(p..p + 4)?;
        p += 4;
        Some(u32::from_le_bytes(v.try_into().ok()?))
    };
    let n = take_u32()? as usize;
    let mut markers = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let m = take_u32()? as usize;
        if m > 1 << 16 {
            return None;
        }
        markers.push((0..m).map(|_| take_u32()).collect::<Option<Vec<u32>>>()?);
    }
    let r = take_u32()? as usize;
    let all = b.get(p..p + r.checked_mul(208)?)?;
    let mut shared = Vec::with_capacity(r);
    for rec in all.as_chunks::<208>().0 {
        let character = u32_at(rec, 4);
        if character as usize >= n {
            return None;
        }
        shared.push(ContextColors {
            context: character,
            colors: colors(rec, u32_at(rec, 0), 8, 16),
        });
    }
    Some((markers, shared))
}

/// A parsed pack; it borrows the file's bytes.
#[derive(Debug, Clone)]
pub struct Pack<'a> {
    tiles: &'a [u8],
    count: usize,
    /// The colours in narrower contexts (layer, palette, map cell), when the pack has them.
    pub contexts: Contexts<'a>,
    /// The sections after the tile records, up to the ROM record (not read yet).
    pub rest: &'a [u8],
    /// The ROM it was made for, when the pack records one.
    pub rom: Option<RomId>,
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

impl<'a> Pack<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Pack<'a>, String> {
        if bytes.len() < 12 || &bytes[..6] != b"VBGOCP" {
            return Err("not a colour pack (no VBGOCP magic)".into());
        }
        if &bytes[..8] != MAGIC_V3 {
            return Err(format!(
                "colour pack version {:?} is not supported (only 03)",
                String::from_utf8_lossy(&bytes[6..8])
            ));
        }
        let count = u32_at(bytes, 8) as usize;
        let end = count
            .checked_mul(TILE_RECORD)
            .and_then(|n| n.checked_add(12))
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| format!("{count} tile records do not fit in {} bytes", bytes.len()))?;
        let tiles = &bytes[12..end];
        let mut previous = None;
        for i in 0..count {
            let k = u32_at(tiles, i * TILE_RECORD);
            if previous.is_some_and(|p| p >= k) {
                return Err(format!("tile record {i}: keys not ascending"));
            }
            previous = Some(k);
        }
        let mut rest = &bytes[end..];
        let mut rom = None;
        if rest.len() >= 16 && &rest[rest.len() - 16..rest.len() - 8] == ROM_MARKER {
            let r = &rest[rest.len() - 8..];
            rom = Some(RomId {
                crc32: u32_at(r, 0),
                size: u32_at(r, 4),
            });
            rest = &rest[..rest.len() - 16];
        }
        Ok(Pack {
            tiles,
            count,
            contexts: contexts(rest).unwrap_or_default(),
            rest,
            rom,
        })
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn record(&self, i: usize) -> TileColors<'a> {
        let r = &self.tiles[i * TILE_RECORD..(i + 1) * TILE_RECORD];
        TileColors {
            key: u32_at(r, 0),
            painted: u64::from_le_bytes(r[4..12].try_into().unwrap()),
            rgb: &r[12..],
        }
    }

    pub fn tiles(&self) -> impl Iterator<Item = TileColors<'a>> + '_ {
        (0..self.count).map(|i| self.record(i))
    }

    /// The colours of the character with this key ([`tile_key`]).
    pub fn tile(&self, key: u32) -> Option<TileColors<'a>> {
        let (mut lo, mut hi) = (0, self.count);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let k = u32_at(self.tiles, mid * TILE_RECORD);
            match k.cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(self.record(mid)),
            }
        }
        None
    }
}

/// A character's key: FNV-1a (32 bit) over its 16 bytes as stored in VRAM.
pub fn tile_key(chr: &[u8; 16]) -> u32 {
    chr.iter().fold(0x811c_9dc5u32, |h, &b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pack of our own: two tiles, a section we do not read, the ROM record.
    fn pack() -> Vec<u8> {
        let mut b = MAGIC_V3.to_vec();
        b.extend_from_slice(&2u32.to_le_bytes());
        for (key, painted, c) in [(5u32, 1u64, 10u8), (9, 1 << 63 | 2, 20)] {
            b.extend_from_slice(&key.to_le_bytes());
            b.extend_from_slice(&painted.to_le_bytes());
            for i in 0..64u8 {
                b.extend_from_slice(&[c, i, 0]);
            }
        }
        b.extend_from_slice(b"VBGOCTX1....");
        b.extend_from_slice(ROM_MARKER);
        b.extend_from_slice(&0x1234_5678u32.to_le_bytes());
        b.extend_from_slice(&0x20_0000u32.to_le_bytes());
        b
    }

    #[test]
    fn parses_tiles_and_the_rom() {
        let b = pack();
        let p = Pack::parse(&b).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(
            p.rom,
            Some(RomId {
                crc32: 0x1234_5678,
                size: 0x20_0000
            })
        );
        assert_eq!(p.rest, b"VBGOCTX1....");
        let t = p.tile(9).unwrap();
        assert_eq!(t.color(1, 0), Some([20, 1, 0]));
        assert_eq!(t.color(7, 7), Some([20, 63, 0]));
        assert_eq!(t.color(0, 0), None);
        assert!(p.tile(6).is_none());
        assert_eq!(p.tiles().map(|t| t.key).collect::<Vec<_>>(), [5, 9]);
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        let mut b = pack();
        assert!(Pack::parse(&b[..40]).is_err());
        b[7] = b'2';
        assert!(Pack::parse(&b).unwrap_err().contains("not supported"));
        let mut b = pack();
        b[12..16].copy_from_slice(&99u32.to_le_bytes());
        assert!(Pack::parse(&b).unwrap_err().contains("ascending"));
    }

    #[test]
    fn reads_the_characters_markers() {
        let mut b = Vec::new();
        let u = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        // Two characters: markers [7] and [8, 9]; tile 5 coloured as the second.
        for v in [2, 1, 7, 2, 8, 9, 1, 5, 1] {
            u(&mut b, v);
        }
        b.extend_from_slice(&1u64.to_le_bytes());
        b.extend_from_slice(&[3; 192]);
        let (markers, shared) = characters(&b).unwrap();
        assert_eq!(markers, [vec![7], vec![8, 9]]);
        assert_eq!(shared[0].context, 1);
        assert_eq!(shared[0].colors.key, 5);
        assert_eq!(shared[0].colors.color(0, 0), Some([3, 3, 3]));
        assert!(characters(&b[..b.len() - 1]).is_none());
    }

    #[test]
    fn reads_the_auto_pixels() {
        let mut b = Vec::new();
        let u = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        // No layer colours, one tile's auto pixels, no palette or map cell colours, brightness.
        u(&mut b, 0);
        u(&mut b, 1);
        u(&mut b, 0xabcd);
        b.extend_from_slice(&0xff00u64.to_le_bytes());
        for v in [0, 0, 63] {
            u(&mut b, v);
        }
        let c = contexts(&b).unwrap();
        assert_eq!(c.auto, [(0xabcd, 0xff00)]);
        assert_eq!(c.reference_brightness, Some(63));
    }

    #[test]
    fn tile_key_is_fnv1a() {
        // FNV-1a's offset basis for no bytes; a blank character.
        assert_eq!(tile_key(&[0; 16]), {
            let mut h = 0x811c_9dc5u32;
            for _ in 0..16 {
                h = h.wrapping_mul(0x0100_0193);
            }
            h
        });
    }

    /// The pack in `orig/`, when the player has fetched it.
    #[test]
    #[ignore]
    fn the_pinned_pack_reads() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../orig/Virtual Boy Wario Land (Japan, USA).vbcp");
        let b = std::fs::read(path).unwrap();
        let p = Pack::parse(&b).unwrap();
        assert_eq!(p.len(), 6348);
        assert_eq!(p.contexts.markers.len(), 128);
        assert_eq!(p.contexts.shared.len(), 266);
        assert_eq!(p.contexts.auto.len(), 67);
        // Never a painted pixel.
        for &(key, pixels) in &p.contexts.auto {
            assert_eq!(p.tile(key).map_or(0, |t| t.painted) & pixels, 0);
        }
        assert_eq!(
            p.rom,
            Some(RomId {
                crc32: 0x133e_9372,
                size: 0x20_0000
            })
        );
    }
}
