// SPDX-License-Identifier: MIT
//! The runtime (docs/ARCHITECTURE.md, "Runtime model"): the Virtual Boy's memory map, the
//! scheduler that catches the hardware up by CPU cycles, interrupts and exceptions, and the V810
//! interpreter. The dispatcher for lifted code joins in M3.

pub mod interp;
pub mod machine;
pub mod trace;

pub use machine::Machine;
pub use rc_abi::Cpu;
pub use rc_hw::keypad;
