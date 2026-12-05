// SPDX-License-Identifier: MIT
//! Native code from the converter (`rc-emit-native`, Cranelift): the step helper it calls, the code
//! blob loaded into executable memory, and its entries in the dispatcher (docs/PLAN.md, M7).
//!
//! A native function is `extern "C" fn(machine, helpers, pc)`. For each instruction it calls the
//! step helper with the instruction's two halfwords; the helper decodes them as the interpreter
//! does, runs the executor and, when it is due, the service, exactly what lifted Rust does after
//! each instruction, and returns the next `pc` or [`LEAVE`]. The blob's format is described in
//! `rc-emit-native`.
#![allow(unsafe_code)]

use crate::lifted::{Code, Lifted};
use crate::Machine;

pub const MAGIC: &[u8; 8] = b"RCV810NB";
pub const FORMAT: u32 = 2;
/// The step helper's answer when control must go back to the dispatcher.
pub const LEAVE: u32 = 1;

/// A native function: the machine, the helper table, the `pc` to start at, the CPU state, WRAM.
pub type NativeFn =
    unsafe extern "C" fn(*mut Machine, *const usize, u32, *mut rc_abi::Cpu, *mut u8);

/// The helpers native code reaches through the table it is given.
unsafe extern "C" fn step(m: *mut Machine, pc: u32, raw: u32) -> u32 {
    // SAFETY: native code calls the helper with the machine it was given, valid and not otherwise
    // borrowed while the call runs (`call`).
    let m = unsafe { &mut *m };
    let i = rc_v810::decode(raw as u16, (raw >> 16) as u16);
    m.exec_kind(pc, i);
    if m.need_service() && m.service() {
        return LEAVE;
    }
    // Native code checks `cycles` against this after the instructions it does itself.
    m.cpu.deadline = m.next_event;
    m.cpu.pc
}

/// The runtime's service after an instruction native code did itself (`cycles` reached the
/// deadline): LEAVE when control must go back to the dispatcher.
unsafe extern "C" fn service(m: *mut Machine) -> u32 {
    // SAFETY: as in `step`.
    let m = unsafe { &mut *m };
    if m.service() {
        return LEAVE;
    }
    m.cpu.deadline = m.next_event;
    0
}

/// The helper table, in the order rc-emit-native calls them.
#[derive(Clone, Copy)]
#[repr(C)]
struct Helpers {
    step: unsafe extern "C" fn(*mut Machine, u32, u32) -> u32,
    service: unsafe extern "C" fn(*mut Machine) -> u32,
}
static HELPERS: Helpers = Helpers { step, service };

/// Runs native function `f` from the CPU's `pc`.
pub fn call(f: NativeFn, m: &mut Machine) {
    let pc = m.cpu.pc;
    // After the instructions native code does itself only `cycles` can make the service due, but
    // an interrupt check may be pending when it is entered: then the first instruction serves.
    m.cpu.deadline = if m.irq_check || m.halted {
        0
    } else {
        m.next_event
    };
    let cpu: *mut rc_abi::Cpu = &mut m.cpu;
    // WRAM is 64 KiB for good (never reallocated).
    let wram = m.wram.as_mut_ptr();
    // SAFETY: `f` comes from a blob made for this machine (checked by `load`) and kept mapped as
    // long as the dispatch table holds it. It touches the machine only through the helpers, and
    // the CPU state (a field of the machine) only between helper calls, never while one runs.
    unsafe {
        f(
            m as *mut Machine,
            (&raw const HELPERS).cast(),
            pc,
            cpu,
            wram,
        )
    }
}

/// The target id this machine runs (rc-emit-native's numbering).
pub fn host_target() -> u32 {
    if cfg!(all(target_arch = "x86_64", windows)) {
        2
    } else if cfg!(target_arch = "x86_64") {
        1
    } else if cfg!(all(target_arch = "aarch64", target_vendor = "apple")) {
        3
    } else if cfg!(all(target_arch = "aarch64", windows)) {
        6
    } else if cfg!(target_arch = "aarch64") {
        4
    } else {
        0
    }
}

