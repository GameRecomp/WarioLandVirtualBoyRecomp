// SPDX-License-Identifier: MIT
//! The NEC V810 as the Virtual Boy's NVC implements it: the decoder shared by the interpreter,
//! the discovery and the lifter, and a disassembler for looking (docs/RESEARCH.md, "The CPU").
//!
//! Instructions are 16 or 32 bits, fetched as little-endian halfwords; the top six bits of the
//! first halfword select the instruction (three bits `100` select `Bcond`). 32-bit instructions
//! take their immediate or displacement from the second halfword. The NVC adds `CLI` and `SEI`
//! and, among the Format VII sub-opcodes, `XB`, `XH`, `REV` and `MPYHW`.

/// What an instruction does. Register fields and immediates are in [`Insn`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    // Format I: reg1, reg2
    Mov,
    Add,
    Sub,
    Cmp,
    Shl,
    Shr,
    Jmp,
    Sar,
    Mul,
    Div,
    Mulu,
    Divu,
    Or,
    And,
    Xor,
    Not,
    // Format II: imm5 (or another 5-bit field), reg2
    MovImm,
    AddImm,
    Setf,
    CmpImm,
    ShlImm,
    ShrImm,
    Cli,
    SarImm,
    Trap,
    Reti,
    Halt,
    Ldsr,
    Stsr,
    Sei,
    /// The bit-string instructions; [`BitString`] names them.
    BitString(BitString),
    // Format III
    Bcond,
    // Format V: imm16, reg1, reg2
    Movea,
    Addi,
    Ori,
    Andi,
    Xori,
    Movhi,
    // Format IV: disp26
    Jr,
    Jal,
    // Format VI: disp16[reg1], reg2
    LdB,
    LdH,
    LdW,
    StB,
    StH,
    StW,
    InB,
    InH,
    InW,
    OutB,
    OutH,
    OutW,
    Caxi,
    // Format VII: reg1, reg2, sub-opcode
    CmpfS,
    CvtWs,
    CvtSw,
    AddfS,
    SubfS,
    MulfS,
    DivfS,
    Xb,
    Xh,
    Rev,
    TrncSw,
    Mpyhw,
    /// An opcode or sub-opcode the CPU refuses (the illegal-opcode exception).
    Illegal,
}

/// Every kind of instruction, indexed by [`Op::index`] (the bit-string instructions share one).
pub const OPS: [Op; 66] = [
    Op::Mov,
    Op::Add,
    Op::Sub,
    Op::Cmp,
    Op::Shl,
    Op::Shr,
    Op::Jmp,
    Op::Sar,
    Op::Mul,
    Op::Div,
    Op::Mulu,
    Op::Divu,
    Op::Or,
    Op::And,
    Op::Xor,
    Op::Not,
    Op::MovImm,
    Op::AddImm,
    Op::Setf,
    Op::CmpImm,
    Op::ShlImm,
    Op::ShrImm,
    Op::Cli,
    Op::SarImm,
    Op::Trap,
    Op::Reti,
    Op::Halt,
    Op::Ldsr,
    Op::Stsr,
    Op::Sei,
    Op::BitString(BitString::Sch0Bsu),
    Op::Bcond,
    Op::Movea,
    Op::Addi,
    Op::Ori,
    Op::Andi,
    Op::Xori,
    Op::Movhi,
    Op::Jr,
    Op::Jal,
    Op::LdB,
    Op::LdH,
    Op::LdW,
    Op::StB,
    Op::StH,
    Op::StW,
    Op::InB,
    Op::InH,
    Op::InW,
    Op::OutB,
    Op::OutH,
    Op::OutW,
    Op::Caxi,
    Op::CmpfS,
    Op::CvtWs,
    Op::CvtSw,
    Op::AddfS,
    Op::SubfS,
    Op::MulfS,
    Op::DivfS,
    Op::Xb,
    Op::Xh,
    Op::Rev,
    Op::TrncSw,
    Op::Mpyhw,
    Op::Illegal,
];

