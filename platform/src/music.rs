// SPDX-License-Identifier: MIT
//! The music played again by a SoundFont's instruments (`music = instruments`, docs/PLAN.md): the
//! notes the VSU's decoder reads ([`rc_hw::music`]) become MIDI messages by the instrument map
//! below, a SoundFont 2 synthesizer (`rustysynth`) plays them, and its sound joins the chip's,
//! which leaves the channels it plays out of its mix. As WarioLand3Recomp's.
//!
//! The SoundFont: the first `.sf2` in `music/` of the user directory, else the one built in (the
//! instruments the map plays cut out of GeneralUser GS by WarioLand3Recomp;
//! LICENSES/GeneralUser-GS.txt).

use rc_hw::music::{Event, Timbre, BEND_RANGE, CHANNELS};
use std::path::{Path, PathBuf};

/// The folder in the user directory with the player's SoundFont.
pub const DIR: &str = "music";

/// The SoundFont built in.
pub fn builtin_soundfont() -> &'static [u8] {
    include_bytes!("../../assets/music/GeneralUser-GS-subset.sf2")
}

/// The player's SoundFont: the first `.sf2` in `music/` of `user`.
pub fn find_soundfont(user: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(user.join(DIR))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf2")))
        .collect();
    files.sort();
    files.into_iter().next()
}

/// A General MIDI instrument: its program (0–127) and the channel's volume (0–127).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patch {
    pub program: u8,
    pub volume: u8,
}

const fn patch(program_1: u8, volume: u8) -> Patch {
    Patch {
        program: program_1 - 1,
        volume,
    }
}

/// Below this key a wave channel plays a bass (the G below middle C).
pub const BASS_BELOW: f32 = 55.0;

/// The instrument for a note: a bass low, else by the wave's timbre. The programs are among the
/// built-in SoundFont's.
pub fn patch_for(timbre: Timbre, key: f32) -> Patch {
    if key < BASS_BELOW {
        return patch(34, 110); // Electric Bass (finger)
    }
    match timbre {
        Timbre::Soft => patch(74, 105),   // Flute
        Timbre::Hollow => patch(72, 100), // Clarinet
        Timbre::Bright => patch(81, 85),  // Lead 1 (square)
    }
}

/// The synthesizer's full scale against the samples': a SoundFont's note at full level is several
/// times quieter than the chip's square; with this the instruments are about as loud as the chip's
/// channels they take over (the recorded session's music, a second at a time: median 1.0).
const LEVEL: f32 = 6.5;

type Message = [u8; 3];

#[derive(Debug, Clone, Copy, Default)]
struct Voice {
    key: Option<u8>,
    patch: Option<Patch>,
}

/// A pitch bend of `semitones` on channel `ch`.
fn bend(ch: u8, semitones: f32) -> Message {
    let v = (8192.0 + semitones / BEND_RANGE * 8192.0)
        .round()
        .clamp(0.0, 16383.0) as u16;
    [0xe0 | ch, (v & 127) as u8, (v >> 7) as u8]
}

/// A linear loudness (0..=1) as a MIDI controller: voices take the square of volume times
/// expression as their gain, the chip's levels multiply linearly.
fn controller(loudness: f32) -> u8 {
    (127.0 * loudness.clamp(0.0, 1.0).sqrt()).round() as u8
}

