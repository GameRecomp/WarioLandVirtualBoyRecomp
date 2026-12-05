// SPDX-License-Identifier: MIT
//! Lifted code as native machine code with Cranelift (docs/PLAN.md, M7): what the converter makes
//! on the player's machine, no Rust compiler needed.
//!
//! The same functions and blocks as `rc-emit-rust` (`rc_discover::functions`), and the same shape:
//! a function is `loop { match pc }` over its blocks. Native code does the dispatch between blocks;
//! an instruction is one call of the runtime's step helper with the instruction's two halfwords as
//! a constant (`rc_runtime::native`): it decodes them as the interpreter does, runs the executor
//! (`Machine::exec`, the code lifted Rust and the interpreter run) and the runtime's service when
//! it is due, and returns the next `pc`, or 1 when control must go back to the dispatcher. So the
//! three ways of running the game agree by construction; the frame hashes of a recorded session
//! check it.
//!
//! A native function is `extern "C" fn(machine, helpers, pc, cpu, wram)`: the helper table comes as an
//! argument, so the blob is position independent and needs no relocation. Its format:
//!
//! ```text
//! 0   "RCV810NB"
//! 8   format (2)
//! 12  target id (Target::id)
//! 16  ROM mask (the image's size minus one)
//! 20  function count F
//! 24  block count B
//! 28  offset of the code from the start of the blob (64-aligned)
//! 32  code size
//! 36  functions: F × (entry's ROM offset, offset in the code)
//!     blocks: B × (ROM offset, function index)
//!     zeros up to the code, then the code
//! ```
//!
//! The output is a function of the input only.

use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::{
    self, condcodes::IntCC, types, AbiParam, InstBuilder, Signature, UserFuncName,
};
use cranelift_codegen::isa::OwnedTargetIsa;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::Context;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Switch};
use rc_abi::offset;
use rc_discover::CodeMap;
use rc_v810::Op;
use std::collections::HashMap;

pub const MAGIC: &[u8; 8] = b"RCV810NB";
pub const FORMAT: u32 = 2;
/// What the step helper returns when control must go back to the dispatcher (no `pc` is odd).
pub const LEAVE: u32 = 1;

/// The machines and calling conventions code is made for (the toolchain's numbering).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// x86-64 with the System V ABI: Linux, macOS on Intel.
    X64SysV,
    /// x86-64 Windows.
    X64Windows,
    /// ARM64 macOS and iOS.
    Arm64Apple,
    /// ARM64 Linux and Android.
    Arm64Linux,
    /// ARM64 Windows.
    Arm64Windows,
}

impl Target {
    pub const ALL: [Target; 5] = [
        Target::X64SysV,
        Target::X64Windows,
        Target::Arm64Apple,
        Target::Arm64Linux,
        Target::Arm64Windows,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Target::X64SysV => "x86_64-sysv",
            Target::X64Windows => "x86_64-windows",
            Target::Arm64Apple => "arm64-apple",
            Target::Arm64Linux => "arm64-linux",
            Target::Arm64Windows => "arm64-windows",
        }
    }

    pub fn from_name(s: &str) -> Option<Target> {
        Target::ALL.into_iter().find(|t| t.name() == s)
    }

    pub fn id(self) -> u32 {
        match self {
            Target::X64SysV => 1,
            Target::X64Windows => 2,
            Target::Arm64Apple => 3,
            Target::Arm64Linux => 4,
            Target::Arm64Windows => 6,
        }
    }

    fn triple(self) -> &'static str {
        match self {
            Target::X64SysV => "x86_64-unknown-linux-gnu",
            Target::X64Windows => "x86_64-pc-windows-msvc",
            Target::Arm64Apple => "aarch64-apple-darwin",
            Target::Arm64Linux => "aarch64-unknown-linux-gnu",
            // Plain integer and pointer calls only: AAPCS64, as Windows on ARM64 has it (and
            // Cranelift never allocates x18, which Windows keeps for the thread).
            Target::Arm64Windows => "aarch64-unknown-linux-gnu",
        }
    }

    /// The machine this program runs on, if it is one of the targets.
    pub fn host() -> Option<Target> {
        if cfg!(target_arch = "x86_64") {
            Some(if cfg!(windows) {
                Target::X64Windows
            } else {
                Target::X64SysV
            })
        } else if cfg!(target_arch = "aarch64") {
            Some(if cfg!(target_vendor = "apple") {
                Target::Arm64Apple
            } else if cfg!(windows) {
                Target::Arm64Windows
            } else {
                Target::Arm64Linux
            })
        } else {
            None
        }
    }

    /// The targets a system's packages carry code for.
    pub fn for_system(system: &str) -> &'static [Target] {
        match system {
            "linux" => &[Target::X64SysV],
            "linux-arm64" => &[Target::Arm64Linux],
            "windows" => &[Target::X64Windows],
            "windows-arm64" => &[Target::Arm64Windows],
            // A universal shell: Apple silicon and Intel.
            "macos" => &[Target::Arm64Apple, Target::X64SysV],
            "ios" => &[Target::Arm64Apple],
            "android" => &[Target::Arm64Linux, Target::X64SysV],
            // The Switch's AArch64 has Linux's calling convention, and the code calls nothing of
            // the system's: the Linux code runs as it is.
            "switch" => &[Target::Arm64Linux],
            _ => &[],
        }
    }
}

