// SPDX-License-Identifier: MIT
//! Small programs of our own, assembled by hand into a ROM image, run on the interpreter.

use crate::Machine;
use rc_abi::psw;

/// Encoders for the formats (docs/RESEARCH.md, "The CPU").
fn f1(op: u16, r2: u16, r1: u16) -> Vec<u16> {
    vec![op << 10 | r2 << 5 | r1]
}
fn f5(op: u16, r2: u16, r1: u16, imm: u16) -> Vec<u16> {
    vec![op << 10 | r2 << 5 | r1, imm]
}
fn br(cond: u16, disp: i16) -> Vec<u16> {
    vec![0b100 << 13 | cond << 9 | (disp as u16 & 0x1ff)]
}
fn halt() -> Vec<u16> {
    f1(0x1a, 0, 0)
}

/// A 64 KiB ROM: the program at its start, the reset vector jumping there, a VIP-free run.
fn machine(prog: &[Vec<u16>]) -> Machine {
    let mut rom = vec![0u8; 0x1_0000];
    let mut o = 0;
    for h in prog.iter().flatten() {
        rom[o..o + 2].copy_from_slice(&h.to_le_bytes());
        o += 2;
    }
    // Reset vector: movhi 0x0700, r0, r1; jmp [r1]
    let reset: Vec<u16> = [f5(0x2f, 1, 0, 0x0700), f1(0x06, 0, 1)].concat();
    for (k, h) in reset.iter().enumerate() {
        rom[0xfff0 + k * 2..0xfff2 + k * 2].copy_from_slice(&h.to_le_bytes());
    }
    Machine::new(rom)
}

fn run(m: &mut Machine, steps: usize) {
    for _ in 0..steps {
        if m.halted {
            break;
        }
        m.step();
    }
}

#[test]
fn arithmetic_loop_and_memory() {
    // r2 = 10; r3 = 0; loop: r3 += r2; r2 -= 1; bne loop; store r3 to WRAM; load it back; halt
    let prog = [
        f1(0x10, 2, 10),        // mov 10, r2
        f1(0x10, 3, 0),         // mov 0, r3
        f1(0x01, 3, 2),         // add r2, r3
        f1(0x11, 2, 0x1f),      // add -1, r2
        br(10, -4),             // bne -4
        f5(0x2f, 4, 0, 0x0500), // movhi 0x0500, r0, r4
        f5(0x37, 3, 4, 0x0010), // st.w r3, 16[r4]
        f5(0x30, 5, 4, 0x0010), // ld.b 16[r4], r5
        f5(0x2c, 6, 0, 0x8000), // ori 0x8000, r0, r6
        f5(0x35, 6, 4, 0x0020), // st.h r6, 32[r4]
        f5(0x31, 7, 4, 0x0020), // ld.h 32[r4], r7 (sign-extended)
        f5(0x39, 8, 4, 0x0020), // in.h 32[r4], r8 (zero-extended)
        halt(),
    ];
    let mut m = machine(&prog);
    run(&mut m, 200);
    assert!(m.halted);
    assert_eq!(m.cpu.r[3], 55);
    assert_eq!(m.cpu.r[5], 55);
    assert_eq!(m.cpu.r[7], 0xffff_8000);
    assert_eq!(m.cpu.r[8], 0x8000);
    assert_eq!(&m.wram[16..20], &55u32.to_le_bytes());
}

#[test]
fn calls_division_and_exceptions() {
    let prog = [
        f1(0x10, 2, 7),      // mov 7, r2
        f1(0x10, 3, 0x1e),   // mov -2, r3
        f1(0x09, 2, 3),      // div r3, r2  → r2 = -3, r30 = 1
        vec![0x2b << 10, 6], // jal +6 → skips the halt below
        halt(),
        f1(0x10, 9, 0), // mov 0, r9 (pad)
        f1(0x0b, 2, 0), // divu r0, r2 → zero division exception
    ];
    let mut m = machine(&prog);
    m.cpu.psw = 0; // as boot code does: out of the reset state (NP would make it fatal)
    run(&mut m, 8);
    assert_eq!(m.cpu.r[2], (-3i32) as u32);
    assert_eq!(m.cpu.r[30], 1);
    assert_eq!(m.cpu.r[31], 0x0700_0000 + 6 + 4);
    assert_eq!(m.cpu.pc, 0xffff_ff80);
    assert_eq!(m.cpu.ecr & 0xffff, 0xff80);
    assert_eq!(m.cpu.eipc, 0x0700_0000 + 14);
    assert_ne!(m.cpu.psw & psw::EP, 0);
}

