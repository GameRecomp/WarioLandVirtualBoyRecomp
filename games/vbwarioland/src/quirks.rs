// SPDX-License-Identifier: MIT
//! What Virtual Boy Wario Land does that is no picture, for the VIP to leave out of the layers
//! (shared with the browser's crate).

/// VRAM bytes the game stores into that are no picture: in some scenes it writes a changing value
/// (a counter) through a null pointer, which lands at address 0, the left frame buffer's first byte:
/// four pixels flicker in the top left corner, red among the colour pack's colours
/// (`rc_hw::vip::Vip::stray_stores`; docs/RESEARCH.md).
pub const STRAY_STORES: [u32; 1] = [0x0000_0000];