fn isa(target: Target) -> Result<OwnedTargetIsa, String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", target.name());
    let mut b = settings::builder();
    for (k, v) in [
        ("opt_level", "speed"),
        ("enable_verifier", "false"),
        ("enable_probestack", "true"),
        ("probestack_strategy", "inline"),
        ("is_pic", "false"),
    ] {
        b.set(k, v).map_err(|e| err(&e))?;
    }
    cranelift_codegen::isa::lookup_by_name(target.triple())
        .map_err(|e| err(&e))?
        .finish(settings::Flags::new(b))
        .map_err(|e| err(&e))
}

/// The two halfwords of the instruction at ROM offset `o`.
fn raw(rom: &[u8], mask: u32, o: u32) -> u32 {
    let h = |a: u32| {
        let a = (a & mask) as usize;
        u32::from(u16::from_le_bytes([rom[a], rom[a + 1]]))
    };
    h(o) | h(o + 2) << 16
}

/// One function's machine code.
fn function(
    isa: &OwnedTargetIsa,
    rom: &[u8],
    map: &CodeMap,
    blocks: &[u32],
    fctx: &mut FunctionBuilderContext,
) -> Result<Vec<u8>, String> {
    let ptr = isa.pointer_type();
    let call_conv = isa.default_call_conv();
    let mut sig = Signature::new(call_conv);
    sig.params.push(AbiParam::new(ptr)); // the machine
    sig.params.push(AbiParam::new(ptr)); // the helper table
    sig.params.push(AbiParam::new(types::I32)); // pc
    sig.params.push(AbiParam::new(ptr)); // the CPU state (rc_abi::Cpu)
    sig.params.push(AbiParam::new(ptr)); // WRAM (64 KiB)
    let mut service = Signature::new(call_conv);
    service.params.push(AbiParam::new(ptr));
    service.returns.push(AbiParam::new(types::I32));
    let mut step = Signature::new(call_conv);
    step.params.push(AbiParam::new(ptr));
    step.params.push(AbiParam::new(types::I32));
    step.params.push(AbiParam::new(types::I32));
    step.returns.push(AbiParam::new(types::I32));

    let mut func = ir::Function::with_name_signature(UserFuncName::default(), sig);
    let mut b = FunctionBuilder::new(&mut func, fctx);
    let step_ref = b.import_signature(step);
    let service_ref = b.import_signature(service);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    let dispatch = b.create_block();
    b.append_block_param(dispatch, types::I32);
    let ret = b.create_block();
    let ir_blocks: HashMap<u32, ir::Block> = blocks
        .iter()
        .map(|&o| {
            let blk = b.create_block();
            b.append_block_param(blk, types::I32);
            (o, blk)
        })
        .collect();

    b.switch_to_block(entry);
    let (m, table, pc0, cpu, wram) = {
        let p = b.block_params(entry);
        (p[0], p[1], p[2], p[3], p[4])
    };
    let flags = ir::MemFlagsData::trusted();
    let step_fn = b.ins().load(ptr, flags, table, 0);
    let service_fn = b
        .ins()
        .load(ptr, flags, table, i32::from(ptr.bytes() as u8));
    b.ins().jump(dispatch, &[pc0.into()]);

    // The dispatch: code in the ROM's area, at one of this function's blocks.
    b.switch_to_block(dispatch);
    let pc = b.block_params(dispatch)[0];
    let area = b.ins().ushr_imm_u(pc, 24);
    let area = b.ins().band_imm_u(area, 7);
    let in_rom = b.ins().icmp_imm_u(IntCC::Equal, area, 7);
    let select = b.create_block();
    b.ins().brif(in_rom, select, &[], ret, &[]);
    b.switch_to_block(select);
    let key = b.ins().band_imm_u(pc, i64::from(map.mask));
    // Each block takes the pc it runs at (the mirror the code runs in).
    let mut targets = Vec::new();
    for &o in blocks {
        let tramp = b.create_block();
        targets.push((o, tramp));
    }
    let mut sw = Switch::new();
    for &(o, t) in &targets {
        sw.set_entry(u128::from(o), t);
    }
    sw.emit(&mut b, key, ret);
    for &(o, t) in &targets {
        b.switch_to_block(t);
        b.ins().jump(ir_blocks[&o], &[pc.into()]);
    }

    for &o in blocks {
        let blk = ir_blocks[&o];
        b.switch_to_block(blk);
        let base = b.block_params(blk)[0];
        let body = map.block(o);
        for (n, &(at, i)) in body.iter().enumerate() {
            let d = at.wrapping_sub(o) & map.mask;
            let ipc = if d == 0 {
                base
            } else {
                b.ins().iadd_imm_s(base, i64::from(d))
            };
            let last = n + 1 == body.len();
            if let Some(next) = inline(&mut b, cpu, ipc, at, i) {
                // The service, when the hardware is due (nothing else can make it due here).
                let cyc = b.ins().load(types::I64, flags, cpu, offset::CYCLES as i32);
                let dl = b
                    .ins()
                    .load(types::I64, flags, cpu, offset::DEADLINE as i32);
                let due = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, cyc, dl);
                let serve = b.create_block();
                let after = b.create_block();
                b.ins().brif(due, serve, &[], after, &[]);
                b.switch_to_block(serve);
                let call = b.ins().call_indirect(service_ref, service_fn, &[m]);
                let res = b.inst_results(call)[0];
                let leave = b.ins().icmp_imm_u(IntCC::Equal, res, i64::from(LEAVE));
                b.ins().brif(leave, ret, &[], after, &[]);
                b.switch_to_block(after);
                if last {
                    b.ins().jump(dispatch, &[next.into()]);
                }
                continue;
            }
            let r = b
                .ins()
                .iconst(types::I32, i64::from(raw(rom, map.mask, at)));
            if is_memory(i.op) {
                // WRAM in native code, the rest of the bus through the step helper.
                let base_r = reg(&mut b, cpu, i.reg1);
                let addr = b.ins().iadd_imm_s(base_r, i64::from(i.imm));
                let area = b.ins().ushr_imm_u(addr, 24);
                let area = b.ins().band_imm_u(area, 7);
                let is_wram = b.ins().icmp_imm_u(IntCC::Equal, area, 5);
                let fast = b.create_block();
                let slow = b.create_block();
                let join = b.create_block();
                b.append_block_param(join, types::I32);
                b.ins().brif(is_wram, fast, &[], slow, &[]);
                b.switch_to_block(fast);
                let next = wram_access(&mut b, cpu, wram, ipc, addr, i);
                let cyc = b.ins().load(types::I64, flags, cpu, offset::CYCLES as i32);
                let dl = b
                    .ins()
                    .load(types::I64, flags, cpu, offset::DEADLINE as i32);
                let due = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, cyc, dl);
                let serve = b.create_block();
                b.ins().brif(due, serve, &[], join, &[next.into()]);
                b.switch_to_block(serve);
                let call = b.ins().call_indirect(service_ref, service_fn, &[m]);
                let res = b.inst_results(call)[0];
                let leave = b.ins().icmp_imm_u(IntCC::Equal, res, i64::from(LEAVE));
                b.ins().brif(leave, ret, &[], join, &[next.into()]);
                b.switch_to_block(slow);
                let call = b.ins().call_indirect(step_ref, step_fn, &[m, ipc, r]);
                let res = b.inst_results(call)[0];
                let leave = b.ins().icmp_imm_u(IntCC::Equal, res, i64::from(LEAVE));
                b.ins().brif(leave, ret, &[], join, &[res.into()]);
                b.switch_to_block(join);
                let next = b.block_params(join)[0];
                if last {
                    b.ins().jump(dispatch, &[next.into()]);
                } else {
                    // A store may have hit the hardware and changed control (the helper's pc).
                    let expect = b.ins().iadd_imm_s(base, i64::from(d + i.len));
                    let same = b.ins().icmp(IntCC::Equal, next, expect);
                    let cont = b.create_block();
                    b.ins().brif(same, cont, &[], dispatch, &[next.into()]);
                    b.switch_to_block(cont);
                }
                continue;
            }
            let call = b.ins().call_indirect(step_ref, step_fn, &[m, ipc, r]);
            let next = b.inst_results(call)[0];
            let leave = b.ins().icmp_imm_u(IntCC::Equal, next, i64::from(LEAVE));
            let go_on = b.create_block();
            b.ins().brif(leave, ret, &[], go_on, &[]);
            b.switch_to_block(go_on);
            if last {
                b.ins().jump(dispatch, &[next.into()]);
            } else if matches!(i.op, Op::BitString(_)) {
                // A bit-string instruction may stop after a word (an interrupt): it runs again.
                let expect = b.ins().iadd_imm_s(base, i64::from(d + i.len));
                let same = b.ins().icmp(IntCC::Equal, next, expect);
                let cont = b.create_block();
                b.ins().brif(same, cont, &[], dispatch, &[next.into()]);
                b.switch_to_block(cont);
            }
        }
    }

    b.switch_to_block(ret);
    b.ins().return_(&[]);
    b.seal_all_blocks();
    b.finalize(isa.frontend_config());

    let mut ctx = Context::for_function(func);
    let code = ctx
        .compile(&**isa, &mut ControlPlane::default())
        .map_err(|e| format!("{:?}", e.inner))?;
    if !code.buffer.relocs().is_empty() {
        return Err("native code with relocations (it must be position independent)".into());
    }
    Ok(code.code_buffer().to_vec())
}

