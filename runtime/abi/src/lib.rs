// SPDX-License-Identifier: MIT
//! What lifted code links against (docs/ARCHITECTURE.md, "Runtime model"): the CPU's state with
//! fixed offsets, which the code-generating back ends (Cranelift, WebAssembly) address directly.
//! The operations shared by the interpreter and the lifted code come with M1 and M3.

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
    pub _reserved: u32,
    /// CPU cycles since the start (20 MHz).
    pub cycles: u64,
    /// The cycle at which the next hardware event or interrupt is due: lifted code enters the
    /// runtime when `cycles` reaches it.
    pub deadline: u64,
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
    pub const CYCLES: usize = 176;
    pub const DEADLINE: usize = 184;
    pub const SIZE: usize = 192;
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
        assert_eq!(offset_of!(Cpu, cycles), offset::CYCLES);
        assert_eq!(offset_of!(Cpu, deadline), offset::DEADLINE);
        assert_eq!(size_of::<Cpu>(), offset::SIZE);
    }
}
