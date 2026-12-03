// SPDX-License-Identifier: MIT
//! Lifted code as a WebAssembly module, made on the page from the player's dump (docs/PLAN.md,
//! M8): the browser's counterpart of `rc-emit-native`.
//!
//! The same functions and blocks as the other back ends (`rc_discover::functions`), each a
//! function of native code's signature on wasm32, `(machine, helpers, pc, cpu, wram)`, all `i32`.
//! The module is not a program of its own: it runs on the player module (`vbwarioland-web`) and
//! shares its memory and its function table. It imports:
//!
//! | import | what |
//! |---|---|
//! | `env.memory` | the player's linear memory (the machine, the CPU state and WRAM are in it) |
//! | `env.table` | the player's function table; this module's functions go to `env.table_base` on |
//! | `env.table_base` | the first slot the page grew the table by for this module |
//!
//! On wasm32 a function pointer is a slot of that table: the runtime calls the module's functions
//! through pointers, and the module calls the runtime's helpers (`rc_runtime::native`) by the
//! slots in the helper table it is given, as native code does. What native code does itself
//! (register operations, forward branches, loads and stores that hit WRAM) this module does too,
//! the same way; the rest is the step helper. A function's blocks are the cases of a `br_table`
//! in a `loop`. The custom section `rc.entries` lists the block starts: (ROM offset, function
//! index) as little-endian u32 pairs.
//!
//! The output is a function of the input only.

use rc_abi::offset;
use rc_discover::CodeMap;
use rc_v810::{Insn, Op};
use std::borrow::Cow;
use wasm_encoder::{
    BlockType, CodeSection, ConstExpr, CustomSection, ElementSection, Elements, EntityType,
    Function, FunctionSection, GlobalType, ImportSection, Instruction as I, MemArg, MemoryType,
    Module, RefType, TableType, TypeSection, ValType,
};

/// The step helper's answer when control must go back to the dispatcher.
const LEAVE: i32 = 1;

// Types.
const T_FN: u32 = 0; // (m, helpers, pc, cpu, wram) -> ()
const T_STEP: u32 = 1; // (m, pc, raw) -> i32
const T_SERVICE: u32 = 2; // (m) -> i32

// Locals: the parameters, then ours.
const L_M: u32 = 0;
const L_HELPERS: u32 = 1;
const L_PC: u32 = 2;
const L_CPU: u32 = 3;
const L_WRAM: u32 = 4;
const L_BASE: u32 = 5; // the pc the current block runs at
const L_R: u32 = 6; // a helper's answer
const L_A: u32 = 7;
const L_B: u32 = 8;
const L_X: u32 = 9;
const L_Y: u32 = 10;

const Z: i32 = 1;
const S: i32 = 2;
const OV: i32 = 4;
const CY: i32 = 8;

fn mem(offset: u64, align: u32) -> MemArg {
    MemArg {
        offset,
        align,
        target: wasm_encoder::MemArgTarget::Memory(0),
        ordering: None,
    }
}

/// A function body being written.
struct F {
    f: Function,
}

impl F {
    fn i(&mut self, ins: I<'_>) -> &mut Self {
        self.f.instruction(&ins);
        self
    }

    /// Pushes register `n`.
    fn reg(&mut self, n: u8) {
        if n == 0 {
            self.i(I::I32Const(0));
        } else {
            self.i(I::LocalGet(L_CPU))
                .i(I::I32Load(mem((offset::R + 4 * usize::from(n)) as u64, 2)));
        }
    }

    /// Stores local `l` into register `n`.
    fn set_reg(&mut self, n: u8, l: u32) {
        if n != 0 {
            self.i(I::LocalGet(L_CPU))
                .i(I::LocalGet(l))
                .i(I::I32Store(mem((offset::R + 4 * usize::from(n)) as u64, 2)));
        }
    }

    /// Replaces the PSW's `mask` by the bits in local `l`.
    fn set_flags(&mut self, mask: i32, l: u32) {
        self.i(I::LocalGet(L_CPU))
            .i(I::LocalGet(L_CPU))
            .i(I::I32Load(mem(offset::PSW as u64, 2)))
            .i(I::I32Const(!mask))
            .i(I::I32And)
            .i(I::LocalGet(l))
            .i(I::I32Or)
            .i(I::I32Store(mem(offset::PSW as u64, 2)));
    }