/// The PSW's flags.
const Z: i64 = 1;
const S: i64 = 2;
const OV: i64 = 4;
const CY: i64 = 8;

fn flags_mem() -> ir::MemFlagsData {
    ir::MemFlagsData::trusted()
}

fn reg(b: &mut FunctionBuilder<'_>, cpu: ir::Value, n: u8) -> ir::Value {
    if n == 0 {
        return b.ins().iconst(types::I32, 0);
    }
    b.ins().load(
        types::I32,
        flags_mem(),
        cpu,
        (offset::R + 4 * usize::from(n)) as i32,
    )
}

fn set_reg(b: &mut FunctionBuilder<'_>, cpu: ir::Value, n: u8, v: ir::Value) {
    if n != 0 {
        b.ins()
            .store(flags_mem(), v, cpu, (offset::R + 4 * usize::from(n)) as i32);
    }
}

/// 1 if `c`, else 0 (i32).
fn bit(b: &mut FunctionBuilder<'_>, c: ir::Value) -> ir::Value {
    b.ins().uextend(types::I32, c)
}

/// The PSW with `mask` replaced by `bits`.
fn set_flags(b: &mut FunctionBuilder<'_>, cpu: ir::Value, mask: i64, bits: ir::Value) {
    let p = b
        .ins()
        .load(types::I32, flags_mem(), cpu, offset::PSW as i32);
    let p = b.ins().band_imm_u(p, !mask & 0xffff_ffff);
    let p = b.ins().bor(p, bits);
    b.ins().store(flags_mem(), p, cpu, offset::PSW as i32);
}

