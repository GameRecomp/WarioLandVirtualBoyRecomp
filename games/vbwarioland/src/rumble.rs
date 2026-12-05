// SPDX-License-Identifier: MIT
//! Rumble (the setting `rumble`, docs/PLAN.md): the host rumbles when something in the game hits
//! hard. The game has no rumble of its own, but each such thing has its sound effect.
//!
//! The game asks for an effect by writing its number into one of four request bytes in WRAM
//! (0x050000F0–F3, one per group of effects); the sound driver, run by the timer interrupt every
//! 20 ms, plays it and clears the byte. The runtime reads the bytes as that interrupt is taken
//! ([`rc_runtime::machine::IrqPeek`]), which every back end leaves to the runtime. The numbers
//! were told apart by their frames in sessions through the first level (docs/RESEARCH.md, "The
//! sound driver's requests").

use rc_platform::Rumble;
use rc_runtime::machine::IrqPeek;

/// The timer's interrupt level, and the request bytes (WRAM offsets).
const TIMER_LEVEL: u8 = 1;
const REQUESTS: std::ops::Range<usize> = 0xf0..0xf4;

/// An effect that rumbles: its request byte, its number, (low motor, high motor, milliseconds),
/// what it is.
type Effect = (usize, u8, (f32, f32, u32), &'static str);

const EFFECTS: [Effect; 4] = [
    (0xf0, 0x31, (1.0, 0.8, 400), "Wario loses a life"),
    (0xf0, 0x0c, (0.9, 0.7, 200), "Wario hurt"),
    (
        0xf0,
        0x08,
        (0.4, 0.4, 70),
        "Wario bumps into something: an enemy he lands on, a block from below",
    ),
    (0xf3, 0x08, (0.45, 0.35, 60), "a block smashed"),
];

/// The frames an effect waits before it rumbles again (a request the driver left for the next
/// interrupt is seen twice).
const AGAIN_AFTER: u64 = 12;

/// The requests the runtime reads for [`Rumbler::frame`].
pub fn peek() -> IrqPeek {
    IrqPeek {
        level: TIMER_LEVEL,
        wram: REQUESTS,
        seen: Vec::new(),
    }
}

/// What rumbled when.
#[derive(Debug, Default)]
pub struct Rumbler {
    frame: u64,
    last: [u64; EFFECTS.len()],
}

impl Rumbler {
    /// The rumble for the effects the game asked for in the last frame (`seen`: the request bytes
    /// read, as [`IrqPeek::seen`]).
    pub fn frame(&mut self, seen: &[(usize, u8)]) -> Option<Rumble> {
        self.frame += 1;
        let mut out: Option<Rumble> = None;
        for &(at, n) in seen {
            let Some(i) = EFFECTS.iter().position(|e| e.0 == at && e.1 == n) else {
                continue;
            };
            if self.last[i] != 0 && self.frame - self.last[i] < AGAIN_AFTER {
                continue;
            }
            self.last[i] = self.frame;
            let (low, high, ms) = EFFECTS[i].2;
            let r = Rumble { low, high, ms };
            out = Some(out.map_or(r, |o| o.max(r)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_rumble_steps_do_not_and_repeats_wait() {
        let mut r = Rumbler::default();
        // A jump, a step, a charge starting: nothing.
        assert_eq!(r.frame(&[(0xf0, 0x02), (0xf0, 0x0e), (0xf0, 0x1c)]), None);
        // The same number in another group: nothing.
        assert_eq!(r.frame(&[(0xf1, 0x0c)]), None);
        // Hurt and a block in one frame: the stronger of each.
        let both = r.frame(&[(0xf3, 0x08), (0xf0, 0x0c)]).unwrap();
        assert_eq!((both.low, both.ms), (0.9, 200));
        // Seen again at the next interrupt: once.
        assert_eq!(r.frame(&[(0xf0, 0x0c)]), None);
        for _ in 0..AGAIN_AFTER - 2 {
            assert_eq!(r.frame(&[]), None);
        }
        assert!(r.frame(&[(0xf0, 0x0c)]).is_some());
    }
}
