//! Origin Bad Blood DOS audio decoders and emulators:
//!
//! - **Music (`MDRV.C00` AdLib OPL2 driver)**: decodes LZW-compressed `.M` song banks
//!   (`TITLE.M` 2 tracks, `INTRO.M` 11 tracks, `ENDGAME.M` 6 tracks) and single-song
//!   in-game tracks (`MUS.C00` overworld, `MUS.C01` crater, `MUS.C02` underground),
//!   driving our pure-Rust YM3812 (`Opl2Chip`) at the exact `MDRV.C00` tick rate
//!   (`1193182 / 5041 / 4 ≈ 59.174 Hz`).
//! - **SFX (`SND.000` PC speaker driver)**: loads the original `SND.000` driver image
//!   at runtime and executes its exact 4-channel priority state machine at `236.695 Hz`
//!   (`1193182 / 5041`), synthesizing all 39 procedural sound effects (`0..38`).
//! - **MIDI channel maps (`*.MID`)**: parsed for Roland MT-32 metadata inspection.

use crate::gamedir::GameDir;
use crate::lzw;
use crate::opl2::Opl2Chip;
use crate::{AssetError, Result};
use std::io::Write;
use std::path::Path;

/// Standard PC PIT clock frequency in Hz.
pub const PIT_CLOCK_HZ: f64 = 1_193_182.0;
/// PIT channel 0 divisor programmed by both `BADB.EXE` (`0x5755`) and `SND.000` (`0x69`).
pub const PIT_DIVISOR: u16 = 0x13b1; // 5041
/// `SND.000` interrupt tick rate in Hz (`1193182 / 5041 ≈ 236.6955 Hz`).
pub const SND_TICK_HZ: f64 = PIT_CLOCK_HZ / (PIT_DIVISOR as f64);
/// `MDRV.C00` sequencer tick rate in Hz (`SND_TICK_HZ / 4 ≈ 59.1739 Hz`).
pub const MDRV_TICK_HZ: f64 = SND_TICK_HZ / 4.0;
/// Default output PCM sample rate.
pub const AUDIO_SAMPLE_RATE: u32 = 44_100;

/// Number of sound effects in `SND.000` (`0..38`).
pub const NUM_SFX: usize = 39;

// Named SFX IDs from `GAME.EXE` `SND.000` call sites:
/// Indoor footstep (`GAME.EXE` `0x026d8`, `building != -1`).
pub const SFX_STEP_INDOOR: u8 = 0;
/// Outdoor footstep (`GAME.EXE` `0x026c9`, `building == -1`).
pub const SFX_STEP_OUTDOOR: u8 = 1;
/// Watercraft / special surface footstep (`GAME.EXE` `0x026b2`).
pub const SFX_STEP_WATER: u8 = 2;
/// Underground door / switch / entrance transition (`GAME.EXE` `0x0bf02`).
pub const SFX_DOOR_SWITCH: u8 = 3;
/// Blocked movement / wall bump (`GAME.EXE` `0x0267d`).
pub const SFX_BUMP: u8 = 5;
/// Leaving building / stairs on non-overworld layer (`GAME.EXE` `0x05123`) & bazooka fire.
pub const SFX_STAIRS: u8 = 7;
/// Sandworm / ground hazard (`GAME.EXE` `0x0e618`).
pub const SFX_HAZARD: u8 = 10;
/// Attack hits target — enemy or player (`GAME.EXE` `0x0f640`, `0x0f758`).
pub const SFX_HIT: u8 = 15;
/// Attack deflected by armor (`GAME.EXE` `0x0f71f`).
pub const SFX_DEFLECT: u8 = 16;
/// Bazooka / grenade explosion (`GAME.EXE` `0x0f809`).
pub const SFX_EXPLOSION: u8 = 19;
/// Projectile hits solid wall (`GAME.EXE` `0x0f629`).
pub const SFX_WALL_HIT: u8 = 24;
/// Portal / map-layer teleport (`GAME.EXE` `0x04438`).
pub const SFX_TELEPORT: u8 = 25;
/// Hazard hits player (`GAME.EXE` `0x0e6a2`).
pub const SFX_HAZARD_HIT: u8 = 31;
/// UI / locked-door beep (`GAME.EXE` `0x02dd0`).
pub const SFX_BEEP: u8 = 33;
/// Item pickup (`GAME.EXE` `0x0551c`).
pub const SFX_PICKUP: u8 = 35;

/// Modulator operator register offsets for channels 0..8 (`MDRV.C00` `0x166`).
const MDRV_OP1: [u8; 9] = [0, 1, 2, 8, 9, 10, 16, 17, 18];
/// Carrier operator register offsets for channels 0..8 (`MDRV.C00` `0x16f`).
const MDRV_OP2: [u8; 9] = [3, 4, 5, 11, 12, 13, 19, 20, 21];

