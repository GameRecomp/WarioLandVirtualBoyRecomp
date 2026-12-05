// SPDX-License-Identifier: MIT
//! The V810 interpreter (docs/PLAN.md, M1): every instruction of the NVC, its flags, the FPU with
//! its exceptions, the bit-string instructions (one word per step, as the hardware does, so an
//! interrupt can come between words), and the cycle counts as documented. It is the reference the
//! lifted code is checked against and the fallback for code in RAM.

use crate::machine::Machine;
use rc_abi::{ops, psw, sysreg};
use rc_v810::{decode, is_long, BitString, Insn, Op, OPS};

/// Cycles of the instructions whose count does not depend on the operands.
fn cycles(op: Op) -> u64 {
    match op {
        Op::Jmp | Op::Jr | Op::Jal => 3,
        Op::Mul | Op::Mulu => 13,
        Op::Div => 38,
        Op::Divu => 36,
        Op::Ldsr | Op::Stsr => 8,
        Op::Reti => 10,
        Op::Trap => 15,
        Op::Cli | Op::Sei => 12,
        Op::Caxi => 26,
        Op::Xb => 6,
        Op::Rev => 22,
        Op::Mpyhw => 9,
        Op::CmpfS => 7,
        Op::CvtWs => 5,
        Op::CvtSw | Op::TrncSw => 9,
        Op::AddfS => 9,
        Op::SubfS => 12,
        Op::MulfS => 8,
        Op::DivfS => 44,
        Op::BitString(_) => 20,
        _ => 1,
    }
}

/// FP exception codes.
const FRO: u16 = 0xff60;
const FIV: u16 = 0xff70;
const FZD: u16 = 0xff68;
const FOV: u16 = 0xff64;

/// A float the FPU refuses: NaN, infinity, a denormal other than zero.
fn reserved(x: u32) -> bool {
    let e = (x >> 23) & 0xff;
    e == 0xff || (e == 0 && x & 0x7f_ffff != 0)
}

impl Machine {
    fn r(&self, n: u8) -> u32 {
        self.cpu.r[usize::from(n)]
    }

    fn set(&mut self, n: u8, v: u32) {
        if n != 0 {
            self.cpu.r[usize::from(n)] = v;
        }
    }

    /// Executes one instruction (or one word of a bit-string instruction).
    pub fn step(&mut self) {
        let pc = self.cpu.pc;
        if let Some(c) = &mut self.pc_counts {
            *c.entry(pc).or_default() += 1;
        }
        if self.cpu.psw & psw::AE != 0 && pc == self.cpu.adtre {
            self.exception(0xffc0, 0xffff_ffc0, pc);
            return;
        }
        let h0 = self.read16(pc);
        let h1 = if is_long(h0) {
            self.read16(pc.wrapping_add(2))
        } else {
            0
        };
        let mut i = decode(h0, h1);
        // A game module's change to this instruction ([`Machine::set_patches`]).
        if !self.patches.is_empty() {
            match self.patches.get(&pc) {
                Some(&crate::machine::Patch::Immediate(v)) => i.imm = v,
                Some(&crate::machine::Patch::AddToRegister(r, v)) => {
                    let x = self.r(r).wrapping_add(v as u32);
                    self.set(r, x);
                }
                None => {}
            }
        }
        if let Some(t) = &mut self.trace {
            t.executed.insert(pc);
            match i.op {
                Op::Jal => {
                    t.calls.insert(pc.wrapping_add(i.imm as u32) & !1);
                }
                Op::Jmp if i.reg1 != 31 => {
                    t.jumps.insert((pc, self.cpu.r[usize::from(i.reg1)] & !1));
                }
                _ => {}
            }
        }
        self.exec(pc, i);
    }

    /// Executes the decoded instruction `i` at `pc` (dispatching on its kind).
    pub fn exec(&mut self, pc: u32, i: Insn) {
        self.instructions += 1;
        self.exec_kind(pc, i);
    }