impl Op {
    /// The instruction kind's index into [`OPS`]: the executor is generic over it, so lifted code
    /// gets one small function per kind.
    pub const fn index(self) -> u8 {
        match self {
            Op::Mov => 0,
            Op::Add => 1,
            Op::Sub => 2,
            Op::Cmp => 3,
            Op::Shl => 4,
            Op::Shr => 5,
            Op::Jmp => 6,
            Op::Sar => 7,
            Op::Mul => 8,
            Op::Div => 9,
            Op::Mulu => 10,
            Op::Divu => 11,
            Op::Or => 12,
            Op::And => 13,
            Op::Xor => 14,
            Op::Not => 15,
            Op::MovImm => 16,
            Op::AddImm => 17,
            Op::Setf => 18,
            Op::CmpImm => 19,
            Op::ShlImm => 20,
            Op::ShrImm => 21,
            Op::Cli => 22,
            Op::SarImm => 23,
            Op::Trap => 24,
            Op::Reti => 25,
            Op::Halt => 26,
            Op::Ldsr => 27,
            Op::Stsr => 28,
            Op::Sei => 29,
            Op::BitString(_) => 30,
            Op::Bcond => 31,
            Op::Movea => 32,
            Op::Addi => 33,
            Op::Ori => 34,
            Op::Andi => 35,
            Op::Xori => 36,
            Op::Movhi => 37,
            Op::Jr => 38,
            Op::Jal => 39,
            Op::LdB => 40,
            Op::LdH => 41,
            Op::LdW => 42,
            Op::StB => 43,
            Op::StH => 44,
            Op::StW => 45,
            Op::InB => 46,
            Op::InH => 47,
            Op::InW => 48,
            Op::OutB => 49,
            Op::OutH => 50,
            Op::OutW => 51,
            Op::Caxi => 52,
            Op::CmpfS => 53,
            Op::CvtWs => 54,
            Op::CvtSw => 55,
            Op::AddfS => 56,
            Op::SubfS => 57,
            Op::MulfS => 58,
            Op::DivfS => 59,
            Op::Xb => 60,
            Op::Xh => 61,
            Op::Rev => 62,
            Op::TrncSw => 63,
            Op::Mpyhw => 64,
            Op::Illegal => 65,
        }
    }
}

/// The bit-string instructions (opcode `0x1F`, sub-opcode in bits 4–0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BitString {
    Sch0Bsu,
    Sch0Bsd,
    Sch1Bsu,
    Sch1Bsd,
    OrBsu,
    AndBsu,
    XorBsu,
    MovBsu,
    OrnBsu,
    AndnBsu,
    XornBsu,
    NotBsu,
}

/// One decoded instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Insn {
    pub op: Op,
    /// 2 or 4 bytes.
    pub len: u32,
    pub reg1: u8,
    pub reg2: u8,
    /// The immediate or displacement, extended as the instruction uses it: imm5 sign-extended
    /// (`MOV`, `ADD`, `CMP`) or zero-extended (shifts, `SETF`'s condition, `TRAP`'s vector, the
    /// system register of `LDSR`/`STSR`); imm16 sign-extended (`MOVEA`, `ADDI`, loads and stores)
    /// or zero-extended (`ORI`, `ANDI`, `XORI`, `MOVHI`); the branch displacements sign-extended.
    pub imm: i32,
    /// `Bcond`'s condition (0–15).
    pub cond: u8,
}

/// The conditions of `Bcond` and `SETF`.
pub const COND_NAMES: [&str; 16] = [
    "v", "c", "z", "nh", "n", "r", "lt", "le", "nv", "nc", "nz", "h", "p", "nop", "ge", "gt",
];

/// Whether the instruction at `first` takes a second halfword.
pub fn is_long(first: u16) -> bool {
    let op = first >> 10;
    op >= 0x28
}

fn sext(v: u32, bits: u32) -> i32 {
    let s = 32 - bits;
    ((v << s) as i32) >> s
}

