//! Pure-Rust TI SN76489 / Tandy 1000 3-voice PSG + noise emulator.
//!
//! Emulates the 3 square-wave tone channels and 15-bit LFSR noise channel
//! clocked from the standard NTSC colorburst crystal (3,579,545 Hz / 16).

/// NTSC colorburst clock (Hz) used by the Tandy 1000 SN76496 / SN76489.
pub const SN76489_CLOCK_HZ: f64 = 3_579_545.0;

/// SN76489 internal divider before the 10-bit tone counters.
const INTERNAL_DIVIDER: f64 = 16.0;

/// 2 dB per attenuation step (0 = loudest, 15 = silent).
const VOLUME_TABLE: [f32; 16] = [
    1.0,
    0.794_328_2,
    0.630_957_37,
    0.501_187_2,
    0.398_107_17,
    0.316_227_76,
    0.251_188_64,
    0.199_526_24,
    0.158_489_32,
    0.125_892_54,
    0.1,
    0.079_432_82,
    0.063_095_74,
    0.050_118_724,
    0.039_810_718,
    0.0,
];

/// Emulated TI SN76489 programmable sound generator.
#[derive(Clone, Debug)]
pub struct Sn76489Chip {
    sample_rate: f64,
    clocks_per_sample: f64,
    /// 10-bit period registers for tone channels 0..2.
    tone_period: [u16; 3],
    /// Fractional countdown timers for tone channels 0..2.
    tone_counter: [f64; 3],
    /// Current square-wave polarity (+1 or -1) for tone channels 0..2.
    tone_out: [i8; 3],
    /// Noise control register (bits 2..0: bit 2 = white/periodic, bits 1..0 = shift rate).
    noise_ctrl: u8,
    /// Noise countdown timer.
    noise_counter: f64,
    /// 15-bit LFSR shift register (Tandy / SN76496).
    noise_lfsr: u16,
    /// Current noise output polarity (+1 or -1).
    noise_out: i8,
    /// 4-bit attenuation registers for channels 0..3 (15 = silent).
    atten: [u8; 4],
    /// Currently latched register: channel (0..3) and type (false = tone/noise, true = volume).
    latched_ch: usize,
    latched_vol: bool,
}