/// 24-entry F-Number table from `MDRV.C00` `0x178` (natural, sharp, flat notes).
const MDRV_FNUM: [u16; 24] = [
    0x000, 0x158, 0x182, 0x1b0, 0x1cc, 0x203, 0x241, 0x286, // natural: -, C, D, E, F, G, A, B
    0x000, 0x16a, 0x196, 0x1c7, 0x1e4, 0x21e, 0x25f, 0x2a8, // sharp:   -, C#, D#, E#, F#, G#, A#, B#
    0x000, 0x147, 0x16e, 0x19a, 0x1b5, 0x1e9, 0x224, 0x266, // flat:    -, Cb, Db, Eb, Fb, Gb, Ab, Bb
];

/// Identifies a specific Bad Blood music track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MusicTrack {
    /// `TITLE.M` track `0..2` (0 = Origin logo / farm, 1 = Bad Blood logo / credits / menu).
    Title(usize),
    /// `INTRO.M` track `0..11` (story intro cutscene).
    Intro(usize),
    /// `ENDGAME.M` track `0..6` (ending cutscene).
    Ending(usize),
    /// `MUS.C00` (Layer 0: Overworld).
    Overworld,
    /// `MUS.C01` (Layer 1: Crater / interiors).
    Crater,
    /// `MUS.C02` (Layer 2: Underground).
    Underground,
}

impl MusicTrack {
    /// Returns the in-game music track for map layer `0..=2`.
    pub fn for_layer(layer: u8) -> Self {
        match layer {
            0 => Self::Overworld,
            1 => Self::Crater,
            _ => Self::Underground,
        }
    }
}

/// All decompressed music tracks and raw `SND.000` driver loaded at runtime from `GameDir`.
#[derive(Clone, Debug)]
pub struct AudioAssets {
    /// `TITLE.M` sub-tracks (2 tracks).
    pub title_tracks: Vec<Vec<u8>>,
    /// `INTRO.M` sub-tracks (11 tracks).
    pub intro_tracks: Vec<Vec<u8>>,
    /// `ENDGAME.M` sub-tracks (6 tracks).
    pub ending_tracks: Vec<Vec<u8>>,
    /// `MUS.C00` (Overworld), `MUS.C01` (Crater), `MUS.C02` (Underground).
    pub game_tracks: [Vec<u8>; 3],
    /// Raw `SND.000` bytes (5441 bytes; code/data begins at offset `0x10`).
    pub snd_raw: Vec<u8>,
    /// Parsed Roland MT-32 channel/patch lines from `*.MID` files (informational).
    pub midi_maps: MidiMaps,
}

/// Parsed `*.MID` text lines (Roland MT-32 channel/program maps).
#[derive(Clone, Debug, Default)]
pub struct MidiMaps {
    pub title: Vec<String>,
    pub intro: Vec<String>,
    pub endgame: Vec<String>,
    pub game: Vec<String>,
}

/// Decodes a multi-track Origin `.M` bank (`TITLE.M`, `INTRO.M`, `ENDGAME.M`).
///
/// Format after Origin LZW decompression: 20 `u16` LE offsets (0 = unused slot),
/// followed by packed `MDRV` bytecode streams. Each track slice runs from its
/// offset to the next non-zero offset (or EOF).
pub fn decode_m_bank(raw_lzw: &[u8]) -> Result<Vec<Vec<u8>>> {
    let data = lzw::decompress(raw_lzw)?;
    if data.len() < 40 {
        return Err(AssetError::InvalidFormat("decompressed .M bank smaller than 40-byte header".into()));
    }
    let mut offsets = Vec::new();
    for i in 0..20 {
        let off = u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]) as usize;
        if off == 0 {
            break;
        }
        if off >= data.len() {
            return Err(AssetError::InvalidFormat(format!(".M track {i} offset 0x{off:x} out of bounds")));
        }
        offsets.push(off);
    }
    if offsets.is_empty() {
        return Err(AssetError::InvalidFormat(".M bank has no track offsets".into()));
    }
    let mut tracks = Vec::with_capacity(offsets.len());
    for i in 0..offsets.len() {
        let start = offsets[i];
        let end = offsets.get(i + 1).copied().unwrap_or(data.len());
        if end < start {
            return Err(AssetError::InvalidFormat(format!(".M track {i} end < start")));
        }
        tracks.push(data[start..end].to_vec());
    }
    Ok(tracks)
}

/// Decodes a single-track LZW-compressed `MUS.C0x` file.
pub fn decode_mus_single(raw_lzw: &[u8]) -> Result<Vec<u8>> {
    let data = lzw::decompress(raw_lzw)?;
    if data.is_empty() {
        return Err(AssetError::InvalidFormat("decompressed MUS.C0x is empty".into()));
    }
    Ok(data)
}

fn parse_mid_lines(raw: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(raw).lines().map(|l| l.trim().trim_end_matches('\x1a').trim()).filter(|l| !l.is_empty()).map(String::from).collect()
}

