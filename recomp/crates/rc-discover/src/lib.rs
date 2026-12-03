// SPDX-License-Identifier: MIT
//! Code discovery (docs/PLAN.md, M2): the code map of a cartridge image.
//!
//! Code is keyed by its offset in the ROM image (the CPU sees the image mirrored over the
//! cartridge area; lifted code works in whichever mirror it runs). What the run traces executed is
//! code for certain and is walked first; then recursive descent from the reset vector, the traced
//! interrupt entries, the seeds and every call target follows branches, jumps and calls; indirect
//! jumps take the targets the traces saw. The map knows every instruction and every block start;
//! problems (overlapping code, illegal opcodes) are reported with where the path came from.

pub mod coverage;
pub mod trace;

use rc_v810::{decode, Flow, Insn, Op};
use std::collections::{BTreeMap, BTreeSet};
use trace::Trace;

/// The code map.
#[derive(Debug, Default, Clone)]
pub struct CodeMap {
    /// ROM offset mask (the image's size minus one).
    pub mask: u32,
    /// Every instruction found, by ROM offset.
    pub insns: BTreeMap<u32, Insn>,
    /// Function entries: the reset vector, interrupt entries, call targets, seeds.
    pub entries: BTreeSet<u32>,
    /// Block starts: entries, branch and jump targets, the instruction after a call or a branch.
    pub blocks: BTreeSet<u32>,
    /// Indirect jumps and the targets the traces saw (ROM offsets).
    pub jumps: BTreeMap<u32, BTreeSet<u32>>,
    pub problems: Vec<String>,
}

/// The ROM offset of a CPU address, if it is in the cartridge ROM area.
pub fn rom_offset(addr: u32, mask: u32) -> Option<u32> {
    ((addr >> 24) & 7 == 7).then_some(addr & mask)
}

/// Finds the code. `seeds` are CPU addresses the descent should start at as well.
pub fn discover(rom: &[u8], seeds: &[u32], trace: &Trace) -> CodeMap {
    let mask = (rom.len() - 1) as u32;
    let mut m = CodeMap {
        mask,
        ..CodeMap::default()
    };
    let half =
        |o: u32| u16::from_le_bytes([rom[o as usize], rom[(o + 1) as usize & mask as usize]]);
    for (site, target) in &trace.jumps {
        if let (Some(s), Some(t)) = (rom_offset(*site, mask), rom_offset(*target, mask)) {
            m.jumps.entry(s).or_default().insert(t);
        }
    }
    // Roots: executed code first, then the entries.
    let mut work: Vec<(u32, u32)> = Vec::new();
    let executed: BTreeSet<u32> = trace
        .executed
        .iter()
        .filter_map(|a| rom_offset(*a, mask))
        .collect();
    let mut entries: Vec<u32> = vec![0xffff_fff0];
    entries.extend(trace.entries.iter().copied());
    entries.extend(trace.calls.iter().copied());
    entries.extend(seeds.iter().copied());
    for e in entries.iter().filter_map(|a| rom_offset(*a, mask)) {
        m.entries.insert(e);
        m.blocks.insert(e);
    }
    for &o in executed.iter().rev() {
        work.push((o, o));
    }
    for &e in m.entries.iter().rev() {
        work.push((e, e));
    }
    // Recursive descent; a path stops at code already known, an illegal opcode or an overlap.
    while let Some((o, from)) = work.pop() {
        if m.insns.contains_key(&o) {
            continue;
        }
        let h0 = half(o);
        let h1 = half((o + 2) & mask);
        let i = decode(h0, h1);
        if i.op == Op::Illegal {
            m.problems.push(format!(
                "{o:06x}: illegal opcode {h0:04x} (path from {from:06x})"
            ));
            continue;
        }
        let before = m.insns.range(..o).next_back();
        let overlaps_before = before.is_some_and(|(&p, pi)| p + pi.len > o);
        let overlaps_after = i.len == 4 && m.insns.contains_key(&((o + 2) & mask));
        if overlaps_before || overlaps_after {
            m.problems.push(format!(
                "{o:06x}: overlaps other code (path from {from:06x})"
            ));
            continue;
        }
        m.insns.insert(o, i);
        let next = (o + i.len) & mask;
        let target = |t: u32| t & mask;
        match i.flow(o) {
            Flow::Next => work.push((next, from)),
            Flow::Branch(t) => {
                let t = target(t);
                m.blocks.insert(t);
                m.blocks.insert(next);
                work.push((next, from));
                work.push((t, o));
            }
            Flow::Jump(t) => {
                let t = target(t);
                m.blocks.insert(t);
                work.push((t, o));
            }
            Flow::Call(t) => {
                let t = target(t);
                m.entries.insert(t);
                m.blocks.insert(t);
                m.blocks.insert(next);
                work.push((next, from));
                work.push((t, o));
            }
            Flow::Indirect => {
                for &t in m.jumps.get(&o).into_iter().flatten() {
                    m.blocks.insert(t);
                    work.push((t, o));
                }
            }
            Flow::Stop => {
                // HALT and TRAP resume at the next instruction (after the interrupt or handler).
                if matches!(i.op, Op::Halt | Op::Trap) {
                    m.blocks.insert(next);
                    work.push((next, from));
                }
            }
        }
    }
    // Every traced address that starts a run of code nobody falls into is a block start too.
    for &o in &executed {
        if m.insns.contains_key(&o) {
            let prev = m.insns.range(..o).next_back();
            let falls_in = prev.is_some_and(|(&p, pi)| p + pi.len == o && pi.flow(p) == Flow::Next);
            if !falls_in {
                m.blocks.insert(o);
            }
        }
    }
    m.blocks.retain(|b| m.insns.contains_key(b));
    m.entries.retain(|b| m.insns.contains_key(b));
    m
}

