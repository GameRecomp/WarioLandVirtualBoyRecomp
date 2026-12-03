// SPDX-License-Identifier: MIT
//! `codemap.json` and the coverage per region (docs/PLAN.md, M2): how much of each part of the
//! image is code the discovery found, how much of that the traces saw run, how much is fill
//! (runs of `0xFF` or `0x00`), and how much is something else: data, or code nobody found yet.
//! Only addresses and counts: nothing of the image's content is written.

use crate::CodeMap;
use std::collections::BTreeSet;
use std::fmt::Write;

/// The image is reported in regions of this size.
pub const REGION: usize = 0x1_0000;
/// A run of one fill byte at least this long counts as fill.
pub const FILL_RUN: usize = 16;

/// One region's counts, in bytes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub start: u32,
    pub size: u32,
    /// Instructions the discovery found.
    pub code: u32,
    /// Of `code`, instructions the traces saw run.
    pub executed: u32,
    /// Runs of `0xFF` or `0x00` of at least [`FILL_RUN`] bytes outside code.
    pub fill: u32,
    /// Neither: data, or code not found.
    pub other: u32,
}

/// Which bytes are code, and which of those were executed.
fn code_bytes(map: &CodeMap, len: usize, executed: &BTreeSet<u32>) -> (Vec<bool>, Vec<bool>) {
    let mut code = vec![false; len];
    let mut ran = vec![false; len];
    for (&o, i) in &map.insns {
        let hit = executed.contains(&o);
        for k in 0..i.len {
            let b = ((o + k) & map.mask) as usize;
            code[b] = true;
            ran[b] |= hit;
        }
    }
    (code, ran)
}

/// The image's regions; `executed`: the ROM offsets the traces ran (empty without traces).
pub fn regions(map: &CodeMap, rom: &[u8], executed: &BTreeSet<u32>) -> Vec<Region> {
    let (code, ran) = code_bytes(map, rom.len(), executed);
    // Fill: runs of one byte value (0xFF or 0x00) outside code.
    let mut fill = vec![false; rom.len()];
    let mut i = 0;
    while i < rom.len() {
        let v = rom[i];
        let mut j = i;
        while j < rom.len() && rom[j] == v && !code[j] {
            j += 1;
        }
        if j == i {
            i += 1;
            continue;
        }
        if (v == 0xff || v == 0x00) && j - i >= FILL_RUN {
            fill[i..j].iter_mut().for_each(|f| *f = true);
        }
        i = j;
    }
    rom.chunks(REGION)
        .enumerate()
        .map(|(n, chunk)| {
            let r = n * REGION..n * REGION + chunk.len();
            let count = |v: &[bool]| v[r.clone()].iter().filter(|&&b| b).count() as u32;
            let (c, f) = (count(&code), count(&fill));
            Region {
                start: r.start as u32,
                size: chunk.len() as u32,
                code: c,
                executed: count(&ran),
                fill: f,
                other: chunk.len() as u32 - c - f,
            }
        })
        .collect()
}

/// Runs of consecutive instructions: (first offset, end offset).
pub fn runs(map: &CodeMap) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (&o, i) in &map.insns {
        match out.last_mut() {
            Some(last) if last.1 == o => last.1 = o + i.len,
            _ => out.push((o, o + i.len)),
        }
    }
    out
}

fn list(s: &mut String, items: impl Iterator<Item = String>) {
    s.push('[');
    for (k, x) in items.enumerate() {
        if k > 0 {
            s.push_str(", ");
        }
        s.push_str(&x);
    }
    s.push(']');
}

fn hex(o: u32) -> String {
    format!("\"0x{o:06x}\"")
}