impl AudioAssets {
    /// Loads all music tracks, `SND.000`, and `*.MID` metadata from `dir`.
    pub fn load(dir: &GameDir) -> Result<Self> {
        let title_tracks = decode_m_bank(&dir.read_file("TITLE.M")?)?;
        let intro_tracks = decode_m_bank(&dir.read_file("INTRO.M")?)?;
        let ending_tracks = decode_m_bank(&dir.read_file("ENDGAME.M")?)?;
        let mus0 = decode_mus_single(&dir.read_file("MUS.C00")?)?;
        let mus1 = decode_mus_single(&dir.read_file("MUS.C01")?)?;
        let mus2 = decode_mus_single(&dir.read_file("MUS.C02")?)?;
        let snd_raw = dir.read_file("SND.000")?;
        if snd_raw.len() < 0x480 {
            return Err(AssetError::InvalidFormat("SND.000 is too small".into()));
        }

        let midi_maps = MidiMaps {
            title: dir.read_file("TITLE.MID").map(|b| parse_mid_lines(&b)).unwrap_or_default(),
            intro: dir.read_file("INTRO.MID").map(|b| parse_mid_lines(&b)).unwrap_or_default(),
            endgame: dir.read_file("ENDGAME.MID").map(|b| parse_mid_lines(&b)).unwrap_or_default(),
            game: dir.read_file("GAME.MID").map(|b| parse_mid_lines(&b)).unwrap_or_default(),
        };

        Ok(Self { title_tracks, intro_tracks, ending_tracks, game_tracks: [mus0, mus1, mus2], snd_raw, midi_maps })
    }

    /// Returns the raw `MDRV` bytecode slice for `track`, if valid.
    pub fn track_bytes(&self, track: MusicTrack) -> Option<&[u8]> {
        match track {
            MusicTrack::Title(i) => self.title_tracks.get(i).map(Vec::as_slice),
            MusicTrack::Intro(i) => self.intro_tracks.get(i).map(Vec::as_slice),
            MusicTrack::Ending(i) => self.ending_tracks.get(i).map(Vec::as_slice),
            MusicTrack::Overworld => Some(&self.game_tracks[0]),
            MusicTrack::Crater => Some(&self.game_tracks[1]),
            MusicTrack::Underground => Some(&self.game_tracks[2]),
        }
    }
}

/// Exact port of Origin's `MDRV.C00` AdLib (OPL2) sequencer.
#[derive(Clone, Debug)]
pub struct MdrvSequencer {
    opl: Opl2Chip,
    song: Vec<u8>,
    playing: bool,
    cur_pos: usize,
    loop_pos: usize,
    delay: u8,
    /// 16-level call stack: `(return_pos, count, target_pos)`.
    stack: Vec<(usize, u16, usize)>,
    /// Instrument definitions (up to 64 slots, each an offset into `song`).
    inst_offs: [Option<usize>; 64],

    // Per-channel state (9 OPL2 channels)
    chan_freq: [u16; 9],
    chan_vol: [u8; 9],
    chan_slide: [i8; 9],
    vib_period: [u8; 9],
    vib_depth: [u8; 9],
    vib_pos: [i8; 9],
    vib_dir: [u8; 9],
    fade_dir: [i8; 9],
    fade_reload: [u8; 9],
    fade_cnt: [u8; 9],

    // Sample-accurate tick accumulator at MDRV_TICK_HZ
    sample_rate: f64,
    tick_accum: f64,
}

impl MdrvSequencer {
    pub fn new(sample_rate: u32) -> Self {
        let mut s = Self {
            opl: Opl2Chip::new(sample_rate),
            song: Vec::new(),
            playing: false,
            cur_pos: 0,
            loop_pos: 0,
            delay: 0,
            stack: Vec::with_capacity(16),
            inst_offs: [None; 64],
            chan_freq: [0; 9],
            chan_vol: [0; 9],
            chan_slide: [0; 9],
            vib_period: [0; 9],
            vib_depth: [0; 9],
            vib_pos: [0; 9],
            vib_dir: [0; 9],
            fade_dir: [0; 9],
            fade_reload: [0; 9],
            fade_cnt: [0; 9],
            sample_rate: sample_rate.max(8000) as f64,
            tick_accum: 0.0,
        };
        s.init_opl();
        s
    }

    fn init_opl(&mut self) {
        self.opl.reset();
        // MDRV.C00 0x31b..0x32a:
        self.opl.write_reg(0x01, 0x20); // waveform select enable
        self.opl.write_reg(0xBD, 0x00); // melodic mode
        self.opl.write_reg(0x08, 0x00); // CSW=0, NOTE-SEL=0
    }

    /// Silences all 9 channels (`MDRV.C00` `0x334`).
    pub fn stop(&mut self) {
        self.playing = false;
        self.song.clear();
        self.stack.clear();
        for ch in 0..9 {
            self.chan_freq[ch] = 0;
            self.write_freq(ch, 0);
        }
    }

