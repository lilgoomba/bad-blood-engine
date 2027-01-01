//! Pure-Rust Yamaha YM3812 (AdLib / OPL2) melodic synthesizer.
//!
//! Designed for Origin's `MDRV.C00` AdLib music driver (9 two-operator FM/AM
//! melodic channels, 4 OPL2 waveforms, ADSR envelopes, KSL/TL attenuation,
//! operator 1 feedback, AM/VIB LFOs). Runs at the native YM3812 clock
//! (`49716 Hz`) and linearly resamples to any output sample rate (e.g. `44100 Hz`).

use std::f64::consts::PI;

/// Native YM3812 (OPL2) sample rate: `3579545 / 72 ≈ 49715.9028 Hz`.
pub const OPL2_NATIVE_RATE: f64 = 3_579_545.0 / 72.0;

/// Operator register offset -> operator slot index (0..17), or `None` for gaps.
const REG_TO_OP: [Option<usize>; 32] = [
    Some(0),
    Some(1),
    Some(2),
    Some(3),
    Some(4),
    Some(5),
    None,
    None,
    Some(6),
    Some(7),
    Some(8),
    Some(9),
    Some(10),
    Some(11),
    None,
    None,
    Some(12),
    Some(13),
    Some(14),
    Some(15),
    Some(16),
    Some(17),
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
];

/// Channel (0..8) -> (modulator operator index, carrier operator index).
const CHAN_OPS: [(usize, usize); 9] = [(0, 3), (1, 4), (2, 5), (6, 9), (7, 10), (8, 11), (12, 15), (13, 16), (14, 17)];

/// OPL2 frequency multiplier table (in half-units, i.e. `2 * mult`).
const MULT_X2: [u32; 16] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30];

/// OPL2 Key Scale Level (KSL) base attenuation table by F-Number top 4 bits (in 0.375 dB units).
const KSL_TABLE: [i32; 16] = [0, 32, 40, 45, 48, 51, 53, 55, 56, 58, 59, 60, 61, 62, 63, 64];

/// Envelope generator state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EnvState {
    Off,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Debug)]
struct Operator {
    // Register fields
    am: bool,
    vib: bool,
    eg_typ: bool, // true = sustained, false = percussive
    ksr: bool,
    mult: u8,
    ksl: u8,
    tl: u8,
    ar: u8,
    dr: u8,
    sl: u8,
    rr: u8,
    ws: u8,

    // Runtime state
    phase: f64, // 0.0 .. 1.0 (one full cycle)
    env_state: EnvState,
    /// Current envelope attenuation in dB (`0.0` = max volume, `96.0` = silence).
    env_db: f64,
    key_on: bool,
    /// Last two raw outputs for operator-1 self-feedback.
    fb_hist: [f64; 2],
}

impl Default for Operator {
    fn default() -> Self {
        Self {
            am: false,
            vib: false,
            eg_typ: false,
            ksr: false,
            mult: 0,
            ksl: 0,
            tl: 0x3f,
            ar: 0,
            dr: 0,
            sl: 0,
            rr: 0,
            ws: 0,
            phase: 0.0,
            env_state: EnvState::Off,
            env_db: 96.0,
            key_on: false,
            fb_hist: [0.0; 2],
        }
    }
}

impl Operator {
    fn key_on(&mut self) {
        if !self.key_on {
            self.key_on = true;
            self.phase = 0.0;
            self.fb_hist = [0.0; 2];
            if self.ar == 0 {
                self.env_state = EnvState::Off;
                self.env_db = 96.0;
            } else if self.ar == 15 {
                self.env_db = 0.0;
                self.env_state = EnvState::Decay;
            } else {
                self.env_state = EnvState::Attack;
            }
        }
    }

    fn key_off(&mut self) {
        if self.key_on {
            self.key_on = false;
            if self.env_state != EnvState::Off {
                self.env_state = EnvState::Release;
            }
        }
    }

    /// Effective rate index (0..63) including Key Scale Rate (KSR).
    #[inline]
    fn effective_rate(&self, rate4: u8, key_code: u8) -> u8 {
        if rate4 == 0 {
            return 0;
        }
        let ksr_val = if self.ksr { key_code } else { key_code >> 2 };
        ((rate4 as u16) * 4 + (ksr_val as u16)).min(63) as u8
    }