/// Z and S of a result.
fn zs(b: &mut FunctionBuilder<'_>, r: ir::Value) -> ir::Value {
    let z = b.ins().icmp_imm_u(IntCC::Equal, r, 0);
    let z = bit(b, z);
    let s = b.ins().ushr_imm_u(r, 31);
    let s = b.ins().ishl_imm_u(s, 1);
    b.ins().bor(z, s)
}

/// `a + b` with its flags (rc_abi::ops::add).
fn add(b: &mut FunctionBuilder<'_>, cpu: ir::Value, a: ir::Value, c: ir::Value) -> ir::Value {
    let r = b.ins().iadd(a, c);
    let cy = b.ins().icmp(IntCC::UnsignedLessThan, r, a);
    let cy = bit(b, cy);
    let cy = b.ins().ishl_imm_u(cy, 3);
    let x = b.ins().bxor(a, c);
    let nx = b.ins().bnot(x);
    let y = b.ins().bxor(a, r);
    let ov = b.ins().band(nx, y);
    let ov = b.ins().ushr_imm_u(ov, 31);
    let ov = b.ins().ishl_imm_u(ov, 2);
    let f = zs(b, r);
    let f = b.ins().bor(f, ov);
    let f = b.ins().bor(f, cy);
    set_flags(b, cpu, Z | S | OV | CY, f);
    r
}