    /// Starts playing an `MDRV` song bytecode stream (`MDRV.C00` `0x1c8`).
    pub fn start_song(&mut self, bytes: &[u8]) {
        self.init_opl();
        self.song = bytes.to_vec();
        self.playing = !self.song.is_empty();
        self.cur_pos = 0;
        self.loop_pos = 0;
        self.delay = 0;
        self.stack.clear();
        self.inst_offs = [None; 64];
        self.chan_freq = [0; 9];
        self.chan_vol = [0; 9];
        self.chan_slide = [0; 9];
        self.vib_period = [0; 9];
        self.vib_depth = [0; 9];
        self.vib_pos = [0; 9];
        self.vib_dir = [0; 9];
        self.fade_dir = [0; 9];
        self.fade_reload = [0; 9];
        self.fade_cnt = [0; 9];
        // Fire the first sequencer tick immediately so notes start without a 1-tick gap.
        self.tick_accum = self.sample_rate / MDRV_TICK_HZ;
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    #[inline]
    fn write_freq(&mut self, ch: usize, fnum_block: u16) {
        self.opl.write_reg(0xA0 + ch as u8, (fnum_block & 0xff) as u8);
        self.opl.write_reg(0xB0 + ch as u8, ((fnum_block >> 8) & 0xff) as u8);
    }

    #[inline]
    fn write_carrier_vol(&mut self, ch: usize, vol: u8) {
        self.opl.write_reg(0x40 + MDRV_OP2[ch], vol);
    }

    #[inline]
    fn decode_note(n: u8) -> u16 {
        let idx = (n & 0x1f) as usize;
        let fnum = MDRV_FNUM.get(idx).copied().unwrap_or(0);
        let oct = ((n & 0xe0) as u16) << 5; // bits 7..5 -> bits 12..10 (OPL2 block)
        fnum.wrapping_add(oct)
    }

    fn load_instrument(&mut self, ch: usize, off: usize) {
        if off + 11 > self.song.len() {
            return;
        }
        let op1 = MDRV_OP1[ch];
        let op2 = MDRV_OP2[ch];
        let b: [u8; 11] = self.song[off..off + 11].try_into().unwrap();
        // Modulator (op1): 0x20, 0x40, 0x60, 0x80, 0xE0
        self.opl.write_reg(0x20 + op1, b[0]);
        self.opl.write_reg(0x40 + op1, b[1]);
        self.opl.write_reg(0x60 + op1, b[2]);
        self.opl.write_reg(0x80 + op1, b[3]);
        self.opl.write_reg(0xE0 + op1, b[4]);
        // Carrier (op2): 0x20, 0x40, 0x60, 0x80, 0xE0
        self.opl.write_reg(0x20 + op2, b[5]);
        self.opl.write_reg(0x40 + op2, b[6]);
        self.opl.write_reg(0x60 + op2, b[7]);
        self.opl.write_reg(0x80 + op2, b[8]);
        self.opl.write_reg(0xE0 + op2, b[9]);
        // Channel feedback/connection: 0xC0 + ch
        self.opl.write_reg(0xC0 + ch as u8, b[10]);
        // Track carrier TL for fades
        self.chan_vol[ch] = b[6] & 0x3f;
    }

    fn read_u8(&mut self) -> Option<u8> {
        let b = *self.song.get(self.cur_pos)?;
        self.cur_pos += 1;
        Some(b)
    }

    fn read_u16(&mut self) -> Option<u16> {
        let lo = self.read_u8()?;
        let hi = self.read_u8()?;
        Some(u16::from_le_bytes([lo, hi]))
    }

    /// Executes one `MDRV.C00` sequencer tick (`0x390..0x624`).
    pub fn tick(&mut self) {
        if !self.playing || self.song.is_empty() {
            return;
        }

        let mut parse_opcodes = true;
        if self.delay != 0 {
            self.delay -= 1;
            if self.delay != 0 {
                parse_opcodes = false;
            }
        }

        if parse_opcodes {
            // Guard against malformed infinite zero-delay loops
            for _ in 0..512 {
                let Some(cmd) = self.read_u8() else {
                    self.cur_pos = self.loop_pos;
                    break;
                };
                let op = cmd >> 4;
                let lo = (cmd & 0x0f) as usize;

                match op {
                    0x0 => {
                        // Note off / pitch without key-on (0x3b1)
                        let Some(note) = self.read_u8() else { break };
                        if lo < 9 {
                            let f = Self::decode_note(note);
                            self.chan_freq[lo] = f;
                            self.write_freq(lo, f);
                        }
                    }
                    0x1 => {
                        // Note on with retrigger (0x3ca)
                        let Some(note) = self.read_u8() else { break };
                        if lo < 9 {
                            self.vib_dir[lo] = 0;
                            self.vib_pos[lo] = 0;
                            let f = Self::decode_note(note);
                            self.write_freq(lo, f); // key-off first
                            let f_on = f | 0x2000;
                            self.chan_freq[lo] = f_on;
                            self.write_freq(lo, f_on);
                        }
                    }
                    0x2 => {
                        // Note tie / legato (0x3fa)
                        let Some(note) = self.read_u8() else { break };
                        if lo < 9 {
                            let f_on = Self::decode_note(note) | 0x2000;
                            self.chan_freq[lo] = f_on;
                            self.write_freq(lo, f_on);
                        }
                    }
                    0x3 => {
                        // Set carrier volume / attenuation (0x417)
                        let Some(vol) = self.read_u8() else { break };
                        if lo < 9 {
                            self.fade_dir[lo] = 0;
                            self.chan_vol[lo] = vol;
                            self.write_carrier_vol(lo, vol);
                        }
                    }
                    0x4 => {
                        // Set modulator level (0x42f)
                        let Some(val) = self.read_u8() else { break };
                        if lo < 9 {
                            self.opl.write_reg(0x40 + MDRV_OP1[lo], val);
                        }
                    }
                    0x5 => {
                        // Set pitch slide (0x444)
                        let Some(slide) = self.read_u8() else { break };
                        if lo < 9 {
                            self.chan_slide[lo] = slide as i8;
                        }
                    }
                    0x6 => {
                        // Set vibrato (0x454)
                        let Some(v) = self.read_u8() else { break };
                        if lo < 9 {
                            self.vib_period[lo] = v >> 4;
                            self.vib_depth[lo] = v & 0x0f;
                        }
                    }
                    0x7 => {
                        // Set channel instrument (0x470)
                        let Some(inst) = self.read_u8() else { break };
                        if lo < 9 {
                            if let Some(off) = self.inst_offs.get(inst as usize).copied().flatten() {
                                self.load_instrument(lo, off);
                            }
                        }
                    }
                    0x8 => match lo {
                        1 => {
                            // 0x81: Call sub-block / repeat (0x4a2)
                            let Some(count) = self.read_u8() else { break };
                            let Some(target) = self.read_u16() else { break };
                            if self.stack.len() < 16 {
                                let ret_pos = self.cur_pos;
                                self.stack.push((ret_pos, count as u16, target as usize));
                                self.cur_pos = target as usize;
                            }
                        }
                        2 => {
                            // 0x82: Delay N ticks (0x4da)
                            let Some(ticks) = self.read_u8() else { break };
                            self.delay = ticks;
                            break;
                        }
                        3 => {
                            // 0x83: Define instrument (0x4e8)
                            let Some(inst_id) = self.read_u8() else { break };
                            if (inst_id as usize) < self.inst_offs.len() {
                                self.inst_offs[inst_id as usize] = Some(self.cur_pos);
                            }
                            self.cur_pos = (self.cur_pos + 11).min(self.song.len());
                        }
                        5 => {
                            // 0x85: Fade out (attenuation up, 0x4fa)
                            let Some(v) = self.read_u8() else { break };
                            let ch = (v >> 4) as usize;
                            if ch < 9 {
                                let rate = (v & 0x0f) + 1;
                                self.fade_dir[ch] = 1;
                                self.fade_reload[ch] = rate;
                                self.fade_cnt[ch] = rate;
                            }
                        }
                        6 => {
                            // 0x86: Fade in (attenuation down, 0x51a)
                            let Some(v) = self.read_u8() else { break };
                            let ch = (v >> 4) as usize;
                            if ch < 9 {
                                let rate = (v & 0x0f) + 1;
                                self.fade_dir[ch] = -1;
                                self.fade_reload[ch] = rate;
                                self.fade_cnt[ch] = rate;
                            }
                        }
                        _ => {}
                    },
                    0xE => {
                        // Set loop point (0x53a)
                        self.loop_pos = self.cur_pos;
                    }
                    0xF => {
                        // Return from sub-block or loop song (0x541)
                        if let Some(top) = self.stack.last_mut() {
                            top.1 = top.1.wrapping_sub(1);
                            if top.1 != 0 {
                                self.cur_pos = top.2;
                            } else {
                                let ret = top.0;
                                self.stack.pop();
                                self.cur_pos = ret;
                            }
                        } else {
                            self.cur_pos = self.loop_pos;
                        }
                    }
                    _ => {}
                }
            }
        }

        // Per-tick pitch slide, vibrato, and volume fade (0x56d..0x624)
        for ch in (0..9).rev() {
            let slide = self.chan_slide[ch];
            if slide != 0 {
                self.chan_freq[ch] = self.chan_freq[ch].wrapping_add(slide as i16 as u16);
                let f = self.chan_freq[ch];
                self.write_freq(ch, f);
            } else if self.vib_depth[ch] != 0 && (self.chan_freq[ch] & 0x2000) != 0 {
                let mut pos = self.vib_pos[ch];
                if pos >= self.vib_period[ch] as i8 {
                    self.vib_dir[ch] = 1;
                } else if pos <= 0 {
                    self.vib_dir[ch] = 0;
                }
                if self.vib_dir[ch] != 0 {
                    pos = pos.wrapping_sub(1);
                } else {
                    pos = pos.wrapping_add(1);
                }
                self.vib_pos[ch] = pos;
                let centered = (pos as i16) - ((self.vib_period[ch] as i16) >> 1);
                let delta = centered.wrapping_mul(self.vib_depth[ch] as i16);
                let f = self.chan_freq[ch].wrapping_add(delta as u16);
                self.write_freq(ch, f);
            }

            let fdir = self.fade_dir[ch];
            if fdir != 0 {
                self.fade_cnt[ch] = self.fade_cnt[ch].saturating_sub(1);
                if self.fade_cnt[ch] == 0 {
                    self.fade_cnt[ch] = self.fade_reload[ch];
                    let next = (self.chan_vol[ch] as i16) + (fdir as i16);
                    let clamped = if next > 0x3f {
                        self.fade_dir[ch] = 0;
                        0x3f
                    } else if next < 0 {
                        self.fade_dir[ch] = 0;
                        0
                    } else {
                        next as u8
                    };
                    self.chan_vol[ch] = clamped;
                    self.write_carrier_vol(ch, clamped);
                }
            }
        }
    }

    /// Generates one `f32` sample at `sample_rate`, advancing the sequencer as needed.
    pub fn next_sample_f32(&mut self) -> f32 {
        if !self.playing {
            return 0.0;
        }
        let samples_per_tick = self.sample_rate / MDRV_TICK_HZ;
        self.tick_accum += 1.0;
        while self.tick_accum >= samples_per_tick {
            self.tick_accum -= samples_per_tick;
            self.tick();
        }
        self.opl.next_sample_f32()
    }

    /// Renders mono 16-bit PCM samples into `out`.
    pub fn render_i16(&mut self, out: &mut [i16]) {
        for s in out.iter_mut() {
            let v = (self.next_sample_f32() * 32767.0).clamp(-32768.0, 32767.0);
            *s = v as i16;
        }
    }
}

/// Exact port of `SND.000` (4-channel priority PC speaker procedural SFX driver).
#[derive(Clone, Debug)]
pub struct SndDriver {
    /// Mutable copy of `SND.000` starting at file offset `0x10` (`CS:0000`).
    mem: Vec<u8>,
    /// Active stage descriptor offset per priority channel (0 = highest, 3 = lowest).
    chan_desc: [u16; 4],
    /// Active SFX ID per priority channel.
    chan_sfx: [u16; 4],
    /// Current random-table byte index (`0x471`).
    rng_idx: u16,
    /// Current PIT channel 2 divisor (`0x46f`, `0` = speaker off).
    pit_div: u16,
    muted: bool,

