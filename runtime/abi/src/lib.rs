// SPDX-License-Identifier: MIT
//! What lifted code links against (docs/ARCHITECTURE.md, "Runtime model"): the CPU's state with
//! fixed offsets, which the code-generating back ends (Cranelift, WebAssembly) address directly.
//! [`ops`] holds the operations the interpreter and (from M3) the lifted code share, so the two
//! cannot differ.

pub mod ops;

/// The V810's state, `repr(C)` with the offsets in [`offset`].
#[repr(C)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cpu {
    /// `r0` (always 0) to `r31` (the link register).
    pub r: [u32; 32],
    pub pc: u32,
    pub psw: u32,
    pub eipc: u32,
    pub eipsw: u32,
    pub fepc: u32,
    pub fepsw: u32,
    pub ecr: u32,
    pub adtre: u32,
    pub chcw: u32,
    pub tkcw: u32,
    pub pir: u32,
    /// System register 29 (read and write).
    pub sr29: u32,
    /// System register 31 (reads back the absolute value written).
    pub sr31: u32,
    /// Load and store timing: bit 0 set when the last instruction was a load, bits 8–15 the stores
    /// in a row (in the CPU state so generated code can reset it).
    pub timing: u32,
    /// CPU cycles since the start (20 MHz).
    pub cycles: u64,
    /// The cycle at which the next hardware event or interrupt is due: lifted code enters the
    /// runtime when `cycles` reaches it.
    pub deadline: u64,
}

/// PSW bits.
pub mod psw {
    pub const Z: u32 = 1 << 0;
    pub const S: u32 = 1 << 1;
    pub const OV: u32 = 1 << 2;
    pub const CY: u32 = 1 << 3;
    pub const FPR: u32 = 1 << 4;
    pub const FUD: u32 = 1 << 5;
    pub const FOV: u32 = 1 << 6;
    pub const FZD: u32 = 1 << 7;
    pub const FIV: u32 = 1 << 8;
    pub const FRO: u32 = 1 << 9;
    pub const ID: u32 = 1 << 12;
    pub const AE: u32 = 1 << 13;
    pub const EP: u32 = 1 << 14;
    pub const NP: u32 = 1 << 15;
    /// The interrupt level mask, bits 16–19.
    pub const I_SHIFT: u32 = 16;
    pub const I_MASK: u32 = 0xf << I_SHIFT;
    /// The bits that exist (the rest reads 0).
    pub const WRITABLE: u32 = 0x000f_f3ff;
}

impl Cpu {
    /// The state after reset (registers other than these are undefined; we clear them).
    pub fn reset() -> Cpu {
        Cpu {
            pc: 0xffff_fff0,
            psw: psw::NP,
            ecr: 0x0000_fff0,
            pir: 0x0000_5346,
            tkcw: 0x0000_00e0,
            ..Cpu::default()
        }
    }

    /// The condition of `Bcond` and `SETF` (0–15).
    pub fn cond(&self, c: u8) -> bool {
        let p = self.psw;
        let z = p & psw::Z != 0;
        let s = p & psw::S != 0;
        let ov = p & psw::OV != 0;
        let cy = p & psw::CY != 0;
        let t = match c & 7 {
            0 => ov,
            1 => cy,
            2 => z,
            3 => cy || z,
            4 => s,
            5 => true,
            6 => ov != s,
            _ => (ov != s) || z,
        };
        t != (c & 8 != 0)
    }
}

/// The system register numbers of `LDSR`/`STSR`.
pub mod sysreg {
    pub const EIPC: u8 = 0;
    pub const EIPSW: u8 = 1;
    pub const FEPC: u8 = 2;
    pub const FEPSW: u8 = 3;
    pub const ECR: u8 = 4;
    pub const PSW: u8 = 5;
    pub const PIR: u8 = 6;
    pub const TKCW: u8 = 7;
    pub const CHCW: u8 = 24;
    pub const ADTRE: u8 = 25;
}

/// Byte offsets into [`Cpu`] for code generators.
pub mod offset {
    pub const R: usize = 0;
    pub const PC: usize = 128;
    pub const PSW: usize = 132;
    pub const TIMING: usize = 180;
    pub const CYCLES: usize = 184;
    pub const DEADLINE: usize = 192;
    pub const SIZE: usize = 200;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn the_layout_is_fixed() {
        assert_eq!(offset_of!(Cpu, r), offset::R);
        assert_eq!(offset_of!(Cpu, pc), offset::PC);
        assert_eq!(offset_of!(Cpu, psw), offset::PSW);
        assert_eq!(offset_of!(Cpu, timing), offset::TIMING);
        assert_eq!(offset_of!(Cpu, cycles), offset::CYCLES);
        assert_eq!(offset_of!(Cpu, deadline), offset::DEADLINE);
        assert_eq!(size_of::<Cpu>(), offset::SIZE);
    }
}
