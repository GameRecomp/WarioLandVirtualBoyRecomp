// SPDX-License-Identifier: MIT
//! Rewind (the setting `rewind`, docs/ARCHITECTURE.md "Rewind"): the machine's state before every
//! frame, kept for as far back as [`BUDGET`] holds, to go back to frame by frame. As
//! WarioLand3Recomp's, simpler: [`Machine::run_frame`] returns with nothing of the guest on the
//! host's stack, so a state is taken and put back between frames.
//!
//! A state is [`Machine::state`] (the CPU, the VIP's registers, the VSU, the timer, the pad with
//! the buttons of the frame run from it) and [`Machine::memory`] (VRAM but the frame buffers, WRAM,
//! the cartridge RAM: 352 KiB). The newest state's memory is kept whole; each older one's only as
//! its difference to the next newer one (the bytes XOR, runs of equal bytes left out), which a
//! frame keeps small.
//!
//! Going back runs the frame before the one shown again, so every frame shown while rewinding is
//! the game's own (its layers, colours and objects as the VIP drew them). The VIP draws a frame's
//! picture at the start of the frame before it is shown, so going back puts the state two frames
//! back and runs two frames: the first draws the picture, the second shows it.

use crate::machine::{Machine, MachineState};
use std::collections::VecDeque;

/// The bytes the states may take.
pub const BUDGET: usize = 32 << 20;

/// A state with its memory as a difference.
struct Saved {
    machine: MachineState,
    /// This state's memory XOR the next newer one's, encoded ([`encode`]); empty for the newest.
    diff: Vec<u8>,
}

/// What a state takes besides its difference.
const STATE_BYTES: usize = std::mem::size_of::<Saved>() + 1024;

/// The states, oldest first.
#[derive(Default)]
pub struct History {
    states: VecDeque<Saved>,
    /// The newest state's memory.
    memory: Vec<u8>,
    /// The machine's memory now, and an older state's (reused).
    now: Vec<u8>,
    older: Vec<u8>,
    /// The bytes the states take but the newest's memory.
    bytes: usize,
}

impl History {
    /// The states kept.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// The bytes the states take.
    pub fn bytes(&self) -> usize {
        self.bytes + self.memory.len()
    }

    /// Keeps the machine's state as it is now, before a frame runs with its buttons set (the
    /// oldest go beyond [`BUDGET`]).
    pub fn push(&mut self, m: &Machine) {
        m.memory(&mut self.now);
        if let Some(newest) = self.states.back_mut() {
            newest.diff = encode(&self.memory, &self.now);
            self.bytes += newest.diff.len();
            std::mem::swap(&mut self.memory, &mut self.now);
        } else {
            self.memory = self.now.clone();
        }
        self.states.push_back(Saved {
            machine: m.state(),
            diff: Vec::new(),
        });
        self.bytes += STATE_BYTES;
        while self.bytes() > BUDGET && self.states.len() > 3 {
            if let Some(old) = self.states.pop_front() {
                self.bytes -= STATE_BYTES + old.diff.len();
            }
        }
    }

    /// One frame back: the newest state is dropped, and the frame before it runs again (from the
    /// state before that, two frames: [`History`]), so the machine shows that frame and stands
    /// where the dropped state was. The first of the two frames' sound, notes and interrupt peeks
    /// are dropped; the second's are the caller's to drop. False at the oldest states: nothing
    /// ran.
    pub fn back(&mut self, m: &mut Machine) -> bool {
        let n = self.states.len();
        if n < 3 {
            return false;
        }
        if self.states.pop_back().is_some() {
            self.bytes -= STATE_BYTES;
        }
        let newest = &mut self.states[n - 2];
        apply(&newest.diff, &mut self.memory);
        self.bytes -= newest.diff.len();
        newest.diff = Vec::new();
        let keys = newest.machine.keys();
        let before = &self.states[n - 3];
        self.older.clear();
        self.older.extend_from_slice(&self.memory);
        apply(&before.diff, &mut self.older);
        m.set_state(&before.machine, &self.older);
        m.run_frame();
        let mut discard = Vec::new();
        m.take_audio(&mut discard);
        m.vsu.take_music();
        if let Some(p) = &mut m.irq_peek {
            p.seen.clear();
        }
        // The buttons of the frame shown, as they were held then.
        m.set_keys(keys);
        m.run_frame();
        true
    }
}

