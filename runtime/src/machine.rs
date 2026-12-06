// SPDX-License-Identifier: MIT
//! The machine: the CPU's state, the memory map, the hardware, and the scheduler that catches
//! the hardware up by CPU cycles (docs/ARCHITECTURE.md, "Runtime model").
//!
//! The bus decodes 27 bits: VIP (`0x00`), VSU (`0x01`), the hardware control registers (`0x02`),
//! unmapped (`0x03`), cartridge expansion (`0x04`), WRAM (`0x05`, 64 KiB), cartridge RAM
//! (`0x06`), cartridge ROM (`0x07`); everything mirrors. The bus is 16 bits wide: a word access
//! is two halfword accesses.

use rc_abi::{psw, Cpu};
use rc_hw::pad::Pad;
use rc_hw::scene::Scene;
use rc_hw::timer::{Timer, TICK_CYCLES};
use rc_hw::vip::Vip;
use rc_hw::vsu::Vsu;

pub const WRAM_SIZE: usize = 0x1_0000;
/// Cartridge RAM kept (and saved): its address range with both byte lanes. The game uses it eight
/// bits wide, on even addresses (docs/SAVES.md) **(open: the real size)**.
pub const SRAM_SIZE: usize = 0x1_0000;

/// A cartridge RAM access (`RC_TRACE=sram`): cycle, pc, offset, value, whether written.
pub type SramAccess = (u64, u32, u32, u8, bool);

pub struct Machine {
    pub cpu: Cpu,
    pub rom: Vec<u8>,
    rom_mask: usize,
    pub wram: Vec<u8>,
    pub sram: Vec<u8>,
    /// Cartridge RAM written since this was last cleared (the shell saves it).
    pub sram_dirty: bool,
    pub vip: Vip,
    pub vsu: Vsu,
    pub timer: Timer,
    pub pad: Pad,
    wcr: u8,
    ccr: u8,
    ccsr: u8,
    cdtr: u8,
    pub halted: bool,
    /// Whether an interrupt may have become acceptable since the last check: set when the hardware
    /// catches up, on writes to its registers and when the PSW changes. Checking only then is
    /// exactly as checking after every instruction, and cheaper for the lifted code.
    pub irq_check: bool,
    /// A fatal exception stopped the CPU until reset.
    pub fatal: bool,
    /// The cycle the hardware has been caught up to.
    synced: u64,
    /// The next 20 µs tick.
    tick_at: u64,
    /// The cycle at which the hardware needs attention next.
    pub next_event: u64,
    pub instructions: u64,
    /// The lifted code, when the program has some and runs it.
    pub lifted: Option<Box<crate::lifted::Lifted>>,
    /// `RC_TRACE=code`: what ran (for the discovery).
    pub trace: Option<crate::trace::Trace>,
    /// `RC_TRACE=pc`: how often each address ran.
    pub pc_counts: Option<std::collections::HashMap<u32, u64>>,
    /// Waiting loops skipped up to the next sync ([`crate::idle`]); off for traces.
    pub skip_idle: bool,
    pub spin: crate::idle::Spin,
    /// Reads of the hardware control registers (they catch the hardware up).
    pub(crate) misc_reads: u64,
    /// Times the hardware was caught up, and exceptions and interrupts taken ([`crate::idle`]).
    pub(crate) syncs: u64,
    pub(crate) exceptions: u64,
    /// `RC_TRACE=sram`: the cartridge RAM's accesses.
    pub sram_log: Option<Vec<SramAccess>>,
    /// `RC_WATCH`: loads and stores in this WRAM range (offsets), logged as [`SramAccess`] (for
    /// research; native code reaches WRAM without it, so with the interpreter or lifted code).
    pub wram_watch: Option<(std::ops::Range<usize>, Vec<SramAccess>)>,
    /// WRAM a game module reads as an interrupt is taken ([`IrqPeek`]).
    pub irq_peek: Option<IrqPeek>,
    /// Changes a game module makes to instructions, by address ([`Machine::set_patches`]).
    pub(crate) patches: std::collections::HashMap<u32, Patch>,
}

/// A change a game module makes to one instruction ([`Machine::set_patches`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Patch {
    /// Its immediate (or displacement) replaced.
    Immediate(i32),
    /// This added to a register just before it runs (where the game compares with no
    /// immediate, as a sum's sign).
    AddToRegister(u8, i32),
}

