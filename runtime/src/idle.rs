// SPDX-License-Identifier: MIT
//! Waiting loops skipped (docs/PLAN.md, M5). Games wait for the hardware by polling: a short loop
//! loads a status register or a flag in WRAM and branches back until it changes. The hardware only
//! changes when the machine catches it up (`Machine::sync`, at `next_event`), and WRAM only when
//! the CPU writes it (an interrupt handler runs only after a sync too). So when a loop
//!
//! - has a body of loads, register operations and branches (no stores, calls, system registers or
//!   anything with an effect beyond the CPU's registers), checked once per loop,
//! - reads nothing from the hardware control registers or the VSU (their reads catch the hardware
//!   up, so the timer's counter moves under them), and
//! - ends two passes in a row with the same registers, flags, load and store state,
//!
//! every further pass before the next sync is the same pass again: same values, same cycles. The
//! branch then adds those passes' cycles (and instructions) at once, stopping one pass short of
//! the sync, so the pass that sees the change starts at exactly the cycle it would have. It is in
//! the executor, so lifted and interpreted code skip alike and their frame hashes stay identical.

use crate::machine::Machine;
use rc_v810::{decode, is_long, Op};

/// The longest loop body looked at, in instructions.
const MAX_BODY: usize = 16;

/// The last backward branch taken, and the state after it.
#[derive(Debug, Clone, Default)]
pub struct Spin {
    /// The branch's address (0: none yet).
    at: u32,
    r: [u32; 32],
    psw: u32,
    cycles: u64,
    instructions: u64,
    misc_reads: u64,
    syncs: u64,
    exceptions: u64,
    timing: u32,
    /// The counted values (tainted registers, then the stored words) after the last pass, and by
    /// how much they grew in it.
    counted: Vec<u32>,
    grew: Option<Vec<u32>>,
    /// Loop bodies checked: (branch, target) → what they are, when they may be skipped.
    pure: std::collections::HashMap<(u32, u32), Option<Body>>,
    /// Cycles skipped so far (`RC_PROFILE`).
    pub skipped: u64,
}

impl Spin {
    /// Forgets the last pass (a rewind put an earlier state back): the next loop is looked at
    /// anew, as after any other branch. The bodies checked stay known.
    pub fn forget(&mut self) {
        self.at = 0;
        self.counted.clear();
        self.grew = None;
    }
}

/// What a loop body that may be skipped is.
#[derive(Debug, Clone, Default)]
struct Body {
    /// Its length in instructions.
    len: u64,
    /// Registers that hold counted values at the end of a pass (bit n: r n).
    tainted: u32,
    /// The words it stores.
    stores: Vec<Addr>,
}

/// Where a loop body accesses memory: a constant address, or a base register never written in
/// the body plus a displacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addr {
    Abs(u32),
    Reg(u8, i32),
}

impl Addr {
    fn resolve(self, r: &[u32; 32]) -> u32 {
        match self {
            Addr::Abs(a) => a,
            Addr::Reg(b, d) => r[usize::from(b)].wrapping_add(d as u32),
        }
    }
}

/// How close a counted value may come to 0 or 0x8000_0000: the flags of the additions it goes
/// through (immediates of at most 16 bits) stay as they were while it keeps this far.
const MARGIN: u32 = 0x1_0000;

/// The flags a condition reads (Z S OV CY as bits 0–3).
fn cond_flags(c: u8) -> u8 {
    match c & 7 {
        0 => 4,
        1 => 8,
        2 => 1,
        3 => 9,
        4 => 2,
        5 => 0,
        6 => 6,
        _ => 7,
    }
}

