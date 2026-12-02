// SPDX-License-Identifier: MIT
//! The runtime (docs/ARCHITECTURE.md, "Runtime model"): the Virtual Boy's memory map, the
//! scheduler, interrupts and exceptions, the dispatcher and the V810 interpreter (docs/PLAN.md,
//! M1). Not written yet.

pub use rc_abi::Cpu;
pub use rc_hw::keypad;