/// Bytes of WRAM a game module wants to see as an interrupt of `level` is taken, before its
/// handler runs: requests the game leaves for the handler, which clears them again (Virtual Boy
/// Wario Land's sound effects, for its rumble). Interrupts are taken by the runtime in every back
/// end, so the interpreter, lifted Rust, native code and WebAssembly see the same; nothing is
/// changed.
#[derive(Debug, Clone, Default)]
pub struct IrqPeek {
    pub level: u8,
    /// WRAM offsets.
    pub wram: std::ops::Range<usize>,
    /// The bytes of `wram` that were not 0 at each such interrupt since the game module last took
    /// them: (offset, value).
    pub seen: Vec<(usize, u8)>,
}

impl IrqPeek {
    /// More between two looks are dropped.
    pub const MOST: usize = 256;
}

/// VRAM a rewind keeps (crate::rewind): all but the four frame buffers, which the VIP draws
/// again in the frame run before the one shown.
const KEPT_VRAM: [std::ops::Range<usize>; 4] = [
    0x6000..0x8000,
    0xe000..0x1_0000,
    0x1_6000..0x1_8000,
    0x1_e000..0x4_0000,
];

/// The machine's state but its memory ([`Machine::memory`]), for a rewind (crate::rewind).
#[derive(Clone)]
pub struct MachineState {
    cpu: Cpu,
    vip: rc_hw::vip::VipState,
    vsu: Vsu,
    timer: Timer,
    pad: Pad,
    regs: [u8; 4],
    halted: bool,
    irq_check: bool,
    fatal: bool,
    synced: u64,
    tick_at: u64,
    next_event: u64,
}

impl MachineState {
    /// The buttons held in the frame run from this state.
    pub fn keys(&self) -> u16 {
        self.pad.held
    }
}

impl Machine {
    /// A machine with this cartridge, just after reset.
    pub fn new(rom: Vec<u8>) -> Machine {
        assert!(
            rom.len().is_power_of_two(),
            "the ROM's size is a power of two"
        );
        let rom_mask = rom.len() - 1;
        let mut m = Machine {
            cpu: Cpu::reset(),
            rom,
            rom_mask,
            wram: vec![0; WRAM_SIZE],
            sram: vec![0; SRAM_SIZE],
            sram_dirty: false,
            vip: Vip::default(),
            vsu: Vsu::default(),
            timer: Timer::default(),
            pad: Pad::default(),
            wcr: 0,
            ccr: 0,
            ccsr: 0xff,
            cdtr: 0,
            halted: false,
            irq_check: true,
            fatal: false,
            synced: 0,
            tick_at: TICK_CYCLES,
            next_event: 0,
            instructions: 0,
            pc_counts: None,
            trace: None,
            lifted: None,
            skip_idle: true,
            spin: Default::default(),
            misc_reads: 0,
            syncs: 0,
            exceptions: 0,
            sram_log: None,
            wram_watch: None,
            irq_peek: None,
            patches: std::collections::HashMap::new(),
        };
        m.schedule();
        m
    }

    /// Starts the console again (its reset button): the CPU, the hardware and WRAM as at power on.
    /// The cartridge (its ROM and RAM), the code, the colours and the settings stay.
    pub fn reset(&mut self) {
        let mut fresh = Machine::new(std::mem::take(&mut self.rom));
        fresh.sram = std::mem::take(&mut self.sram);
        fresh.lifted = self.lifted.take();
        fresh.patches = std::mem::take(&mut self.patches);
        fresh.skip_idle = self.skip_idle;
        std::mem::swap(&mut fresh.vip.colors, &mut self.vip.colors);
        fresh.vsu.music = self.vsu.music.as_ref().map(|_| Default::default());
        fresh.vip.blend_flicker = self.vip.blend_flicker;
        fresh.vip.text = self.vip.text.take();
        fresh.vip.motion = self.vip.motion;
        fresh.vip.stray_stores = std::mem::take(&mut self.vip.stray_stores);
        fresh.vip.eyes_shown = self.vip.eyes_shown;
        fresh.irq_peek = self.irq_peek.take().map(|mut p| {
            p.seen.clear();
            p
        });
        *self = fresh;
    }

    // ---- state (rewind) ----

    /// Everything a frame run from here depends on but the memory ([`Machine::memory`]).
    pub fn state(&self) -> MachineState {
        MachineState {
            cpu: self.cpu.clone(),
            vip: self.vip.state(),
            vsu: self.vsu.state(),
            timer: self.timer.clone(),
            pad: self.pad.clone(),
            regs: [self.wcr, self.ccr, self.ccsr, self.cdtr],
            halted: self.halted,
            irq_check: self.irq_check,
            fatal: self.fatal,
            synced: self.synced,
            tick_at: self.tick_at,
            next_event: self.next_event,
        }
    }