    /// Pushes Z and S of local `r`.
    fn zs(&mut self, r: u32) {
        self.i(I::LocalGet(r))
            .i(I::I32Eqz)
            .i(I::LocalGet(r))
            .i(I::I32Const(31))
            .i(I::I32ShrU)
            .i(I::I32Const(1))
            .i(I::I32Shl)
            .i(I::I32Or);
    }

    /// `A + B` (locals) into `X` with its flags (rc_abi::ops::add); `sub` for `A - B`.
    fn add_sub(&mut self, sub: bool) {
        self.i(I::LocalGet(L_A)).i(I::LocalGet(L_B));
        self.i(if sub { I::I32Sub } else { I::I32Add });
        self.i(I::LocalSet(L_X));
        // CY
        if sub {
            self.i(I::LocalGet(L_A)).i(I::LocalGet(L_B)).i(I::I32LtU);
        } else {
            self.i(I::LocalGet(L_X)).i(I::LocalGet(L_A)).i(I::I32LtU);
        }
        self.i(I::I32Const(3)).i(I::I32Shl);
        // OV
        self.i(I::LocalGet(L_A)).i(I::LocalGet(L_B)).i(I::I32Xor);
        if !sub {
            self.i(I::I32Const(-1)).i(I::I32Xor);
        }
        self.i(I::LocalGet(L_A))
            .i(I::LocalGet(L_X))
            .i(I::I32Xor)
            .i(I::I32And)
            .i(I::I32Const(31))
            .i(I::I32ShrU)
            .i(I::I32Const(2))
            .i(I::I32Shl)
            .i(I::I32Or);
        self.zs(L_X);
        self.i(I::I32Or).i(I::LocalSet(L_Y));
        self.set_flags(Z | S | OV | CY, L_Y);
    }

    /// The flags of a logical result in `X`: Z S, OV cleared, CY kept.
    fn logic(&mut self) {
        self.zs(L_X);
        self.i(I::LocalSet(L_Y));
        self.set_flags(Z | S | OV, L_Y);
    }

    /// Pushes condition `c` (0 or 1), as rc_abi::Cpu::cond.
    fn cond(&mut self, c: u8) {
        let flag = |s: &mut F, m: i32| {
            s.i(I::LocalGet(L_CPU))
                .i(I::I32Load(mem(offset::PSW as u64, 2)))
                .i(I::I32Const(m))
                .i(I::I32And)
                .i(I::I32Const(0))
                .i(I::I32Ne);
        };
        match c & 7 {
            0 => flag(self, OV),
            1 => flag(self, CY),
            2 => flag(self, Z),
            3 => flag(self, CY | Z),
            4 => flag(self, S),
            5 => {
                self.i(I::I32Const(1));
            }
            6 => {
                flag(self, OV);
                flag(self, S);
                self.i(I::I32Xor);
            }
            _ => {
                flag(self, OV);
                flag(self, S);
                self.i(I::I32Xor);
                flag(self, Z);
                self.i(I::I32Or);
            }
        }
        if c & 8 != 0 {
            self.i(I::I32Const(1)).i(I::I32Xor);
        }
    }

    /// `cpu.pc = X`, `timing = 0`, `cycles += Y` (locals; Y as i32).
    fn finish(&mut self, timing: Option<u32>) {
        self.i(I::LocalGet(L_CPU))
            .i(I::LocalGet(L_X))
            .i(I::I32Store(mem(offset::PC as u64, 2)));
        self.i(I::LocalGet(L_CPU));
        match timing {
            Some(l) => self.i(I::LocalGet(l)),
            None => self.i(I::I32Const(0)),
        };
        self.i(I::I32Store(mem(offset::TIMING as u64, 2)));
        self.i(I::LocalGet(L_CPU))
            .i(I::LocalGet(L_CPU))
            .i(I::I64Load(mem(offset::CYCLES as u64, 3)))
            .i(I::LocalGet(L_Y))
            .i(I::I64ExtendI32U)
            .i(I::I64Add)
            .i(I::I64Store(mem(offset::CYCLES as u64, 3)));
    }

    /// The service when `cycles` reached the deadline; leaves when it says so.
    fn serve(&mut self) {
        self.i(I::LocalGet(L_CPU))
            .i(I::I64Load(mem(offset::CYCLES as u64, 3)))
            .i(I::LocalGet(L_CPU))
            .i(I::I64Load(mem(offset::DEADLINE as u64, 3)))
            .i(I::I64GeU)
            .i(I::If(BlockType::Empty))
            .i(I::LocalGet(L_M))
            .i(I::LocalGet(L_HELPERS))
            .i(I::I32Load(mem(4, 2)))
            .i(I::CallIndirect {
                type_index: T_SERVICE,
                table_index: 0,
            })
            .i(I::I32Const(LEAVE))
            .i(I::I32Eq)
            .i(I::If(BlockType::Empty))
            .i(I::Return)
            .i(I::End)
            .i(I::End);
    }