impl Sn76489Chip {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8000) as f64;
        let mut chip = Self {
            sample_rate: sr,
            clocks_per_sample: (SN76489_CLOCK_HZ / INTERNAL_DIVIDER) / sr,
            tone_period: [0; 3],
            tone_counter: [0.0; 3],
            tone_out: [1; 3],
            noise_ctrl: 0,
            noise_counter: 0.0,
            noise_lfsr: 0x4000,
            noise_out: 1,
            atten: [15; 4],
            latched_ch: 0,
            latched_vol: false,
        };
        chip.reset();
        chip
    }

    pub fn reset(&mut self) {
        self.tone_period = [0; 3];
        self.tone_counter = [0.0; 3];
        self.tone_out = [1; 3];
        self.noise_ctrl = 0;
        self.noise_counter = 0.0;
        self.noise_lfsr = 0x4000;
        self.noise_out = 1;
        self.atten = [15; 4];
        self.latched_ch = 0;
        self.latched_vol = false;
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate as u32
    }

    /// Writes a byte to the SN76489 I/O port (Tandy `0xC0`..`0xC7`).
    pub fn write(&mut self, val: u8) {
        if (val & 0x80) != 0 {
            let ch = ((val >> 5) & 0x03) as usize;
            let is_vol = (val & 0x10) != 0;
            let data = val & 0x0f;
            self.latched_ch = ch;
            self.latched_vol = is_vol;
            if is_vol {
                self.atten[ch] = data;
            } else if ch < 3 {
                self.tone_period[ch] = (self.tone_period[ch] & 0x03f0) | (data as u16);
            } else {
                self.noise_ctrl = data & 0x07;
                self.noise_lfsr = 0x4000;
            }
        } else {
            let ch = self.latched_ch;
            if self.latched_vol {
                self.atten[ch] = val & 0x0f;
            } else if ch < 3 {
                self.tone_period[ch] = (self.tone_period[ch] & 0x000f) | (((val & 0x3f) as u16) << 4);
            } else {
                self.noise_ctrl = val & 0x07;
                self.noise_lfsr = 0x4000;
            }
        }
    }

    #[inline]
    fn effective_tone_period(&self, ch: usize) -> u16 {
        let p = self.tone_period[ch] & 0x03ff;
        if p == 0 {
            1024
        } else {
            p
        }
    }

    #[inline]
    fn noise_period(&self) -> f64 {
        match self.noise_ctrl & 0x03 {
            0 => 16.0,
            1 => 32.0,
            2 => 64.0,
            _ => self.effective_tone_period(2) as f64,
        }
    }

    /// Generates one mono sample in `i16`.
    #[inline]
    pub fn next_sample(&mut self) -> i16 {
        let step = self.clocks_per_sample;
        let mut sum = 0.0f32;

        for ch in 0..3 {
            let p = self.tone_period[ch] & 0x03ff;
            if p <= 1 {
                self.tone_out[ch] = 1;
            } else {
                self.tone_counter[ch] -= step;
                let reload = p as f64;
                while self.tone_counter[ch] <= 0.0 {
                    self.tone_counter[ch] += reload;
                    self.tone_out[ch] = -self.tone_out[ch];
                }
            }
            let vol = VOLUME_TABLE[(self.atten[ch] & 0x0f) as usize];
            sum += (self.tone_out[ch] as f32) * vol;
        }

        // Noise channel (only audible if attenuation < 15)
        let nvol = VOLUME_TABLE[(self.atten[3] & 0x0f) as usize];
        if nvol > 0.0 {
            self.noise_counter -= step;
            let nreload = self.noise_period().max(1.0);
            while self.noise_counter <= 0.0 {
                self.noise_counter += nreload;
                self.noise_out = -self.noise_out;
                if self.noise_out > 0 {
                    let fb = if (self.noise_ctrl & 0x04) != 0 {
                        // White noise: parity of bits 0 and 3 (Tandy / SN76496 15-bit LFSR)
                        (self.noise_lfsr ^ (self.noise_lfsr >> 3)) & 1
                    } else {
                        // Periodic noise: bit 0
                        self.noise_lfsr & 1
                    };
                    self.noise_lfsr = (self.noise_lfsr >> 1) | (fb << 14);
                }
            }
            let nbit = if (self.noise_lfsr & 1) != 0 { 1.0f32 } else { -1.0f32 };
            sum += nbit * nvol;
        }

        // Scale 3 tone channels cleanly into i16 without clipping
        let scaled = (sum * 8_000.0).clamp(-32_767.0, 32_767.0);
        scaled as i16
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        for s in out.iter_mut() {
            *s = self.next_sample();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_channel_generates_expected_frequency() {
        let sr = 44_100u32;
        let mut chip = Sn76489Chip::new(sr);
        // Period 426 -> 3,579,545 / (32 * 426) = ~262.6 Hz (C4)
        let period: u16 = 426;
        chip.write(0x80 | (period & 0x0f) as u8);
        chip.write(((period >> 4) & 0x3f) as u8);
        chip.write(0x90 | 0x00); // ch 0 full volume

        let mut buf = vec![0i16; sr as usize];
        chip.render_i16(&mut buf);

        let crossings = buf.windows(2).filter(|w| (w[0] < 0 && w[1] >= 0) || (w[0] >= 0 && w[1] < 0)).count();
        let approx_hz = crossings as f64 / 2.0;
        assert!((approx_hz - 262.6).abs() < 3.0, "expected ~262.6 Hz, got {approx_hz}");
    }

    #[test]
    fn muted_chip_is_silent() {
        let mut chip = Sn76489Chip::new(44_100);
        let mut buf = vec![0i16; 1024];
        chip.render_i16(&mut buf);
        assert!(buf.iter().all(|&s| s == 0));
    }
}
