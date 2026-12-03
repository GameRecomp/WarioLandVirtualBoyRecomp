// SPDX-License-Identifier: MIT
//! The timer (`TLR`, `THR`, `TCR`): a 16-bit down-counter ticking every 20 µs or every 100 µs,
//! reloading after zero. Reaching zero sets the zero status and, when enabled, requests interrupt
//! level 1; the request is acknowledged by writing `TCR` with the interrupt disabled (or with
//! Z-Stat-Clr), whatever the zero status then is: Virtual Boy Wario Land acknowledges that way and
//! leaves the status set.

/// CPU cycles (20 MHz) per 20 µs tick.
pub const TICK_CYCLES: u64 = 400;

const T_ENB: u8 = 1 << 0;
const Z_STAT: u8 = 1 << 1;
const Z_STAT_CLR: u8 = 1 << 2;
const TIM_Z_INT: u8 = 1 << 3;
const T_CLK_SEL: u8 = 1 << 4;

#[derive(Debug, Clone)]
pub struct Timer {
    pub counter: u16,
    pub reload: u16,
    tcr: u8,
    /// The 20 µs tick counter, modulo 5.
    tick: u8,
    /// Interrupt level 1 requested (until acknowledged).
    request: bool,
}

impl Default for Timer {
    fn default() -> Timer {
        Timer {
            counter: 0xffff,
            reload: 0,
            tcr: 0,
            tick: 0,
            request: false,
        }
    }
}

impl Timer {
    fn enabled(&self) -> bool {
        self.tcr & T_ENB != 0
    }

    /// One 20 µs tick.
    pub fn tick(&mut self) {
        self.tick = (self.tick + 1) % 5;
        if self.enabled() && (self.tcr & T_CLK_SEL != 0 || self.tick == 0) {
            self.count();
        }
    }

    fn count(&mut self) {
        if self.counter == 0 {
            self.counter = self.reload;
        } else {
            self.counter -= 1;
            if self.counter == 0 {
                self.zero();
            }
        }
    }

    fn zero(&mut self) {
        self.tcr |= Z_STAT;
        if self.tcr & TIM_Z_INT != 0 {
            self.request = true;
        }
    }

    /// Whether the next tick can change anything (else the runtime need not tick it).
    pub fn running(&self) -> bool {
        self.enabled()
    }

    /// How many 20 µs ticks from now the counter next reaches zero (the one thing a tick does
    /// that the CPU sees without reading the registers, which catch the timer up anyway).
    pub fn ticks_until_zero(&self) -> Option<u64> {
        if !self.enabled() {
            return None;
        }
        let decrements = match (self.counter, self.reload) {
            (0, 0) => return None,
            (0, r) => 1 + u64::from(r),
            (c, _) => u64::from(c),
        };
        if self.tcr & T_CLK_SEL != 0 {
            Some(decrements)
        } else {
            Some((5 - u64::from(self.tick)) + 5 * (decrements - 1))
        }
    }

    /// Interrupt level 1 requested.
    pub fn irq(&self) -> bool {
        self.request
    }

    /// A register read: `0x18` TLR, `0x1C` THR, `0x20` TCR (unused bits and Z-Stat-Clr read 1).
    pub fn read(&self, reg: u32) -> u8 {
        match reg {
            0x18 => self.counter as u8,
            0x1c => (self.counter >> 8) as u8,
            _ => self.tcr | 0xe4,
        }
    }

    pub fn write(&mut self, reg: u32, v: u8) {
        match reg {
            0x18 | 0x1c => {
                self.reload = if reg == 0x18 {
                    (self.reload & 0xff00) | u16::from(v)
                } else {
                    (self.reload & 0x00ff) | u16::from(v) << 8
                };
                let was = self.counter;
                self.counter = self.reload;
                self.tick = 0;
                if was != 0 && self.counter == 0 && self.enabled() {
                    self.zero();
                }
            }
            _ => {
                let was_enabled = self.enabled();
                let was_fast = self.tcr & T_CLK_SEL != 0;
                self.tcr = (self.tcr & Z_STAT) | (v & (T_ENB | TIM_Z_INT | T_CLK_SEL));
                if v & Z_STAT_CLR != 0
                    && !(was_enabled && !self.enabled())
                    && (self.counter != 0 || !self.enabled())
                {
                    self.tcr &= !Z_STAT;
                    self.request = false;
                }
                if self.tcr & TIM_Z_INT == 0 {
                    self.request = false;
                }
                if !was_fast && v & T_CLK_SEL != 0 && self.tick != 0 && self.enabled() {
                    self.count();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_reloads_and_interrupts() {
        let mut t = Timer::default();
        t.write(0x18, 2);
        t.write(0x1c, 0);
        t.write(0x20, T_ENB | TIM_Z_INT | T_CLK_SEL);
        t.tick();
        assert!(!t.irq());
        t.tick();
        assert_eq!(t.counter, 0);
        assert!(t.irq());
        t.tick();
        assert_eq!(t.counter, 2);
        t.tick();
        t.write(0x20, T_ENB | TIM_Z_INT | T_CLK_SEL | Z_STAT_CLR);
        assert!(!t.irq());
    }

    #[test]
    fn disabling_the_interrupt_acknowledges_it() {
        let mut t = Timer::default();
        t.write(0x18, 1);
        t.write(0x20, T_ENB | TIM_Z_INT | T_CLK_SEL);
        t.tick();
        assert!(t.irq());
        t.write(0x20, T_ENB | T_CLK_SEL);
        t.write(0x20, T_ENB | TIM_Z_INT | T_CLK_SEL);
        assert!(!t.irq(), "acknowledged, though the zero status stays");
        assert_ne!(t.read(0x20) & Z_STAT, 0);
    }

    #[test]
    fn the_next_zero_is_foreseen() {
        for fast in [false, true] {
            let mut t = Timer::default();
            t.write(0x18, 7);
            t.write(0x20, T_ENB | if fast { T_CLK_SEL } else { 0 });
            t.tick();
            t.tick();
            for _ in 0..3 {
                let n = t.ticks_until_zero().unwrap();
                // No new zero before the predicted tick (it may stay 0 until it reloads).
                for _ in 1..n {
                    let was = t.counter;
                    t.tick();
                    assert!(t.counter != 0 || was == 0, "fast {fast}: early zero");
                }
                t.tick();
                assert_eq!(t.counter, 0, "fast {fast}");
            }
        }
    }

    #[test]
    fn slow_ticks_every_fifth() {
        let mut t = Timer::default();
        t.write(0x18, 10);
        t.write(0x20, T_ENB);
        for _ in 0..4 {
            t.tick();
        }
        assert_eq!(t.counter, 10);
        t.tick();
        assert_eq!(t.counter, 9);
    }
}
