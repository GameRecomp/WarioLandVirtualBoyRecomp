// SPDX-License-Identifier: MIT
//! No window: frames are counted and dropped (scripted runs, tests, benchmarks).
//! `RC_RUMBLE_LOG=1`: each rumble the game module asks for on stderr, with its frame.

use crate::{Host, Input, Scene};

#[derive(Debug, Default)]
pub struct Null {
    pub frames: u64,
}

impl Host for Null {
    fn frame(&mut self, _scene: &Scene) -> Input {
        self.frames += 1;
        Input::default()
    }

    fn rumble(&mut self, r: crate::Rumble) {
        if std::env::var_os("RC_RUMBLE_LOG").is_some() {
            eprintln!(
                "rumble {} low {:.2} high {:.2} {} ms",
                self.frames, r.low, r.high, r.ms
            );
        }
    }
}