/// `a` XOR `b` (the same length) as runs: the count of equal bytes skipped, the count of bytes
/// that follow, those bytes XOR; counts as LEB128.
fn encode(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let n = a.len().min(b.len());
    let mut i = 0;
    while i < n {
        let start = i;
        // Equal bytes, eight at a time where they can be.
        while i + 8 <= n && a[i..i + 8] == b[i..i + 8] {
            i += 8;
        }
        while i < n && a[i] == b[i] {
            i += 1;
        }
        if i == n {
            break;
        }
        let skip = i - start;
        // The bytes that differ, up to a run of 8 equal ones (shorter runs are cheaper inside).
        let from = i;
        let mut end = i;
        while i < n {
            if a[i] != b[i] {
                i += 1;
                end = i;
            } else if i - end >= 8 {
                break;
            } else {
                i += 1;
            }
        }
        i = end;
        leb(&mut out, skip);
        leb(&mut out, end - from);
        out.extend(a[from..end].iter().zip(&b[from..end]).map(|(x, y)| x ^ y));
    }
    out
}

/// XORs a difference [`encode`] made into `ram`: one of the two it was made of becomes the other.
fn apply(diff: &[u8], ram: &mut [u8]) {
    let mut at = 0;
    let mut i = 0;
    while i < diff.len() {
        let skip = read_leb(diff, &mut i);
        let len = read_leb(diff, &mut i);
        at += skip;
        for (r, d) in ram[at..at + len].iter_mut().zip(&diff[i..i + len]) {
            *r ^= d;
        }
        at += len;
        i += len;
    }
}

fn leb(out: &mut Vec<u8>, mut v: usize) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn read_leb(b: &[u8], i: &mut usize) -> usize {
    let mut v = 0;
    let mut shift = 0;
    while let Some(&x) = b.get(*i) {
        *i += 1;
        v |= usize::from(x & 0x7f) << shift;
        shift += 7;
        if x & 0x80 == 0 {
            break;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_difference_turns_either_into_the_other() {
        let a: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut b = a.clone();
        for i in [0, 1, 3, 200, 201, 209, 4000, 4999] {
            b[i] ^= 0x5a;
        }
        b[300..700].fill(9);
        let d = encode(&a, &b);
        assert!(d.len() < 450, "{}", d.len());
        let mut x = a.clone();
        apply(&d, &mut x);
        assert_eq!(x, b);
        apply(&d, &mut x);
        assert_eq!(x, a);
        assert!(encode(&a, &a).is_empty());
    }

    /// A cartridge whose code counts in WRAM and draws nothing: a loop that adds 1 to a word.
    fn counting_machine() -> Machine {
        let mut rom = vec![0u8; 0x1_0000];
        // At the reset vector (0xFFFFFFF0): jr to 0x07000000 (offset 0 of the image).
        let reset = 0xfff0;
        let jr = |from: u32, to: u32| {
            let d = to.wrapping_sub(from) & 0x03ff_ffff;
            let h0 = (0b101010u32 << 10 | d >> 16) as u16;
            let h1 = d as u16;
            [h0.to_le_bytes(), h1.to_le_bytes()].concat()
        };
        rom[reset..reset + 4].copy_from_slice(&jr(0xffff_fff0, 0xffff_0000));
        // movhi 0x0500, r0, r6; ld.w 0[r6], r7; add 1, r7; st.w r7, 0[r6]; jr -10
        let code: [u16; 9] = [
            0xbcc0, 0x0500, // movhi 0x500, r0, r6
            0xcce6, 0x0000, // ld.w 0[r6], r7
            0x44e1, // add 1, r7
            0xdce6, 0x0000, // st.w r7, 0[r6]
            0xabff, 0xfff6, // jr -10
        ];
        for (i, h) in code.iter().enumerate() {
            rom[i * 2..i * 2 + 2].copy_from_slice(&h.to_le_bytes());
        }
        Machine::new(rom)
    }

    fn counter(m: &Machine) -> u32 {
        u32::from_le_bytes(m.wram[..4].try_into().unwrap())
    }

    #[test]
    fn going_back_runs_the_frame_before_again_and_stays_at_the_oldest() {
        let mut m = counting_machine();
        let mut h = History::default();
        assert!(!h.back(&mut m));
        // The counter at the end of each frame.
        let mut ends = Vec::new();
        for _ in 0..6 {
            h.push(&m);
            m.run_frame();
            ends.push((counter(&m), m.cpu.cycles));
        }
        assert!(ends[0].0 > 0, "the loop runs");
        // Back from the frame shown last (5): 4, 3, 2, 1; then no more.
        for shown in (1..5).rev() {
            assert!(h.back(&mut m));
            assert_eq!((counter(&m), m.cpu.cycles), ends[shown], "frame {shown}");
        }
        assert_eq!(h.len(), 2);
        assert!(!h.back(&mut m));
        // On from there: as the first time.
        h.push(&m);
        m.run_frame();
        assert_eq!((counter(&m), m.cpu.cycles), ends[2]);
    }
}
