// SPDX-License-Identifier: MIT
//! The VSU (docs/RESEARCH.md, "The VSU"): five wave channels of 32 six-bit samples (the fifth with
//! sweep and modulation) and a noise channel, each with an interval timer, an envelope and a stereo
//! level; mixed to 10 bits per side and passed through the console's high-pass filter.
//!
//! Clocks: the VSU runs at 5 MHz (a quarter of the CPU's 20 MHz) and puts out a sample every 120
//! clocks (41 666.7 Hz). A wave channel steps to its next sample every `2048 − F` clocks, noise
//! every `10 × (2048 − F)`; the interval timer ticks every 3.84 ms, the envelope every 15.36 ms,
//! sweep and modulation every 0.96 ms or 7.68 ms.

/// CPU cycles per output sample.
pub const SAMPLE_CYCLES: u32 = 480;
/// Output samples a second (`20 MHz / 480`, rounded).
pub const RATE: u32 = 41_667;

const CLOCKS_PER_SAMPLE: i32 = 120;
const INTERVAL_CLOCKS: i32 = 19_200;
const ENVELOPE_CLOCKS: i32 = 76_800;

#[derive(Debug, Clone, Default)]
struct Channel {
    on: bool,
    auto: bool,
    interval: u8,
    interval_left: i32,
    interval_count: u8,
    left: u8,
    right: u8,
    /// The frequency as last written, and as now in effect (sweep and modulation change this).
    freq_written: u16,
    freq: u16,
    env_value: u8,
    env_up: bool,
    env_interval: u8,
    env_repeat: bool,
    env_on: bool,
    env_level: u8,
    env_left: i32,
    wave: u8,
    pos: u8,
    step_left: i32,
    /// Channel 5: sweep and modulation.
    mod_on: bool,
    mod_repeat: bool,
    modulate: bool,
    swp: u8,
    mod_left: i32,
    mod_pos: u8,
    /// Channel 6: the noise register and its tap.
    tap: u8,
    lfsr: u16,
    noise_out: u8,
}

#[derive(Clone)]
pub struct Vsu {
    channels: [Channel; 6],
    /// Five waves of 32 samples.
    waves: [[u8; 32]; 5],
    modulation: [i8; 32],
    /// CPU cycles not yet turned into a sample.
    pending: u32,
    /// Interleaved stereo samples made since the last `take`.
    out: Vec<i16>,
    /// The high-pass filter's state per side: last input and output.
    filter: [(f32, f32); 2],
    /// `music = instruments`: the notes read from the wave channels, which are muted while an
    /// instrument plays them (none: the chip alone, as the original).
    pub music: Option<crate::music::Decoder>,
}

impl Default for Vsu {
    fn default() -> Vsu {
        Vsu {
            channels: Default::default(),
            waves: [[0; 32]; 5],
            modulation: [0; 32],
            pending: 0,
            out: Vec::new(),
            filter: [(0.0, 0.0); 2],
            music: None,
        }
    }
}

const TAPS: [u16; 8] = [14, 10, 13, 4, 8, 6, 9, 11];

impl Vsu {
    fn any_on(&self) -> bool {
        self.channels.iter().any(|c| c.on)
    }

    /// A byte written at `addr` (the VSU takes bytes only).
    pub fn write8(&mut self, addr: u32, v: u8) {
        let a = (addr & 0x7ff) as usize;
        match a {
            0x000..=0x27f => {
                if !self.any_on() {
                    self.waves[a >> 7][(a >> 2) & 31] = v & 63;
                }
            }
            0x280..=0x2ff => {
                if !self.channels[4].on {
                    self.modulation[(a >> 2) & 31] = v as i8;
                }
            }
            0x400..=0x57f => {
                let n = (a - 0x400) >> 6;
                let reg = (a >> 2) & 15;
                self.reg(n, reg, v);
            }
            0x580 if v & 1 != 0 => {
                for c in &mut self.channels {
                    c.on = false;
                }
            }
            _ => {}
        }
    }

