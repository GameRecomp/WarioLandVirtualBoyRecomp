// SPDX-License-Identifier: MIT
//! The music played again by a SoundFont's instruments (`music = instruments`, docs/PLAN.md): the
//! notes the VSU's decoder reads ([`rc_hw::music`]) become MIDI messages by the instrument map
//! below, a SoundFont 2 synthesizer (`rustysynth`) plays them, and its sound joins the chip's,
//! which leaves the channels it plays out of its mix. As WarioLand3Recomp's.
//!
//! The SoundFont: the first `.sf2` in `music/` of the user directory, else the one built in (the
//! instruments the map plays cut out of GeneralUser GS by WarioLand3Recomp;
//! LICENSES/GeneralUser-GS.txt).

use rc_hw::music::{Event, Timbre, BEND_RANGE, CHANNELS, HARMONICS};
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

/// The map that takes the built-in one's place, in `music/` of the user directory: to tune the
/// instruments by ear (as WarioLand3Recomp's `instruments.toml`).
pub const MAP_FILE: &str = "instruments.toml";

/// Which instrument plays a note: a bass low, else by the wave's timbre, or by the wave itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Map {
    /// Below this key a wave channel plays [`Map::bass`].
    pub bass_below: f32,
    pub bass: Patch,
    pub soft: Patch,
    pub hollow: Patch,
    pub bright: Patch,
    /// By the wave's id ([`rc_hw::music::wave_id`], as `RC_MUSIC_LOG` prints it): before all else.
    pub waves: std::collections::HashMap<u32, Patch>,
    /// Each wave played by the instrument whose harmonics lie closest to its own (measured,
    /// [`Instruments`]) rather than by `soft`, `hollow` and `bright`; the bass and `waves` still
    /// first. On without a map file; a map file turns it off unless it says `spectral = true`.
    pub spectral: bool,
}

/// The instruments a wave may be matched to (General MIDI numbers, 1-128) and their channel
/// volume: the melodic ones of the built-in SoundFont.
pub const CANDIDATES: [(u8, u8); 6] = [
    (74, 105), // Flute
    (72, 100), // Clarinet
    (81, 85),  // Lead 1 (square)
    (49, 95),  // String Ensemble 1
    (20, 90),  // Church Organ
    (51, 90),  // Synth Strings 1
];

/// How far apart two sets of harmonics are: the logarithms of harmonics 2-8 compared (a little
/// floor so that silence and near-silence count as alike).
pub fn distance(a: &[f32; HARMONICS], b: &[f32; HARMONICS]) -> f32 {
    (1..HARMONICS)
        .map(|k| ((a[k] + 0.02) / (b[k] + 0.02)).ln().abs())
        .sum()
}

impl Default for Map {
    /// The built-in map (its programs are among the built-in SoundFont's): below the G under
    /// middle C a bass; a soft wave a flute, a hollow one a clarinet, a bright one a square lead.
    fn default() -> Map {
        Map {
            bass_below: 55.0,
            bass: patch(34, 110),   // Electric Bass (finger)
            soft: patch(74, 105),   // Flute
            hollow: patch(72, 100), // Clarinet
            bright: patch(81, 85),  // Lead 1 (square)
            waves: Default::default(),
            spectral: true,
        }
    }
}

impl Map {
    /// The instrument for a note of `wave` (its id and timbre) at `key`.
    pub fn patch(&self, wave: u32, timbre: Timbre, key: f32) -> Patch {
        if let Some(p) = self.waves.get(&wave) {
            return *p;
        }
        if key < self.bass_below {
            return self.bass;
        }
        match timbre {
            Timbre::Soft => self.soft,
            Timbre::Hollow => self.hollow,
            Timbre::Bright => self.bright,
        }
    }

