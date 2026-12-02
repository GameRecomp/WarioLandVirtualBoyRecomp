// SPDX-License-Identifier: MIT
//! The game pad's serial interface (`SCR`, `SDLR`, `SDHR`): a hardware read takes 512 µs and then
//! holds the buttons; the key interrupt (level 0) fires when one of bits 15–4 is set.

use crate::keypad;

/// CPU cycles (20 MHz) a hardware read takes: 16 bits at 31.25 kHz.
pub const READ_CYCLES: u64 = 10_240;

const K_INT_INH: u8 = 1 << 7;
const PARA_SI: u8 = 1 << 5;
const SOFT_CK: u8 = 1 << 4;
const HW_SI: u8 = 1 << 2;
const SI_STAT: u8 = 1 << 1;
const S_ABT: u8 = 1 << 0;

#[derive(Debug, Clone, Default)]
pub struct Pad {
    scr: u8,
    /// The buttons as last read.
    pub data: u16,
    /// The buttons held now (from the host).
    pub held: u16,
    /// When a hardware read in progress ends (CPU cycles).
    pub busy_until: Option<u64>,
    irq: bool,
    /// Software read: the bit being clocked out.
    soft_bit: u8,
}

impl Pad {
    pub fn irq(&self) -> bool {
        self.irq
    }

    fn latch(&mut self) {
        self.data = self.held | keypad::SIGNATURE;
    }

    /// Called at `busy_until`: the read completes.
    pub fn complete(&mut self) {
        self.busy_until = None;
        self.latch();
        if self.scr & K_INT_INH == 0 && self.data & 0xfff0 != 0 {
            self.irq = true;
        }
    }

    pub fn read(&self, reg: u32) -> u8 {
        match reg {
            0x10 => self.data as u8,
            0x14 => (self.data >> 8) as u8,
            _ => {
                self.scr
                    | 0x4c
                    | if self.busy_until.is_some() {
                        SI_STAT
                    } else {
                        0
                    }
            }
        }
    }

    pub fn write(&mut self, reg: u32, v: u8, now: u64) {
        if reg != 0x28 {
            return;
        }
        if v & S_ABT != 0 {
            self.busy_until = None;
        }
        if v & K_INT_INH != 0 {
            self.irq = false;
        }
        // Software read: a latch, then each clock shifts the next button in.
        if v & PARA_SI != 0 {
            self.latch();
            self.soft_bit = 0;
        } else if (self.scr ^ v) & SOFT_CK != 0 && v & SOFT_CK == 0 {
            self.soft_bit = (self.soft_bit + 1) & 15;
        }
        self.scr = v & (K_INT_INH | PARA_SI | SOFT_CK | S_ABT);
        if v & HW_SI != 0 && self.busy_until.is_none() && v & S_ABT == 0 {
            self.busy_until = Some(now + READ_CYCLES);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_read() {
        let mut p = Pad {
            held: keypad::A | keypad::START,
            ..Pad::default()
        };
        p.write(0x28, HW_SI, 100);
        assert_eq!(p.read(0x28) & SI_STAT, SI_STAT);
        assert_eq!(p.busy_until, Some(100 + READ_CYCLES));
        p.complete();
        assert_eq!(p.read(0x28) & SI_STAT, 0);
        assert_eq!(
            u16::from(p.read(0x10)) | u16::from(p.read(0x14)) << 8,
            keypad::A | keypad::START | 2
        );
        assert!(p.irq());
        p.write(0x28, K_INT_INH, 0);
        assert!(!p.irq());
    }
}