    fn reg(&mut self, n: usize, reg: usize, v: u8) {
        let c = &mut self.channels[n];
        match reg {
            0 => {
                if let Some(m) = &mut self.music {
                    if n < crate::music::CHANNELS && v & 0x80 != 0 {
                        m.restarted[n] = true;
                    }
                }
                let c = &mut self.channels[n];
                c.on = v & 0x80 != 0;
                c.auto = v & 0x20 != 0;
                c.interval = v & 31;
                c.interval_count = 0;
                c.interval_left = INTERVAL_CLOCKS;
                c.pos = 0;
                c.step_left = period(n, c.freq);
                c.env_left = ENVELOPE_CLOCKS * (i32::from(c.env_interval) + 1);
                c.mod_left = mod_period(c.swp);
                c.mod_pos = 0;
                if n == 5 {
                    c.lfsr = 0;
                }
            }
            1 => {
                c.left = v >> 4;
                c.right = v & 15;
            }
            2 => {
                c.freq_written = (c.freq_written & 0x700) | u16::from(v);
                c.freq = c.freq_written;
            }
            3 => {
                c.freq_written = (c.freq_written & 0xff) | u16::from(v & 7) << 8;
                c.freq = c.freq_written;
            }
            4 => {
                c.env_value = v >> 4;
                c.env_level = v >> 4;
                c.env_up = v & 8 != 0;
                c.env_interval = v & 7;
            }
            5 => {
                c.env_repeat = v & 2 != 0;
                c.env_on = v & 1 != 0;
                if n == 4 {
                    c.mod_on = v & 0x40 != 0;
                    c.mod_repeat = v & 0x20 != 0;
                    c.modulate = v & 0x10 != 0;
                }
                if n == 5 {
                    c.tap = (v >> 4) & 7;
                    c.lfsr = 0;
                }
            }
            6 if n < 5 => c.wave = v & 7,
            7 if n == 4 => c.swp = v,
            _ => {}
        }
    }

    /// Runs the VSU for `cycles` CPU cycles, making samples.
    pub fn advance(&mut self, cycles: u32) {
        self.pending += cycles;
        while self.pending >= SAMPLE_CYCLES {
            self.pending -= SAMPLE_CYCLES;
            self.sample();
        }
    }

    /// Cycles until the next sample (the runtime catches the VSU up before a register write).
    pub fn until_sample(&self) -> u32 {
        SAMPLE_CYCLES - self.pending
    }

    fn sample(&mut self) {
        let mut mix = [0u32; 2];
        let at = self.out.len() / 2;
        for n in 0..6 {
            self.clock(n);
            let c = &self.channels[n];
            if let (Some(m), true) = (&mut self.music, n < crate::music::CHANNELS) {
                let now = crate::music::Now {
                    sounding: c.on && c.env_level > 0 && (c.left | c.right) > 0,
                    freq: c.freq,
                    volume: c.env_level,
                    pan: (c.left, c.right),
                    wave: self.waves.get(usize::from(c.wave)).copied(),
                };
                if m.sample(n, at, now) {
                    continue;
                }
            }
            if !c.on {
                continue;
            }
            let s = if n == 5 {
                u32::from(c.noise_out)
            } else if c.wave < 5 {
                u32::from(self.waves[usize::from(c.wave)][usize::from(c.pos)])
            } else {
                0
            };
            for (side, lv) in [c.left, c.right].into_iter().enumerate() {
                let mut amp = (u32::from(lv) * u32::from(c.env_level)) >> 3;
                if lv != 0 && c.env_level != 0 {
                    amp += 1;
                }
                mix[side] += s * amp;
            }
        }
        // 14 bits to 10, then the console's high-pass filter (RC = 0.022 s).
        const ALPHA: f32 = 0.022 / (0.022 + 1.0 / RATE as f32);
        for (side, m) in mix.into_iter().enumerate() {
            let x = (m >> 3) as f32;
            let (px, py) = self.filter[side];
            let y = ALPHA * (py + x - px);
            self.filter[side] = (x, y);
            self.out.push((y * 80.0).clamp(-32768.0, 32767.0) as i16);
        }
    }

    /// One sample's worth of clocks for channel `n`: its wave or noise, interval, envelope, sweep.
    fn clock(&mut self, n: usize) {
        let c = &mut self.channels[n];
        if !c.on {
            return;
        }
        c.step_left -= CLOCKS_PER_SAMPLE;
        while c.step_left <= 0 {
            c.step_left += period(n, c.freq);
            if n == 5 {
                let bit = !(((c.lfsr >> 7) ^ (c.lfsr >> TAPS[usize::from(c.tap)])) & 1) & 1;
                c.lfsr = ((c.lfsr << 1) | bit) & 0x7fff;
                c.noise_out = if bit != 0 { 63 } else { 0 };
            } else {
                c.pos = (c.pos + 1) & 31;
            }
        }
        if c.auto {
            c.interval_left -= CLOCKS_PER_SAMPLE;
            if c.interval_left <= 0 {
                c.interval_left += INTERVAL_CLOCKS;
                if c.interval_count >= c.interval {
                    c.on = false;
                    return;
                }
                c.interval_count += 1;
            }
        }
        c.env_left -= CLOCKS_PER_SAMPLE;
        if c.env_left <= 0 {
            c.env_left += ENVELOPE_CLOCKS * (i32::from(c.env_interval) + 1);
            if c.env_on {
                if !c.env_up && c.env_level > 0 {
                    c.env_level -= 1;
                } else if c.env_up && c.env_level < 15 {
                    c.env_level += 1;
                } else if c.env_repeat {
                    c.env_level = c.env_value;
                }
            }
        }
        if n == 4 {
            let interval = (c.swp >> 4) & 7;
            c.mod_left -= CLOCKS_PER_SAMPLE;
            if c.mod_left <= 0 {
                c.mod_left += mod_period(c.swp);
                if c.mod_on && interval != 0 {
                    if c.modulate {
                        if c.mod_pos < 32 {
                            let m = i32::from(self.modulation[usize::from(c.mod_pos)]);
                            c.freq = ((i32::from(c.freq_written) + m) & 0x7ff) as u16;
                            c.mod_pos += 1;
                            if c.mod_pos == 32 && c.mod_repeat {
                                c.mod_pos = 0;
                            }
                        }
                    } else {
                        let d = c.freq >> (c.swp & 7);
                        let f = if c.swp & 8 != 0 {
                            c.freq + d
                        } else {
                            c.freq.wrapping_sub(d)
                        };
                        if f > 2047 {
                            c.on = false;
                        } else {
                            c.freq = f;
                        }
                    }
                }
            }
        }
    }