/// `codemap.json`: the regions, the code runs, the entries, the block starts, the indirect jumps
/// with their targets and the problems; offsets in the image, as hex strings.
pub fn json(map: &CodeMap, rom: &[u8], executed: &BTreeSet<u32>) -> String {
    let regions = regions(map, rom, executed);
    let total = |f: fn(&Region) -> u32| regions.iter().map(f).sum::<u32>();
    let mut s = String::from("{\n");
    let _ = writeln!(s, "  \"rom_size\": {},", rom.len());
    let _ = writeln!(
        s,
        "  \"totals\": {{\"code\": {}, \"executed\": {}, \"fill\": {}, \"other\": {}}},",
        total(|r| r.code),
        total(|r| r.executed),
        total(|r| r.fill),
        total(|r| r.other)
    );
    s.push_str("  \"regions\": [\n");
    for (k, r) in regions.iter().enumerate() {
        let _ = write!(
            s,
            "    {{\"start\": {}, \"size\": {}, \"code\": {}, \"executed\": {}, \"fill\": {}, \"other\": {}}}",
            hex(r.start),
            r.size,
            r.code,
            r.executed,
            r.fill,
            r.other
        );
        s.push_str(if k + 1 < regions.len() { ",\n" } else { "\n" });
    }
    s.push_str("  ],\n  \"code\": ");
    list(
        &mut s,
        runs(map)
            .into_iter()
            .map(|(a, b)| format!("[{}, {}]", hex(a), hex(b))),
    );
    s.push_str(",\n  \"entries\": ");
    list(&mut s, map.entries.iter().map(|&o| hex(o)));
    s.push_str(",\n  \"blocks\": ");
    list(&mut s, map.blocks.iter().map(|&o| hex(o)));
    s.push_str(",\n  \"jumps\": {");
    for (k, (site, targets)) in map.jumps.iter().enumerate() {
        s.push_str(if k > 0 { ", " } else { "" });
        let _ = write!(s, "{}: ", hex(*site));
        list(&mut s, targets.iter().map(|&t| hex(t)));
    }
    s.push_str("},\n  \"problems\": ");
    list(
        &mut s,
        map.problems
            .iter()
            .map(|p| format!("\"{}\"", p.replace('\\', "\\\\").replace('"', "\\\""))),
    );
    s.push_str("\n}\n");
    s
}

/// The regions as a table for the terminal.
pub fn table(regions: &[Region], traced: bool) -> String {
    let pct = |a: u32, b: u32| 100.0 * f64::from(a) / f64::from(b.max(1));
    let mut s = String::from(if traced {
        "region     code   run    fill   other\n"
    } else {
        "region     code   fill   other\n"
    });
    for r in regions {
        let _ = write!(s, "{:06x}  {:5.1}%", r.start, pct(r.code, r.size));
        if traced {
            let _ = write!(s, " {:5.1}%", pct(r.executed, r.code));
        }
        let _ = writeln!(
            s,
            " {:5.1}% {:5.1}%",
            pct(r.fill, r.size),
            pct(r.other, r.size)
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::Trace;

    #[test]
    fn counts_code_fill_and_other() {
        // Two regions of 0xFF; at 0: mov 1, r2, then a branch to itself.
        let mut rom = vec![0xffu8; REGION * 2];
        rom[0..2].copy_from_slice(&0x4041u16.to_le_bytes());
        rom[2..4].copy_from_slice(&0x8a00u16.to_le_bytes()); // br +0 (to itself)
                                                             // Reset (0xFFF0 of the last region): jr to 0.
        let at = rom.len() - 16;
        let d = -(at as i32);
        rom[at..at + 2].copy_from_slice(&(0x2a << 10 | ((d >> 16) as u16 & 0x3ff)).to_le_bytes());
        rom[at + 2..at + 4].copy_from_slice(&(d as u16).to_le_bytes());
        // Something that is neither code nor fill.
        rom[0x100..0x108].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let map = crate::discover(&rom, &[], &Trace::default());
        assert!(map.problems.is_empty(), "{:?}", map.problems);
        let executed: BTreeSet<u32> = [0].into();
        let r = regions(&map, &rom, &executed);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].code, r[0].executed, r[0].other), (4, 2, 8));
        assert_eq!(r[0].fill, REGION as u32 - 12);
        assert_eq!(r[1].code, 4);
        assert_eq!(runs(&map), vec![(0, 4), (at as u32, at as u32 + 4)]);
        let j = json(&map, &rom, &executed);
        assert!(j.contains("\"code\": [[\"0x000000\", \"0x000004\"]"), "{j}");
        assert!(
            j.contains("\"totals\": {\"code\": 8, \"executed\": 2"),
            "{j}"
        );
    }
}
