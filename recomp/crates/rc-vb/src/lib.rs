// SPDX-License-Identifier: MIT
//! Virtual Boy cartridge images (docs/RESEARCH.md, "The cartridge").
//!
//! A ROM image is a power of two in size and is mirrored over the cartridge ROM area
//! (`0x0700_0000..0x0800_0000`); the CPU starts at `0xFFFF_FFF0`, which the mirroring puts 16 bytes
//! before the image's end. The header sits `0x220` bytes before the end, the interrupt and exception
//! vectors in the last `0x200`. Nothing here reads files.

/// Where cartridge ROM is mapped.
pub const ROM_BASE: u32 = 0x0700_0000;
/// The largest ROM the address space holds (16 MiB).
pub const ROM_MAX: usize = 0x0100_0000;
/// The header's offset from the image's end.
pub const HEADER_FROM_END: usize = 0x220;

/// The vectors: the CPU jumps to these addresses (mirrored into the end of the ROM).
pub mod vector {
    /// Interrupt level `n` (0 keypad, 1 timer, 2 cartridge expansion, 3 link, 4 VIP).
    pub const fn interrupt(level: u32) -> u32 {
        0xFFFF_FE00 + 0x10 * level
    }
    pub const FLOATING_POINT: u32 = 0xFFFF_FF60;
    pub const ZERO_DIVISION: u32 = 0xFFFF_FF80;
    pub const ILLEGAL_OPCODE: u32 = 0xFFFF_FF90;
    /// `TRAP 0..15`; `TRAP 16..31` at `TRAP_HIGH`.
    pub const TRAP_LOW: u32 = 0xFFFF_FFA0;
    pub const TRAP_HIGH: u32 = 0xFFFF_FFB0;
    pub const ADDRESS_TRAP: u32 = 0xFFFF_FFC0;
    pub const DUPLEXED: u32 = 0xFFFF_FFD0;
    pub const RESET: u32 = 0xFFFF_FFF0;
}

/// What the header says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// The title, decoded (ASCII and half-width katakana; anything else as `\xNN`).
    pub title: String,
    /// The title's 20 bytes as stored (Shift-JIS).
    pub title_raw: [u8; 20],
    /// The two-character maker code (`"01"`: Nintendo).
    pub maker: String,
    /// The four-character game code.
    pub game_code: String,
    pub version: u8,
}

/// A cartridge image, checked for size.
#[derive(Debug, Clone, Copy)]
pub struct Rom<'a> {
    bytes: &'a [u8],
}

impl<'a> Rom<'a> {
    /// The bytes as a ROM image: a power of two between 1 KiB and 16 MiB.
    pub fn new(bytes: &'a [u8]) -> Result<Rom<'a>, String> {
        let n = bytes.len();
        if !n.is_power_of_two() || !(0x400..=ROM_MAX).contains(&n) {
            return Err(format!(
                "{n} bytes: a Virtual Boy ROM is a power of two from 1 KiB to 16 MiB"
            ));
        }
        Ok(Rom { bytes })
    }

    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The image offset a CPU address in the ROM area reads (the image is mirrored).
    pub fn offset(&self, address: u32) -> usize {
        address as usize & (self.bytes.len() - 1)
    }

    /// A little-endian halfword at a CPU address.
    pub fn read_u16(&self, address: u32) -> u16 {
        let o = self.offset(address & !1);
        u16::from_le_bytes([self.bytes[o], self.bytes[o + 1]])
    }

    pub fn header(&self) -> Header {
        let h = &self.bytes[self.bytes.len() - HEADER_FROM_END..];
        let mut title_raw = [0; 20];
        title_raw.copy_from_slice(&h[..20]);
        Header {
            title: decode_title(&title_raw),
            title_raw,
            maker: ascii(&h[0x19..0x1b]),
            game_code: ascii(&h[0x1b..0x1f]),
            version: h[0x1f],
        }
    }
}

fn ascii(b: &[u8]) -> String {
    b.iter()
        .map(|&c| {
            if c.is_ascii_graphic() || c == b' ' {
                char::from(c).to_string()
            } else {
                format!("\\x{c:02x}")
            }
        })
        .collect()
}

/// The header's title: ASCII and JIS X 0201 half-width katakana, trailing spaces and NULs dropped.
pub fn decode_title(raw: &[u8]) -> String {
    let mut s = String::new();
    for &c in raw {
        match c {
            0x20..=0x7e => s.push(char::from(c)),
            // Half-width katakana: U+FF61..U+FF9F.
            0xa1..=0xdf => s.push(char::from_u32(0xff61 + u32::from(c - 0xa1)).unwrap()),
            0 => s.push(' '),
            _ => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s.trim_end().to_string()
}

/// CRC-32 (IEEE, as zip and No-Intro use it).
pub fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    let mut c = !0u32;
    for &b in bytes {
        c = TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic 64 KiB image with a header of our own.
    fn image() -> Vec<u8> {
        let mut b = vec![0xffu8; 0x1_0000];
        let h = b.len() - HEADER_FROM_END;
        b[h..h + 20].copy_from_slice(b"TEST \xc3\xbd\xc4            ");
        b[h + 0x14..h + 0x19].fill(0);
        b[h + 0x19..h + 0x1b].copy_from_slice(b"01");
        b[h + 0x1b..h + 0x1f].copy_from_slice(b"VTSE");
        b[h + 0x1f] = 2;
        let r = b.len() - 0x10;
        b[r..r + 2].copy_from_slice(&0x1234u16.to_le_bytes());
        b
    }

    #[test]
    fn header_and_vectors() {
        let b = image();
        let rom = Rom::new(&b).unwrap();
        let h = rom.header();
        assert_eq!(h.title, "TEST ﾃｽﾄ");
        assert_eq!(h.maker, "01");
        assert_eq!(h.game_code, "VTSE");
        assert_eq!(h.version, 2);
        assert_eq!(rom.read_u16(vector::RESET), 0x1234);
        // Mirrored: the reset vector is also at the end of the ROM area's first copy.
        assert_eq!(rom.read_u16(ROM_BASE + 0xfff0), 0x1234);
        assert_eq!(vector::interrupt(4), 0xffff_fe40);
    }

    #[test]
    fn sizes() {
        assert!(Rom::new(&[0; 0x300]).is_err());
        assert!(Rom::new(&[0; 0x800]).is_ok());
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }
}