    /// The samples made since the last call (interleaved stereo at [`RATE`]).
    /// Its state for a rewind: everything (the notes' decoder too) but the samples not taken yet.
    pub fn state(&self) -> Vsu {
        Vsu {
            channels: self.channels.clone(),
            waves: self.waves,
            modulation: self.modulation,
            pending: self.pending,
            out: Vec::new(),
            filter: self.filter,
            music: self.music.clone(),
        }
    }

    /// Back to a state [`Vsu::state`] took; the samples not taken yet stay, and so does whether
    /// the notes are read (`music = instruments` may have changed since).
    pub fn set_state(&mut self, s: &Vsu) {
        let out = std::mem::take(&mut self.out);
        let music = self.music.is_some();
        *self = s.state();
        self.out = out;
        // The notes read but not taken belong to the time left behind.
        if let Some(m) = &mut self.music {
            m.take();
        }
        match (music, &self.music) {
            (false, Some(_)) => self.music = None,
            (true, None) => self.music = Some(Default::default()),
            _ => {}
        }
    }

    pub fn take(&mut self, into: &mut Vec<i16>) {
        into.append(&mut self.out);
    }

    /// The notes read since the last [`Vsu::take`], each at its sample among the ones it hands
    /// on (take them together).
    pub fn take_music(&mut self) -> Vec<(usize, crate::music::Event)> {
        self.music.as_mut().map(|m| m.take()).unwrap_or_default()
    }
}

/// VSU clocks between two steps of channel `n` at frequency value `f`.
fn period(n: usize, f: u16) -> i32 {
    let p = 2048 - i32::from(f & 0x7ff);
    if n == 5 {
        p * 10
    } else {
        p
    }
}

fn mod_period(swp: u8) -> i32 {
    let unit = if swp & 0x80 != 0 { 38_400 } else { 4_800 };
    unit * i32::from(((swp >> 4) & 7).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(v: &mut Vsu, a: u32, x: u8) {
        v.write8(0x0100_0000 + a, x);
    }

    #[test]
    fn a_square_wave_sounds_at_its_frequency() {
        let mut v = Vsu::default();
        for i in 0..32 {
            w(&mut v, i * 4, if i < 16 { 63 } else { 0 });
        }
        // Channel 1: F = 2048 - 40 → a step every 40 clocks, a cycle every 1280 clocks (3906 Hz).
        let f = 2048 - 40u16;
        w(&mut v, 0x404, 0xff);
        w(&mut v, 0x408, f as u8);
        w(&mut v, 0x40c, (f >> 8) as u8);
        w(&mut v, 0x410, 0xf0);
        w(&mut v, 0x418, 0);
        w(&mut v, 0x400, 0x80);
        v.advance(SAMPLE_CYCLES * RATE / 10);
        let mut out = Vec::new();
        v.take(&mut out);
        assert_eq!(out.len(), (RATE / 10 * 2) as usize);
        // Count sign changes of the filtered left channel: about 2 × 3906 per second.
        let left: Vec<i16> = out.iter().step_by(2).copied().collect();
        let crossings = left
            .windows(2)
            .filter(|p| (p[0] >= 0) != (p[1] >= 0))
            .count();
        assert!(
            (700..=860).contains(&crossings),
            "{crossings} crossings in 0.1 s"
        );
        // Wave RAM is locked while a channel plays.
        w(&mut v, 0, 5);
        assert_eq!(v.waves[0][0], 63);
    }

    #[test]
    fn interval_and_envelope_end_a_note() {
        let mut v = Vsu::default();
        w(&mut v, 0x404, 0xff);
        w(&mut v, 0x410, 0xf1); // level 15, decay every 2 × 15.36 ms
        w(&mut v, 0x414, 0x01);
        w(&mut v, 0x400, 0x80 | 0x20 | 2); // auto-stop after 3 × 3.84 ms
        v.advance(SAMPLE_CYCLES * 200);
        assert!(v.channels[0].on);
        v.advance(SAMPLE_CYCLES * 400);
        assert!(!v.channels[0].on);
    }
}