/// The name of this machine's target, as packages name their code (`code-<name>.bin`).
pub fn target_name() -> Option<&'static str> {
    match host_target() {
        1 => Some("x86_64-sysv"),
        2 => Some("x86_64-windows"),
        3 => Some("arm64-apple"),
        4 => Some("arm64-linux"),
        6 => Some("arm64-windows"),
        _ => None,
    }
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| "the code blob is cut short".to_string())
}

#[cfg(all(
    target_arch = "aarch64",
    not(any(target_family = "wasm", target_os = "horizon"))
))]
fn flush_instruction_cache(start: *const u8, len: usize) {
    // ARM64 keeps instruction and data caches apart: clean, then invalidate, every line.
    let line = 4usize;
    let mut a = start as usize & !(line - 1);
    let end = start as usize + len;
    // SAFETY: cache maintenance on memory this process just wrote; no memory is accessed.
    unsafe {
        while a < end {
            std::arch::asm!("dc cvau, {0}", in(reg) a);
            a += line;
        }
        std::arch::asm!("dsb ish");
        a = start as usize & !(line - 1);
        while a < end {
            std::arch::asm!("ic ivau, {0}", in(reg) a);
            a += line;
        }
        std::arch::asm!("dsb ish", "isb");
    }
}

#[cfg(not(any(target_arch = "aarch64", target_family = "wasm", target_os = "horizon")))]
fn flush_instruction_cache(_: *const u8, _: usize) {}

/// A blob's header checked for this machine and ROM: (functions, blocks, code offset, code size).
fn header(b: &[u8], rom_len: usize) -> Result<(usize, usize, usize, usize), String> {
    if b.get(..8) != Some(&MAGIC[..]) {
        return Err("not a code blob".into());
    }
    if u32_at(b, 8)? != FORMAT {
        return Err(format!(
            "code blob format {} (this program reads {FORMAT})",
            u32_at(b, 8)?
        ));
    }
    let target = u32_at(b, 12)?;
    if target != host_target() {
        return Err(format!(
            "code made for target {target}, this machine is {}",
            host_target()
        ));
    }
    if u32_at(b, 16)? as usize != rom_len - 1 {
        return Err("code made for another size of ROM".into());
    }
    let (nf, nb) = (u32_at(b, 20)? as usize, u32_at(b, 24)? as usize);
    let (code_at, code_size) = (u32_at(b, 28)? as usize, u32_at(b, 32)? as usize);
    if code_at.saturating_add(code_size) > b.len() {
        return Err("the code blob is cut short".into());
    }
    Ok((nf, nb, code_at, code_size))
}

/// The dispatch entries of a blob whose code is executable at `base`.
fn entries(
    b: &[u8],
    nf: usize,
    nb: usize,
    base: *const u8,
    code_size: usize,
) -> Result<Vec<(u32, Code)>, String> {
    let mut funcs = Vec::with_capacity(nf);
    for i in 0..nf {
        let off = u32_at(b, 36 + i * 8 + 4)? as usize;
        if off >= code_size {
            return Err("a function outside the code".into());
        }
        // SAFETY: `off` is inside the executable code, where the blob put a function of this
        // signature (made by rc-emit-native for this target, checked by `header`).
        let f: NativeFn = unsafe { std::mem::transmute(base.add(off)) };
        funcs.push(f);
    }
    let at = 36 + nf * 8;
    let mut out = Vec::with_capacity(nb);
    for i in 0..nb {
        let offset = u32_at(b, at + i * 8)?;
        let fi = u32_at(b, at + i * 8 + 4)? as usize;
        let f = *funcs.get(fi).ok_or("a block of no function")?;
        out.push((offset, Code::Native(f)));
    }
    Ok(out)
}