/// Passes a counted value `v` growing by `d` may take before it comes within [`MARGIN`] of 0 or
/// 0x8000_0000.
fn passes_left(v: u32, d: u32) -> u64 {
    if d == 0 {
        return u64::MAX;
    }
    let (v, d, up) = if (d as i32) > 0 {
        (u64::from(v), u64::from(d), true)
    } else {
        (u64::from(v), u64::from(d.wrapping_neg()), false)
    };
    let half = 0x8000_0000u64;
    let room = if up {
        let next = if v < half { half } else { 2 * half };
        next.saturating_sub(v)
    } else {
        let below = if v >= half { half } else { 0 };
        v.saturating_sub(below)
    };
    room.saturating_sub(u64::from(MARGIN)) / d
}

/// Whether an instruction only reads memory and changes the CPU's registers and flags.
fn harmless(op: Op) -> bool {
    use Op::*;
    matches!(
        op,
        Mov | Add
            | Sub
            | Cmp
            | Shl
            | Shr
            | Sar
            | Or
            | And
            | Xor
            | Not
            | MovImm
            | AddImm
            | Setf
            | CmpImm
            | ShlImm
            | ShrImm
            | SarImm
            | Bcond
            | Movea
            | Addi
            | Ori
            | Andi
            | Xori
            | Movhi
            | LdB
            | LdH
            | LdW
            | InB
            | InH
            | InW
            | Xb
            | Xh
    )
}

impl Machine {
    /// After a backward branch at `pc` to `target` was taken: skip the passes of a waiting loop
    /// up to the next sync, if it is one.
    #[inline(never)]
    pub(crate) fn spin(&mut self, pc: u32, target: u32) {
        // Traces count every pass.
        if !self.skip_idle || self.trace.is_some() || self.pc_counts.is_some() {
            return;
        }
        let body = self.loop_body(pc, target);
        let tainted = body.as_ref().map_or(0, |b| b.tainted);
        // The counted values now: tainted registers, then the stored words (WRAM only).
        let mut counted: Vec<u32> = (0..32)
            .filter(|n| tainted >> n & 1 != 0)
            .map(|n| self.cpu.r[n])
            .collect();
        let mut stores_ok = true;
        if let Some(b) = &body {
            for st in &b.stores {
                let a = st.resolve(&self.cpu.r);
                if (a >> 24) & 7 != 5 || a & 3 != 0 {
                    stores_ok = false;
                    break;
                }
                counted.push(self.read32(a));
            }
        }
        let s = &self.spin;
        let regs_same = (0..32).all(|n| tainted >> n & 1 != 0 || s.r[n] == self.cpu.r[n]);
        let grew: Option<Vec<u32>> = (s.counted.len() == counted.len()).then(|| {
            counted
                .iter()
                .zip(&s.counted)
                .map(|(a, b)| a.wrapping_sub(*b))
                .collect()
        });
        // Counted values must grow alike pass after pass.
        let steady = counted.is_empty() || (grew.is_some() && grew == s.grew);
        let same = s.at == pc
            && regs_same
            && stores_ok
            && steady
            && s.psw == self.cpu.psw
            && s.misc_reads == self.misc_reads
            // Nothing else ran in between: no interrupt, no sync.
            && s.syncs == self.syncs
            && s.exceptions == self.exceptions
            && s.timing == self.cpu.timing;
        let (pass, insns) = (
            self.cpu.cycles - s.cycles,
            self.instructions - s.instructions,
        );
        if same && pass > 0 && body.as_ref().is_some_and(|b| insns <= b.len) {
            let now = self.cpu.cycles;
            // The last instruction of a skipped pass must end before the sync is due.
            if self.next_event > now + pass {
                let mut k = (self.next_event - now - 1) / pass;
                let d = grew.clone().unwrap_or_default();
                for (v, g) in counted.iter().zip(&d) {
                    k = k.min(passes_left(*v, *g));
                }
                if k > 0 {
                    self.cpu.cycles += k * pass;
                    self.instructions += k * insns;
                    self.spin.skipped += k * pass;
                    // The counted values as k more passes leave them.
                    let regs: Vec<usize> = (0..32).filter(|n| tainted >> n & 1 != 0).collect();
                    for (j, (v, g)) in counted.iter_mut().zip(&d).enumerate() {
                        *v = v.wrapping_add(g.wrapping_mul(k as u32));
                        if let Some(&n) = regs.get(j) {
                            self.cpu.r[n] = *v;
                        } else if let Some(b) = &body {
                            let a = b.stores[j - regs.len()].resolve(&self.cpu.r);
                            let o = (a & 0xffff) as usize;
                            self.wram[o..o + 4].copy_from_slice(&v.to_le_bytes());
                        }
                    }
                }
            }
        }
        let s = &mut self.spin;
        s.grew = grew;
        s.counted = counted;
        s.at = pc;
        s.r = self.cpu.r;
        s.psw = self.cpu.psw;
        s.cycles = self.cpu.cycles;
        s.instructions = self.instructions;
        s.misc_reads = self.misc_reads;
        s.syncs = self.syncs;
        s.exceptions = self.exceptions;
        s.timing = self.cpu.timing;
    }