/// `a - b` with its flags (rc_abi::ops::sub).
fn sub(b: &mut FunctionBuilder<'_>, cpu: ir::Value, a: ir::Value, c: ir::Value) -> ir::Value {
    let r = b.ins().isub(a, c);
    let cy = b.ins().icmp(IntCC::UnsignedLessThan, a, c);
    let cy = bit(b, cy);
    let cy = b.ins().ishl_imm_u(cy, 3);
    let x = b.ins().bxor(a, c);
    let y = b.ins().bxor(a, r);
    let ov = b.ins().band(x, y);
    let ov = b.ins().ushr_imm_u(ov, 31);
    let ov = b.ins().ishl_imm_u(ov, 2);
    let f = zs(b, r);
    let f = b.ins().bor(f, ov);
    let f = b.ins().bor(f, cy);
    set_flags(b, cpu, Z | S | OV | CY, f);
    r
}

/// A logical result's flags (rc_abi::ops::logic): Z S, OV cleared, CY kept.
fn logic(b: &mut FunctionBuilder<'_>, cpu: ir::Value, r: ir::Value) -> ir::Value {
    let f = zs(b, r);
    set_flags(b, cpu, Z | S | OV, f);
    r
}

/// A shift by the constant `n` (1–31) with its flags (rc_abi::ops::shl, shr, sar).
fn shift(b: &mut FunctionBuilder<'_>, cpu: ir::Value, op: Op, a: ir::Value, n: u32) -> ir::Value {
    let n = n & 31;
    let (r, out) = match op {
        Op::ShlImm => (
            b.ins().ishl_imm_u(a, i64::from(n)),
            b.ins().ushr_imm_u(a, i64::from((32 - n) & 31)),
        ),
        Op::ShrImm => (
            b.ins().ushr_imm_u(a, i64::from(n)),
            b.ins().ushr_imm_u(a, i64::from(n.wrapping_sub(1) & 31)),
        ),
        _ => (
            b.ins().sshr_imm_u(a, i64::from(n)),
            b.ins().ushr_imm_u(a, i64::from(n.wrapping_sub(1) & 31)),
        ),
    };
    let f = zs(b, r);
    let f = if n == 0 {
        f
    } else {
        let cy = b.ins().band_imm_u(out, 1);
        let cy = b.ins().ishl_imm_u(cy, 3);
        b.ins().bor(f, cy)
    };
    set_flags(b, cpu, Z | S | OV | CY, f);
    r
}