/// The dispatch table of a blob for this machine and `rom_len` bytes of ROM, the code copied into
/// executable memory.
#[cfg(not(any(target_family = "wasm", target_os = "horizon")))]
pub fn load(b: &[u8], rom_len: usize) -> Result<Lifted, String> {
    let (nf, nb, code_at, code_size) = header(b, rom_len)?;
    let code = &b[code_at..code_at + code_size];
    let mut map = memmap2::MmapMut::map_anon(code_size.max(1)).map_err(|e| e.to_string())?;
    map[..code_size].copy_from_slice(code);
    let map = map.make_exec().map_err(|e| e.to_string())?;
    flush_instruction_cache(map.as_ptr(), code_size);
    let e = entries(b, nf, nb, map.as_ptr(), code_size)?;
    Ok(Lifted::with_code(rom_len, &e, Some(Box::new(map))))
}

/// The Switch gives homebrew no memory it may make executable: code comes only from the
/// program's own section ([`load_in_place`]).
#[cfg(target_os = "horizon")]
pub fn load(b: &[u8], rom_len: usize) -> Result<Lifted, String> {
    header(b, rom_len)?;
    Err("no executable memory on this system: the code must be inside the program".into())
}

/// A blob that is executable where it is, for good (iOS and the Switch: in the program's own
/// code section, signed with it or mapped executable with it): run in place, nothing copied or
/// mapped. The code is position independent.
pub fn load_in_place(b: &'static [u8], rom_len: usize) -> Result<Lifted, String> {
    let (nf, nb, code_at, code_size) = header(b, rom_len)?;
    let e = entries(b, nf, nb, b[code_at..].as_ptr(), code_size)?;
    Ok(Lifted::with_code(rom_len, &e, None))
}

/// The program's code section (iOS and the Switch, `rc_convert::section`): its directory names
/// each blob by its target; the blob for `target`, if the converter put one there.
pub fn section_blob(section: &'static [u8], target: &str) -> Option<&'static [u8]> {
    const SECTION_MAGIC: &[u8; 8] = b"RCCODES\0";
    const ENTRY: usize = 72;
    if section.len() < 12 || &section[..8] != SECTION_MAGIC {
        return None;
    }
    let count = u32_at(section, 8).ok()? as usize;
    (0..count).find_map(|i| {
        let e = 12 + i * ENTRY;
        let entry = section.get(e..e + ENTRY)?;
        let name = &entry[..64];
        let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(64)];
        if name != target.as_bytes() {
            return None;
        }
        let at = u32_at(entry, 64).ok()? as usize;
        let len = u32_at(entry, 68).ok()? as usize;
        section.get(at..at.checked_add(len)?)
    })
}

impl Machine {
    /// Runs the native code of blob `b` where it has some (the interpreter elsewhere); the number
    /// of block starts.
    #[cfg(not(target_family = "wasm"))]
    pub fn set_native(&mut self, b: &[u8]) -> Result<usize, String> {
        self.set_native_table(load(b, self.rom.len())?)
    }

    /// Runs the native code in the program's own section (iOS, the Switch) for this machine, if the
    /// converter put one there.
    pub fn set_native_in_place(&mut self, section: &'static [u8]) -> Result<usize, String> {
        let target = target_name().ok_or("this machine is no target")?;
        let b = section_blob(section, target).ok_or("no code in the program")?;
        self.set_native_table(load_in_place(b, self.rom.len())?)
    }

    /// The browser: runs the code module (`rc-emit-wasm`) whose functions the page put into the
    /// function table from `table_base` on; `entries`: (ROM offset, function index) pairs from its
    /// `rc.entries` section. The number of block starts.
    #[cfg(target_family = "wasm")]
    pub fn set_code_module(&mut self, entries: &[(u32, u32)], table_base: u32) -> usize {
        let codes: Vec<(u32, Code)> = entries
            .iter()
            .map(|&(offset, f)| {
                // SAFETY: on wasm32 a function pointer is a slot of the function table; the page
                // put the module's function `f` (of this signature) into slot `table_base + f`.
                let g: NativeFn = unsafe { std::mem::transmute((table_base + f) as usize) };
                (offset, Code::Native(g))
            })
            .collect();
        let l = Lifted::with_code(self.rom.len(), &codes, None);
        let n = l.blocks();
        self.lifted = Some(Box::new(l));
        n
    }

    fn set_native_table(&mut self, l: Lifted) -> Result<usize, String> {
        let n = l.blocks();
        self.lifted = Some(Box::new(l));
        Ok(n)
    }
}
