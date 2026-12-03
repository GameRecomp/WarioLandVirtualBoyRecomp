// SPDX-License-Identifier: MIT
//! The runtime (docs/ARCHITECTURE.md, "Runtime model"): the Virtual Boy's memory map, the
//! scheduler that catches the hardware up by CPU cycles, interrupts and exceptions, and the V810
//! interpreter. The dispatcher for lifted code joins in M3.

pub mod idle;
pub mod interp;
pub mod lifted;
pub mod machine;
#[cfg(not(target_family = "wasm"))]
pub mod native;
pub use rc_discover::trace;

pub use lifted::LiftedFn;
pub use machine::Machine;
pub use rc_abi::Cpu;
pub use rc_hw::keypad;
/// For the generated code.
pub use rc_v810::{BitString, Insn, Op};
