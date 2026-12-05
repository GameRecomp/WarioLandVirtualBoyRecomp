// SPDX-License-Identifier: MIT
//! The music read as notes from the VSU (`music = instruments`, docs/PLAN.md): for the four plain
//! wave channels, a note starts when a channel sounds (it is on, its envelope and its stereo level
//! above 0), ends when it stops, and starts again when the game starts the channel anew or its key
//! jumps further than [`BEND_RANGE`]; a smaller move bends the sounding note (the game's slides).
//! A key the game holds within a hundredth of a semitone is not bent again. The fifth channel (sweep and modulation: effects) and the
//! noise stay the chip's. As WarioLand3Recomp's decoder for the Color Game Boy, made for the VSU.
//!
//! A channel the instruments play is muted on the chip while its note sounds, so the two never
//! play the same note; nothing of the game's state depends on the sound.

/// The channels the decoder reads: the four plain wave channels.
pub const CHANNELS: usize = 4;
/// Semitones a note is bent at most (the synthesizer's pitch bend range).
pub const BEND_RANGE: f32 = 12.0;

/// How a wave sounds, from its 32 samples: what the map picks an instrument by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Timbre {
    /// Mostly the fundamental (a sine or triangle).
    Soft,
    /// Odd harmonics strong (a square or pulse near half).
    Hollow,
    /// Even harmonics too (a saw, a thin pulse).
    Bright,
}

/// A change in what a channel plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// A note: its MIDI key (a fraction: the chip's pitch between keys), its loudness (0–15, the
    /// envelope), the stereo levels (0–15 each) and the timbre of its wave.
    On {
        ch: u8,
        key: f32,
        volume: u8,
        pan: (u8, u8),
        timbre: Timbre,
        /// The wave's id ([`wave_id`]), for an instrument map that names the game's waves.
        wave: u32,
        /// The wave's harmonics 1–8 against the first ([`harmonics_of`]), to match an instrument to.
        harmonics: [f32; HARMONICS],
    },
    /// The envelope moved.
    Volume {
        ch: u8,
        volume: u8,
    },
    /// The key moved (a slide): the note bent to it.
    Bend {
        ch: u8,
        key: f32,
    },
    Off {
        ch: u8,
    },
}

/// The MIDI key of a wave channel at frequency value `f`: 5 MHz / ((2048 − f) × 32) Hz.
pub fn key_of(f: u16) -> f32 {
    let hz = 5_000_000.0 / ((2048.0 - f32::from(f & 0x7ff)) * 32.0);
    69.0 + 12.0 * (hz / 440.0).log2()
}

/// Harmonics compared between a wave and an instrument.
pub const HARMONICS: usize = 8;

/// A wave's harmonics 1–8 (magnitudes of its discrete Fourier transform), each against the
/// first (the fundamental): its timbre as numbers.
pub fn harmonics_of(wave: &[u8; 32]) -> [f32; HARMONICS] {
    let mean = wave.iter().map(|&s| f32::from(s)).sum::<f32>() / 32.0;
    let h = |k: usize| {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, &s) in wave.iter().enumerate() {
            let a = std::f32::consts::TAU * (k * i) as f32 / 32.0;
            re += (f32::from(s) - mean) * a.cos();
            im += (f32::from(s) - mean) * a.sin();
        }
        re.hypot(im)
    };
    let h1 = h(1).max(1e-3);
    std::array::from_fn(|k| h(k + 1) / h1)
}

/// A wave's id: FNV-1a over its 32 samples (`RC_MUSIC_LOG` prints it in hexadecimal).
pub fn wave_id(wave: &[u8; 32]) -> u32 {
    wave.iter().fold(0x811c_9dc5u32, |h, &s| {
        (h ^ u32::from(s)).wrapping_mul(0x0100_0193)
    })
}

