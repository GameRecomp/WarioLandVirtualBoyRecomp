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
    last_load: bool,
    stores: u8,
    /// Loop bodies checked: (branch, target) → their length in instructions when they may be
    /// skipped.
    pure: std::collections::HashMap<(u32, u32), Option<u64>>,
    /// Cycles skipped so far (`RC_PROFILE`).
    pub skipped: u64,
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
        let s = &self.spin;
        let same = s.at == pc
            && s.r == self.cpu.r
            && s.psw == self.cpu.psw
            && s.misc_reads == self.misc_reads
            // Nothing else ran in between: no interrupt, no sync.
            && s.syncs == self.syncs
            && s.exceptions == self.exceptions
            && s.last_load == self.last_load
            && s.stores == self.stores;
        let (pass, insns) = (
            self.cpu.cycles - s.cycles,
            self.instructions - s.instructions,
        );
        if same && pass > 0 && self.loop_body(pc, target).is_some_and(|n| insns <= n) {
            let now = self.cpu.cycles;
            // The last instruction of a skipped pass must end before the sync is due.
            if self.next_event > now + pass {
                let k = (self.next_event - now - 1) / pass;
                self.cpu.cycles += k * pass;
                self.instructions += k * insns;
                self.spin.skipped += k * pass;
            }
        }
        let s = &mut self.spin;
        s.at = pc;
        s.r = self.cpu.r;
        s.psw = self.cpu.psw;
        s.cycles = self.cpu.cycles;
        s.instructions = self.instructions;
        s.misc_reads = self.misc_reads;
        s.syncs = self.syncs;
        s.exceptions = self.exceptions;
        s.last_load = self.last_load;
        s.stores = self.stores;
    }

    /// The length in instructions of the body from `target` to the branch at `pc`, if it may be
    /// skipped (only code in ROM, which cannot change; remembered).
    fn loop_body(&mut self, pc: u32, target: u32) -> Option<u64> {
        if (pc >> 24) & 7 != 7 || (target >> 24) & 7 != 7 {
            return None;
        }
        if let Some(&p) = self.spin.pure.get(&(pc, target)) {
            return p;
        }
        let mut ok = None;
        let mut a = target;
        for n in 1..=MAX_BODY as u64 {
            let h0 = self.read16(a);
            let h1 = if is_long(h0) {
                self.read16(a.wrapping_add(2))
            } else {
                0
            };
            let i = decode(h0, h1);
            if !harmless(i.op) {
                break;
            }
            if a == pc {
                ok = Some(n);
                break;
            }
            // A branch inside the body must stay inside it.
            if i.op == Op::Bcond {
                let t = a.wrapping_add(i.imm as u32) & !1;
                if t < target || t > pc {
                    break;
                }
            }
            a = a.wrapping_add(i.len);
        }
        self.spin.pure.insert((pc, target), ok);
        ok
    }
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

    #[test]
    fn a_waiting_loop_is_skipped_exactly() {
        let (c1, skipped1, r1) = run(false);
        let (c2, skipped2, r2) = run(true);
        assert_eq!(skipped1, 0);
        assert!(skipped2 > c2 / 2, "{skipped2} of {c2} cycles skipped");
        assert_eq!((c1, r1), (c2, r2));
    }
}
