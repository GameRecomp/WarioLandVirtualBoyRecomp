// SPDX-License-Identifier: MIT
//! The NEC V810 as the Virtual Boy's NVC implements it (docs/PLAN.md, M1): the decoder shared by
//! the interpreter, the discovery and the lifter. Instructions are 16 or 32 bits, little-endian;
//! the top six bits of the first halfword select the format (I–VII), the NVC adds `CLI`, `SEI` and
//! the Format VII extensions (`XB`, `XH`, `REV`, `MPYHW`). Not written yet.
