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
//! | further sections (palette and map cell colours, brightness, `VBGOCTX1`, `VBGOAMB1`) | kept as bytes, not read yet **(open)** |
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

/// A parsed pack; it borrows the file's bytes.
#[derive(Debug, Clone)]
pub struct Pack<'a> {
    tiles: &'a [u8],
    count: usize,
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
        assert_eq!(
            p.rom,
            Some(RomId {
                crc32: 0x133e_9372,
                size: 0x20_0000
            })
        );
    }
}
