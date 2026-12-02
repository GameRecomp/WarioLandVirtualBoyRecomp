// SPDX-License-Identifier: MIT
//! Integer operations with their flags, as the hardware sets them (docs/RESEARCH.md, "The CPU").
//! Each takes the operands and the CPU (for its PSW) and returns the result.

use crate::{psw, Cpu};

const ZSOC: u32 = psw::Z | psw::S | psw::OV | psw::CY;
const ZSO: u32 = psw::Z | psw::S | psw::OV;

fn zs(r: u32) -> u32 {
    (if r == 0 { psw::Z } else { 0 }) | (if r & 0x8000_0000 != 0 { psw::S } else { 0 })
}

fn set(cpu: &mut Cpu, mask: u32, bits: u32) {
    cpu.psw = (cpu.psw & !mask) | bits;
}

/// `a + b`: Z S OV CY.
pub fn add(cpu: &mut Cpu, a: u32, b: u32) -> u32 {
    let (r, cy) = a.overflowing_add(b);
    let ov = (!(a ^ b) & (a ^ r)) >> 31 != 0;
    set(
        cpu,
        ZSOC,
        zs(r) | if ov { psw::OV } else { 0 } | if cy { psw::CY } else { 0 },
    );
    r
}

/// `a - b` (`SUB`, `CMP`): Z S OV CY.
pub fn sub(cpu: &mut Cpu, a: u32, b: u32) -> u32 {
    let (r, cy) = a.overflowing_sub(b);
    let ov = ((a ^ b) & (a ^ r)) >> 31 != 0;
    set(
        cpu,
        ZSOC,
        zs(r) | if ov { psw::OV } else { 0 } | if cy { psw::CY } else { 0 },
    );
    r
}

/// Logical results (`AND`, `OR`, `XOR`, `NOT`, `ORI`, `XORI`, `ANDI`): Z S, OV cleared, CY kept.
pub fn logic(cpu: &mut Cpu, r: u32) -> u32 {
    set(cpu, ZSO, zs(r));
    r
}

/// Shifts by `n & 31`: Z S, OV cleared, CY the last bit out (cleared for no shift).
pub fn shl(cpu: &mut Cpu, a: u32, n: u32) -> u32 {
    let n = n & 31;
    let r = a << n;
    let cy = n != 0 && (a >> (32 - n)) & 1 != 0;
    set(cpu, ZSOC, zs(r) | if cy { psw::CY } else { 0 });
    r
}

pub fn shr(cpu: &mut Cpu, a: u32, n: u32) -> u32 {
    let n = n & 31;
    let r = a >> n;
    let cy = n != 0 && (a >> (n - 1)) & 1 != 0;
    set(cpu, ZSOC, zs(r) | if cy { psw::CY } else { 0 });
    r
}

pub fn sar(cpu: &mut Cpu, a: u32, n: u32) -> u32 {
    let n = n & 31;
    let r = ((a as i32) >> n) as u32;
    let cy = n != 0 && (a >> (n - 1)) & 1 != 0;
    set(cpu, ZSOC, zs(r) | if cy { psw::CY } else { 0 });
    r
}

/// `MUL`: (low, high); Z S of the low word, OV when the product does not fit 32 bits.
pub fn mul(cpu: &mut Cpu, a: u32, b: u32) -> (u32, u32) {
    let p = i64::from(a as i32) * i64::from(b as i32);
    let lo = p as u32;
    let ov = p != i64::from(lo as i32);
    set(cpu, ZSO, zs(lo) | if ov { psw::OV } else { 0 });
    (lo, (p >> 32) as u32)
}

/// `MULU`.
pub fn mulu(cpu: &mut Cpu, a: u32, b: u32) -> (u32, u32) {
    let p = u64::from(a) * u64::from(b);
    let lo = p as u32;
    let ov = p >> 32 != 0;
    set(cpu, ZSO, zs(lo) | if ov { psw::OV } else { 0 });
    (lo, (p >> 32) as u32)
}

/// `DIV` by a non-zero divisor: (quotient, remainder); OV for `0x8000_0000 / -1`.
pub fn div(cpu: &mut Cpu, a: u32, b: u32) -> (u32, u32) {
    let (a, b) = (a as i32, b as i32);
    let (q, r, ov) = if a == i32::MIN && b == -1 {
        (i32::MIN, 0, true)
    } else {
        (a / b, a % b, false)
    };
    set(cpu, ZSO, zs(q as u32) | if ov { psw::OV } else { 0 });
    (q as u32, r as u32)
}

/// `DIVU` by a non-zero divisor: (quotient, remainder); OV cleared.
pub fn divu(cpu: &mut Cpu, a: u32, b: u32) -> (u32, u32) {
    let q = a / b;
    set(cpu, ZSO, zs(q));
    (q, a % b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(c: &Cpu) -> u32 {
        c.psw & ZSOC
    }

    #[test]
    fn add_and_sub_flags() {
        let mut c = Cpu::default();
        assert_eq!(add(&mut c, 0x7fff_ffff, 1), 0x8000_0000);
        assert_eq!(flags(&c), psw::S | psw::OV);
        assert_eq!(add(&mut c, 0xffff_ffff, 1), 0);
        assert_eq!(flags(&c), psw::Z | psw::CY);
        sub(&mut c, 1, 2);
        assert_eq!(flags(&c), psw::S | psw::CY);
        sub(&mut c, 0x8000_0000, 1);
        assert_eq!(flags(&c), psw::OV);
        assert!(c.cond(6)); // lt: OV != S
    }

    #[test]
    fn shifts_mul_div() {
        let mut c = Cpu::default();
        assert_eq!(shl(&mut c, 0x8000_0001, 1), 2);
        assert_eq!(flags(&c), psw::CY);
        assert_eq!(sar(&mut c, 0x8000_0000, 31), 0xffff_ffff);
        assert_eq!(shr(&mut c, 3, 0), 3);
        assert_eq!(flags(&c), 0);
        assert_eq!(mul(&mut c, 0x10000, 0x10000), (0, 1));
        assert_eq!(flags(&c), psw::Z | psw::OV);
        assert_eq!(
            div(&mut c, (-7i32) as u32, 2),
            ((-3i32) as u32, (-1i32) as u32)
        );
        assert_eq!(div(&mut c, 0x8000_0000, u32::MAX), (0x8000_0000, 0));
        assert_ne!(c.psw & psw::OV, 0);
        assert!(!Cpu::reset().cond(13) && Cpu::reset().cond(5));
    }
}