    /// The body from `target` to the branch at `pc`, if it may be skipped (only code in ROM,
    /// which cannot change; remembered). A body without stores may branch inside itself; one
    /// that stores words (to count its passes) must be straight, its stored words and what is
    /// computed from them ("counted") may only be moved and added to by immediates, and neither
    /// the branch's flags nor any address may depend on them.
    fn loop_body(&mut self, pc: u32, target: u32) -> Option<Body> {
        if (pc >> 24) & 7 != 7 || (target >> 24) & 7 != 7 {
            return None;
        }
        if let Some(p) = self.spin.pure.get(&(pc, target)) {
            return p.clone();
        }
        let mut insns = Vec::new();
        let mut a = target;
        let mut ended = false;
        for _ in 0..MAX_BODY {
            let h0 = self.read16(a);
            let h1 = if is_long(h0) {
                self.read16(a.wrapping_add(2))
            } else {
                0
            };
            let i = decode(h0, h1);
            insns.push((a, i));
            if a == pc {
                ended = true;
                break;
            }
            a = a.wrapping_add(i.len);
        }
        let body = ended.then(|| analyse(&insns, target, pc)).flatten();
        self.spin.pure.insert((pc, target), body.clone());
        body
    }
}

/// The analysis of a loop body (`insns`, the branch last); see [`Machine::loop_body`].
fn analyse(insns: &[(u32, rc_v810::Insn)], target: u32, pc: u32) -> Option<Body> {
    let len = insns.len() as u64;
    let has_stores = insns.iter().any(|(_, i)| i.op == Op::StW);
    let other_stores = insns
        .iter()
        .any(|(_, i)| matches!(i.op, Op::StB | Op::StH | Op::OutB | Op::OutH | Op::OutW));
    if other_stores {
        return None;
    }
    if !has_stores {
        // Loads, register operations and branches that stay inside.
        for &(a, i) in insns {
            if !harmless(i.op) {
                return None;
            }
            if i.op == Op::Bcond && a != pc {
                let t = a.wrapping_add(i.imm as u32) & !1;
                if t < target || t > pc {
                    return None;
                }
            }
        }
        return Some(Body {
            len,
            ..Body::default()
        });
    }
    // A counting body: straight; every address a constant or a base never written in it.
    let written: u32 = insns
        .iter()
        .filter(|(_, i)| !matches!(i.op, Op::StW | Op::Bcond | Op::Cmp | Op::CmpImm))
        .map(|(_, i)| 1u32 << i.reg2)
        .fold(0, |a, b| a | b);
    let mut known: [Option<u32>; 32] = [None; 32];
    known[0] = Some(0);
    let mut stores: Vec<Addr> = Vec::new();
    let mut taint = 0u32;
    let mut flags = 0u8; // Z S OV CY tainted
    for (k, &(_, i)) in insns.iter().enumerate() {
        let last = k + 1 == insns.len();
        let t = |r: u8| taint >> r & 1 != 0;
        let set = |taint: &mut u32, r: u8, v: bool| {
            if r != 0 {
                *taint = (*taint & !(1 << r)) | (u32::from(v) << r);
            }
        };
        let addr = |known: &[Option<u32>; 32]| match known[usize::from(i.reg1)] {
            Some(v) => Some(Addr::Abs(v.wrapping_add(i.imm as u32))),
            None if written >> i.reg1 & 1 == 0 => Some(Addr::Reg(i.reg1, i.imm)),
            None => None,
        };
        // What the instruction makes known (constants), before its taint.
        let known_after = match i.op {
            Op::MovImm => Some(i.imm as u32),
            Op::Movhi => known[usize::from(i.reg1)].map(|v| v.wrapping_add((i.imm as u32) << 16)),
            Op::Movea => known[usize::from(i.reg1)].map(|v| v.wrapping_add(i.imm as u32)),
            Op::Mov => known[usize::from(i.reg1)],
            _ => None,
        };
        match i.op {
            Op::Bcond => {
                if !last || cond_flags(i.cond) & flags != 0 {
                    return None;
                }
            }
            Op::LdB | Op::LdH | Op::LdW | Op::InB | Op::InH | Op::InW => {
                if t(i.reg1) {
                    return None;
                }
                let a = addr(&known)?;
                // A word it stores later in the pass (or stored earlier): a counted value.
                let counted = i.op == Op::LdW
                    && insns.iter().any(|&(_, j)| {
                        j.op == Op::StW && {
                            // The store's address, as far as known here (same constants).
                            let ka = known[usize::from(j.reg1)]
                                .map(|v| Addr::Abs(v.wrapping_add(j.imm as u32)));
                            ka == Some(a)
                                || (j.reg1 == i.reg1
                                    && j.imm == i.imm
                                    && written >> i.reg1 & 1 == 0)
                        }
                    });
                set(&mut taint, i.reg2, counted);
            }
            Op::StW => {
                if t(i.reg1) {
                    return None;
                }
                stores.push(addr(&known)?);
            }
            Op::Mov => {
                let v = t(i.reg1);
                set(&mut taint, i.reg2, v);
            }
            Op::Movea => {
                let v = t(i.reg1);
                set(&mut taint, i.reg2, v);
            }
            Op::AddImm => {
                let v = t(i.reg2);
                flags = if v { 0xf } else { 0 };
                set(&mut taint, i.reg2, v);
            }
            Op::Addi => {
                let v = t(i.reg1);
                flags = if v { 0xf } else { 0 };
                set(&mut taint, i.reg2, v);
            }
            Op::MovImm => set(&mut taint, i.reg2, false),
            Op::Movhi => {
                if t(i.reg1) {
                    return None;
                }
                set(&mut taint, i.reg2, false);
            }
            // Logical operations with clean inputs: Z S from them, OV cleared, CY kept.
            Op::Andi | Op::Ori | Op::Xori | Op::Not => {
                if t(i.reg1) {
                    return None;
                }
                flags &= 8;
                set(&mut taint, i.reg2, false);
            }
            Op::And | Op::Or | Op::Xor => {
                if t(i.reg1) || t(i.reg2) {
                    return None;
                }
                flags &= 8;
                set(&mut taint, i.reg2, false);
            }
            Op::Cmp | Op::Sub | Op::Add => {
                if t(i.reg1) || t(i.reg2) {
                    return None;
                }
                flags = 0;
                if i.op != Op::Cmp {
                    set(&mut taint, i.reg2, false);
                }
            }
            Op::CmpImm => {
                if t(i.reg2) {
                    return None;
                }
                flags = 0;
            }
            _ => return None,
        }
        if !matches!(i.op, Op::StW | Op::Bcond | Op::Cmp | Op::CmpImm) && i.reg2 != 0 {
            known[usize::from(i.reg2)] = if taint >> i.reg2 & 1 != 0 {
                None
            } else {
                known_after
            };
        }
    }
    Some(Body {
        len,
        tainted: taint,
        stores,
    })
}

