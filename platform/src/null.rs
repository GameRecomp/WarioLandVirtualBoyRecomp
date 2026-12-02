// SPDX-License-Identifier: MIT
//! No window: frames are counted and dropped (scripted runs, tests, benchmarks).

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
}
