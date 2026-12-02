// SPDX-License-Identifier: MIT
//! The VSU (sound): five wave channels and noise. Registers are kept; the synthesis follows.

#[derive(Debug, Clone, Default)]
pub struct Vsu {
    pub regs: Vec<u8>,
}

impl Vsu {
    pub fn write8(&mut self, addr: u32, v: u8) {
        if self.regs.is_empty() {
            self.regs = vec![0; 0x800];
        }
        self.regs[(addr & 0x7ff) as usize] = v;
    }
}