#[cfg(test)]
mod tests {
    use crate::machine::Machine;

    /// A ROM whose reset jumps to a loop polling WRAM: `movhi 0x0500, r0, r1` /
    /// `ld.w 0[r1], r2` / `cmp 0, r2` / `bz -6`. Nothing ever writes the word: it waits forever.
    fn rom() -> Vec<u8> {
        let mut rom = vec![0xffu8; 0x1_0000];
        let words: [u16; 5] = [
            0xbc20, 0x0500, // movhi 0x500, r0, r1
            0xcc41, 0x0000, // ld.w 0[r1], r2
            0x4c40, // cmp 0, r2
        ];
        let words = [&words[..], &[0x85fa]].concat(); // bz -6
        for (k, w) in words.iter().enumerate() {
            rom[k * 2..k * 2 + 2].copy_from_slice(&w.to_le_bytes());
        }
        // Reset at 0xFFF0: jr to 0.
        let d = -0xfff0i32;
        rom[0xfff0..0xfff2].copy_from_slice(&(0xa800 | ((d >> 16) as u16 & 0x3ff)).to_le_bytes());
        rom[0xfff2..0xfff4].copy_from_slice(&(d as u16).to_le_bytes());
        rom
    }

    fn run(skip: bool) -> (u64, u64, [u32; 32]) {
        let mut m = Machine::new(rom());
        m.skip_idle = skip;
        for _ in 0..3 {
            m.run_frame();
        }
        (m.cpu.cycles, m.spin.skipped, m.cpu.r)
    }