    /// The memory a rewind keeps, into `out`: VRAM but the frame buffers, WRAM and the cartridge
    /// RAM, one after the other.
    pub fn memory(&self, out: &mut Vec<u8>) {
        out.clear();
        for r in KEPT_VRAM {
            out.extend_from_slice(&self.vip.vram[r]);
        }
        out.extend_from_slice(&self.wram);
        out.extend_from_slice(&self.sram);
    }

    /// Back to a [`Machine::state`] and a [`Machine::memory`] taken together. The statistics,
    /// the settings and whether the cartridge RAM waits to be saved stay.
    pub fn set_state(&mut self, s: &MachineState, memory: &[u8]) {
        self.cpu = s.cpu.clone();
        self.vsu.set_state(&s.vsu);
        self.timer = s.timer.clone();
        self.pad = s.pad.clone();
        [self.wcr, self.ccr, self.ccsr, self.cdtr] = s.regs;
        self.halted = s.halted;
        self.irq_check = s.irq_check;
        self.fatal = s.fatal;
        self.synced = s.synced;
        self.tick_at = s.tick_at;
        self.next_event = s.next_event;
        let mut at = 0;
        let mut take = |n: usize| {
            let part = &memory[at..at + n];
            at += n;
            part
        };
        for r in KEPT_VRAM {
            let n = r.len();
            self.vip.vram[r].copy_from_slice(take(n));
        }
        self.wram.copy_from_slice(take(WRAM_SIZE));
        self.sram.copy_from_slice(take(SRAM_SIZE));
        self.vip.set_state(&s.vip);
        self.spin.forget();
        if let Some(p) = &mut self.irq_peek {
            p.seen.clear();
        }
    }

    // ---- memory ----

    /// `RC_WATCH`: a load or store at WRAM offset `o`.
    #[inline]
    fn watch(&mut self, o: usize, v: u32, write: bool) {
        if let Some((range, log)) = &mut self.wram_watch {
            if range.contains(&o) {
                log.push((self.cpu.cycles, self.cpu.pc, o as u32, v as u8, write));
            }
        }
    }

    pub fn read16(&mut self, a: u32) -> u16 {
        let a = a & 0x07ff_fffe;
        match a >> 24 {
            0 => self.vip.read16(a),
            2 => u16::from(self.misc_read(a)),
            5 => {
                let o = a as usize & (WRAM_SIZE - 1);
                self.watch(o, u32::from(self.wram[o]), false);
                u16::from_le_bytes([self.wram[o], self.wram[o + 1]])
            }
            6 => {
                let o = a as usize & (SRAM_SIZE - 1);
                if let Some(l) = &mut self.sram_log {
                    l.push((self.cpu.cycles, self.cpu.pc, o as u32, self.sram[o], false));
                }
                u16::from_le_bytes([self.sram[o], self.sram[o + 1]])
            }
            7 => {
                let o = a as usize & self.rom_mask;
                u16::from_le_bytes([self.rom[o], self.rom[o + 1]])
            }
            _ => 0,
        }
    }

    pub fn read8(&mut self, a: u32) -> u8 {
        let a = a & 0x07ff_ffff;
        match a >> 24 {
            0 => self.vip.read8(a),
            2 => self.misc_read(a),
            5 => {
                let o = a as usize & (WRAM_SIZE - 1);
                self.watch(o, u32::from(self.wram[o]), false);
                self.wram[o]
            }
            6 => {
                let o = a as usize & (SRAM_SIZE - 1);
                if let Some(l) = &mut self.sram_log {
                    l.push((self.cpu.cycles, self.cpu.pc, o as u32, self.sram[o], false));
                }
                self.sram[o]
            }
            7 => self.rom[a as usize & self.rom_mask],
            _ => 0,
        }
    }

    pub fn read32(&mut self, a: u32) -> u32 {
        let a = a & !3;
        u32::from(self.read16(a)) | u32::from(self.read16(a + 2)) << 16
    }

    pub fn write8(&mut self, a: u32, v: u8) {
        let a = a & 0x07ff_ffff;
        match a >> 24 {
            0 => {
                self.irq_check |= a & 0x7_ffff >= 0x5_e000;
                self.vip.write8(a, v)
            }
            1 => {
                self.sync();
                self.vsu.write8(a, v)
            }
            2 => self.misc_write(a, v),
            5 => {
                let o = a as usize & (WRAM_SIZE - 1);
                self.watch(o, u32::from(v), true);
                self.wram[o] = v;
            }
            6 => {
                let o = a as usize & (SRAM_SIZE - 1);
                if let Some(l) = &mut self.sram_log {
                    l.push((self.cpu.cycles, self.cpu.pc, o as u32, v, true));
                }
                self.sram[o] = v;
                self.sram_dirty = true;
            }
            _ => {}
        }
    }