    // Synthesis state
    sample_rate: f64,
    tick_accum: f64,
    phase: f64,
    lp_state: f32,
}

impl SndDriver {
    /// Creates a new `SndDriver` from the raw `SND.000` file bytes.
    pub fn new(snd_raw: &[u8], sample_rate: u32) -> Self {
        let mem = if snd_raw.len() > 0x10 { snd_raw[0x10..].to_vec() } else { Vec::new() };
        Self { mem, chan_desc: [0; 4], chan_sfx: [0; 4], rng_idx: 0, pit_div: 0, muted: false, sample_rate: sample_rate.max(8000) as f64, tick_accum: 0.0, phase: 0.0, lp_state: 0.0 }
    }

    #[inline]
    fn read_u16(&self, off: u16) -> u16 {
        let i = off as usize;
        if i + 2 <= self.mem.len() {
            u16::from_le_bytes([self.mem[i], self.mem[i + 1]])
        } else {
            0
        }
    }

    #[inline]
    fn read_i16(&self, off: u16) -> i16 {
        self.read_u16(off) as i16
    }

    #[inline]
    fn write_u16(&mut self, off: u16, val: u16) {
        let i = off as usize;
        if i + 2 <= self.mem.len() {
            let b = val.to_le_bytes();
            self.mem[i] = b[0];
            self.mem[i + 1] = b[1];
        }
    }

