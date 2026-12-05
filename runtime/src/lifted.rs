// SPDX-License-Identifier: MIT
//! The dispatcher for lifted code (docs/ARCHITECTURE.md, "Runtime model").
//!
//! A lifted function runs blocks of the game's code from wherever the CPU's `pc` is a block start
//! it owns, until an instruction needs the runtime ([`Machine::need_service`]: the hardware is due,
//! an interrupt may be acceptable, the CPU halted) or control leaves its blocks. It then returns
//! here with `pc` set, and the runtime does exactly what it does after an interpreted instruction.
//! Addresses no lifted function owns (code in RAM, the middle of a block after an interrupt, code
//! the discovery missed) run on the interpreter.

use crate::Machine;
use std::collections::BTreeSet;

/// A lifted function.
pub type LiftedFn = fn(&mut Machine);

/// Code the dispatcher can enter: lifted Rust, or a function of a native code blob.
#[derive(Clone, Copy)]
pub enum Code {
    Rust(LiftedFn),
    Native(crate::native::NativeFn),
}

impl Code {
    /// Runs it from the CPU's `pc`.
    #[inline]
    pub fn run(self, m: &mut Machine) {
        match self {
            Code::Rust(f) => f(m),
            Code::Native(f) => crate::native::call(f, m),
        }
    }
}

/// Block starts by ROM halfword, to the function that owns them.
pub struct Lifted {
    mask: u32,
    /// Per ROM halfword: index + 1 into `fns`, or 0.
    table: Vec<u32>,
    fns: Vec<Code>,
    /// What keeps native code mapped (dropped with the table).
    #[allow(dead_code)]
    keep: Option<Box<dyn std::any::Any>>,
    /// `RC_TRACE=misses`: ROM addresses the interpreter ran in lifted mode.
    pub misses: Option<BTreeSet<u32>>,
    pub miss_count: u64,
    /// Table entries taken out ([`Lifted::bypass`]): index and what it held, and for how many
    /// changed instructions.
    bypassed: Vec<(usize, u32)>,
    bypass_count: usize,
}

impl Lifted {
    /// The table for a ROM of `rom_len` bytes from (ROM offset, function) pairs.
    pub fn new(rom_len: usize, entries: &[(u32, LiftedFn)]) -> Lifted {
        let codes: Vec<(u32, Code)> = entries.iter().map(|&(o, f)| (o, Code::Rust(f))).collect();
        Lifted::with_code(rom_len, &codes, None)
    }

    /// The table for (ROM offset, code) pairs; `keep` holds what the code needs alive.
    pub fn with_code(
        rom_len: usize,
        entries: &[(u32, Code)],
        keep: Option<Box<dyn std::any::Any>>,
    ) -> Lifted {
        let mask = (rom_len - 1) as u32;
        let mut table = vec![0u32; rom_len / 2];
        let mut fns: Vec<Code> = Vec::new();
        let mut index = std::collections::HashMap::<usize, u32>::new();
        for &(offset, f) in entries {
            let addr = match f {
                Code::Rust(g) => g as usize,
                Code::Native(g) => g as usize,
            };
            let k = *index.entry(addr).or_insert_with(|| {
                fns.push(f);
                fns.len() as u32
            });
            table[((offset & mask) >> 1) as usize] = k;
        }
        Lifted {
            mask,
            table,
            fns,
            misses: None,
            miss_count: 0,
            keep,
            bypassed: Vec::new(),
            bypass_count: 0,
        }
    }

    /// Takes the functions holding the instructions at `pcs` out of the table (their blocks then
    /// run on the interpreter), after putting back what an earlier call took out. A function is
    /// the one owning the nearest block start at or before the instruction; all its blocks go,
    /// since a function runs its own blocks without the dispatcher.
    pub fn bypass(&mut self, pcs: &[u32]) {
        for (i, k) in self.bypassed.drain(..) {
            self.table[i] = k;
        }
        self.bypass_count = pcs.len();
        let mut owners = BTreeSet::new();
        for &pc in pcs {
            let mut i = ((pc & self.mask) >> 1) as usize;
            // Blocks are short: a few hundred halfwords back at most.
            for _ in 0..4096 {
                if self.table[i] != 0 {
                    owners.insert(self.table[i]);
                    break;
                }
                let Some(j) = i.checked_sub(1) else { break };
                i = j;
            }
        }
        for (i, k) in self.table.iter_mut().enumerate() {
            if *k != 0 && owners.contains(k) {
                self.bypassed.push((i, *k));
                *k = 0;
            }
        }
    }

    /// Whether the table was last made without the functions of `count` changed instructions.
    pub fn bypasses(&self, count: usize) -> bool {
        self.bypass_count == count
    }

    /// The function owning the block that starts at `pc`, if any.
    #[inline]
    pub fn lookup(&self, pc: u32) -> Option<Code> {
        if (pc >> 24) & 7 != 7 {
            return None;
        }
        match self.table[((pc & self.mask) >> 1) as usize] {
            0 => None,
            k => Some(self.fns[k as usize - 1]),
        }
    }

    pub fn functions(&self) -> usize {
        self.fns.len()
    }

    /// Block starts in the table.
    pub fn blocks(&self) -> usize {
        self.table.iter().filter(|&&k| k != 0).count()
    }
}

impl Machine {
    /// Whether lifted code must return to the runtime after the instruction it just ran.
    #[inline(always)]
    pub fn need_service(&self) -> bool {
        self.cpu.cycles >= self.next_event || self.irq_check || self.halted
    }

    /// What the runtime does after an instruction, done by the lifted code itself: catch the
    /// hardware up when due, take an acceptable interrupt. True when control must leave the lifted
    /// code (an interrupt was taken, the frame is done, the CPU halted or stopped); false when it
    /// goes on with its next instruction, exactly as after a return to the dispatcher.
    #[cold]
    #[inline(never)]
    pub fn service(&mut self) -> bool {
        if self.halted || self.fatal {
            return true;
        }
        let pc = self.cpu.pc;
        if self.cpu.cycles >= self.next_event {
            self.sync();
        }
        if self.irq_check {
            self.irq_check = false;
            self.interrupts();
        }
        self.vip.frame_done || self.halted || self.fatal || self.cpu.pc != pc
    }

    /// Runs lifted code where there is some (see [`Machine::run_frame`]).
    pub fn set_lifted(&mut self, entries: &[(u32, LiftedFn)]) {
        self.lifted = Some(Box::new(Lifted::new(self.rom.len(), entries)));
    }
}