#[test]
fn floats_and_bit_strings() {
    let mut m = machine(&[halt()]);
    m.cpu.psw = 0;
    // 1.5 + 2.25 through the FPU's path.
    let prog = [
        vec![0x3e << 10 | 2 << 5 | 3, 0x04 << 10], // addf.s r3, r2
        vec![0x3e << 10 | 4 << 5 | 2, 0x03 << 10], // cvt.sw r2, r4 (3.75 → 4)
        vec![0x3e << 10 | 5 << 5 | 2, 0x0b << 10], // trnc.sw r2, r5 (→ 3)
        // movbsu: 40 bits from WRAM+0 bit 4 to WRAM+16 bit 0
        f1(0x1f, 0, 11),
        halt(),
    ];
    let mut m2 = machine(&prog);
    m2.cpu.psw = 0;
    m2.cpu.pc = 0x0700_0000;
    m2.cpu.r[2] = 1.5f32.to_bits();
    m2.cpu.r[3] = 2.25f32.to_bits();
    m2.wram[0..8].copy_from_slice(&0x0123_4567_89ab_cdefu64.to_le_bytes());
    m2.cpu.r[30] = 0x0500_0000;
    m2.cpu.r[27] = 4;
    m2.cpu.r[29] = 0x0500_0010;
    m2.cpu.r[26] = 0;
    m2.cpu.r[28] = 40;
    run(&mut m2, 20);
    assert_eq!(f32::from_bits(m2.cpu.r[2]), 3.75);
    assert_eq!(m2.cpu.r[4], 4);
    assert_eq!(m2.cpu.r[5], 3);
    assert_ne!(m2.cpu.psw & psw::FPR, 0);
    let got = u64::from_le_bytes(m2.wram[16..24].try_into().unwrap()) & 0xff_ffff_ffff;
    assert_eq!(got, (0x0123_4567_89ab_cdefu64 >> 4) & 0xff_ffff_ffff);
    assert_eq!(m2.cpu.r[28], 0);
    let _ = m;
}

#[test]
fn interrupts_wake_halt() {
    // Timer: reload 1, 20 µs ticks, interrupt on; halt until it fires.
    let prog = [
        f5(0x2f, 1, 0, 0x0200), // movhi 0x0200, r0, r1
        f1(0x10, 2, 1),         // mov 1, r2
        f5(0x3c, 2, 1, 0x0018), // out.b r2, 0x18[r1] (TLR)
        f1(0x10, 2, 0),         // mov 0, r2
        f5(0x3c, 2, 1, 0x001c), // out.b r2, 0x1c[r1] (THR)
        f5(0x2c, 2, 0, 0x0019), // ori 0x19, r0, r2: T-Enb | Tim-Z-Int | 20 µs
        f5(0x3c, 2, 1, 0x0020), // out.b r2, 0x20[r1] (TCR)
        f1(0x16, 0, 0),         // cli
        halt(),
    ];
    let mut m = machine(&prog);
    m.cpu.psw = 0;
    m.cpu.pc = 0x0700_0000;
    for _ in 0..100 {
        if m.cpu.pc == 0xffff_fe10 {
            break;
        }
        if m.halted {
            m.cpu.cycles = m.cpu.cycles.max(m.next_event);
            m.sync();
        } else {
            m.step();
            if m.cpu.cycles >= m.next_event {
                m.sync();
            }
        }
        m.interrupts();
    }
    assert_eq!(m.cpu.pc, 0xffff_fe10, "the timer interrupt");
    assert_eq!(m.cpu.ecr & 0xffff, 0xfe10);
    assert_eq!((m.cpu.psw & psw::I_MASK) >> psw::I_SHIFT, 2);
    assert!(!m.halted);
}

#[test]
fn changed_instructions_and_the_lifted_code_bypassed() {
    let prog = [
        f1(0x10, 2, 5),      // mov 5, r2 (0x0700_0000)
        f5(0x28, 3, 0, 100), // movea 100, r0, r3 (0x0700_0002)
        halt(),
    ];
    let mut m = machine(&prog);
    assert_eq!(m.instruction(0x0700_0000).imm, 5);
    assert_eq!(m.instruction(0x0700_0002).imm, 100);
    use crate::Patch;
    m.set_patches(&[
        (0x0700_0000, Patch::Immediate(9)),
        (0x0700_0002, Patch::Immediate(300)),
    ]);
    run(&mut m, 20);
    assert_eq!((m.cpu.r[2], m.cpu.r[3]), (9, 300));
    // A register added to just before an instruction: 7 to r2 (5 by then) before the movea.
    let mut m = machine(&prog);
    m.set_patches(&[(0x0700_0002, Patch::AddToRegister(2, 7))]);
    run(&mut m, 20);
    assert_eq!((m.cpu.r[2], m.cpu.r[3]), (12, 100));
    // As the ROM has them again.
    let mut m = machine(&prog);
    m.set_patches(&[]);
    run(&mut m, 20);
    assert_eq!((m.cpu.r[2], m.cpu.r[3]), (5, 100));

    // A function owning blocks at 0x0700_0000 and 0x0700_0010, another at 0x0700_0100: replacing
    // an immediate inside the first takes all its blocks out of the table, and only them.
    fn a(m: &mut Machine) {
        m.cpu.r[1] = 1;
    }
    fn b(m: &mut Machine) {
        m.cpu.r[1] = 2;
    }
    let mut l = crate::lifted::Lifted::new(0x1_0000, &[(0, a), (0x10, a), (0x100, b)]);
    l.bypass(&[0x0700_0014]);
    assert!(l.lookup(0x0700_0000).is_none() && l.lookup(0x0700_0010).is_none());
    assert!(l.lookup(0x0700_0100).is_some());
    assert!(l.bypasses(1));
    l.bypass(&[]);
    assert!(l.lookup(0x0700_0000).is_some() && l.lookup(0x0700_0010).is_some());
}