    pub fn write16(&mut self, a: u32, v: u16) {
        let a = a & 0x07ff_fffe;
        match a >> 24 {
            0 => {
                self.irq_check |= a & 0x7_ffff >= 0x5_e000;
                self.vip.write16(a, v)
            }
            // The VSU and the control registers take bytes; a wider write gives them its low one.
            1 | 2 => self.write8(a, v as u8),
            5 | 6 => {
                let [lo, hi] = v.to_le_bytes();
                self.write8(a, lo);
                self.write8(a + 1, hi);
            }
            _ => {}
        }
    }

    pub fn write32(&mut self, a: u32, v: u32) {
        let a = a & !3;
        self.write16(a, v as u16);
        self.write16(a + 2, (v >> 16) as u16);
    }

    /// The hardware control registers, 4 bytes apart, mirrored every 0x40.
    fn misc_read(&mut self, a: u32) -> u8 {
        let r = a & 0x3f;
        if r & 3 != 0 {
            return 0;
        }
        self.misc_reads += 1;
        self.sync();
        match r {
            0x00 => self.ccr | 0x6d,
            0x04 => self.ccsr | 0x60,
            0x08 => self.cdtr,
            0x0c => 0,
            0x10 | 0x14 | 0x28 => self.pad.read(r),
            0x18 | 0x1c | 0x20 => self.timer.read(r),
            0x24 => self.wcr | 0xfc,
            _ => 0,
        }
    }

    fn misc_write(&mut self, a: u32, v: u8) {
        let r = a & 0x3f;
        if r & 3 != 0 {
            return;
        }
        self.sync();
        self.irq_check = true;
        match r {
            0x00 => self.ccr = v & 0x90,
            0x04 => self.ccsr = (self.ccsr & 0x05) | (v & 0x9a),
            0x08 => self.cdtr = v,
            0x18 | 0x1c | 0x20 => self.timer.write(r, v),
            0x24 => self.wcr = v & 3,
            0x28 => self.pad.write(r, v, self.cpu.cycles),
            _ => {}
        }
        self.schedule();
    }

    // ---- time ----

    /// Catches the hardware up to the CPU's cycle count.
    pub fn sync(&mut self) {
        self.irq_check = true;
        self.syncs += 1;
        let now = self.cpu.cycles;
        if now > self.synced {
            let mut left = now - self.synced;
            while left > 0 {
                let step = left.min(u64::from(u32::MAX));
                self.vip.advance(step as u32);
                self.vsu.advance(step as u32);
                left -= step;
            }
            while self.tick_at <= now {
                self.timer.tick();
                self.tick_at += TICK_CYCLES;
            }
            if self.pad.busy_until.is_some_and(|t| t <= now) {
                self.pad.complete();
            }
            self.synced = now;
        }
        self.schedule();
    }

    fn schedule(&mut self) {
        let now = self.synced;
        let mut next = now + u64::from(self.vip.until_event());
        if let Some(n) = self.timer.ticks_until_zero() {
            next = next.min(self.tick_at + (n - 1) * TICK_CYCLES);
        }
        if let Some(t) = self.pad.busy_until {
            next = next.min(t);
        }
        self.next_event = next;
    }

    /// The highest interrupt level requested, if any.
    pub fn irq_level(&self) -> Option<u8> {
        if self.vip.irq() {
            Some(4)
        } else if self.timer.irq() {
            Some(1)
        } else if self.pad.irq() {
            Some(0)
        } else {
            None
        }
    }

    /// Takes a requested interrupt when the CPU accepts it.
    pub(crate) fn interrupts(&mut self) {
        let Some(level) = self.irq_level() else {
            return;
        };
        let p = self.cpu.psw;
        if p & (psw::ID | psw::EP | psw::NP) != 0
            || (p & psw::I_MASK) >> psw::I_SHIFT > u32::from(level)
        {
            return;
        }
        if let Some(peek) = self.irq_peek.as_mut().filter(|p| p.level == level) {
            for o in peek.wram.clone() {
                let v = self.wram[o & (WRAM_SIZE - 1)];
                if v != 0 && peek.seen.len() < IrqPeek::MOST {
                    peek.seen.push((o, v));
                }
            }
        }
        let code = 0xfe00 + u16::from(level) * 0x10;
        let restore = self.cpu.pc;
        self.exception(code, 0xffff_fe00 + u32::from(level) * 0x10, restore);
        if let Some(t) = &mut self.trace {
            t.entries.insert(self.cpu.pc);
        }
        let p = &mut self.cpu.psw;
        *p = (*p & !psw::I_MASK) | (u32::from(level + 1).min(15) << psw::I_SHIFT);
        *p |= psw::ID;
        *p &= !psw::AE;
        self.halted = false;
    }

