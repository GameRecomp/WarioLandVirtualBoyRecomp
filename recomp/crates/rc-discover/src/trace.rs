// SPDX-License-Identifier: MIT
//! Run traces for the discovery (docs/PLAN.md, M2): every address the interpreter executed, every
//! call target and every indirect jump with its target. They are addresses the game ran with the
//! player's input: kept local (`traces/`, git-ignored), never committed.

use std::collections::BTreeSet;
use std::fmt::Write;

#[derive(Debug, Default, Clone)]
pub struct Trace {
    pub executed: BTreeSet<u32>,
    pub calls: BTreeSet<u32>,
    /// (site, target) of `JMP [reg]` other than returns through r31.
    pub jumps: BTreeSet<(u32, u32)>,
    /// Where interrupts and exceptions entered.
    pub entries: BTreeSet<u32>,
}

impl Trace {
    /// The trace as text: `x addr`, `c addr`, `j site target`, `e addr`, sorted.
    pub fn text(&self) -> String {
        let mut s =
            String::from("# run trace: x executed, c call target, j indirect jump, e entry\n");
        for a in &self.executed {
            let _ = writeln!(s, "x {a:08x}");
        }
        for a in &self.calls {
            let _ = writeln!(s, "c {a:08x}");
        }
        for (a, b) in &self.jumps {
            let _ = writeln!(s, "j {a:08x} {b:08x}");
        }
        for a in &self.entries {
            let _ = writeln!(s, "e {a:08x}");
        }
        s
    }

    /// Reads a trace written by [`Trace::text`] (several may be merged).
    pub fn parse(&mut self, text: &str) -> Result<(), String> {
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.split_whitespace();
            let kind = it.next().unwrap_or("");
            let mut hex = || -> Result<u32, String> {
                let v = it
                    .next()
                    .ok_or(format!("line {}: missing address", n + 1))?;
                u32::from_str_radix(v, 16).map_err(|e| format!("line {}: {v}: {e}", n + 1))
            };
            match kind {
                "x" => {
                    self.executed.insert(hex()?);
                }
                "c" => {
                    self.calls.insert(hex()?);
                }
                "j" => {
                    let a = hex()?;
                    self.jumps.insert((a, hex()?));
                }
                "e" => {
                    self.entries.insert(hex()?);
                }
                k => return Err(format!("line {}: unknown kind {k:?}", n + 1)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trip() {
        let mut t = Trace::default();
        t.executed.extend([0xfffe_4000, 0x0700_0010]);
        t.calls.insert(0xfffe_4956);
        t.jumps.insert((0xfffe_4994, 0xfffe_40b8));
        t.entries.insert(0xffff_fe10);
        let mut u = Trace::default();
        u.parse(&t.text()).unwrap();
        assert_eq!(u.text(), t.text());
    }
}