/// The synthesizer with its notes waiting for the samples they belong to.
pub struct Instruments {
    synth: rustysynth::Synthesizer,
    voices: [Voice; CHANNELS],
    queue: Vec<(usize, Event)>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Instruments {
    /// The instruments of the SoundFont in `sf2` (its bytes).
    pub fn new(sf2: &[u8]) -> Result<Instruments, String> {
        let font = rustysynth::SoundFont::new(&mut std::io::Cursor::new(sf2))
            .map_err(|e| format!("SoundFont: {e:?}"))?;
        let settings = rustysynth::SynthesizerSettings::new(crate::AUDIO_RATE as i32);
        let mut synth = rustysynth::Synthesizer::new(&std::sync::Arc::new(font), &settings)
            .map_err(|e| format!("synthesizer: {e:?}"))?;
        // Each channel's pitch bend range (RPN 0).
        for c in 0..CHANNELS as u8 {
            let s = 0xb0 | c;
            for m in [
                [s, 101, 0],
                [s, 100, 0],
                [s, 6, BEND_RANGE as u8],
                [s, 38, 0],
                [s, 101, 127],
                [s, 100, 127],
            ] {
                send(&mut synth, m);
            }
        }
        Ok(Instruments {
            synth,
            voices: Default::default(),
            queue: Vec::new(),
            left: Vec::new(),
            right: Vec::new(),
        })
    }

    /// The player's SoundFont in `user`'s `music/`, else the built-in one.
    pub fn load(user: &Path) -> Result<Instruments, String> {
        match find_soundfont(user) {
            Some(p) => {
                let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                eprintln!("music: {}", p.display());
                Instruments::new(&bytes)
            }
            None => Instruments::new(builtin_soundfont()),
        }
    }

    /// The loudness of an envelope level.
    fn expression(volume: u8) -> u8 {
        controller(f32::from(volume.min(15)) / 15.0)
    }

    fn translate(&mut self, e: Event) -> Vec<Message> {
        let mut out = Vec::new();
        match e {
            Event::On {
                ch,
                key,
                volume,
                pan: (l, r),
                timbre,
            } => {
                let v = &mut self.voices[usize::from(ch)];
                if let Some(k) = v.key.take() {
                    out.push([0x80 | ch, k, 0]);
                }
                let p = patch_for(timbre, key);
                if v.patch != Some(p) {
                    v.patch = Some(p);
                    out.push([0xc0 | ch, p.program, 0]);
                }
                let loud = f32::from(l.max(r)) / 15.0;
                let vol = controller(loud * (f32::from(p.volume) / 127.0).powi(2));
                let pan = (64 + (i32::from(r) - i32::from(l)) * 63 / 15).clamp(0, 127) as u8;
                out.push([0xb0 | ch, 7, vol]);
                out.push([0xb0 | ch, 10, pan]);
                out.push([0xb0 | ch, 11, Instruments::expression(volume)]);
                let k = key.round().clamp(0.0, 127.0) as u8;
                out.push(bend(ch, key - f32::from(k)));
                out.push([0x90 | ch, k, 100]);
                v.key = Some(k);
            }
            Event::Volume { ch, volume } => {
                out.push([0xb0 | ch, 11, Instruments::expression(volume)]);
            }
            Event::Bend { ch, key } => {
                if let Some(k) = self.voices[usize::from(ch)].key {
                    out.push(bend(ch, key - f32::from(k)));
                }
            }
            Event::Off { ch } => {
                if let Some(k) = self.voices[usize::from(ch)].key.take() {
                    out.push([0x80 | ch, k, 0]);
                }
            }
        }
        out
    }

    fn apply(&mut self, e: Event) {
        for m in self.translate(e) {
            send(&mut self.synth, m);
        }
    }

    /// Notes for the samples [`Instruments::mix`] gets next; notes still waiting from before (no
    /// samples came) take effect first.
    pub fn notes(&mut self, events: &[(usize, Event)]) {
        for (_, e) in std::mem::take(&mut self.queue) {
            self.apply(e);
        }
        self.queue.extend_from_slice(events);
    }

    /// The instruments played into `samples` (interleaved stereo), each note at its sample.
    pub fn mix(&mut self, samples: &mut [i16]) {
        let frames = samples.len() / 2;
        self.left.resize(frames, 0.0);
        self.right.resize(frames, 0.0);
        let queue = std::mem::take(&mut self.queue);
        let mut done = 0;
        for (at, e) in queue {
            let at = at.min(frames);
            if at > done {
                self.synth
                    .render(&mut self.left[done..at], &mut self.right[done..at]);
                done = at;
            }
            self.apply(e);
        }
        if frames > done {
            self.synth
                .render(&mut self.left[done..frames], &mut self.right[done..frames]);
        }
        let gain = LEVEL * 32767.0;
        for i in 0..frames {
            for (side, buf) in [&self.left, &self.right].into_iter().enumerate() {
                let s = &mut samples[2 * i + side];
                *s = soft_clip(f32::from(*s) + buf[i] * gain);
            }
        }
    }
}

/// A sample, its peaks above three quarters of the range bent towards the end of it, not cut.
fn soft_clip(v: f32) -> i16 {
    const KNEE: f32 = 24_000.0;
    const ROOM: f32 = 32_767.0 - KNEE;
    let a = v.abs();
    let a = if a <= KNEE {
        a
    } else {
        KNEE + (a - KNEE) / (1.0 + (a - KNEE) / ROOM)
    };
    a.copysign(v) as i16
}

fn send(synth: &mut rustysynth::Synthesizer, [status, a, b]: Message) {
    synth.process_midi_message(
        i32::from(status & 15),
        i32::from(status & 0xf0),
        i32::from(a),
        i32::from(b),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_sounds_and_stops() {
        let mut ins = Instruments::new(builtin_soundfont()).unwrap();
        let mut quiet = vec![0i16; 2 * 4000];
        ins.mix(&mut quiet);
        assert!(quiet.iter().all(|&s| s == 0), "nothing before a note");
        ins.notes(&[(
            100,
            Event::On {
                ch: 0,
                key: 69.0,
                volume: 15,
                pan: (15, 15),
                timbre: Timbre::Soft,
            },
        )]);
        let mut played = vec![0i16; 2 * 8000];
        ins.mix(&mut played);
        let peak = played.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 1000, "peak {peak}");
        assert!(
            played[..200].iter().all(|&s| s == 0),
            "the note at its sample"
        );
        // Every programme of the map is in the built-in SoundFont: each makes a sound.
        for (t, key) in [
            (Timbre::Hollow, 70.0),
            (Timbre::Bright, 70.0),
            (Timbre::Soft, 40.0),
        ] {
            let mut ins = Instruments::new(builtin_soundfont()).unwrap();
            ins.notes(&[(
                0,
                Event::On {
                    ch: 1,
                    key,
                    volume: 15,
                    pan: (15, 15),
                    timbre: t,
                },
            )]);
            let mut s = vec![0i16; 2 * 8000];
            ins.mix(&mut s);
            assert!(s.iter().any(|&x| x.unsigned_abs() > 500), "{t:?} at {key}");
        }
    }
}

/// A note's loudness per instrument, to tune [`LEVEL`] by (`cargo test -p rc-platform loudness --
/// --ignored --nocapture`); the chip's loudest square on one channel is about 9000 RMS.
#[cfg(test)]
mod measure {
    use super::*;
    #[test]
    #[ignore]
    fn loudness() {
        for (t, key) in [
            (Timbre::Soft, 70.0),
            (Timbre::Hollow, 70.0),
            (Timbre::Bright, 70.0),
            (Timbre::Soft, 45.0),
        ] {
            let mut ins = Instruments::new(builtin_soundfont()).unwrap();
            ins.notes(&[(
                0,
                Event::On {
                    ch: 0,
                    key,
                    volume: 15,
                    pan: (15, 15),
                    timbre: t,
                },
            )]);
            let mut s = vec![0i16; 2 * 20000];
            ins.mix(&mut s);
            let rms =
                (s.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
            eprintln!("{t:?} {key}: rms {rms:.0}");
        }
    }
}