    /// The step helper for the instruction (`raw`) at `L_BASE + d`; its answer in `L_R`; leaves
    /// when it says so.
    fn step(&mut self, d: u32, raw: u32) {
        self.i(I::LocalGet(L_M))
            .i(I::LocalGet(L_BASE))
            .i(I::I32Const(d as i32))
            .i(I::I32Add)
            .i(I::I32Const(raw as i32))
            .i(I::LocalGet(L_HELPERS))
            .i(I::I32Load(mem(0, 2)))
            .i(I::CallIndirect {
                type_index: T_STEP,
                table_index: 0,
            })
            .i(I::LocalTee(L_R))
            .i(I::I32Const(LEAVE))
            .i(I::I32Eq)
            .i(I::If(BlockType::Empty))
            .i(I::Return)
            .i(I::End);
    }
}

/// The two halfwords of the instruction at ROM offset `o`.
fn raw(rom: &[u8], mask: u32, o: u32) -> u32 {
    let h = |a: u32| {
        let a = (a & mask) as usize;
        u32::from(u16::from_le_bytes([rom[a], rom[a + 1]]))
    };
    h(o) | h(o + 2) << 16
}

/// The instruction `i` at `L_BASE + d` done here when it touches only the CPU's registers and
/// flags (as `Machine::exec_op`): leaves the next pc in `X`. False for the rest.
fn inline(f: &mut F, d: u32, i: Insn) -> bool {
    let imm = i.imm;
    let pc_plus = |f: &mut F, k: i32| {
        f.i(I::LocalGet(L_BASE))
            .i(I::I32Const(d as i32 + k))
            .i(I::I32Add);
    };
    let one = |f: &mut F| {
        f.i(I::I32Const(1)).i(I::LocalSet(L_Y));
    };
    match i.op {
        Op::Mov => {
            f.reg(i.reg1);
            f.i(I::LocalSet(L_X));
            f.set_reg(i.reg2, L_X);
        }
        Op::MovImm => {
            f.i(I::I32Const(imm)).i(I::LocalSet(L_X));
            f.set_reg(i.reg2, L_X);
        }
        Op::Movea | Op::Movhi => {
            f.reg(i.reg1);
            let k = if i.op == Op::Movea {
                imm
            } else {
                ((imm as u32) << 16) as i32
            };
            f.i(I::I32Const(k)).i(I::I32Add).i(I::LocalSet(L_X));
            f.set_reg(i.reg2, L_X);
        }
        Op::Add | Op::Sub | Op::Cmp | Op::AddImm | Op::CmpImm | Op::Addi => {
            match i.op {
                Op::Add | Op::Sub | Op::Cmp => {
                    f.reg(i.reg2);
                    f.i(I::LocalSet(L_A));
                    f.reg(i.reg1);
                    f.i(I::LocalSet(L_B));
                }
                Op::Addi => {
                    f.reg(i.reg1);
                    f.i(I::LocalSet(L_A));
                    f.i(I::I32Const(imm)).i(I::LocalSet(L_B));
                }
                _ => {
                    f.reg(i.reg2);
                    f.i(I::LocalSet(L_A));
                    f.i(I::I32Const(imm)).i(I::LocalSet(L_B));
                }
            }
            f.add_sub(matches!(i.op, Op::Sub | Op::Cmp | Op::CmpImm));
            if !matches!(i.op, Op::Cmp | Op::CmpImm) {
                f.set_reg(i.reg2, L_X);
            }
        }
        Op::Or | Op::And | Op::Xor | Op::Ori | Op::Andi | Op::Xori | Op::Not => {
            match i.op {
                Op::Or | Op::And | Op::Xor => {
                    f.reg(i.reg2);
                    f.reg(i.reg1);
                }
                Op::Not => {
                    f.reg(i.reg1);
                    f.i(I::I32Const(-1));
                }
                _ => {
                    f.reg(i.reg1);
                    f.i(I::I32Const(imm));
                }
            }
            f.i(match i.op {
                Op::Or | Op::Ori => I::I32Or,
                Op::And | Op::Andi => I::I32And,
                _ => I::I32Xor,
            });
            f.i(I::LocalSet(L_X));
            f.logic();
            f.set_reg(i.reg2, L_X);
        }
        Op::ShlImm | Op::ShrImm | Op::SarImm => {
            let n = (imm as u32) & 31;
            f.reg(i.reg2);
            f.i(I::LocalTee(L_A));
            f.i(I::I32Const(n as i32));
            f.i(match i.op {
                Op::ShlImm => I::I32Shl,
                Op::ShrImm => I::I32ShrU,
                _ => I::I32ShrS,
            });
            f.i(I::LocalSet(L_X));
            f.zs(L_X);
            if n != 0 {
                // CY: the last bit shifted out.
                let out = if i.op == Op::ShlImm { 32 - n } else { n - 1 };
                f.i(I::LocalGet(L_A))
                    .i(I::I32Const(out as i32))
                    .i(I::I32ShrU)
                    .i(I::I32Const(1))
                    .i(I::I32And)
                    .i(I::I32Const(3))
                    .i(I::I32Shl)
                    .i(I::I32Or);
            }
            f.i(I::LocalSet(L_Y));
            f.set_flags(Z | S | OV | CY, L_Y);
            f.set_reg(i.reg2, L_X);
        }
        Op::Setf => {
            f.cond(imm as u8);
            f.i(I::LocalSet(L_X));
            f.set_reg(i.reg2, L_X);
        }
        Op::Jr | Op::Jal => {
            if i.op == Op::Jal {
                pc_plus(f, 4);
                f.i(I::LocalSet(L_X));
                f.set_reg(31, L_X);
            }
            pc_plus(f, imm);
            f.i(I::I32Const(-2)).i(I::I32And).i(I::LocalSet(L_X));
            f.i(I::I32Const(3)).i(I::LocalSet(L_Y));
            f.finish(None);
            return true;
        }
        Op::Bcond if imm >= 0 => {
            // (Backward branches go to the step helper: they may close a waiting loop.)
            pc_plus(f, imm);
            f.i(I::I32Const(-2)).i(I::I32And);
            pc_plus(f, i.len as i32);
            f.cond(i.cond);
            f.i(I::LocalTee(L_A));
            f.i(I::Select).i(I::LocalSet(L_X));
            f.i(I::I32Const(3))
                .i(I::I32Const(1))
                .i(I::LocalGet(L_A))
                .i(I::Select)
                .i(I::LocalSet(L_Y));
            f.finish(None);
            return true;
        }
        _ => return false,
    }
    pc_plus(f, i.len as i32);
    f.i(I::LocalSet(L_X));
    one(f);
    f.finish(None);
    true
}