    /// [`Machine::exec`] without counting the instruction, as lifted code runs it (native code's
    /// step helper).
    pub fn exec_kind(&mut self, pc: u32, i: Insn) {
        macro_rules! dispatch {
            ($($k:literal)*) => {
                match i.op.index() {
                    $($k => self.exec_op::<$k>(pc, i),)*
                    _ => unreachable!(),
                }
            };
        }
        dispatch!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30
            31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57 58 59 60
            61 62 63 64 65);
    }

    /// Executes instruction `i` of kind `K` ([`Op::index`]) at `pc`: its effect, its cycles and
    /// the next `pc`. The interpreter reaches it through [`Machine::exec`]; the lifted code calls it
    /// directly with `i` a constant, so each kind is compiled once and folded to what that
    /// instruction does, and lifted and interpreted runs cannot differ.
    #[inline(always)]
    pub fn exec_op<const K: u8>(&mut self, pc: u32, i: Insn) {
        let op = const { OPS[K as usize] };
        let mut next = pc.wrapping_add(i.len);
        let mut cyc = cycles(op);
        let (r1, r2) = (self.r(i.reg1), self.r(i.reg2));
        let imm = i.imm as u32;
        let is_load = matches!(
            op,
            Op::LdB | Op::LdH | Op::LdW | Op::InB | Op::InH | Op::InW
        );
        let is_store = matches!(
            op,
            Op::StB | Op::StH | Op::StW | Op::OutB | Op::OutH | Op::OutW
        );
        match op {
            Op::Mov => self.set(i.reg2, r1),
            Op::Add => {
                let v = ops::add(&mut self.cpu, r2, r1);
                self.set(i.reg2, v)
            }
            Op::Sub => {
                let v = ops::sub(&mut self.cpu, r2, r1);
                self.set(i.reg2, v)
            }
            Op::Cmp => {
                ops::sub(&mut self.cpu, r2, r1);
            }
            Op::Shl => {
                let v = ops::shl(&mut self.cpu, r2, r1);
                self.set(i.reg2, v)
            }
            Op::Shr => {
                let v = ops::shr(&mut self.cpu, r2, r1);
                self.set(i.reg2, v)
            }
            Op::Sar => {
                let v = ops::sar(&mut self.cpu, r2, r1);
                self.set(i.reg2, v)
            }
            Op::Jmp => next = r1 & !1,
            Op::Mul | Op::Mulu => {
                let (lo, hi) = if op == Op::Mul {
                    ops::mul(&mut self.cpu, r2, r1)
                } else {
                    ops::mulu(&mut self.cpu, r2, r1)
                };
                self.set(30, hi);
                self.set(i.reg2, lo);
            }
            Op::Div | Op::Divu => {
                if r1 == 0 {
                    self.exception(0xff80, 0xffff_ff80, pc);
                    self.cpu.cycles += cyc;
                    return;
                }
                let (q, rem) = if op == Op::Div {
                    ops::div(&mut self.cpu, r2, r1)
                } else {
                    ops::divu(&mut self.cpu, r2, r1)
                };
                self.set(30, rem);
                self.set(i.reg2, q);
            }
            Op::Or => {
                let v = ops::logic(&mut self.cpu, r2 | r1);
                self.set(i.reg2, v)
            }
            Op::And => {
                let v = ops::logic(&mut self.cpu, r2 & r1);
                self.set(i.reg2, v)
            }
            Op::Xor => {
                let v = ops::logic(&mut self.cpu, r2 ^ r1);
                self.set(i.reg2, v)
            }
            Op::Not => {
                let v = ops::logic(&mut self.cpu, !r1);
                self.set(i.reg2, v)
            }
            Op::MovImm => self.set(i.reg2, imm),
            Op::AddImm => {
                let v = ops::add(&mut self.cpu, r2, imm);
                self.set(i.reg2, v)
            }
            Op::Setf => {
                let v = u32::from(self.cpu.cond(imm as u8));
                self.set(i.reg2, v)
            }
            Op::CmpImm => {
                ops::sub(&mut self.cpu, r2, imm);
            }
            Op::ShlImm => {
                let v = ops::shl(&mut self.cpu, r2, imm);
                self.set(i.reg2, v)
            }
            Op::ShrImm => {
                let v = ops::shr(&mut self.cpu, r2, imm);
                self.set(i.reg2, v)
            }
            Op::SarImm => {
                let v = ops::sar(&mut self.cpu, r2, imm);
                self.set(i.reg2, v)
            }
            Op::Cli => {
                self.cpu.psw &= !psw::ID;
                self.irq_check = true;
            }
            Op::Sei => self.cpu.psw |= psw::ID,
            Op::Trap => {
                let handler = if imm < 16 { 0xffff_ffa0 } else { 0xffff_ffb0 };
                self.exception(0xffa0 + imm as u16, handler, next);
                self.cpu.cycles += cyc;
                return;
            }
            Op::Reti => {
                self.irq_check = true;
                let c = &mut self.cpu;
                if c.psw & psw::NP != 0 {
                    next = c.fepc;
                    c.psw = c.fepsw;
                } else {
                    next = c.eipc;
                    c.psw = c.eipsw;
                }
            }
            Op::Halt => self.halted = true,
            Op::Ldsr => self.ldsr(imm as u8, r2),
            Op::Stsr => {
                let v = self.stsr(imm as u8);
                self.set(i.reg2, v)
            }
            Op::BitString(_) => {
                let Op::BitString(b) = i.op else {
                    unreachable!()
                };
                if !self.bit_string(b) {
                    next = pc;
                }
            }
            Op::Bcond => {
                if self.cpu.cond(i.cond) {
                    next = pc.wrapping_add(imm) & !1;
                    cyc = 3;
                    if next < pc {
                        self.cpu.pc = next;
                        self.cpu.cycles += cyc;
                        self.cpu.timing = 0;
                        self.spin(pc, next);
                        return;
                    }
                }
            }
            Op::Movea => self.set(i.reg2, r1.wrapping_add(imm)),
            Op::Addi => {
                let v = ops::add(&mut self.cpu, r1, imm);
                self.set(i.reg2, v)
            }
            Op::Jr => next = pc.wrapping_add(imm) & !1,
            Op::Jal => {
                self.set(31, pc.wrapping_add(4));
                next = pc.wrapping_add(imm) & !1;
            }
            Op::Ori => {
                let v = ops::logic(&mut self.cpu, r1 | imm);
                self.set(i.reg2, v)
            }
            Op::Andi => {
                let v = ops::logic(&mut self.cpu, r1 & imm);
                self.set(i.reg2, v)
            }
            Op::Xori => {
                let v = ops::logic(&mut self.cpu, r1 ^ imm);
                self.set(i.reg2, v)
            }
            Op::Movhi => self.set(i.reg2, r1.wrapping_add(imm << 16)),
            Op::LdB | Op::InB => {
                let b = self.read8(r1.wrapping_add(imm));
                let v = if op == Op::LdB {
                    b as i8 as u32
                } else {
                    u32::from(b)
                };
                self.set(i.reg2, v)
            }
            Op::LdH | Op::InH => {
                let h = self.read16(r1.wrapping_add(imm));
                let v = if op == Op::LdH {
                    h as i16 as u32
                } else {
                    u32::from(h)
                };
                self.set(i.reg2, v)
            }
            Op::LdW | Op::InW => {
                let v = self.read32(r1.wrapping_add(imm));
                self.set(i.reg2, v)
            }
            Op::StB | Op::OutB => self.write8(r1.wrapping_add(imm), r2 as u8),
            Op::StH | Op::OutH => self.write16(r1.wrapping_add(imm), r2 as u16),
            Op::StW | Op::OutW => self.write32(r1.wrapping_add(imm), r2),
            Op::Caxi => {
                let a = r1.wrapping_add(imm);
                let value = self.read32(a);
                ops::sub(&mut self.cpu, r2, value);
                if self.cpu.psw & psw::Z != 0 {
                    let v = self.r(30);
                    self.write32(a, v);
                } else {
                    self.write32(a, value);
                    self.set(i.reg2, value);
                }
            }
            Op::Xb => self.set(
                i.reg2,
                (r2 & 0xffff_0000) | ((r2 << 8) & 0xff00) | ((r2 >> 8) & 0xff),
            ),
            Op::Xh => self.set(i.reg2, r2.rotate_left(16)),
            Op::Rev => self.set(i.reg2, r1.reverse_bits()),
            Op::Mpyhw => {
                let b = ((r1 << 15) as i32) >> 15;
                self.set(i.reg2, (r2 as i32).wrapping_mul(b) as u32)
            }
            Op::CmpfS
            | Op::AddfS
            | Op::SubfS
            | Op::MulfS
            | Op::DivfS
            | Op::CvtWs
            | Op::CvtSw
            | Op::TrncSw => {
                if let Err(code) = self.float(op, i.reg2, r1, r2) {
                    self.exception(code, 0xffff_ff60, pc);
                    self.cpu.cycles += cyc;
                    return;
                }
            }
            Op::Illegal => {
                self.exception(0xff90, 0xffff_ff90, pc);
                self.cpu.cycles += 1;
                return;
            }
        }
        // Loads take 5 cycles alone, 4 right after another load; stores 1 for the first two in a
        // row, 4 after that.
        let t = self.cpu.timing;
        if is_load {
            cyc = if t & 1 != 0 { 4 } else { 5 };
        }
        let mut stores = 0u32;
        if is_store {
            stores = ((t >> 8) & 0xff).saturating_add(1).min(0xff);
            cyc = if stores > 2 { 4 } else { 1 };
        }
        self.cpu.timing = u32::from(is_load) | stores << 8;
        self.cpu.r[0] = 0;
        self.cpu.pc = next;
        self.cpu.cycles += cyc;
    }

    fn ldsr(&mut self, reg: u8, v: u32) {
        self.irq_check = true;
        let c = &mut self.cpu;
        match reg {
            sysreg::EIPC => c.eipc = v & !1,
            sysreg::EIPSW => c.eipsw = v & psw::WRITABLE,
            sysreg::FEPC => c.fepc = v & !1,
            sysreg::FEPSW => c.fepsw = v & psw::WRITABLE,
            sysreg::PSW => c.psw = v & psw::WRITABLE,
            sysreg::CHCW => c.chcw = v & 2,
            sysreg::ADTRE => c.adtre = v & !1,
            29 => c.sr29 = v,
            31 => c.sr31 = (v as i32).unsigned_abs(),
            _ => {}
        }
    }

    fn stsr(&self, reg: u8) -> u32 {
        let c = &self.cpu;
        match reg {
            sysreg::EIPC => c.eipc,
            sysreg::EIPSW => c.eipsw,
            sysreg::FEPC => c.fepc,
            sysreg::FEPSW => c.fepsw,
            sysreg::ECR => c.ecr,
            sysreg::PSW => c.psw,
            sysreg::PIR => c.pir,
            sysreg::TKCW => c.tkcw,
            sysreg::CHCW => c.chcw,
            sysreg::ADTRE => c.adtre,
            29 => c.sr29,
            30 => 4,
            31 => c.sr31,
            _ => 0,
        }
    }

    /// The FPU: `a` is reg2, `b` reg1. Its status flags are sticky.
    fn float(&mut self, op: Op, reg2: u8, b: u32, a: u32) -> Result<(), u16> {
        let set_zs = |cpu: &mut rc_abi::Cpu, bits: u32, cy: bool| {
            let neg = bits & 0x8000_0000 != 0 && bits & 0x7fff_ffff != 0;
            let mut m = psw::Z | psw::S | psw::OV;
            if cy {
                m |= psw::CY;
            }
            cpu.psw &= !m;
            if bits & 0x7fff_ffff == 0 {
                cpu.psw |= psw::Z;
            }
            if neg {
                cpu.psw |= psw::S | if cy { psw::CY } else { 0 };
            }
        };
        match op {
            Op::CvtWs => {
                let f = (b as i32) as f32;
                if f64::from(f) != f64::from(b as i32) {
                    self.cpu.psw |= psw::FPR;
                }
                set_zs(&mut self.cpu, f.to_bits(), true);
                self.set(reg2, f.to_bits());
                Ok(())
            }
            Op::CvtSw | Op::TrncSw => {
                if reserved(b) {
                    self.cpu.psw |= psw::FRO;
                    return Err(FRO);
                }
                let f = f32::from_bits(b);
                let r = if op == Op::CvtSw {
                    f.round_ties_even()
                } else {
                    f.trunc()
                };
                if !(-2_147_483_648.0..2_147_483_648.0).contains(&r) {
                    self.cpu.psw |= psw::FIV;
                    return Err(FIV);
                }
                if r != f {
                    self.cpu.psw |= psw::FPR;
                }
                let v = r as i32 as u32;
                let p = &mut self.cpu.psw;
                *p &= !(psw::Z | psw::S | psw::OV);
                if v == 0 {
                    *p |= psw::Z;
                }
                if v & 0x8000_0000 != 0 {
                    *p |= psw::S;
                }
                self.set(reg2, v);
                Ok(())
            }
            _ => {
                if reserved(a) || reserved(b) {
                    self.cpu.psw |= psw::FRO;
                    return Err(FRO);
                }
                let (x, y) = (f64::from(f32::from_bits(a)), f64::from(f32::from_bits(b)));
                if op == Op::CmpfS {
                    let d = (x - y) as f32;
                    set_zs(&mut self.cpu, if x == y { 0 } else { d.to_bits() }, true);
                    return Ok(());
                }
                if op == Op::DivfS && y == 0.0 {
                    if x == 0.0 {
                        self.cpu.psw |= psw::FIV;
                        return Err(FIV);
                    }
                    self.cpu.psw |= psw::FZD;
                    return Err(FZD);
                }
                let exact = match op {
                    Op::AddfS => x + y,
                    Op::SubfS => x - y,
                    Op::MulfS => x * y,
                    _ => x / y,
                };
                let mut r = exact as f32;
                if r.is_infinite() {
                    self.cpu.psw |= psw::FOV;
                    set_zs(&mut self.cpu, r.to_bits(), true);
                    self.set(reg2, r.to_bits());
                    return Err(FOV);
                }
                if r != 0.0 && r.abs() < f32::MIN_POSITIVE {
                    self.cpu.psw |= psw::FUD;
                    r = 0.0;
                } else if f64::from(r) != exact {
                    self.cpu.psw |= psw::FPR;
                }
                set_zs(&mut self.cpu, r.to_bits(), true);
                self.set(reg2, r.to_bits());
                Ok(())
            }
        }
    }

    /// One word of a bit-string instruction; true when the whole string is done.
    fn bit_string(&mut self, b: BitString) -> bool {
        use BitString::*;
        let c = &mut self.cpu;
        c.r[26] &= 31;
        c.r[27] &= 31;
        c.r[29] &= !3;
        c.r[30] &= !3;
        match b {
            Sch0Bsu | Sch0Bsd | Sch1Bsu | Sch1Bsd => {
                let target = u32::from(matches!(b, Sch1Bsu | Sch1Bsd));
                let up = matches!(b, Sch0Bsu | Sch1Bsu);
                self.cpu.psw |= psw::Z;
                let word = self.read32(self.cpu.r[30]);
                let c = &mut self.cpu;
                loop {
                    if c.r[28] == 0 {
                        return true;
                    }
                    let bit = (word >> c.r[27]) & 1;
                    c.r[28] -= 1;
                    let crossed = if up {
                        c.r[27] += 1;
                        if c.r[27] == 32 {
                            c.r[27] = 0;
                            c.r[30] = c.r[30].wrapping_add(4);
                            true
                        } else {
                            false
                        }
                    } else if c.r[27] == 0 {
                        c.r[27] = 31;
                        c.r[30] = c.r[30].wrapping_sub(4);
                        true
                    } else {
                        c.r[27] -= 1;
                        false
                    };
                    if bit == target {
                        c.psw &= !psw::Z;
                        return true;
                    }
                    c.r[29] = c.r[29].wrapping_add(1);
                    if crossed {
                        return c.r[28] == 0;
                    }
                }
            }
            _ => {
                if self.cpu.r[28] == 0 {
                    return true;
                }
                let mut dst = self.read32(self.cpu.r[29]);
                let mut src = self.read32(self.cpu.r[30]);
                loop {
                    let c = &mut self.cpu;
                    let s = (src >> c.r[27]) & 1;
                    let d = (dst >> c.r[26]) & 1;
                    let v = match b {
                        OrBsu => d | s,
                        AndBsu => d & s,
                        XorBsu => d ^ s,
                        MovBsu => s,
                        OrnBsu => d | (s ^ 1),
                        AndnBsu => d & (s ^ 1),
                        XornBsu => d ^ (s ^ 1),
                        _ => s ^ 1,
                    };
                    dst = (dst & !(1 << c.r[26])) | v << c.r[26];
                    c.r[28] -= 1;
                    c.r[26] += 1;
                    c.r[27] += 1;
                    if c.r[27] == 32 {
                        c.r[27] = 0;
                        c.r[30] = c.r[30].wrapping_add(4);
                        let a = c.r[30];
                        src = self.read32(a);
                    }
                    let c = &mut self.cpu;
                    if c.r[26] == 32 || c.r[28] == 0 {
                        break;
                    }
                }
                let a = self.cpu.r[29];
                self.write32(a, dst);
                let c = &mut self.cpu;
                if c.r[26] == 32 {
                    c.r[26] = 0;
                    c.r[29] = c.r[29].wrapping_add(4);
                }
                c.r[28] == 0
            }
        }
    }
}

#[cfg(test)]
mod tests;