    /// Triggers sound effect `sfx_id` (`0..38`), matching `SND.000` `fn=0x00` (`0x241`).
    pub fn play_sfx(&mut self, sfx_id: u8) {
        if (sfx_id as usize) >= NUM_SFX || self.mem.len() < 0x480 {
            return;
        }
        let tbl_off = 0x00bbu16 + (sfx_id as u16) * 8;
        let desc = self.read_u16(tbl_off);
        let ch_off = self.read_u16(tbl_off + 2);
        let ch = (ch_off / 2) as usize;
        if ch >= 4 || desc == 0 {
            return;
        }
        self.chan_desc[ch] = desc;
        self.chan_sfx[ch] = sfx_id as u16;
        // Mark stage as needing initialization (+0x0a = non-zero) and load initial loop count (+0x22 -> +0x0c)
        self.write_u16(desc + 0x0a, desc);
        let init_loop = self.read_u16(desc + 0x22);
        self.write_u16(desc + 0x0c, init_loop);
    }

    /// Stops all active SFX channels (`SND.000` `fn=0x08`).
    pub fn stop_all(&mut self) {
        self.chan_desc = [0; 4];
        self.pit_div = 0;
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if muted {
            self.pit_div = 0;
        }
    }

    pub fn is_active(&self) -> bool {
        self.chan_desc.iter().any(|&d| d != 0)
    }