/// Condition `c` (0–15) of the PSW, as rc_abi::Cpu::cond computes it (i8 0 or 1).
fn cond(b: &mut FunctionBuilder<'_>, cpu: ir::Value, c: u8) -> ir::Value {
    let p = b
        .ins()
        .load(types::I32, flags_mem(), cpu, offset::PSW as i32);
    let flag = |b: &mut FunctionBuilder<'_>, m: i64| {
        let v = b.ins().band_imm_u(p, m);
        b.ins().icmp_imm_u(IntCC::NotEqual, v, 0)
    };
    let t = match c & 7 {
        0 => flag(b, OV),
        1 => flag(b, CY),
        2 => flag(b, Z),
        3 => {
            let v = b.ins().band_imm_u(p, CY | Z);
            b.ins().icmp_imm_u(IntCC::NotEqual, v, 0)
        }
        4 => flag(b, S),
        5 => b.ins().iconst(types::I8, 1),
        6 | 7 => {
            let ov = flag(b, OV);
            let s = flag(b, S);
            let lt = b.ins().bxor(ov, s);
            if c & 7 == 6 {
                lt
            } else {
                let z = flag(b, Z);
                b.ins().bor(lt, z)
            }
        }
        _ => unreachable!(),
    };
    if c & 8 != 0 {
        b.ins().bxor_imm_u(t, 1)
    } else {
        t
    }
}

