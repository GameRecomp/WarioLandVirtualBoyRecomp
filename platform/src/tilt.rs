// SPDX-License-Identifier: MIT
//! The camera's tilt for [`crate::View::Layers`] (docs/RENDERING.md, "Parallax by tilt").
//!
//! A gyro reports turning speed; the tilt is its integral, pulled back to the centre a little all
//! the time, so the picture follows a movement of the device and settles again when it is held
//! still (and the gyro's drift never adds up). The mouse (right button held) sets the tilt
//! directly.

/// How far (radians) a device is turned for full tilt.
pub const FULL: f32 = 0.35;
/// Seconds in which an angle falls back to about a third.
pub const SETTLE: f32 = 1.5;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tilt {
    angle: [f32; 2],
    /// Set while the mouse decides.
    pointer: Option<[f32; 2]>,
}

impl Tilt {
    /// A gyro sample: turning speed (rad/s) to the right and down, over `dt` seconds.
    pub fn turn(&mut self, speed: [f32; 2], dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let keep = (-dt / SETTLE).exp();
        for (a, s) in self.angle.iter_mut().zip(speed) {
            *a = ((*a + s * dt) * keep).clamp(-FULL, FULL);
        }
    }

    /// The pointer's position over the picture, -1..1 each way, or none.
    pub fn point(&mut self, at: Option<[f32; 2]>) {
        self.pointer = at.map(|p| p.map(|v| v.clamp(-1.0, 1.0)));
    }

    /// -1..1 on each axis.
    pub fn get(&self) -> [f32; 2] {
        self.pointer.unwrap_or(self.angle.map(|a| a / FULL))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_and_settles() {
        let mut t = Tilt::default();
        t.turn([1.0, 0.0], 0.1);
        let a = t.get()[0];
        assert!(a > 0.2 && a < 0.3);
        for _ in 0..100 {
            t.turn([0.0, 0.0], 0.1);
        }
        assert!(t.get()[0] < 0.01);
    }

    #[test]
    fn the_pointer_wins_while_held() {
        let mut t = Tilt::default();
        t.turn([0.0, -2.0], 0.1);
        t.point(Some([0.5, 3.0]));
        assert_eq!(t.get(), [0.5, 1.0]);
        t.point(None);
        assert!(t.get()[1] < 0.0);
    }
}