    /// Steps one channel descriptor (`SND.000` `0x3aa..0x469`).
    fn step_channel(&mut self, ch: usize, rng_di: &mut u16) {
        let mut bx = self.chan_desc[ch];
        if bx == 0 {
            return;
        }
        // Loop handles chained stages transitioning on the same tick (0x466 -> 0x3b4)
        for _ in 0..8 {
            if self.read_u16(bx + 0x0a) != 0 {
                self.write_u16(bx + 0x0a, 0);
                // 4 randomized parameters: (+0x12/+0x14 -> +0x00), (+0x16/+0x18 -> +0x02),
                // (+0x1a/+0x1c -> +0x06), (+0x1e/+0x20 -> +0x08)
                for &(base_off, rand_off, dst_off) in &[(0x12u16, 0x14u16, 0x00u16), (0x16u16, 0x18u16, 0x02u16), (0x1au16, 0x1cu16, 0x06u16), (0x1eu16, 0x20u16, 0x08u16)] {
                    let scale = self.read_i16(bx + rand_off) as i32;
                    let r = self.read_i16(0x047c + (*rng_di & 0x1ff)) as i32;
                    *rng_di = rng_di.wrapping_add(2);
                    let hi = ((scale * r) >> 16) as i16;
                    let base = self.read_u16(bx + base_off);
                    self.write_u16(bx + dst_off, base.wrapping_add(hi as u16));
                }
                self.write_u16(bx + 0x28, 0);
            }

            let on_ticks = self.read_u16(bx + 0x06);
            if on_ticks != 0 {
                self.write_u16(bx + 0x06, on_ticks - 1);
                let delta = self.read_u16(bx + 0x02);
                let cur = self.read_u16(bx).wrapping_add(delta);
                self.write_u16(bx, cur);

                let wpos = self.read_u16(bx + 0x28);
                let wptr = self.read_u16(bx + 0x24);
                let mod_amp = self.read_i16(bx + 0x04) as i32;
                let wval = self.read_i16(wptr.wrapping_add(wpos)) as i32;
                let mod_hi = ((mod_amp * wval) >> 16) as i16;
                self.pit_div = cur.wrapping_add(mod_hi as u16);

                let wstep = self.read_u16(bx + 0x2a);
                let wlen = self.read_u16(bx + 0x26);
                let mut next_pos = wpos.wrapping_add(wstep) as i16;
                if wlen > 0 && next_pos >= wlen as i16 {
                    next_pos = next_pos.wrapping_sub(wlen as i16);
                }
                self.write_u16(bx + 0x28, next_pos as u16);
                return;
            }

            let off_ticks = self.read_u16(bx + 0x08);
            if off_ticks != 0 {
                self.write_u16(bx + 0x08, off_ticks - 1);
                return;
            }

            // Stage complete: advance to next descriptor (+0x0e or +0x10 if loop finishes)
            let old_bx = bx;
            let mut next_bx = self.read_u16(bx + 0x0e);
            let loop_rem = self.read_u16(bx + 0x0c);
            if loop_rem != 0 {
                let rem = loop_rem - 1;
                self.write_u16(bx + 0x0c, rem);
                if rem == 0 {
                    next_bx = self.read_u16(bx + 0x10);
                }
            }
            self.chan_desc[ch] = next_bx;
            if next_bx == 0 {
                return;
            }
            bx = next_bx;
            if bx != old_bx {
                let init_loop = self.read_u16(bx + 0x22);
                self.write_u16(bx + 0x0c, init_loop);
            }
            // Mark next stage to initialize on this tick
            self.write_u16(bx + 0x0a, bx);
        }
    }

    /// Executes one `SND.000` timer tick at `236.695 Hz` (`0x348..0x3a6`).
    pub fn tick(&mut self) {
        self.rng_idx = self.rng_idx.wrapping_add(3);
        self.pit_div = 0;
        let mut di = self.rng_idx & 0x1ff;
        for ch in (0..4).rev() {
            if self.chan_desc[ch] != 0 {
                self.step_channel(ch, &mut di);
            }
        }
        self.rng_idx = di;
        if self.muted {
            self.pit_div = 0;
        }
    }

    /// Generates one `f32` sample at `sample_rate`.
    pub fn next_sample_f32(&mut self) -> f32 {
        let samples_per_tick = self.sample_rate / SND_TICK_HZ;
        self.tick_accum += 1.0;
        while self.tick_accum >= samples_per_tick {
            self.tick_accum -= samples_per_tick;
            self.tick();
        }
        let raw = if self.pit_div >= 18 && !self.muted {
            let freq = PIT_CLOCK_HZ / (self.pit_div as f64);
            // Ignore ultrasonic frequencies above Nyquist
            if freq < self.sample_rate * 0.45 {
                self.phase = (self.phase + freq / self.sample_rate).fract();
                if self.phase < 0.5 {
                    0.22
                } else {
                    -0.22
                }
            } else {
                0.0
            }
        } else {
            0.0
        };
        // Gentle 1-pole low-pass filter (~6 kHz) to soften PC speaker square-wave edges
        self.lp_state += 0.55 * (raw - self.lp_state);
        self.lp_state
    }