/// The timbre of a wave: its harmonics' strength against the fundamental's.
pub fn timbre_of(wave: &[u8; 32]) -> Timbre {
    let mean = wave.iter().map(|&s| f32::from(s)).sum::<f32>() / 32.0;
    let harmonic = |k: usize| {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, &s) in wave.iter().enumerate() {
            let a = std::f32::consts::TAU * (k * i) as f32 / 32.0;
            re += (f32::from(s) - mean) * a.cos();
            im += (f32::from(s) - mean) * a.sin();
        }
        re.hypot(im)
    };
    let h1 = harmonic(1).max(1e-3);
    let even = (harmonic(2) + harmonic(4)) / h1;
    let odd = (harmonic(3) + harmonic(5)) / h1;
    if even > 0.25 {
        Timbre::Bright
    } else if odd > 0.2 {
        Timbre::Hollow
    } else {
        Timbre::Soft
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Voice {
    sounding: bool,
    /// The key the note started at, and the one it is bent to now.
    first: f32,
    key: f32,
    volume: u8,
}

/// The decoder: what each channel played at the last sample, and the events since the last take.
#[derive(Debug, Clone, Default)]
pub struct Decoder {
    voices: [Voice; CHANNELS],
    /// A channel started anew (its control register written with the channel on) since the last
    /// sample.
    pub(crate) restarted: [bool; CHANNELS],
    events: Vec<(usize, Event)>,
}

/// What a channel is doing at a sample, as the decoder sees it.
pub(crate) struct Now {
    pub sounding: bool,
    pub freq: u16,
    pub volume: u8,
    pub pan: (u8, u8),
    pub wave: Option<[u8; 32]>,
}

impl Decoder {
    /// Channel `ch` at sample `at` (counted from the last take): events for what changed. Whether
    /// the chip leaves the channel out of its mix: while a note of the instruments sounds.
    pub(crate) fn sample(&mut self, ch: usize, at: usize, now: Now) -> bool {
        let v = &mut self.voices[ch];
        let restarted = std::mem::take(&mut self.restarted[ch]);
        let c = ch as u8;
        let sounding = now.sounding && now.wave.is_some();
        if !sounding {
            if v.sounding {
                v.sounding = false;
                self.events.push((at, Event::Off { ch: c }));
            }
            return false;
        }
        let key = key_of(now.freq);
        if v.sounding && !restarted && (key - v.first).abs() <= BEND_RANGE {
            if (key - v.key).abs() > 0.01 {
                v.key = key;
                self.events.push((at, Event::Bend { ch: c, key }));
            }
            if now.volume != v.volume {
                v.volume = now.volume;
                self.events.push((
                    at,
                    Event::Volume {
                        ch: c,
                        volume: now.volume,
                    },
                ));
            }
            return true;
        }
        if v.sounding {
            self.events.push((at, Event::Off { ch: c }));
        }
        *v = Voice {
            sounding: true,
            first: key,
            key,
            volume: now.volume,
        };
        self.events.push((
            at,
            Event::On {
                ch: c,
                key,
                volume: now.volume,
                pan: now.pan,
                timbre: timbre_of(&now.wave.unwrap_or([0; 32])),
                wave: wave_id(&now.wave.unwrap_or([0; 32])),
                harmonics: harmonics_of(&now.wave.unwrap_or([0; 32])),
            },
        ));
        true
    }

    /// The events since the last call, each at its sample (counted as `Vsu::take` hands them on).
    pub fn take(&mut self) -> Vec<(usize, Event)> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_timbres() {
        // 440 Hz: 5 MHz / 32 / 440 = 355.1 clocks, f = 2048 − 355.
        assert!((key_of(2048 - 355) - 69.0).abs() < 0.05);
        let square: [u8; 32] = std::array::from_fn(|i| if i < 16 { 63 } else { 0 });
        let saw: [u8; 32] = std::array::from_fn(|i| (i * 2) as u8);
        let sine: [u8; 32] = std::array::from_fn(|i| {
            (31.5 + 31.5 * (std::f32::consts::TAU * i as f32 / 32.0).sin()).round() as u8
        });
        assert_eq!(timbre_of(&square), Timbre::Hollow);
        assert_eq!(timbre_of(&saw), Timbre::Bright);
        assert_eq!(timbre_of(&sine), Timbre::Soft);
        // A square: odd harmonics at 1/k, even ones none.
        let h = harmonics_of(&square);
        assert!((h[2] - 1.0 / 3.0).abs() < 0.03 && h[1] < 0.01, "{h:?}");
        assert!(harmonics_of(&sine)[1..].iter().all(|&x| x < 0.05));
    }

    #[test]
    fn notes_start_change_and_stop() {
        let mut d = Decoder::default();
        let now = |sounding, freq, volume| Now {
            sounding,
            freq,
            volume,
            pan: (15, 15),
            wave: Some([0; 32]),
        };
        assert!(d.sample(0, 0, now(true, 1700, 15)));
        assert!(d.sample(0, 1, now(true, 1700, 14)));
        // A semitone up: the note bent.
        assert!(d.sample(0, 2, now(true, 1720, 14)));
        // Started anew by the game: a new note.
        d.restarted[0] = true;
        assert!(d.sample(0, 3, now(true, 1720, 14)));
        assert!(!d.sample(0, 4, now(false, 1720, 14)));
        let e = d.take();
        assert!(matches!(e[0], (0, Event::On { ch: 0, .. })));
        assert!(matches!(e[1], (1, Event::Volume { ch: 0, volume: 14 })));
        assert!(matches!(e[2], (2, Event::Bend { ch: 0, .. })));
        assert!(matches!(e[3], (3, Event::Off { ch: 0 })));
        assert!(matches!(e[4], (3, Event::On { ch: 0, .. })));
        assert!(matches!(e[5], (4, Event::Off { ch: 0 })));
        assert_eq!(e.len(), 6);
    }
}
