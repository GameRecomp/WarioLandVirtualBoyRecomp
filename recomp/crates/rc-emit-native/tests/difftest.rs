// SPDX-License-Identifier: MIT
//! Native code against the interpreter, instruction by instruction: random instruction words
//! (decoded by the decoder both use), random registers, flags and WRAM; each instruction runs once
//! in the interpreter and once in native code, and the CPU state (registers, PSW, pc, cycles,
//! timing) and WRAM must be the same. The instruction after it and any branch target are function
//! entries of their own, so native code returns right after it.

use rc_discover::trace::Trace;
use rc_emit_native::{compile, Target};
use rc_runtime::Machine;
use rc_v810::{decode, is_long, Flow, Op};

/// A small deterministic generator (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
}

const ROM: usize = 0x1_0000;
/// `jmp [r31]` everywhere else: the discovery stops at it (no traced targets).
const FILL: u16 = 0x06 << 10 | 31;

/// The kinds native code does itself, and the memory instructions (WRAM itself, else the helper).
fn tested(op: Op) -> bool {
    use Op::*;
    matches!(
        op,
        Mov | MovImm
            | Movea
            | Movhi
            | Add
            | Sub
            | Cmp
            | AddImm
            | CmpImm
            | Addi
            | Or
            | And
            | Xor
            | Not
            | Ori
            | Andi
            | Xori
            | ShlImm
            | ShrImm
            | SarImm
            | Setf
            | Jr
            | Jal
            | Bcond
            | LdB
            | LdH
            | LdW
            | InB
            | InH
            | InW
            | StB
            | StH
            | StW
            | OutB
            | OutH
            | OutW
    )
}

#[test]
fn native_code_agrees_with_the_interpreter() {
    let Some(target) = Target::host() else {
        eprintln!("no native target here: skipped");
        return;
    };
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut done = 0;
    let mut by_kind = std::collections::BTreeMap::<String, u32>::new();
    while done < 3000 {
        let (h0, h1) = (rng.next() as u16, rng.next() as u16);
        let i = decode(h0, if is_long(h0) { h1 } else { 0 });
        if !tested(i.op) {
            continue;
        }
        // A branch to itself would run again and again (nothing else ends it here).
        let next = i.len;
        let target_off = match i.flow(0) {
            Flow::Branch(t) | Flow::Jump(t) | Flow::Call(t) => Some(t & (ROM as u32 - 1)),
            _ => None,
        };
        if target_off == Some(0) {
            continue;
        }
        // The ROM: the instruction at 0, the filler everywhere else, the reset jumping to 0.
        let mut rom = vec![0u8; ROM];
        for k in (0..ROM).step_by(2) {
            rom[k..k + 2].copy_from_slice(&FILL.to_le_bytes());
        }
        rom[0..2].copy_from_slice(&h0.to_le_bytes());
        if i.len == 4 {
            rom[2..4].copy_from_slice(&h1.to_le_bytes());
        }
        let d = -(0xfff0i32);
        rom[0xfff0..0xfff2].copy_from_slice(&(0xa800 | ((d >> 16) as u16 & 0x3ff)).to_le_bytes());
        rom[0xfff2..0xfff4].copy_from_slice(&(d as u16).to_le_bytes());
        let mut seeds = vec![0x0700_0000, 0x0700_0000 + next];
        if let Some(t) = target_off {
            seeds.push(0x0700_0000 | t);
        }
        let map = rc_discover::discover(&rom, &seeds, &Trace::default());
        let blob = compile(&rom, &map, target).expect("compiles");

        // The same random state in both machines.
        let mut a = Machine::new(rom.clone());
        for r in a.cpu.r.iter_mut().skip(1) {
            *r = rng.next();
        }
        // Memory instructions: half the time at WRAM, near the end too (words cross no edge).
        if matches!(
            i.op,
            Op::LdB
                | Op::LdH
                | Op::LdW
                | Op::InB
                | Op::InH
                | Op::InW
                | Op::StB
                | Op::StH
                | Op::StW
                | Op::OutB
                | Op::OutH
                | Op::OutW
        ) && rng.next() & 1 == 0
            && i.reg1 != 0
        {
            a.cpu.r[usize::from(i.reg1)] =
                (0x0500_0000 | (rng.next() & 0xffff)).wrapping_sub(i.imm as u32);
        }
        a.cpu.psw = rng.next() & 0xf; // the flags, interrupts allowed
        a.cpu.timing = if rng.next() & 1 == 0 {
            1
        } else {
            (rng.next() % 4) << 8
        };
        for w in a.wram.iter_mut() {
            *w = rng.next() as u8;
        }
        a.cpu.pc = 0x0700_0000;
        a.next_event = u64::MAX;
        a.skip_idle = false;
        let mut b = Machine::new(rom);
        b.cpu = a.cpu.clone();
        b.wram.copy_from_slice(&a.wram);
        b.next_event = u64::MAX;
        b.skip_idle = false;
        b.set_native(&blob).expect("loads");

        a.step();
        let f = b
            .lifted
            .as_ref()
            .and_then(|l| l.lookup(b.cpu.pc))
            .expect("the block is native code");
        f.run(&mut b);

        let mut ca = a.cpu.clone();
        let mut cb = b.cpu.clone();
        // `deadline` is native code's working copy of the next event, nothing of the machine's.
        ca.deadline = 0;
        cb.deadline = 0;
        assert_eq!(
            ca, cb,
            "{:?} ({h0:04x} {h1:04x}): interpreter {:x?}, native {:x?}",
            i, a.cpu, b.cpu
        );
        assert!(a.wram == b.wram, "{i:?} ({h0:04x} {h1:04x}): WRAM differs");
        *by_kind.entry(format!("{:?}", i.op)).or_default() += 1;
        done += 1;
    }
    eprintln!("{done} instructions: {by_kind:?}");
}