/// Decodes the instruction whose halfwords are `h0` and (for 32-bit ones) `h1`.
pub fn decode(h0: u16, h1: u16) -> Insn {
    let reg1 = (h0 & 31) as u8;
    let reg2 = ((h0 >> 5) & 31) as u8;
    let imm5 = u32::from(h0 & 31);
    let mut i = Insn {
        op: Op::Illegal,
        len: 2,
        reg1,
        reg2,
        imm: 0,
        cond: 0,
    };
    if h0 >> 13 == 0b100 {
        i.op = Op::Bcond;
        i.cond = ((h0 >> 9) & 15) as u8;
        i.imm = sext(u32::from(h0 & 0x1ff), 9);
        return i;
    }
    let op = h0 >> 10;
    if op >= 0x28 {
        i.len = 4;
    }
    let s16 = i32::from(h1 as i16);
    let z16 = i32::from(h1);
    let (o, imm) = match op {
        0x00 => (Op::Mov, 0),
        0x01 => (Op::Add, 0),
        0x02 => (Op::Sub, 0),
        0x03 => (Op::Cmp, 0),
        0x04 => (Op::Shl, 0),
        0x05 => (Op::Shr, 0),
        0x06 => (Op::Jmp, 0),
        0x07 => (Op::Sar, 0),
        0x08 => (Op::Mul, 0),
        0x09 => (Op::Div, 0),
        0x0a => (Op::Mulu, 0),
        0x0b => (Op::Divu, 0),
        0x0c => (Op::Or, 0),
        0x0d => (Op::And, 0),
        0x0e => (Op::Xor, 0),
        0x0f => (Op::Not, 0),
        0x10 => (Op::MovImm, sext(imm5, 5)),
        0x11 => (Op::AddImm, sext(imm5, 5)),
        0x12 => (Op::Setf, (imm5 & 15) as i32),
        0x13 => (Op::CmpImm, sext(imm5, 5)),
        0x14 => (Op::ShlImm, imm5 as i32),
        0x15 => (Op::ShrImm, imm5 as i32),
        0x16 => (Op::Cli, 0),
        0x17 => (Op::SarImm, imm5 as i32),
        0x18 => (Op::Trap, imm5 as i32),
        0x19 => (Op::Reti, 0),
        0x1a => (Op::Halt, 0),
        0x1c => (Op::Ldsr, imm5 as i32),
        0x1d => (Op::Stsr, imm5 as i32),
        0x1e => (Op::Sei, 0),
        0x1f => {
            use BitString::*;
            let b = match imm5 {
                0 => Sch0Bsu,
                1 => Sch0Bsd,
                2 => Sch1Bsu,
                3 => Sch1Bsd,
                8 => OrBsu,
                9 => AndBsu,
                10 => XorBsu,
                11 => MovBsu,
                12 => OrnBsu,
                13 => AndnBsu,
                14 => XornBsu,
                15 => NotBsu,
                _ => return i,
            };
            (Op::BitString(b), 0)
        }
        0x28 => (Op::Movea, s16),
        0x29 => (Op::Addi, s16),
        0x2a | 0x2b => {
            let d = sext((u32::from(h0) & 0x3ff) << 16 | u32::from(h1), 26);
            (if op == 0x2a { Op::Jr } else { Op::Jal }, d)
        }
        0x2c => (Op::Ori, z16),
        0x2d => (Op::Andi, z16),
        0x2e => (Op::Xori, z16),
        0x2f => (Op::Movhi, z16),
        0x30 => (Op::LdB, s16),
        0x31 => (Op::LdH, s16),
        0x33 => (Op::LdW, s16),
        0x34 => (Op::StB, s16),
        0x35 => (Op::StH, s16),
        0x37 => (Op::StW, s16),
        0x38 => (Op::InB, s16),
        0x39 => (Op::InH, s16),
        0x3a => (Op::Caxi, s16),
        0x3b => (Op::InW, s16),
        0x3c => (Op::OutB, s16),
        0x3d => (Op::OutH, s16),
        0x3f => (Op::OutW, s16),
        0x3e => {
            let o = match h1 >> 10 {
                0x00 => Op::CmpfS,
                0x02 => Op::CvtWs,
                0x03 => Op::CvtSw,
                0x04 => Op::AddfS,
                0x05 => Op::SubfS,
                0x06 => Op::MulfS,
                0x07 => Op::DivfS,
                0x08 => Op::Xb,
                0x09 => Op::Xh,
                0x0a => Op::Rev,
                0x0b => Op::TrncSw,
                0x0c => Op::Mpyhw,
                _ => Op::Illegal,
            };
            (o, 0)
        }
        _ => (Op::Illegal, 0),
    };
    i.op = o;
    i.imm = imm;
    i
}