    /// A loop that counts its passes in WRAM while it waits: `movhi 0x0500, r0, r1` / then
    /// `ld.w 0[r1], r11` / `add 1, r11` / `st.w r11, 0[r1]` / `ld.w 4[r1], r12` / `cmp 0, r12` /
    /// `bz` back to the first load.
    fn counting_rom() -> Vec<u8> {
        let mut rom = vec![0xffu8; 0x1_0000];
        let words: [u16; 12] = [
            0xbc20, 0x0500, // movhi 0x500, r0, r1
            0xcd61, 0x0000, // ld.w 0[r1], r11
            0x4561, // add 1, r11
            0xdd61, 0x0000, // st.w r11, 0[r1]
            0xcd81, 0x0004, // ld.w 4[r1], r12
            0x4d80, // cmp 0, r12
            0x85f0, // bz -16
            0x0000,
        ];
        for (k, w) in words.iter().enumerate() {
            rom[k * 2..k * 2 + 2].copy_from_slice(&w.to_le_bytes());
        }
        let d = -0xfff0i32;
        rom[0xfff0..0xfff2].copy_from_slice(&(0xa800 | ((d >> 16) as u16 & 0x3ff)).to_le_bytes());
        rom[0xfff2..0xfff4].copy_from_slice(&(d as u16).to_le_bytes());
        rom
    }

    #[test]
    fn a_counting_loop_is_skipped_exactly() {
        let run = |skip: bool| {
            let mut m = Machine::new(counting_rom());
            m.skip_idle = skip;
            for _ in 0..3 {
                m.run_frame();
            }
            (m.cpu.cycles, m.spin.skipped, m.cpu.r, m.wram[..8].to_vec())
        };
        let (c1, s1, r1, w1) = run(false);
        let (c2, s2, r2, w2) = run(true);
        assert_eq!(s1, 0);
        assert!(s2 > c2 / 2, "{s2} of {c2} cycles skipped");
        assert_eq!((c1, r1, w1.clone()), (c2, r2, w2));
        assert!(u32::from_le_bytes(w1[..4].try_into().unwrap()) > 1000);
    }

    #[test]
    fn a_waiting_loop_is_skipped_exactly() {
        let (c1, skipped1, r1) = run(false);
        let (c2, skipped2, r2) = run(true);
        assert_eq!(skipped1, 0);
        assert!(skipped2 > c2 / 2, "{skipped2} of {c2} cycles skipped");
        assert_eq!((c1, r1), (c2, r2));
    }
}