    /// A map file over the defaults: `bass_below`, the patches `bass`, `soft`, `hollow`,
    /// `bright` as `{ program = 1-128, volume = 0-127 }` (the General MIDI list's numbers), and
    /// `[waves]` with patches by the wave's id in hexadecimal. What it leaves out keeps the
    /// default.
    pub fn parse(text: &str) -> Result<Map, String> {
        let v: toml::Table = text.parse().map_err(|e| format!("{e}"))?;
        let mut m = Map {
            spectral: false,
            ..Map::default()
        };
        let patch_of = |name: &str, t: &toml::Value, d: Patch| -> Result<Patch, String> {
            let t = t
                .as_table()
                .ok_or(format!("{name}: {{ program, volume }}"))?;
            let num = |k: &str, lo: i64, hi: i64, default: i64| -> Result<i64, String> {
                match t.get(k) {
                    None => Ok(default),
                    Some(x) => x
                        .as_integer()
                        .filter(|n| (lo..=hi).contains(n))
                        .ok_or(format!("{name}.{k}: {lo} to {hi}")),
                }
            };
            Ok(Patch {
                program: (num("program", 1, 128, i64::from(d.program) + 1)? - 1) as u8,
                volume: num("volume", 0, 127, i64::from(d.volume))? as u8,
            })
        };
        for (k, val) in &v {
            match k.as_str() {
                "bass_below" => {
                    m.bass_below = val
                        .as_integer()
                        .map(|n| n as f32)
                        .or(val.as_float().map(|f| f as f32))
                        .ok_or("bass_below: a MIDI key")?;
                }
                "spectral" => m.spectral = val.as_bool().ok_or("spectral: true or false")?,
                "bass" => m.bass = patch_of(k, val, m.bass)?,
                "soft" => m.soft = patch_of(k, val, m.soft)?,
                "hollow" => m.hollow = patch_of(k, val, m.hollow)?,
                "bright" => m.bright = patch_of(k, val, m.bright)?,
                "waves" => {
                    let t = val.as_table().ok_or("[waves]: wave ids and patches")?;
                    for (id, p) in t {
                        let n = u32::from_str_radix(id.trim_start_matches("0x"), 16)
                            .map_err(|_| format!("waves: {id} is no hexadecimal id"))?;
                        m.waves.insert(n, patch_of(id, p, m.soft)?);
                    }
                }
                _ => {
                    return Err(format!(
                        "{k}: unknown (bass_below, bass, soft, hollow, bright, spectral, waves)"
                    ))
                }
            }
        }
        Ok(m)
    }