/// How an instruction leaves the straight line (for the discovery).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Goes on with the next instruction.
    Next,
    /// A conditional branch: to the target or the next instruction.
    Branch(u32),
    /// An unconditional jump to the target.
    Jump(u32),
    /// A call (`JAL`): to the target, returning to the next instruction.
    Call(u32),
    /// A jump through a register (`JMP [reg]`; `JMP [r31]` is a return).
    Indirect,
    /// `RETI`, `HALT` (which resumes through an interrupt), an illegal opcode, `TRAP`.
    Stop,
}

impl Insn {
    pub fn flow(&self, pc: u32) -> Flow {
        let target = pc.wrapping_add(self.imm as u32) & !1;
        match self.op {
            Op::Bcond if self.cond == 13 => Flow::Next,
            Op::Bcond if self.cond == 5 => Flow::Jump(target),
            Op::Bcond => Flow::Branch(target),
            Op::Jr => Flow::Jump(target),
            Op::Jal => Flow::Call(target),
            Op::Jmp => Flow::Indirect,
            Op::Reti | Op::Halt | Op::Illegal | Op::Trap => Flow::Stop,
            _ => Flow::Next,
        }
    }

    /// The instruction as text (`pc` for branch targets).
    pub fn disasm(&self, pc: u32) -> String {
        let (r1, r2, imm) = (self.reg1, self.reg2, self.imm);
        let target = pc.wrapping_add(imm as u32) & !1;
        let name = format!("{:?}", self.op).to_lowercase();
        match self.op {
            Op::Mov
            | Op::Add
            | Op::Sub
            | Op::Cmp
            | Op::Shl
            | Op::Shr
            | Op::Sar
            | Op::Mul
            | Op::Div
            | Op::Mulu
            | Op::Divu
            | Op::Or
            | Op::And
            | Op::Xor
            | Op::Not => {
                format!("{name} r{r1}, r{r2}")
            }
            Op::Jmp => format!("jmp [r{r1}]"),
            Op::MovImm | Op::AddImm | Op::CmpImm => {
                format!("{} {imm}, r{r2}", name.trim_end_matches("imm"))
            }
            Op::ShlImm | Op::ShrImm | Op::SarImm => {
                format!("{} {imm}, r{r2}", name.trim_end_matches("imm"))
            }
            Op::Setf => format!("setf {}, r{r2}", COND_NAMES[imm as usize & 15]),
            Op::Trap => format!("trap {imm}"),
            Op::Ldsr => format!("ldsr r{r2}, sr{imm}"),
            Op::Stsr => format!("stsr sr{imm}, r{r2}"),
            Op::Cli | Op::Sei | Op::Reti | Op::Halt | Op::Illegal => name,
            Op::BitString(b) => format!("{b:?}").to_lowercase(),
            Op::Bcond => format!("b{} {target:#010x}", COND_NAMES[usize::from(self.cond)]),
            Op::Movea | Op::Addi => format!("{name} {imm}, r{r1}, r{r2}"),
            Op::Ori | Op::Andi | Op::Xori | Op::Movhi => format!("{name} {imm:#x}, r{r1}, r{r2}"),
            Op::Jr | Op::Jal => format!("{name} {target:#010x}"),
            Op::LdB | Op::LdH | Op::LdW | Op::InB | Op::InH | Op::InW | Op::Caxi => {
                format!("{} {imm}[r{r1}], r{r2}", dotted(&name))
            }
            Op::StB | Op::StH | Op::StW | Op::OutB | Op::OutH | Op::OutW => {
                format!("{} r{r2}, {imm}[r{r1}]", dotted(&name))
            }
            Op::CmpfS
            | Op::CvtWs
            | Op::CvtSw
            | Op::AddfS
            | Op::SubfS
            | Op::MulfS
            | Op::DivfS
            | Op::TrncSw => format!("{} r{r1}, r{r2}", dotted(&name)),
            Op::Xb | Op::Xh => format!("{name} r{r2}"),
            Op::Rev | Op::Mpyhw => format!("{name} r{r1}, r{r2}"),
        }
    }
}