    /// OPL2 envelope decay/release rate in dB per native sample (49716 Hz).
    /// Approximate YM3812 hardware timing: rate 60 decays 96 dB in ~10.6 ms;
    /// each -4 in rate doubles the time.
    #[inline]
    fn decay_db_per_sample(eff_rate: u8) -> f64 {
        if eff_rate == 0 {
            return 0.0;
        }
        // YM3812: at eff_rate = 60, time for 96 dB decay ≈ 0.01057 s (525 samples).
        // Each step of 4 in eff_rate halves the decay time.
        let shift = (60.0 - eff_rate as f64) / 4.0;
        let samples_96db = 525.0 * 2.0_f64.powf(shift);
        96.0 / samples_96db.max(1.0)
    }

    /// OPL2 envelope attack time in samples for full 96 dB rise (exponential curve).
    /// YM3812 attack is ~1/13.2 of decay time at the same effective rate.
    #[inline]
    fn attack_step(eff_rate: u8, current_db: f64) -> f64 {
        if eff_rate >= 60 {
            return 0.0;
        }
        if eff_rate == 0 {
            return current_db;
        }
        let shift = (60.0 - eff_rate as f64) / 4.0;
        let attack_samples = 40.0 * 2.0_f64.powf(shift);
        // Exponential approach toward 0 dB with a small linear floor so it finishes cleanly.
        let decay_factor = (-6.0 / attack_samples.max(1.0)).exp();
        let next = current_db * decay_factor - (18.0 / attack_samples.max(1.0));
        next.max(0.0)
    }

    /// Key Scale Level attenuation in dB for this operator at `(block, fnum)`.
    #[inline]
    fn ksl_db(&self, block: u8, fnum: u16) -> f64 {
        if self.ksl == 0 {
            return 0.0;
        }
        let f_hi = ((fnum >> 6) & 0x0f) as usize;
        let base = KSL_TABLE[f_hi] - 8 * (7 - block as i32);
        if base <= 0 {
            return 0.0;
        }
        // ksl: 1 -> 1.5 dB/oct, 2 -> 3.0 dB/oct, 3 -> 6.0 dB/oct
        let scale = match self.ksl {
            1 => 0.1875, // 1.5 dB / 8
            2 => 0.375,  // 3.0 dB / 8
            3 => 0.75,   // 6.0 dB / 8
            _ => 0.0,
        };
        (base as f64) * scale
    }

    /// Advances envelope by one native OPL2 sample.
    fn step_envelope(&mut self, key_code: u8) {
        match self.env_state {
            EnvState::Off => {
                self.env_db = 96.0;
            }
            EnvState::Attack => {
                let eff = self.effective_rate(self.ar, key_code);
                self.env_db = Self::attack_step(eff, self.env_db);
                if self.env_db <= 0.001 {
                    self.env_db = 0.0;
                    self.env_state = EnvState::Decay;
                }
            }
            EnvState::Decay => {
                let eff = self.effective_rate(self.dr, key_code);
                self.env_db += Self::decay_db_per_sample(eff);
                let sl_db = if self.sl == 15 { 93.0 } else { (self.sl as f64) * 3.0 };
                if self.env_db >= sl_db {
                    self.env_db = sl_db;
                    self.env_state = if self.eg_typ { EnvState::Sustain } else { EnvState::Release };
                }
            }
            EnvState::Sustain => {
                // Hold at sustain level until key-off.
            }
            EnvState::Release => {
                let eff = self.effective_rate(self.rr, key_code);
                self.env_db += Self::decay_db_per_sample(eff);
                if self.env_db >= 96.0 {
                    self.env_db = 96.0;
                    self.env_state = EnvState::Off;
                }
            }
        }
    }

    /// Evaluates one OPL2 waveform sample for normalized phase `p` in `[0, 1)`.
    #[inline]
    fn eval_wave(ws: u8, p: f64, ws_enable: bool) -> f64 {
        let p = p.rem_euclid(1.0);
        let w = if ws_enable { ws & 0x03 } else { 0 };
        match w {
            0 => (p * 2.0 * PI).sin(),
            1 => {
                if p < 0.5 {
                    (p * 2.0 * PI).sin()
                } else {
                    0.0
                }
            }
            2 => (p * 2.0 * PI).sin().abs(),
            3 if p < 0.25 || (0.5..0.75).contains(&p) => (p * 2.0 * PI).sin().abs(),
            _ => 0.0,
        }
    }

