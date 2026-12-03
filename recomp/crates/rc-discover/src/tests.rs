// SPDX-License-Identifier: MIT
//! Discovery on small images of our own.

use super::*;

/// A 64 KiB image: code at `at` (halfwords), the reset vector jumping to 0x07000000 + 0.
fn image(code: &[(u32, &[u16])]) -> Vec<u8> {
    let mut rom = vec![0xffu8; 0x1_0000];
    for (at, hs) in code {
        for (k, h) in hs.iter().enumerate() {
            let o = *at as usize + k * 2;
            rom[o..o + 2].copy_from_slice(&h.to_le_bytes());
        }
    }
    rom
}

// Binary literals grouped by field (opcode, condition, displacement).
#[allow(clippy::unusual_byte_groupings)]
#[test]
fn follows_branches_calls_and_traced_jumps() {
    let jr = |d: i32| [0x2a << 10 | ((d >> 16) as u16 & 0x3ff), d as u16];
    let jal = |d: i32| [0x2b << 10 | ((d >> 16) as u16 & 0x3ff), d as u16];
    let rom = image(&[
        (0xfff0, &jr(-0xfff0)),                   // reset: jr 0
        (0x0000, &[0x4041]),                      // mov 1, r2
        (0x0002, &jal(0x0e)),                     // jal 0x10
        (0x0006, &[0b100_1010_0_0000_0100]),      // bnz +4 → 0x0a
        (0x0008, &[0x1a << 10]),                  // halt
        (0x000a, &[0x06 << 10 | 7]),              // jmp [r7]
        (0x0010, &[0x06 << 10 | 31]),             // jmp [r31] (return)
        (0x0020, &[0x1a << 10, 0x06 << 10 | 31]), // halt; jmp [r31] (a jump table target)
    ]);
    let mut t = Trace::default();
    t.jumps.insert((0xfff0_000a, 0xfff0_0020));
    let m = discover(&rom, &[], &t);
    assert!(m.problems.is_empty(), "{:?}", m.problems);
    for o in [
        0x0000, 0x0002, 0x0006, 0x0008, 0x000a, 0x0010, 0x0020, 0xfff0,
    ] {
        assert!(m.insns.contains_key(&o), "{o:04x}");
    }
    assert!(m.entries.contains(&0x0010) && m.entries.contains(&0xfff0));
    for b in [0x0006, 0x0008, 0x000a, 0x0020] {
        assert!(m.blocks.contains(&b), "block {b:04x}");
    }
    assert_eq!(m.block(0x0000).len(), 2);
}