/// `ldb` → `ld.b`, `cmpfs` → `cmpf.s`, `cvtws` → `cvt.ws`.
fn dotted(n: &str) -> String {
    let n = n.replace('.', "");
    for (p, q) in [
        ("cvtws", "cvt.ws"),
        ("cvtsw", "cvt.sw"),
        ("trncsw", "trnc.sw"),
        ("cmpfs", "cmpf.s"),
        ("addfs", "addf.s"),
        ("subfs", "subf.s"),
        ("mulfs", "mulf.s"),
        ("divfs", "divf.s"),
    ] {
        if n == p {
            return q.into();
        }
    }
    if n == "caxi" {
        return n;
    }
    let (a, b) = n.split_at(n.len() - 1);
    format!("{a}.{b}")
}

#[cfg(test)]
// The binary literals are grouped by field (opcode, condition, displacement).
#[allow(clippy::unusual_byte_groupings)]
mod tests {
    use super::*;

    /// Encodings of our own, built from the format layouts.
    fn f1(op: u16, r2: u16, r1: u16) -> u16 {
        op << 10 | r2 << 5 | r1
    }

    #[test]
    fn formats() {
        let i = decode(f1(0x01, 3, 4), 0);
        assert_eq!((i.op, i.reg1, i.reg2, i.len), (Op::Add, 4, 3, 2));
        let i = decode(f1(0x10, 7, 0x1f), 0);
        assert_eq!((i.op, i.imm), (Op::MovImm, -1));
        let i = decode(f1(0x14, 7, 0x1f), 0);
        assert_eq!((i.op, i.imm), (Op::ShlImm, 31));
        let i = decode(f1(0x28, 1, 2), 0xfffe);
        assert_eq!((i.op, i.imm, i.len), (Op::Movea, -2, 4));
        let i = decode(f1(0x2c, 1, 2), 0xfffe);
        assert_eq!((i.op, i.imm), (Op::Ori, 0xfffe));
        let i = decode(f1(0x2f, 1, 0), 0x0700);
        assert_eq!(i.disasm(0), "movhi 0x700, r0, r1");
    }

    #[test]
    fn branches_and_jumps() {
        // bne -4: 100 1010 111111100
        let i = decode(0b100_1010_1_1111_1100, 0);
        assert_eq!((i.op, i.cond, i.imm), (Op::Bcond, 10, -4));
        assert_eq!(i.flow(0x0700_0010), Flow::Branch(0x0700_000c));
        assert_eq!(
            decode(0b100_0101_0_0000_1000, 0).flow(0x100),
            Flow::Jump(0x108)
        );
        assert_eq!(decode(0b100_1101_0_0000_1000, 0).flow(0x100), Flow::Next);
        // jal with a negative 26-bit displacement
        let i = decode(0x2b << 10 | 0x3ff, 0xfff0);
        assert_eq!((i.op, i.imm), (Op::Jal, -16));
        assert_eq!(i.flow(0x1000), Flow::Call(0xff0));
        assert_eq!(decode(f1(0x06, 0, 31), 0).flow(0), Flow::Indirect);
    }

    #[test]
    fn illegal_and_extended() {
        for op in [0x1b, 0x32, 0x36] {
            assert_eq!(decode(op << 10, 0).op, Op::Illegal);
        }
        assert_eq!(decode(f1(0x1f, 0, 4), 0).op, Op::Illegal);
        assert_eq!(
            decode(f1(0x1f, 0, 11), 0).op,
            Op::BitString(BitString::MovBsu)
        );
        assert_eq!(decode(f1(0x3e, 1, 2), 0x0c << 10).op, Op::Mpyhw);
        assert_eq!(decode(f1(0x3e, 1, 2), 0x01 << 10).op, Op::Illegal);
        assert_eq!(
            decode(f1(0x3e, 1, 2), 0x02 << 10).disasm(0),
            "cvt.ws r2, r1"
        );
        assert_eq!(decode(f1(0x33, 1, 2), 8).disasm(0), "ld.w 8[r2], r1");
        assert_eq!(decode(f1(0x37, 1, 2), 8).disasm(0), "st.w r1, 8[r2]");
        assert!(is_long(0xa000) && !is_long(0x8000));
        for (k, op) in OPS.iter().enumerate() {
            assert_eq!(usize::from(op.index()), k);
        }
    }
}
