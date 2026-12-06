// SPDX-License-Identifier: MIT
//! The Virtual Boy's hardware (docs/ARCHITECTURE.md, "Hardware").
//!
//! The VIP draws the worlds into the frame buffers and hands the renderer the same worlds as
//! layers ([`scene`]); the VSU makes the sound; the timer, the pad's serial interface and the
//! link port (no partner) are the rest. The runtime owns them and catches them up by CPU cycles.

pub mod colors;
pub mod music;
pub mod pad;
pub mod parallel;
pub mod scene;
pub mod text;
pub mod timer;
pub mod vip;
pub mod vsu;

/// A struct of some of another's fields, with the ways between them: the part of a unit's state a
/// rewind keeps (docs/ARCHITECTURE.md, "Rewind"), without its memory and what it produces for the
/// host. `save` copies the fields out, `load` puts them back. (As WarioLand3Recomp's.)
#[macro_export]
macro_rules! state_of {
    ($(#[$m:meta])* $vis:vis struct $name:ident of $outer:ty { $($f:ident: $t:ty,)* }) => {
        $(#[$m])*
        #[derive(Debug, Clone)]
        $vis struct $name {
            $($f: $t,)*
        }

        impl $name {
            fn save(o: &$outer) -> $name {
                $name { $($f: o.$f.clone(),)* }
            }

            fn load(&self, o: &mut $outer) {
                $(o.$f = self.$f.clone();)*
            }
        }
    };
}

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