fn is_memory(op: Op) -> bool {
    matches!(
        op,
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
    )
}

/// A load or store: WRAM done here (as `Machine::exec_op`), the rest by the step helper. Leaves
/// the next pc in `L_R`.
fn memory(f: &mut F, d: u32, i: Insn, raw: u32) {
    let (size, store) = match i.op {
        Op::LdB | Op::InB => (1, false),
        Op::LdH | Op::InH => (2, false),
        Op::LdW | Op::InW => (4, false),
        Op::StB | Op::OutB => (1, true),
        Op::StH | Op::OutH => (2, true),
        _ => (4, true),
    };
    // The address, and whether it is in WRAM (area 5).
    f.reg(i.reg1);
    f.i(I::I32Const(i.imm)).i(I::I32Add).i(I::LocalTee(L_A));
    f.i(I::I32Const(24))
        .i(I::I32ShrU)
        .i(I::I32Const(7))
        .i(I::I32And)
        .i(I::I32Const(5))
        .i(I::I32Eq)
        .i(I::If(BlockType::Empty));
    // The place in WRAM.
    f.i(I::LocalGet(L_WRAM))
        .i(I::LocalGet(L_A))
        .i(I::I32Const(0xffff & !(size - 1)))
        .i(I::I32And)
        .i(I::I32Add)
        .i(I::LocalSet(L_B));
    // The timing state.
    f.i(I::LocalGet(L_CPU))
        .i(I::I32Load(mem(offset::TIMING as u64, 2)))
        .i(I::LocalSet(L_Y));
    if store {
        f.i(I::LocalGet(L_B));
        f.reg(i.reg2);
        f.i(match size {
            1 => I::I32Store8(mem(0, 0)),
            2 => I::I32Store16(mem(0, 0)),
            _ => I::I32Store(mem(0, 0)),
        });
        // Stores: one cycle for the first two in a row, four after that.
        f.i(I::LocalGet(L_Y))
            .i(I::I32Const(8))
            .i(I::I32ShrU)
            .i(I::I32Const(0xff))
            .i(I::I32And)
            .i(I::I32Const(1))
            .i(I::I32Add)
            .i(I::LocalSet(L_B));
        // At most 255 in a row.
        f.i(I::LocalGet(L_B))
            .i(I::I32Const(0xff))
            .i(I::LocalGet(L_B))
            .i(I::I32Const(0xff))
            .i(I::I32LtU)
            .i(I::Select)
            .i(I::LocalSet(L_B));
        f.i(I::I32Const(4))
            .i(I::I32Const(1))
            .i(I::LocalGet(L_B))
            .i(I::I32Const(2))
            .i(I::I32GtU)
            .i(I::Select)
            .i(I::LocalSet(L_Y));
        f.i(I::LocalGet(L_B))
            .i(I::I32Const(8))
            .i(I::I32Shl)
            .i(I::LocalSet(L_B));
    } else {
        f.i(I::LocalGet(L_B));
        f.i(match (size, i.op) {
            (1, Op::LdB) => I::I32Load8S(mem(0, 0)),
            (1, _) => I::I32Load8U(mem(0, 0)),
            (2, Op::LdH) => I::I32Load16S(mem(0, 0)),
            (2, _) => I::I32Load16U(mem(0, 0)),
            _ => I::I32Load(mem(0, 0)),
        });
        f.i(I::LocalSet(L_X));
        f.set_reg(i.reg2, L_X);
        // Loads: five cycles alone, four right after another load.
        f.i(I::I32Const(4))
            .i(I::I32Const(5))
            .i(I::LocalGet(L_Y))
            .i(I::I32Const(1))
            .i(I::I32And)
            .i(I::Select)
            .i(I::LocalSet(L_Y));
        f.i(I::I32Const(1)).i(I::LocalSet(L_B));
    }
    f.i(I::LocalGet(L_BASE))
        .i(I::I32Const((d + i.len) as i32))
        .i(I::I32Add)
        .i(I::LocalSet(L_X));
    f.finish(Some(L_B));
    f.serve();
    f.i(I::LocalGet(L_X)).i(I::LocalSet(L_R));
    f.i(I::Else);
    f.step(d, raw);
    f.i(I::End);
}

