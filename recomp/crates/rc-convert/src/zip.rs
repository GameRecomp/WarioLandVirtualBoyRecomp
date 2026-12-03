// SPDX-License-Identifier: MIT
//! A zip writer that stores (no compression: the files are mostly the program and the dump), with
//! Unix permissions so programs stay executable. No dependency.

#[derive(Default)]
pub struct Writer {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u16,
}

impl Writer {
    /// Adds a file; `exec` marks it executable (mode 755).
    pub fn add(&mut self, name: &str, data: &[u8], exec: bool) {
        let crc = rc_vb::crc32(data);
        let offset = self.out.len() as u32;
        let size = data.len() as u32;
        let n = name.len() as u16;
        // Local header.
        self.out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        for v in [20u16, 0, 0, 0, 0x21] {
            self.out.extend_from_slice(&v.to_le_bytes());
        }
        self.out.extend_from_slice(&crc.to_le_bytes());
        self.out.extend_from_slice(&size.to_le_bytes());
        self.out.extend_from_slice(&size.to_le_bytes());
        self.out.extend_from_slice(&n.to_le_bytes());
        self.out.extend_from_slice(&0u16.to_le_bytes());
        self.out.extend_from_slice(name.as_bytes());
        self.out.extend_from_slice(data);
        // Central directory entry: made by Unix (3), version 2.0.
        let mode: u32 = if exec { 0o100_755 } else { 0o100_644 };
        self.central
            .extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        for v in [0x0314u16, 20, 0, 0, 0, 0x21] {
            self.central.extend_from_slice(&v.to_le_bytes());
        }
        self.central.extend_from_slice(&crc.to_le_bytes());
        self.central.extend_from_slice(&size.to_le_bytes());
        self.central.extend_from_slice(&size.to_le_bytes());
        self.central.extend_from_slice(&n.to_le_bytes());
        for v in [0u16, 0, 0, 0] {
            self.central.extend_from_slice(&v.to_le_bytes());
        }
        self.central.extend_from_slice(&(mode << 16).to_le_bytes());
        self.central.extend_from_slice(&offset.to_le_bytes());
        self.central.extend_from_slice(name.as_bytes());
        self.count += 1;
    }

    pub fn finish(mut self) -> Vec<u8> {
        let start = self.out.len() as u32;
        let size = self.central.len() as u32;
        self.out.append(&mut self.central);
        self.out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        for v in [0u16, 0, self.count, self.count] {
            self.out.extend_from_slice(&v.to_le_bytes());
        }
        self.out.extend_from_slice(&size.to_le_bytes());
        self.out.extend_from_slice(&start.to_le_bytes());
        self.out.extend_from_slice(&0u16.to_le_bytes());
        self.out
    }
}

/// The file names in a zip this writer made (tests).
pub fn names(z: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut o = 0;
    while o + 30 <= z.len() && z[o..o + 4] == 0x0403_4b50u32.to_le_bytes() {
        let size = u32::from_le_bytes(z[o + 18..o + 22].try_into().unwrap()) as usize;
        let n = u16::from_le_bytes([z[o + 26], z[o + 27]]) as usize;
        out.push(String::from_utf8_lossy(&z[o + 30..o + 30 + n]).into_owned());
        o += 30 + n + size;
    }
    out
}