    /// Renders mono 16-bit PCM samples into `out`.
    pub fn render_i16(&mut self, out: &mut [i16]) {
        for s in out.iter_mut() {
            let v = (self.next_sample_f32() * 32767.0).clamp(-32768.0, 32767.0);
            *s = v as i16;
        }
    }
}

/// Combined AdLib OPL2 music + PC speaker SFX mixer.
#[derive(Clone, Debug)]
pub struct AudioMixer {
    pub music: MdrvSequencer,
    pub sfx: SndDriver,
    pub music_enabled: bool,
    pub sfx_enabled: bool,
    pub music_volume: f32,
    pub sfx_volume: f32,
}

impl AudioMixer {
    pub fn new(snd_raw: &[u8], sample_rate: u32) -> Self {
        Self { music: MdrvSequencer::new(sample_rate), sfx: SndDriver::new(snd_raw, sample_rate), music_enabled: true, sfx_enabled: true, music_volume: 1.0, sfx_volume: 0.75 }
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        for s in out.iter_mut() {
            let m = if self.music_enabled { self.music.next_sample_f32() * self.music_volume } else { 0.0 };
            let e = if self.sfx_enabled { self.sfx.next_sample_f32() * self.sfx_volume } else { 0.0 };
            let mixed = ((m + e) * 32767.0).clamp(-32768.0, 32767.0);
            *s = mixed as i16;
        }
    }
}

/// Writes mono 16-bit PCM samples to a standard RIFF WAVE (`.wav`) file.
pub fn write_wav(path: &Path, samples: &[i16], sample_rate: u32) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * 2;
    f.write_all(b"RIFF")?;
    f.write_all(&riff_size.to_le_bytes())?;
    f.write_all(b"WAVE")?;
    f.write_all(b"fmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&1u16.to_le_bytes())?; // mono
    f.write_all(&sample_rate.to_le_bytes())?;
    f.write_all(&byte_rate.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?; // block align
    f.write_all(&16u16.to_le_bytes())?; // bits per sample
    f.write_all(b"data")?;
    f.write_all(&data_bytes.to_le_bytes())?;
    for &s in samples {
        f.write_all(&s.to_le_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opl2_produces_deterministic_non_silent_tone() {
        let mut a = Opl2Chip::new(AUDIO_SAMPLE_RATE);
        let mut b = Opl2Chip::new(AUDIO_SAMPLE_RATE);
        for chip in [&mut a, &mut b] {
            chip.write_reg(0x01, 0x20);
            chip.write_reg(0x20, 0x01); // mod mult=1
            chip.write_reg(0x40, 0x10); // mod tl
            chip.write_reg(0x60, 0xf0); // mod ar=15
            chip.write_reg(0x80, 0x77);
            chip.write_reg(0x23, 0x21); // car sustained, mult=1
            chip.write_reg(0x43, 0x00); // car full volume
            chip.write_reg(0x63, 0xf0); // car ar=15
            chip.write_reg(0x83, 0x07); // car sl=0, rr=7
            chip.write_reg(0xC0, 0x00);
            chip.write_reg(0xA0, 0x41); // A4 fnum
            chip.write_reg(0xB0, 0x32); // key-on, block 4
        }
        let mut buf_a = vec![0i16; 4410];
        let mut buf_b = vec![0i16; 4410];
        a.render_i16(&mut buf_a);
        b.render_i16(&mut buf_b);
        assert_eq!(buf_a, buf_b, "OPL2 rendering must be deterministic");
        let peak = buf_a.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 1000, "OPL2 tone should be audible, got peak={peak}");
    }

    #[test]
    fn mdrv_sequencer_plays_synthetic_song_and_loops() {
        // Minimal synthetic MDRV song:
        // 0x83 0x00 <11 bytes inst 0>
        // 0x70 0x00 (ch0 = inst 0)
        // 0xE0      (loop point)
        // 0x10 0x86 (ch0 note on: oct 4, A)
        // 0x82 0x08 (delay 8 ticks)
        // 0xF0      (loop)
        let song: Vec<u8> = vec![0x83, 0x00, 0x01, 0x10, 0xf0, 0x77, 0x00, 0x21, 0x00, 0xf0, 0x07, 0x00, 0x00, 0x70, 0x00, 0xE0, 0x10, 0x86, 0x82, 0x08, 0xF0];
        let mut seq = MdrvSequencer::new(AUDIO_SAMPLE_RATE);
        seq.start_song(&song);
        let mut buf = vec![0i16; 8820];
        seq.render_i16(&mut buf);
        let peak = buf.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 1000, "MDRV sequencer should render audible audio, got peak={peak}");
    }
}