/// One function's body.
fn function(rom: &[u8], map: &CodeMap, blocks: &[u32]) -> Function {
    let mut f = F {
        f: Function::new([(6, ValType::I32)]),
    };
    let n = blocks.len() as u32;
    let lo = blocks[0];
    let hi = *blocks.last().unwrap();
    // pc as entered
    f.i(I::LocalGet(L_PC)).i(I::LocalSet(L_BASE));
    f.i(I::Loop(BlockType::Empty));
    f.i(I::Block(BlockType::Empty)); // exit
    for _ in 0..n {
        f.i(I::Block(BlockType::Empty));
    }
    // The dispatch: code in the ROM's area, at one of the blocks.
    f.i(I::LocalGet(L_BASE))
        .i(I::I32Const(24))
        .i(I::I32ShrU)
        .i(I::I32Const(7))
        .i(I::I32And)
        .i(I::I32Const(7))
        .i(I::I32Ne)
        .i(I::BrIf(n));
    let mut targets = vec![n; ((hi - lo) / 2 + 1) as usize];
    for (k, &b) in blocks.iter().enumerate() {
        targets[((b - lo) / 2) as usize] = k as u32;
    }
    f.i(I::LocalGet(L_BASE))
        .i(I::I32Const(map.mask as i32))
        .i(I::I32And)
        .i(I::I32Const(lo as i32))
        .i(I::I32Sub)
        .i(I::LocalTee(L_A))
        .i(I::I32Const(1))
        .i(I::I32And)
        .i(I::BrIf(n))
        .i(I::LocalGet(L_A))
        .i(I::I32Const(1))
        .i(I::I32ShrU)
        .i(I::BrTable(Cow::Owned(targets), n));
    for (k, &b) in blocks.iter().enumerate() {
        f.i(I::End);
        let to_loop = n - k as u32; // the loop's depth from here
        let body = map.block(b);
        for (j, &(at, i)) in body.iter().enumerate() {
            let d = at.wrapping_sub(b) & map.mask;
            let last = j + 1 == body.len();
            let r = raw(rom, map.mask, at);
            if inline(&mut f, d, i) {
                f.serve();
                if last {
                    f.i(I::LocalGet(L_X))
                        .i(I::LocalSet(L_BASE))
                        .i(I::Br(to_loop));
                }
                continue;
            }
            if is_memory(i.op) {
                memory(&mut f, d, i, r);
            } else {
                f.step(d, r);
            }
            if last {
                f.i(I::LocalGet(L_R))
                    .i(I::LocalSet(L_BASE))
                    .i(I::Br(to_loop));
            } else if is_memory(i.op) || matches!(i.op, Op::BitString(_)) {
                // Control may have changed (a hardware store; a bit string stopped by an
                // interrupt): dispatch again unless it goes on here.
                f.i(I::LocalGet(L_R))
                    .i(I::LocalGet(L_BASE))
                    .i(I::I32Const((d + i.len) as i32))
                    .i(I::I32Add)
                    .i(I::I32Ne)
                    .i(I::If(BlockType::Empty))
                    .i(I::LocalGet(L_R))
                    .i(I::LocalSet(L_BASE))
                    .i(I::Br(to_loop + 1))
                    .i(I::End);
            }
        }
    }
    f.i(I::End); // exit
    f.i(I::Return);
    f.i(I::End); // loop
    f.i(I::End);
    f.f
}