    /// Exception processing: regular, duplexed (during another), or fatal (during a duplexed one).
    pub(crate) fn exception(&mut self, code: u16, handler: u32, restore: u32) {
        self.irq_check = true;
        self.exceptions += 1;
        let c = &mut self.cpu;
        if c.psw & psw::NP != 0 {
            let (p, pc) = (c.psw, c.pc);
            self.write32(0x0000_0000, 0xffff_0000 | u32::from(code));
            self.write32(0x0000_0004, p);
            self.write32(0x0000_0008, pc);
            self.fatal = true;
            return;
        }
        if c.psw & psw::EP != 0 {
            c.ecr = (c.ecr & 0xffff) | u32::from(code) << 16;
            c.fepsw = c.psw;
            c.fepc = restore;
            c.psw |= psw::NP;
            c.pc = 0xffff_ffd0;
        } else {
            c.ecr = (c.ecr & 0xffff_0000) | u32::from(code);
            c.eipsw = c.psw;
            c.eipc = restore;
            c.psw |= psw::EP;
            c.pc = handler;
        }
    }

    /// Changes these instructions (address, change) from now on, all others as they are again:
    /// a game module changes limits of the game this way (a wider view's objects). The functions
    /// that hold them run on the interpreter while any is changed (lifted and native code have
    /// the original's built in); with none, nothing changes.
    pub fn set_patches(&mut self, list: &[(u32, Patch)]) {
        self.patches = list.iter().copied().collect();
        self.bypass_lifted();
    }

    /// The instruction at `pc` as the ROM has it (to check an address before changing it).
    pub fn instruction(&mut self, pc: u32) -> rc_v810::Insn {
        let h0 = self.read16(pc);
        let h1 = self.read16(pc.wrapping_add(2));
        rc_v810::decode(h0, h1)
    }

    /// The changes made now ([`Machine::set_patches`]).
    pub fn patches(&self) -> &std::collections::HashMap<u32, Patch> {
        &self.patches
    }

    /// The lifted table without the functions that hold a changed instruction.
    fn bypass_lifted(&mut self) {
        if let Some(l) = &mut self.lifted {
            let pcs: Vec<u32> = self.patches.keys().copied().collect();
            l.bypass(&pcs);
        }
    }

    /// Runs until the VIP finishes a display frame (or the CPU stops for good).
    pub fn run_frame(&mut self) {
        // Lifted code set after the changes were (the browser attaches its module late).
        if self
            .lifted
            .as_ref()
            .is_some_and(|l| !l.bypasses(self.patches.len()))
        {
            self.bypass_lifted();
        }
        self.vip.frame_done = false;
        while !self.vip.frame_done && !self.fatal {
            if self.halted {
                self.cpu.cycles = self.cpu.cycles.max(self.next_event);
                self.sync();
                self.interrupts();
                continue;
            }
            match self.lifted.as_ref().and_then(|l| l.lookup(self.cpu.pc)) {
                Some(f) => f.run(self),
                None => {
                    if let Some(l) = &mut self.lifted {
                        l.miss_count += 1;
                        if let Some(m) = &mut l.misses {
                            if (self.cpu.pc >> 24) & 7 == 7 {
                                m.insert(self.cpu.pc);
                            }
                        }
                    }
                    self.step();
                }
            }
            if self.cpu.cycles >= self.next_event {
                self.sync();
            }
            if self.irq_check {
                self.irq_check = false;
                self.interrupts();
            }
        }
    }

    /// The sound made since the last call (interleaved stereo at [`rc_hw::vsu::RATE`]).
    pub fn take_audio(&mut self, into: &mut Vec<i16>) {
        self.sync();
        self.vsu.take(into);
    }

    /// A hash of both eyes' frame buffers on display (FNV-1a, 64 bit): equal pictures, equal hashes.
    pub fn frame_hash(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for right in [false, true] {
            for p in self.vip.frame_buffer(right) {
                h = (h ^ u64::from(p)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        h
    }

    /// The frame on display, as layers.
    pub fn scene(&mut self, out: &mut Scene) {
        self.vip.scene(out);
    }

    /// The buttons held now ([`rc_hw::keypad`] bits).
    pub fn set_keys(&mut self, keys: u16) {
        self.pad.held = keys;
    }
}