    /// Computes operator output in `[-1.0, 1.0]` and advances phase by one native sample.
    fn sample(&mut self, block: u8, fnum: u16, phase_mod: f64, ws_enable: bool, am_db: f64, vib_ratio: f64) -> f64 {
        let freq_mult = MULT_X2[self.mult as usize] as f64 * 0.5;
        let vib_mul = if self.vib { vib_ratio } else { 1.0 };
        // Native OPL2 phase increment: fnum * 2^(block - 1) / 2^19 cycles per native sample
        let base_cycles = ((fnum as f64) * (1u32 << block) as f64) / 1_048_576.0;
        let phase_inc = base_cycles * freq_mult * vib_mul;

        let out = if self.env_state == EnvState::Off {
            0.0
        } else {
            let total_db = self.env_db + (self.tl as f64) * 0.75 + self.ksl_db(block, fnum) + if self.am { am_db } else { 0.0 };
            if total_db >= 96.0 {
                0.0
            } else {
                let amp = 10.0_f64.powf(-total_db / 20.0);
                Self::eval_wave(self.ws, self.phase + phase_mod, ws_enable) * amp
            }
        };

        self.phase = (self.phase + phase_inc).fract();
        out
    }
}

#[derive(Clone, Debug, Default)]
struct Channel {
    fnum: u16,
    block: u8,
    key_on: bool,
    feedback: u8,
    additive: bool,
}

/// Emulated Yamaha YM3812 (AdLib / OPL2) chip.
#[derive(Clone, Debug)]
pub struct Opl2Chip {
    ops: [Operator; 18],
    chans: [Channel; 9],
    ws_enable: bool,
    note_sel: bool,
    am_deep: bool,
    vib_deep: bool,
    lfo_sample: u64,

    // Resampling state from OPL2_NATIVE_RATE -> output_rate
    output_rate: f64,
    resample_pos: f64,
    prev_sample: f64,
    curr_sample: f64,
}

impl Opl2Chip {
    /// Creates a reset OPL2 chip targeting `output_rate` Hz (e.g. `44100`).
    pub fn new(output_rate: u32) -> Self {
        Self {
            ops: std::array::from_fn(|_| Operator::default()),
            chans: std::array::from_fn(|_| Channel::default()),
            ws_enable: false,
            note_sel: false,
            am_deep: false,
            vib_deep: false,
            lfo_sample: 0,
            output_rate: output_rate.max(8000) as f64,
            resample_pos: 0.0,
            prev_sample: 0.0,
            curr_sample: 0.0,
        }
    }

    /// Resets all registers and voices to silence.
    pub fn reset(&mut self) {
        let rate = self.output_rate as u32;
        *self = Self::new(rate);
    }

    /// Writes one OPL2 register (`reg`, `val`), matching AdLib port `0x388`/`0x389`.
    pub fn write_reg(&mut self, reg: u8, val: u8) {
        match reg {
            0x01 => {
                self.ws_enable = (val & 0x20) != 0;
            }
            0x08 => {
                self.note_sel = (val & 0x40) != 0;
            }
            0xBD => {
                self.am_deep = (val & 0x80) != 0;
                self.vib_deep = (val & 0x40) != 0;
            }
            0x20..=0x35 => {
                if let Some(op) = REG_TO_OP[(reg - 0x20) as usize] {
                    let o = &mut self.ops[op];
                    o.am = (val & 0x80) != 0;
                    o.vib = (val & 0x40) != 0;
                    o.eg_typ = (val & 0x20) != 0;
                    o.ksr = (val & 0x10) != 0;
                    o.mult = val & 0x0f;
                }
            }
            0x40..=0x55 => {
                if let Some(op) = REG_TO_OP[(reg - 0x40) as usize] {
                    let o = &mut self.ops[op];
                    o.ksl = (val >> 6) & 0x03;
                    o.tl = val & 0x3f;
                }
            }
            0x60..=0x75 => {
                if let Some(op) = REG_TO_OP[(reg - 0x60) as usize] {
                    let o = &mut self.ops[op];
                    o.ar = (val >> 4) & 0x0f;
                    o.dr = val & 0x0f;
                }
            }
            0x80..=0x95 => {
                if let Some(op) = REG_TO_OP[(reg - 0x80) as usize] {
                    let o = &mut self.ops[op];
                    o.sl = (val >> 4) & 0x0f;
                    o.rr = val & 0x0f;
                }
            }
            0xE0..=0xF5 => {
                if let Some(op) = REG_TO_OP[(reg - 0xE0) as usize] {
                    self.ops[op].ws = val & 0x03;
                }
            }
            0xA0..=0xA8 => {
                let ch = (reg - 0xA0) as usize;
                self.chans[ch].fnum = (self.chans[ch].fnum & 0x0300) | (val as u16);
            }
            0xB0..=0xB8 => {
                let ch = (reg - 0xB0) as usize;
                let new_key = (val & 0x20) != 0;
                self.chans[ch].block = (val >> 2) & 0x07;
                self.chans[ch].fnum = (self.chans[ch].fnum & 0x00ff) | (((val & 0x03) as u16) << 8);
                let prev_key = self.chans[ch].key_on;
                self.chans[ch].key_on = new_key;
                let (m, c) = CHAN_OPS[ch];
                if new_key && !prev_key {
                    self.ops[m].key_on();
                    self.ops[c].key_on();
                } else if !new_key && prev_key {
                    self.ops[m].key_off();
                    self.ops[c].key_off();
                }
            }
            0xC0..=0xC8 => {
                let ch = (reg - 0xC0) as usize;
                self.chans[ch].feedback = (val >> 1) & 0x07;
                self.chans[ch].additive = (val & 0x01) != 0;
            }
            _ => {}
        }
    }