/// The code map of `rom` as a module.
pub fn compile(rom: &[u8], map: &CodeMap) -> Vec<u8> {
    let functions = rc_discover::functions(map);
    let mut types = TypeSection::new();
    types.ty().function([ValType::I32; 5], []);
    types.ty().function([ValType::I32; 3], [ValType::I32]);
    types.ty().function([ValType::I32], [ValType::I32]);
    let mut imports = ImportSection::new();
    imports.import(
        "env",
        "memory",
        EntityType::Memory(MemoryType {
            minimum: 1,
            maximum: None,
            memory64: false,
            shared: false,
            page_size_log2: None,
        }),
    );
    imports.import(
        "env",
        "table",
        EntityType::Table(TableType {
            element_type: RefType::FUNCREF,
            minimum: 1,
            maximum: None,
            table64: false,
            shared: false,
        }),
    );
    imports.import(
        "env",
        "table_base",
        EntityType::Global(GlobalType {
            val_type: ValType::I32,
            mutable: false,
            shared: false,
        }),
    );
    let mut funcs = FunctionSection::new();
    let mut code = CodeSection::new();
    let mut entries = Vec::new();
    for (k, (_, blocks)) in functions.iter().enumerate() {
        funcs.function(T_FN);
        code.function(&function(rom, map, blocks));
        for &b in blocks {
            entries.extend_from_slice(&b.to_le_bytes());
            entries.extend_from_slice(&(k as u32).to_le_bytes());
        }
    }
    let mut elems = ElementSection::new();
    let indices: Vec<u32> = (0..functions.len() as u32).collect();
    elems.active(
        Some(0),
        &ConstExpr::global_get(0),
        Elements::Functions(Cow::Owned(indices)),
    );
    let mut module = Module::new();
    module
        .section(&types)
        .section(&imports)
        .section(&funcs)
        .section(&elems)
        .section(&code)
        .section(&CustomSection {
            name: Cow::Borrowed("rc.entries"),
            data: Cow::Owned(entries),
        });
    module.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_discover::trace::Trace;

    #[allow(clippy::unusual_byte_groupings)]
    #[test]
    fn the_module_validates_and_is_deterministic() {
        let mut rom = vec![0xffu8; 0x1_0000];
        // mov 1, r2; ld.w 0[r1], r3; bnz back; halt; jmp [r31]
        for (k, h) in [
            0x4041u16,
            0xcc61,
            0x0000,
            0b100_1010_1_1111_1010,
            0x1a << 10,
            0x06 << 10 | 31,
        ]
        .iter()
        .enumerate()
        {
            rom[k * 2..k * 2 + 2].copy_from_slice(&h.to_le_bytes());
        }
        let d: i32 = -0xfff0;
        rom[0xfff0..0xfff2]
            .copy_from_slice(&(0x2a << 10 | ((d >> 16) as u16 & 0x3ff)).to_le_bytes());
        rom[0xfff2..0xfff4].copy_from_slice(&(d as u16).to_le_bytes());
        let map = rc_discover::discover(&rom, &[], &Trace::default());
        let m = compile(&rom, &map);
        wasmparser::Validator::new().validate_all(&m).unwrap();
        assert_eq!(m, compile(&rom, &map));
    }
}
