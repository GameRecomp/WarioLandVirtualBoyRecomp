// SPDX-License-Identifier: MIT
//! The Virtual Boy's hardware (docs/ARCHITECTURE.md, "Hardware").
//!
//! So far the parts other crates are built against: the keypad's bits and the [`scene`] the VIP
//! hands to the renderer. The VIP, the VSU, the timer and the link port come with M1.

pub mod scene;

/// The keypad as the hardware reports it (`SDHR`:`SDLR`), one bit per button.
pub mod keypad {
    /// Low battery (never set by us).
    pub const LOW_BATTERY: u16 = 1 << 0;
    /// Always reads as 1.
    pub const SIGNATURE: u16 = 1 << 1;
    pub const A: u16 = 1 << 2;
    pub const B: u16 = 1 << 3;
    pub const R: u16 = 1 << 4;
    pub const L: u16 = 1 << 5;
    pub const RIGHT_UP: u16 = 1 << 6;
    pub const RIGHT_RIGHT: u16 = 1 << 7;
    pub const LEFT_RIGHT: u16 = 1 << 8;
    pub const LEFT_LEFT: u16 = 1 << 9;
    pub const LEFT_DOWN: u16 = 1 << 10;
    pub const LEFT_UP: u16 = 1 << 11;
    pub const START: u16 = 1 << 12;
    pub const SELECT: u16 = 1 << 13;
    pub const RIGHT_LEFT: u16 = 1 << 14;
    pub const RIGHT_DOWN: u16 = 1 << 15;
}