    /// Generates one native OPL2 sample (at 49716 Hz), normalized to roughly `[-1.0, 1.0]`.
    fn next_native_sample(&mut self) -> f64 {
        let t = (self.lfo_sample as f64) / OPL2_NATIVE_RATE;
        self.lfo_sample = self.lfo_sample.wrapping_add(1);

        // AM LFO: 3.7 Hz triangle/sine, depth 1.0 dB (normal) or 4.8 dB (deep)
        let am_depth = if self.am_deep { 4.8 } else { 1.0 };
        let am_db = 0.5 * (1.0 - (2.0 * PI * 3.7 * t).cos()) * am_depth;

        // VIB LFO: 6.1 Hz, depth ±7 cents (normal) or ±14 cents (deep)
        let vib_cents = if self.vib_deep { 14.0 } else { 7.0 };
        let vib_ratio = 2.0_f64.powf(((2.0 * PI * 6.1 * t).sin() * vib_cents) / 1200.0);

        let mut mix = 0.0;
        for ch in 0..9 {
            let (m_idx, c_idx) = CHAN_OPS[ch];
            let block = self.chans[ch].block;
            let fnum = self.chans[ch].fnum;
            let fb = self.chans[ch].feedback;
            let additive = self.chans[ch].additive;

            let f_bit = if self.note_sel { (fnum >> 8) & 1 } else { (fnum >> 9) & 1 };
            let key_code = (block << 1) | (f_bit as u8);

            // Step envelopes for both operators
            self.ops[m_idx].step_envelope(key_code);
            self.ops[c_idx].step_envelope(key_code);

            // Fast skip when both operators are completely off
            if self.ops[m_idx].env_state == EnvState::Off && self.ops[c_idx].env_state == EnvState::Off {
                continue;
            }

            // Operator 1 (modulator) self-feedback:
            // YM3812 feedback shifts (fb_hist[0] + fb_hist[1]) by (9 - fb), scaled to cycles.
            let fb_mod = if fb == 0 {
                0.0
            } else {
                let avg = 0.5 * (self.ops[m_idx].fb_hist[0] + self.ops[m_idx].fb_hist[1]);
                avg * 2.0_f64.powi((fb as i32) - 7) * 2.0
            };

            let mod_out = self.ops[m_idx].sample(block, fnum, fb_mod, self.ws_enable, am_db, vib_ratio);
            self.ops[m_idx].fb_hist[1] = self.ops[m_idx].fb_hist[0];
            self.ops[m_idx].fb_hist[0] = mod_out;

            // Operator 2 (carrier)
            let chan_out = if additive {
                let car_out = self.ops[c_idx].sample(block, fnum, 0.0, self.ws_enable, am_db, vib_ratio);
                0.5 * (mod_out + car_out)
            } else {
                // YM3812 FM modulation index: full-scale modulator shifts carrier phase by ~4 cycles (8π rad)
                let phase_mod = mod_out * 2.0;
                self.ops[c_idx].sample(block, fnum, phase_mod, self.ws_enable, am_db, vib_ratio)
            };

            mix += chan_out;
        }

        // Scale 9 channels comfortably without clipping
        mix * 0.22
    }

    /// Generates one resampled `f32` sample at `output_rate`.
    pub fn next_sample_f32(&mut self) -> f32 {
        let step = OPL2_NATIVE_RATE / self.output_rate;
        self.resample_pos += step;
        while self.resample_pos >= 1.0 {
            self.resample_pos -= 1.0;
            self.prev_sample = self.curr_sample;
            self.curr_sample = self.next_native_sample();
        }
        let frac = self.resample_pos;
        (self.prev_sample + (self.curr_sample - self.prev_sample) * frac) as f32
    }

    /// Fills `out` with mono 16-bit PCM samples at `output_rate`.
    pub fn render_i16(&mut self, out: &mut [i16]) {
        for s in out.iter_mut() {
            let v = (self.next_sample_f32() * 32767.0).clamp(-32768.0, 32767.0);
            *s = v as i16;
        }
    }
}