impl CodeMap {
    /// The instructions of the block starting at `start`: up to a control transfer or the next
    /// block start.
    pub fn block(&self, start: u32) -> Vec<(u32, Insn)> {
        let mut out = Vec::new();
        let mut o = start;
        while let Some(&i) = self.insns.get(&o) {
            out.push((o, i));
            let next = (o + i.len) & self.mask;
            if i.flow(o) != Flow::Next
                || self.blocks.contains(&next)
                || !self.insns.contains_key(&next)
            {
                break;
            }
            o = next;
        }
        out
    }

    /// The report: sizes and problems.
    pub fn report(&self) -> String {
        let bytes: u32 = self.insns.values().map(|i| i.len).sum();
        let mut s = format!(
            "{} instructions ({} bytes), {} blocks, {} entries, {} indirect jump sites, {} problems\n",
            self.insns.len(),
            bytes,
            self.blocks.len(),
            self.entries.len(),
            self.jumps.len(),
            self.problems.len()
        );
        for p in self.problems.iter().take(50) {
            s.push_str(p);
            s.push('\n');
        }
        s
    }
}

/// Successors of a block inside its function.
pub fn successors(map: &CodeMap, block: &[(u32, Insn)]) -> Vec<u32> {
    let Some(&(o, i)) = block.last() else {
        return vec![];
    };
    let next = (o + i.len) & map.mask;
    match i.flow(o) {
        Flow::Next => vec![next],
        Flow::Branch(t) => vec![t & map.mask, next],
        Flow::Jump(t) => vec![t & map.mask],
        Flow::Call(_) => vec![next],
        Flow::Indirect => map
            .jumps
            .get(&o)
            .map(|t| t.iter().copied().collect())
            .unwrap_or_default(),
        Flow::Stop if matches!(i.op, Op::Halt | Op::Trap) => vec![next],
        Flow::Stop => vec![],
    }
}

/// The blocks grouped into functions, as every back end lays them out: entries first, in address
/// order, each taking the blocks it reaches (falling through, branching, jumping, through traced
/// jump tables, past calls) that no earlier function took and that are no other entry; blocks no
/// entry reaches become functions of their own. (entry, its blocks in address order).
pub fn functions(map: &CodeMap) -> Vec<(u32, Vec<u32>)> {
    use std::collections::VecDeque;
    let mut owner: BTreeMap<u32, u32> = BTreeMap::new();
    let mut functions: Vec<(u32, Vec<u32>)> = Vec::new();
    let roots: Vec<u32> = map
        .entries
        .iter()
        .copied()
        .chain(map.blocks.iter().copied())
        .collect();
    for root in roots {
        if owner.contains_key(&root) {
            continue;
        }
        let mut blocks = Vec::new();
        let mut queue = VecDeque::from([root]);
        while let Some(b) = queue.pop_front() {
            if owner.contains_key(&b) || !map.blocks.contains(&b) {
                continue;
            }
            if b != root && map.entries.contains(&b) {
                continue;
            }
            owner.insert(b, root);
            blocks.push(b);
            for s in successors(map, &map.block(b)) {
                queue.push_back(s);
            }
        }
        blocks.sort_unstable();
        functions.push((root, blocks));
    }
    functions
}

#[cfg(test)]
mod tests;