    /// `music/instruments.toml` of `user`, else the built-in map; what is wrong in the file is
    /// reported and the built-in map taken.
    pub fn load(user: &Path) -> Map {
        let f = user.join(DIR).join(MAP_FILE);
        match std::fs::read_to_string(&f) {
            Ok(text) => match Map::parse(&text) {
                Ok(m) => {
                    eprintln!("music: {}", f.display());
                    m
                }
                Err(e) => {
                    eprintln!("{}: {e} (the built-in map plays)", f.display());
                    Map::default()
                }
            },
            Err(_) => Map::default(),
        }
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
    pub map: Map,
    /// The candidates' harmonics as this SoundFont plays them, and the instrument each wave got.
    profiles: Vec<(Patch, [f32; HARMONICS])>,
    chosen: std::collections::HashMap<u32, Patch>,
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
        let font = std::sync::Arc::new(font);
        let profiles = profiles(&font, &settings);
        let mut synth = rustysynth::Synthesizer::new(&font, &settings)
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
            map: Map::default(),
            profiles,
            chosen: Default::default(),
            queue: Vec::new(),
            left: Vec::new(),
            right: Vec::new(),
        })
    }

    /// The player's SoundFont in `user`'s `music/`, else the built-in one, and the map there
    /// ([`Map::load`]).
    pub fn load(user: &Path) -> Result<Instruments, String> {
        let mut i = match find_soundfont(user) {
            Some(p) => {
                let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                eprintln!("music: {}", p.display());
                Instruments::new(&bytes)?
            }
            None => Instruments::new(builtin_soundfont())?,
        };
        i.map = Map::load(user);
        Ok(i)
    }

    /// The instrument for a note: a wave's own patch, the bass, then (with `spectral`) the
    /// candidate closest to the wave's harmonics, else by its timbre.
    fn patch(&mut self, wave: u32, timbre: Timbre, h: &[f32; HARMONICS], key: f32) -> Patch {
        let m = &self.map;
        if m.waves.contains_key(&wave)
            || key < m.bass_below
            || !m.spectral
            || self.profiles.is_empty()
        {
            return m.patch(wave, timbre, key);
        }
        let profiles = &self.profiles;
        *self.chosen.entry(wave).or_insert_with(|| {
            profiles
                .iter()
                .min_by(|a, b| distance(h, &a.1).total_cmp(&distance(h, &b.1)))
                .map(|p| p.0)
                .unwrap()
        })
    }

    /// The instrument each wave played so far got (its id, the General MIDI number 1-128), for a
    /// map file.
    pub fn chosen(&self) -> Vec<(u32, u8)> {
        let mut v: Vec<(u32, u8)> = self
            .chosen
            .iter()
            .map(|(&w, p)| (w, p.program + 1))
            .collect();
        v.sort();
        v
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
                wave,
                harmonics,
            } => {
                let p = self.patch(wave, timbre, &harmonics, key);
                let v = &mut self.voices[usize::from(ch)];
                if let Some(k) = v.key.take() {
                    out.push([0x80 | ch, k, 0]);
                }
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

/// Each candidate the SoundFont has, played alone (A at 440 Hz, a synthesizer of its own, so
/// nothing is heard) and measured: its harmonics 1-8 against the first, over its held part.
fn profiles(
    font: &std::sync::Arc<rustysynth::SoundFont>,
    settings: &rustysynth::SynthesizerSettings,
) -> Vec<(Patch, [f32; HARMONICS])> {
    let has = |program: u8| {
        font.get_presets()
            .iter()
            .any(|p| p.get_bank_number() == 0 && p.get_patch_number() == i32::from(program))
    };
    let rate = settings.sample_rate as f32;
    let mut out = Vec::new();
    for (number, volume) in CANDIDATES {
        let p = patch(number, volume);
        if !has(p.program) {
            continue;
        }
        let Ok(mut synth) = rustysynth::Synthesizer::new(font, settings) else {
            continue;
        };
        send(&mut synth, [0xc0, p.program, 0]);
        send(&mut synth, [0x90, 69, 100]);
        let n = (rate * 0.35) as usize;
        let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
        synth.render(&mut l, &mut r);
        // The held part, past the attack.
        let held: Vec<f32> = l[n / 3..]
            .iter()
            .zip(&r[n / 3..])
            .map(|(a, b)| a + b)
            .collect();
        let magnitude = |hz: f32| {
            // Goertzel's algorithm at `hz`.
            let w = std::f32::consts::TAU * hz / rate;
            let c = 2.0 * w.cos();
            let (mut s1, mut s2) = (0.0f32, 0.0f32);
            for &x in &held {
                let s0 = x + c * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt()
        };
        let h1 = magnitude(440.0).max(1e-6);
        let h = std::array::from_fn(|k| magnitude(440.0 * (k + 1) as f32) / h1);
        out.push((p, h));
    }
    out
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
    fn waves_get_the_instrument_closest_to_their_harmonics() {
        let mut ins = Instruments::new(builtin_soundfont()).unwrap();
        assert_eq!(
            ins.profiles.len(),
            CANDIDATES.len(),
            "every candidate in the SoundFont"
        );
        let square: [u8; 32] = std::array::from_fn(|i| if i < 16 { 63 } else { 0 });
        let sine: [u8; 32] = std::array::from_fn(|i| {
            (31.5 + 31.5 * (std::f32::consts::TAU * i as f32 / 32.0).sin()).round() as u8
        });
        for (wave, id) in [(sine, 1), (square, 2)] {
            ins.notes(&[(
                0,
                Event::On {
                    ch: 0,
                    key: 70.0,
                    volume: 15,
                    pan: (15, 15),
                    timbre: rc_hw::music::timbre_of(&wave),
                    wave: id,
                    harmonics: rc_hw::music::harmonics_of(&wave),
                },
            )]);
            ins.mix(&mut [0i16; 64]);
        }
        let chosen = ins.chosen();
        eprintln!("chosen {chosen:?}");
        for (p, h) in &ins.profiles {
            eprintln!("program {}: {h:.3?}", p.program + 1);
        }
        assert_eq!(chosen.len(), 2);
        assert_ne!(
            chosen[0].1, chosen[1].1,
            "a sine and a square: different instruments"
        );
    }

    #[test]
    fn a_map_file_over_the_built_in_map() {
        let m = Map::parse(
            "bass_below = 48\nsoft = { program = 49, volume = 90 }\n[waves]\nab12cd34 = { program = 20 }\n",
        )
        .unwrap();
        assert_eq!(m.bass_below, 48.0);
        assert_eq!(
            m.soft,
            Patch {
                program: 48,
                volume: 90
            }
        );
        assert_eq!(m.hollow, Map::default().hollow, "left out: the default");
        assert_eq!(
            m.patch(0xab12_cd34, Timbre::Bright, 30.0).program,
            19,
            "a wave's own first"
        );
        assert_eq!(m.patch(1, Timbre::Soft, 50.0), m.soft);
        assert_eq!(m.patch(1, Timbre::Soft, 40.0), m.bass);
        let v = Map::parse("bright = { volume = 60 }").unwrap();
        assert_eq!(
            v.bright.program,
            Map::default().bright.program,
            "program left out: kept"
        );
        assert_eq!(v.bright.volume, 60);
        assert!(Map::parse("loud = 3").is_err());
        assert!(Map::parse("soft = { program = 200 }").is_err());
    }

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
                wave: 0,
                harmonics: [0.0; HARMONICS],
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
                    wave: 0,
                    harmonics: [0.0; HARMONICS],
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
                    wave: 0,
                    harmonics: [0.0; HARMONICS],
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