/// The instruction `i` at `pc` (ROM offset `at`) done in native code, when it touches only the
/// CPU's registers and flags: its effect, `pc`, its cycles and the timing state, exactly as
/// `Machine::exec_op`; the next `pc`. None for the rest (the step helper does them).
fn inline(
    b: &mut FunctionBuilder<'_>,
    cpu: ir::Value,
    pc: ir::Value,
    _at: u32,
    i: rc_v810::Insn,
) -> Option<ir::Value> {
    let imm = i.imm as u32;
    let c = |b: &mut FunctionBuilder<'_>, v: u32| b.ins().iconst(types::I32, i64::from(v));
    let mut cycles: ir::Value = b.ins().iconst(types::I64, 1);
    let mut next = None;
    match i.op {
        Op::Mov => {
            let v = reg(b, cpu, i.reg1);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::MovImm => {
            let v = c(b, imm);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::Movea | Op::Movhi => {
            let a = reg(b, cpu, i.reg1);
            let k = if i.op == Op::Movea { imm } else { imm << 16 };
            let v = b.ins().iadd_imm_s(a, i64::from(k as i32));
            set_reg(b, cpu, i.reg2, v);
        }
        Op::Add | Op::Sub | Op::Cmp => {
            let (x, y) = (reg(b, cpu, i.reg2), reg(b, cpu, i.reg1));
            let v = if i.op == Op::Add {
                add(b, cpu, x, y)
            } else {
                sub(b, cpu, x, y)
            };
            if i.op != Op::Cmp {
                set_reg(b, cpu, i.reg2, v);
            }
        }
        Op::AddImm | Op::CmpImm => {
            let x = reg(b, cpu, i.reg2);
            let y = c(b, imm);
            let v = if i.op == Op::AddImm {
                add(b, cpu, x, y)
            } else {
                sub(b, cpu, x, y)
            };
            if i.op == Op::AddImm {
                set_reg(b, cpu, i.reg2, v);
            }
        }
        Op::Addi => {
            let x = reg(b, cpu, i.reg1);
            let y = c(b, imm);
            let v = add(b, cpu, x, y);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::Or | Op::And | Op::Xor => {
            let (x, y) = (reg(b, cpu, i.reg2), reg(b, cpu, i.reg1));
            let r = match i.op {
                Op::Or => b.ins().bor(x, y),
                Op::And => b.ins().band(x, y),
                _ => b.ins().bxor(x, y),
            };
            let v = logic(b, cpu, r);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::Not => {
            let x = reg(b, cpu, i.reg1);
            let r = b.ins().bnot(x);
            let v = logic(b, cpu, r);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::Ori | Op::Andi | Op::Xori => {
            let x = reg(b, cpu, i.reg1);
            let y = c(b, imm);
            let r = match i.op {
                Op::Ori => b.ins().bor(x, y),
                Op::Andi => b.ins().band(x, y),
                _ => b.ins().bxor(x, y),
            };
            let v = logic(b, cpu, r);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::ShlImm | Op::ShrImm | Op::SarImm => {
            let x = reg(b, cpu, i.reg2);
            let v = shift(b, cpu, i.op, x, imm);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::Setf => {
            let t = cond(b, cpu, imm as u8);
            let v = b.ins().uextend(types::I32, t);
            set_reg(b, cpu, i.reg2, v);
        }
        Op::Jr | Op::Jal => {
            if i.op == Op::Jal {
                let ret = b.ins().iadd_imm_s(pc, 4);
                set_reg(b, cpu, 31, ret);
            }
            let t = b.ins().iadd_imm_s(pc, i64::from(i.imm));
            next = Some(b.ins().band_imm_u(t, 0xffff_fffe));
            cycles = b.ins().iconst(types::I64, 3);
        }
        Op::Bcond => {
            // A branch taken backwards may close a waiting loop: the step helper (crate idle).
            if i.imm < 0 {
                return None;
            }
            let t = cond(b, cpu, i.cond);
            let target = b.ins().iadd_imm_s(pc, i64::from(i.imm));
            let target = b.ins().band_imm_u(target, 0xffff_fffe);
            let fall = b.ins().iadd_imm_s(pc, i64::from(i.len));
            next = Some(b.ins().select(t, target, fall));
            let three = b.ins().iconst(types::I64, 3);
            let one = b.ins().iconst(types::I64, 1);
            cycles = b.ins().select(t, three, one);
        }
        _ => return None,
    }
    let next = next.unwrap_or_else(|| b.ins().iadd_imm_s(pc, i64::from(i.len)));
    b.ins().store(flags_mem(), next, cpu, offset::PC as i32);
    let zero = b.ins().iconst(types::I32, 0);
    b.ins().store(flags_mem(), zero, cpu, offset::TIMING as i32);
    let cyc = b
        .ins()
        .load(types::I64, flags_mem(), cpu, offset::CYCLES as i32);
    let cyc = b.ins().iadd(cyc, cycles);
    b.ins().store(flags_mem(), cyc, cpu, offset::CYCLES as i32);
    Some(next)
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

/// A load or store at `addr` in WRAM, as `Machine::exec_op` does it: the access (little-endian,
/// halfwords and words aligned down), the register, `pc`, the cycles by the timing state and the
/// new timing state; the next `pc`.
fn wram_access(
    b: &mut FunctionBuilder<'_>,
    cpu: ir::Value,
    wram: ir::Value,
    pc: ir::Value,
    addr: ir::Value,
    i: rc_v810::Insn,
) -> ir::Value {
    let mf = flags_mem();
    let (size, store) = match i.op {
        Op::LdB | Op::InB => (1i64, false),
        Op::LdH | Op::InH => (2, false),
        Op::LdW | Op::InW => (4, false),
        Op::StB | Op::OutB => (1, true),
        Op::StH | Op::OutH => (2, true),
        _ => (4, true),
    };
    let off = b.ins().band_imm_u(addr, 0xffff & !(size - 1));
    let ptr_ty = b.func.dfg.value_type(wram);
    let off = if ptr_ty == types::I64 {
        b.ins().uextend(types::I64, off)
    } else {
        off
    };
    let at = b.ins().iadd(wram, off);
    let t = b.ins().load(types::I32, mf, cpu, offset::TIMING as i32);
    let cycles;
    if store {
        let v = reg(b, cpu, i.reg2);
        match size {
            1 => {
                b.ins().istore8(mf, v, at, 0);
            }
            2 => {
                b.ins().istore16(mf, v, at, 0);
            }
            _ => {
                b.ins().store(mf, v, at, 0);
            }
        }
        // Stores: 1 cycle for the first two in a row, 4 after that.
        let n = b.ins().ushr_imm_u(t, 8);
        let n = b.ins().band_imm_u(n, 0xff);
        let n1 = b.ins().iadd_imm_s(n, 1);
        let cap = b.ins().iconst(types::I32, 0xff);
        let n = b.ins().umin(n1, cap);
        let many = b.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, n, 2);
        let four = b.ins().iconst(types::I64, 4);
        let one = b.ins().iconst(types::I64, 1);
        cycles = b.ins().select(many, four, one);
        let nt = b.ins().ishl_imm_u(n, 8);
        b.ins().store(mf, nt, cpu, offset::TIMING as i32);
    } else {
        let v = match (size, i.op) {
            (1, Op::LdB) => b.ins().sload8(types::I32, mf, at, 0),
            (1, _) => b.ins().uload8(types::I32, mf, at, 0),
            (2, Op::LdH) => b.ins().sload16(types::I32, mf, at, 0),
            (2, _) => b.ins().uload16(types::I32, mf, at, 0),
            _ => b.ins().load(types::I32, mf, at, 0),
        };
        set_reg(b, cpu, i.reg2, v);
        // Loads: 5 cycles alone, 4 right after another load.
        let after = b.ins().band_imm_u(t, 1);
        let after = b.ins().icmp_imm_u(IntCC::NotEqual, after, 0);
        let four = b.ins().iconst(types::I64, 4);
        let five = b.ins().iconst(types::I64, 5);
        cycles = b.ins().select(after, four, five);
        let one = b.ins().iconst(types::I32, 1);
        b.ins().store(mf, one, cpu, offset::TIMING as i32);
    }
    let next = b.ins().iadd_imm_s(pc, i64::from(i.len));
    b.ins().store(mf, next, cpu, offset::PC as i32);
    let cyc = b.ins().load(types::I64, mf, cpu, offset::CYCLES as i32);
    let cyc = b.ins().iadd(cyc, cycles);
    b.ins().store(mf, cyc, cpu, offset::CYCLES as i32);
    next
}

fn push32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// The code map of `rom` for `target`, as a blob.
pub fn compile(rom: &[u8], map: &CodeMap, target: Target) -> Result<Vec<u8>, String> {
    let isa = isa(target)?;
    let functions = rc_discover::functions(map);
    let mut fctx = FunctionBuilderContext::new();
    let mut code = Vec::new();
    let mut offsets = Vec::with_capacity(functions.len());
    for (_, blocks) in &functions {
        while code.len() % 16 != 0 {
            code.push(0);
        }
        offsets.push(code.len() as u32);
        code.extend(function(&isa, rom, map, blocks, &mut fctx)?);
    }
    let nb: usize = functions.iter().map(|f| f.1.len()).sum();
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    push32(&mut out, FORMAT);
    push32(&mut out, target.id());
    push32(&mut out, map.mask);
    push32(&mut out, functions.len() as u32);
    push32(&mut out, nb as u32);
    let table_end = 36 + functions.len() * 8 + nb * 8;
    let code_at = table_end.div_ceil(64) * 64;
    push32(&mut out, code_at as u32);
    push32(&mut out, code.len() as u32);
    for ((entry, _), off) in functions.iter().zip(&offsets) {
        push32(&mut out, *entry);
        push32(&mut out, *off);
    }
    for (k, (_, blocks)) in functions.iter().enumerate() {
        for &blk in blocks {
            push32(&mut out, blk);
            push32(&mut out, k as u32);
        }
    }
    out.resize(code_at, 0);
    out.extend(code);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_discover::trace::Trace;

    #[allow(clippy::unusual_byte_groupings)]
    fn rom() -> Vec<u8> {
        let mut rom = vec![0xffu8; 0x1_0000];
        // 0x0000: mov 1, r2; bnz -2 (back to 0); halt; jmp [r31]
        for (k, h) in [
            0x4041u16,
            0b100_1010_1_1111_1110,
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
        rom
    }

    #[test]
    fn every_target_compiles_deterministically() {
        let rom = rom();
        let map = rc_discover::discover(&rom, &[], &Trace::default());
        for t in Target::ALL {
            let a = compile(&rom, &map, t).unwrap();
            assert_eq!(&a[..8], MAGIC);
            assert_eq!(u32::from_le_bytes(a[12..16].try_into().unwrap()), t.id());
            assert_eq!(a, compile(&rom, &map, t).unwrap(), "{}", t.name());
        }
    }
}
