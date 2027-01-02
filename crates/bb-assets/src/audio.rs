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
use crate::gm::{GmMode, GmPlayer, GmSoundFont};
use crate::lzw;
use crate::mt32::{Mt32Player, Mt32RomSet};
use crate::opl2::Opl2Chip;
use crate::sn76489::Sn76489Chip;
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

/// Selectable music hardware device.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MusicDevice {
    Adlib,
    Tandy,
    Mt32,
    Gm,
}

impl MusicDevice {
    /// Short lowercase identifier for CLI flags and settings files.
    pub fn as_str(self) -> &'static str {
        match self {
            MusicDevice::Adlib => "adlib",
            MusicDevice::Tandy => "tandy",
            MusicDevice::Mt32 => "mt32",
            MusicDevice::Gm => "gm",
        }
    }

    /// Human-readable display name for in-game notifications and logs.
    pub fn display_name(self) -> &'static str {
        match self {
            MusicDevice::Adlib => "AdLib",
            MusicDevice::Tandy => "Tandy",
            MusicDevice::Mt32 => "Roland MT-32",
            MusicDevice::Gm => "General MIDI",
        }
    }

    /// Cycles to the next supported music device (`AdLib -> Tandy -> MT-32 -> AdLib`).
    pub fn next(self) -> Self {
        match self {
            MusicDevice::Adlib => MusicDevice::Tandy,
            MusicDevice::Tandy => MusicDevice::Mt32,
            MusicDevice::Mt32 => MusicDevice::Gm,
            MusicDevice::Gm => MusicDevice::Adlib,
        }
    }

    /// Parses a device name from CLI arguments or a settings file (case-insensitive).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "adlib" | "opl2" => Some(MusicDevice::Adlib),
            "tandy" | "sn76489" => Some(MusicDevice::Tandy),
            "mt32" | "mt-32" | "roland" | "cm32l" => Some(MusicDevice::Mt32),
            "gm" | "general-midi" | "generalmidi" | "midi" => Some(MusicDevice::Gm),
            _ => None,
        }
    }

    /// Reads the original DOS `CONFIG.BB` music device byte (offset 1).
    ///
    /// `CONFIG.BB` holds a NUL-terminated ASCII string such as `Va388` (AdLib),
    /// `Vt` (Tandy), or `Vr` (Roland MT-32).
    pub fn from_config_bb(bytes: &[u8]) -> Option<Self> {
        let b = *bytes.get(1)?;
        match b.to_ascii_lowercase() {
            b'a' => Some(MusicDevice::Adlib),
            b't' => Some(MusicDevice::Tandy),
            b'r' => Some(MusicDevice::Mt32),
            _ => None,
        }
    }
}

/// Resolves the active music device using the engine precedence order:
/// CLI flag > saved setting > `CONFIG.BB` > AdLib default.
pub fn resolve_music_device(cli: Option<MusicDevice>, saved: Option<MusicDevice>, config_bb: Option<MusicDevice>) -> MusicDevice {
    cli.or(saved).or(config_bb).unwrap_or(MusicDevice::Adlib)
}

/// Per-track instrument-to-MIDI channel/program map loaded from `*.MID` files
/// (`TITLE.MID`, `INTRO.MID`, `ENDGAME.MID`, `GAME.MID`).
///
/// Matches `MDRV.C03` entry point `+0x0c` (`0x23e`): up to 16 instrument slots,
/// each mapping to a 0-based MIDI channel (`0..15`) and 0-based program (`0..127`,
/// or `0xFF` for no program change).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiChannelMap {
    pub slots: [(u8, u8); 16],
}

impl Default for MidiChannelMap {
    fn default() -> Self {
        // MDRV.C03 static defaults: [0x159..0x168] = 1 (MIDI ch 2 = MT-32 Part 1),
        // [0x169..0x178] = 0 (program 0).
        Self { slots: [(1, 0); 16] }
    }
}

impl MidiChannelMap {
    /// Parses one `(ch/prog,ch/prog,...)` line from an Origin `*.MID` file.
    pub fn parse_line(line: &str) -> Option<Self> {
        let start = line.find('(')?;
        let end = line[start + 1..].find(')')?;
        let inner = &line[start + 1..start + 1 + end];
        let mut map = Self::default();
        for (slot, part) in inner.split(',').enumerate() {
            if slot >= 16 {
                break;
            }
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let mut it = part.split('/');
            let ch_1based: u16 = it.next()?.trim().parse().ok()?;
            let prog_1based: u16 = it.next()?.trim().parse().ok()?;
            let ch = ch_1based.wrapping_sub(1) as u8;
            let prog = prog_1based.wrapping_sub(1) as u8;
            map.slots[slot] = (ch, prog);
        }
        Some(map)
    }

    /// Parses all track lines from a `*.MID` file.
    pub fn parse_file(bytes: &[u8]) -> Vec<Self> {
        let text = String::from_utf8_lossy(bytes);
        text.lines().filter_map(Self::parse_line).collect()
    }
}

/// MIDI event emitted by `Mt32Sequencer` (`MDRV.C03`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MidiEvent {
    NoteOn { ch: u8, note: u8, vel: u8 },
    NoteOff { ch: u8, note: u8, vel: u8 },
    ProgramChange { ch: u8, prog: u8 },
    AllNotesOff,
}

impl MidiEvent {
    /// Packs a channel message into the 32-bit short-message word expected by
    /// `mt32_rs::engine::Engine::play_msg` (status in bits 0..7, data1 in 8..15, data2 in 16..23).
    pub fn to_short_msg(self) -> u32 {
        match self {
            MidiEvent::NoteOn { ch, note, vel } => ((0x90 | (ch & 0x0f)) as u32) | (((note & 0x7f) as u32) << 8) | (((vel & 0x7f) as u32) << 16),
            MidiEvent::NoteOff { ch, note, vel } => ((0x80 | (ch & 0x0f)) as u32) | (((note & 0x7f) as u32) << 8) | (((vel & 0x7f) as u32) << 16),
            MidiEvent::ProgramChange { ch, prog } => ((0xC0 | (ch & 0x0f)) as u32) | (((prog & 0x7f) as u32) << 8),
            MidiEvent::AllNotesOff => 0x0000_7BB0,
        }
    }
}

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
    /// Parsed Roland MT-32 channel/patch lines from `*.MID` files.
    pub midi_maps: MidiMaps,
    /// Music device parsed from `CONFIG.BB`, if present and recognized.
    pub config_device: Option<MusicDevice>,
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

        let config_device = dir.read_file("CONFIG.BB").ok().and_then(|b| MusicDevice::from_config_bb(&b));
        Ok(Self { title_tracks, intro_tracks, ending_tracks, game_tracks: [mus0, mus1, mus2], snd_raw, midi_maps, config_device })
    }

    /// Returns the parsed `*.MID` channel/program map for `track`, if present.
    pub fn track_midi_map(&self, track: MusicTrack) -> Option<MidiChannelMap> {
        let line = match track {
            MusicTrack::Title(i) => self.midi_maps.title.get(i),
            MusicTrack::Intro(i) => self.midi_maps.intro.get(i),
            MusicTrack::Ending(i) => self.midi_maps.endgame.get(i),
            MusicTrack::Overworld => self.midi_maps.game.first(),
            MusicTrack::Crater => self.midi_maps.game.get(1),
            MusicTrack::Underground => self.midi_maps.game.get(2),
        }?;
        MidiChannelMap::parse_line(line)
    }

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

/// 24-entry SN76489 base period table from `MDRV.C02` at `0x01c7`.
const MDRV_C02_PERIODS: [u16; 24] = [
    0x0000, 0x06a9, 0x05f1, 0x054f, 0x04fc, 0x0473, 0x03f9, 0x038c, // natural
    0x0000, 0x0654, 0x05a6, 0x050b, 0x04bd, 0x043a, 0x03c6, 0x035f, // sharp
    0x0000, 0x0704, 0x0643, 0x0597, 0x0540, 0x04af, 0x042e, 0x03bb, // flat
];

/// Sub-block call/repeat stack frame shared by `TandySequencer` and `Mt32Sequencer`.
#[derive(Copy, Clone, Debug)]
struct CallFrame {
    return_pos: usize,
    target_pos: usize,
    remaining: u16,
}

/// Envelope phase for `TandySequencer` (`MDRV.C02` `[bx+0x166]`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum TandyEnvPhase {
    Off,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Port of Origin's `MDRV.C02` Tandy 3-voice SN76489 music sequencer (`59.1739 Hz`).
#[derive(Clone, Debug)]
pub struct TandySequencer {
    psg: Sn76489Chip,
    song: Vec<u8>,
    playing: bool,
    cur_pos: usize,
    loop_pos: usize,
    delay: u8,
    stack: Vec<CallFrame>,
    inst_offs: [Option<usize>; 64],
    /// Current 10-bit period + bit `0x2000` key-on flag (`[bx+0xd6]`).
    chan_period: [u16; 9],
    /// Carrier attenuation `0..=63` (`[bx+0xf1]`).
    chan_vol: [u8; 9],
    /// Signed pitch slide (`[bx+0x16f]`).
    chan_slide: [i8; 9],
    vib_period: [u8; 9],
    vib_depth: [u8; 9],
    vib_pos: [i8; 9],
    vib_dir: [u8; 9],
    fade_dir: [i8; 9],
    fade_reload: [u8; 9],
    fade_cnt: [u8; 9],
    /// Software ADSR envelope state derived from OPL2 carrier bytes `+7/+8`.
    env_level: [i16; 9],
    env_attack: [i16; 9],
    env_decay: [i16; 9],
    env_sustain: [i16; 9],
    env_release: [i16; 9],
    env_phase: [TandyEnvPhase; 9],
    sample_rate: f64,
    tick_accum: f64,
}

impl TandySequencer {
    pub fn new(sample_rate: u32) -> Self {
        let mut s = Self {
            psg: Sn76489Chip::new(sample_rate),
            song: Vec::new(),
            playing: false,
            cur_pos: 0,
            loop_pos: 0,
            delay: 0,
            stack: Vec::with_capacity(16),
            inst_offs: [None; 64],
            chan_period: [0; 9],
            chan_vol: [0; 9],
            chan_slide: [0; 9],
            vib_period: [0; 9],
            vib_depth: [0; 9],
            vib_pos: [0; 9],
            vib_dir: [0; 9],
            fade_dir: [0; 9],
            fade_reload: [0; 9],
            fade_cnt: [0; 9],
            env_level: [0; 9],
            env_attack: [0; 9],
            env_decay: [0; 9],
            env_sustain: [0; 9],
            env_release: [0; 9],
            env_phase: [TandyEnvPhase::Off; 9],
            sample_rate: sample_rate.max(8000) as f64,
            tick_accum: 0.0,
        };
        s.silence_psg();
        s
    }

    fn silence_psg(&mut self) {
        self.psg.reset();
        for ch in 0..3 {
            self.write_vol(ch, 0x3f);
        }
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.song.clear();
        self.stack.clear();
        self.silence_psg();
    }

    pub fn start_song(&mut self, bytes: &[u8]) {
        self.silence_psg();
        self.song = bytes.to_vec();
        self.playing = !self.song.is_empty();
        self.cur_pos = 0;
        self.loop_pos = 0;
        self.delay = 0;
        self.stack.clear();
        self.inst_offs = [None; 64];
        self.chan_period = [0; 9];
        self.chan_vol = [0; 9];
        self.chan_slide = [0; 9];
        self.vib_period = [0; 9];
        self.vib_depth = [0; 9];
        self.vib_pos = [0; 9];
        self.vib_dir = [0; 9];
        self.fade_dir = [0; 9];
        self.fade_reload = [0; 9];
        self.fade_cnt = [0; 9];
        self.env_level = [0; 9];
        self.env_attack = [0; 9];
        self.env_decay = [0; 9];
        self.env_sustain = [0; 9];
        self.env_release = [0; 9];
        self.env_phase = [TandyEnvPhase::Off; 9];
        self.tick_accum = self.sample_rate / MDRV_TICK_HZ;
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Exact port of `MDRV.C02` `0x294`: computes 4-bit SN76489 attenuation from
    /// carrier attenuation (`vol`) and current software ADSR `env_level`.
    #[inline]
    fn write_vol(&mut self, ch: usize, vol: u8) {
        if ch >= 3 {
            return;
        }
        let al = (vol ^ 0x3f) as u16;
        let env = self.env_level[ch].max(0) as u16;
        let prod = al.wrapping_mul(env);
        let ah = ((prod >> 8) as u8).wrapping_add(4) >> 3;
        let atten = (ah ^ 0x0f) & 0x0f;
        let cmd = ((ch as u8) << 5) | 0x90 | atten;
        self.psg.write(cmd);
    }

    /// Exact port of `MDRV.C02` `0x2ba`: writes 10-bit period to SN76489.
    #[inline]
    fn write_period(&mut self, ch: usize, period: u16) {
        if ch >= 3 {
            return;
        }
        let lo = ((ch as u8) << 5) | 0x80 | ((period & 0x0f) as u8);
        let hi = ((period >> 4) & 0x3f) as u8;
        self.psg.write(lo);
        self.psg.write(hi);
    }

    /// Exact port of `MDRV.C02` `0x336`: decodes MDRV note byte to 10-bit SN76489 period.
    #[inline]
    fn decode_note(n: u8) -> u16 {
        let idx = (n & 0x1f) as usize;
        let oct = n >> 5;
        let base = MDRV_C02_PERIODS.get(idx).copied().unwrap_or(0);
        let shift = oct.wrapping_sub(2);
        let mut p = if shift >= 16 { 0 } else { base >> shift };
        while p > 0x03ff {
            p >>= 1;
        }
        p
    }

    /// Exact port of `MDRV.C02` `0x2d6`: extracts software ADSR rates from OPL2
    /// instrument bytes `+7` (carrier AR/DR) and `+8` (carrier SL/RR).
    fn load_instrument(&mut self, ch: usize, off: usize) {
        if ch >= 9 || off + 9 > self.song.len() {
            return;
        }
        let b7 = self.song[off + 7];
        let b8 = self.song[off + 8];
        let dr = (b7 & 0x0f).min(10);
        self.env_decay[ch] = ((1u16 << dr) >> 1) as i16;
        let ar = (b7 >> 4).min(8);
        self.env_attack[ch] = (2u16 << ar) as i16;
        let sl = ((b8 & 0xf0) as u16) << 1;
        self.env_sustain[ch] = 0x1e0u16.wrapping_sub(sl) as i16;
        let rr = (b8 & 0x0f).min(10);
        self.env_release[ch] = ((1u16 << rr) >> 1) as i16;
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

    /// Executes one `MDRV.C02` sequencer tick (`0x373..0x6ce`).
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
            for _ in 0..512 {
                let Some(cmd) = self.read_u8() else {
                    self.cur_pos = self.loop_pos;
                    break;
                };
                let op = cmd >> 4;
                let lo = (cmd & 0x0f) as usize;

                match op {
                    0x0 => {
                        let Some(note) = self.read_u8() else { break };
                        let p = Self::decode_note(note);
                        if lo < 3 {
                            self.chan_period[lo] = p;
                            self.write_period(lo, p);
                            self.env_phase[lo] = TandyEnvPhase::Release;
                        }
                    }
                    0x1 => {
                        if lo < 9 {
                            self.vib_dir[lo] = 0;
                            self.vib_pos[lo] = 0;
                        }
                        let Some(note) = self.read_u8() else { break };
                        let p = Self::decode_note(note);
                        if lo < 3 {
                            self.write_period(lo, p);
                            let p_on = p | 0x2000;
                            self.chan_period[lo] = p_on;
                            self.write_period(lo, p_on);
                            self.env_phase[lo] = TandyEnvPhase::Attack;
                        }
                    }
                    0x2 => {
                        let Some(note) = self.read_u8() else { break };
                        let p = Self::decode_note(note) | 0x2000;
                        if lo < 3 {
                            self.chan_period[lo] = p;
                            self.write_period(lo, p);
                            self.env_phase[lo] = TandyEnvPhase::Attack;
                        }
                    }
                    0x3 => {
                        let Some(vol) = self.read_u8() else { break };
                        if lo < 9 {
                            self.fade_dir[lo] = 0;
                            self.chan_vol[lo] = vol;
                            self.write_vol(lo, vol);
                        }
                    }
                    0x4 => {
                        let _ = self.read_u8();
                    }
                    0x5 => {
                        let Some(slide) = self.read_u8() else { break };
                        if lo < 9 {
                            self.chan_slide[lo] = slide as i8;
                        }
                    }
                    0x6 => {
                        let Some(pv) = self.read_u8() else { break };
                        if lo < 9 {
                            self.vib_period[lo] = pv >> 4;
                            self.vib_depth[lo] = pv & 0x0f;
                        }
                    }
                    0x7 => {
                        let Some(inst) = self.read_u8() else { break };
                        if lo < 9 {
                            if let Some(off) = self.inst_offs.get(inst as usize).copied().flatten() {
                                self.load_instrument(lo, off);
                            }
                        }
                    }
                    0x8 => match lo {
                        1 => {
                            let Some(cnt) = self.read_u8() else { break };
                            let Some(target) = self.read_u16() else { break };
                            if self.stack.len() < 16 {
                                let return_pos = self.cur_pos;
                                self.stack.push(CallFrame { return_pos, target_pos: target as usize, remaining: cnt as u16 });
                                self.cur_pos = target as usize;
                            }
                        }
                        2 => {
                            let Some(d) = self.read_u8() else { break };
                            self.delay = d;
                            break;
                        }
                        3 => {
                            let Some(id) = self.read_u8() else { break };
                            if (id as usize) < self.inst_offs.len() {
                                self.inst_offs[id as usize] = Some(self.cur_pos);
                            }
                            self.cur_pos = (self.cur_pos + 11).min(self.song.len());
                        }
                        5 | 6 => {
                            let Some(cr) = self.read_u8() else { break };
                            let ch = (cr >> 4) as usize;
                            let rate = (cr & 0x0f) + 1;
                            if ch < 9 {
                                self.fade_dir[ch] = if lo == 5 { 1 } else { -1 };
                                self.fade_reload[ch] = rate;
                                self.fade_cnt[ch] = rate;
                            }
                        }
                        _ => {}
                    },
                    0xE => {
                        self.loop_pos = self.cur_pos;
                    }
                    0xF => {
                        if let Some(top) = self.stack.last_mut() {
                            top.remaining = top.remaining.wrapping_sub(1);
                            if top.remaining == 0 {
                                let ret = top.return_pos;
                                self.stack.pop();
                                self.cur_pos = ret;
                            } else {
                                self.cur_pos = top.target_pos;
                            }
                        } else {
                            self.cur_pos = self.loop_pos;
                        }
                    }
                    _ => {}
                }
            }
        }

        // Per-tick update on tone channels 2, 1, 0 (MDRV.C02 0x598..0x6ce)
        for ch in (0..3).rev() {
            if self.chan_slide[ch] != 0 {
                let delta = (self.chan_slide[ch] as i16) >> 1;
                let p = self.chan_period[ch].wrapping_add(delta as u16);
                self.chan_period[ch] = p;
                self.write_period(ch, p);
            } else if self.vib_depth[ch] != 0 && (self.chan_period[ch] & 0x2000) != 0 {
                let mut pos = self.vib_pos[ch];
                let period = self.vib_period[ch] as i8;
                if pos >= period {
                    self.vib_dir[ch] = 1;
                } else if pos <= 0 {
                    self.vib_dir[ch] = 0;
                }
                if self.vib_dir[ch] != 0 {
                    pos = pos.wrapping_sub(2);
                }
                pos = pos.wrapping_add(1);
                self.vib_pos[ch] = pos;
                let half = ((self.vib_period[ch] as u16) >> 1) as i16;
                let diff = (pos as i16).wrapping_sub(half);
                let prod = (diff as i8 as i16).wrapping_mul(self.vib_depth[ch] as i8 as i16) as u16;
                let vib_p = self.chan_period[ch].wrapping_add(prod >> 1);
                self.write_period(ch, vib_p);
            }

            if self.fade_dir[ch] != 0 {
                self.fade_cnt[ch] = self.fade_cnt[ch].wrapping_sub(1);
                if self.fade_cnt[ch] == 0 {
                    self.fade_cnt[ch] = self.fade_reload[ch];
                    let nv = (self.chan_vol[ch] as i16) + (self.fade_dir[ch] as i16);
                    let clamped = if nv > 0x3f {
                        self.fade_dir[ch] = 0;
                        0x3f
                    } else if nv < 0 {
                        self.fade_dir[ch] = 0;
                        0
                    } else {
                        nv as u8
                    };
                    self.chan_vol[ch] = clamped;
                    self.write_vol(ch, clamped);
                }
            }

            match self.env_phase[ch] {
                TandyEnvPhase::Attack => {
                    let lv = self.env_level[ch].saturating_add(self.env_attack[ch]);
                    if lv > 0x1e0 {
                        self.env_level[ch] = 0x1e0;
                        self.env_phase[ch] = TandyEnvPhase::Decay;
                    } else {
                        self.env_level[ch] = lv;
                    }
                    self.write_vol(ch, self.chan_vol[ch]);
                }
                TandyEnvPhase::Decay => {
                    let lv = self.env_level[ch].saturating_sub(self.env_decay[ch]);
                    if lv < self.env_sustain[ch] {
                        self.env_level[ch] = self.env_sustain[ch];
                        self.env_phase[ch] = TandyEnvPhase::Sustain;
                    } else {
                        self.env_level[ch] = lv;
                    }
                    self.write_vol(ch, self.chan_vol[ch]);
                }
                TandyEnvPhase::Release => {
                    let lv = self.env_level[ch].saturating_sub(self.env_release[ch]);
                    if lv < 0 {
                        self.env_level[ch] = 0;
                        self.env_phase[ch] = TandyEnvPhase::Off;
                    } else {
                        self.env_level[ch] = lv;
                    }
                    self.write_vol(ch, self.chan_vol[ch]);
                }
                TandyEnvPhase::Sustain | TandyEnvPhase::Off => {}
            }
        }
    }

    /// Generates one `f32` sample at `sample_rate`.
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
        self.psg.next_sample() as f32 / 32_768.0
    }

    /// Renders mono 16-bit PCM samples into `out`.
    pub fn render_i16(&mut self, out: &mut [i16]) {
        for s in out.iter_mut() {
            let v = (self.next_sample_f32() * 32_767.0).clamp(-32_768.0, 32_767.0);
            *s = v as i16;
        }
    }
}

/// 24-entry MIDI note offset table from `MDRV.C03` at `0x0189`.
const MDRV_C03_NOTES: [u8; 24] = [
    0, 12, 14, 16, 17, 19, 21, 23, // natural (C..B)
    0, 13, 15, 17, 18, 20, 22, 24, // sharp
    0, 11, 13, 15, 16, 18, 20, 22, // flat
];

/// Port of Origin's `MDRV.C03` Roland MT-32 / MPU-401 MIDI sequencer (`59.1739 Hz`).
///
/// Pure MIDI event generator; requires no ROMs to run or test.
#[derive(Clone, Debug)]
pub struct Mt32Sequencer {
    song: Vec<u8>,
    playing: bool,
    cur_pos: usize,
    loop_pos: usize,
    delay: u8,
    stack: Vec<CallFrame>,
    /// Instrument slot -> (0-based MIDI channel, 0-based program).
    slot_map: [(u8, u8); 16],
    /// Current 0-based MIDI channel per song channel `0..9` (`[bx+0x149]`).
    chan_midi_ch: [u8; 9],
    /// Active sounding MIDI note per song channel (`0xFF` = none, `[bx+0x120]`).
    active_note: [u8; 9],
    /// Deferred Note On queued for the start of the next tick (`0` = none, `[bx+0x130]`).
    pending_note: [u8; 9],
    /// MIDI velocity `0..=127` per song channel (`[bx+0x140]`, default `0x7f`).
    chan_vel: [u8; 9],
}

impl Default for Mt32Sequencer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mt32Sequencer {
    pub fn new() -> Self {
        Self {
            song: Vec::new(),
            playing: false,
            cur_pos: 0,
            loop_pos: 0,
            delay: 0,
            stack: Vec::with_capacity(16),
            slot_map: MidiChannelMap::default().slots,
            chan_midi_ch: [1; 9],
            active_note: [0xff; 9],
            pending_note: [0; 9],
            chan_vel: [0x7f; 9],
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Silences all channels (`MDRV.C03` `0x36d`).
    pub fn stop(&mut self, out: &mut Vec<MidiEvent>) {
        self.playing = false;
        self.song.clear();
        self.stack.clear();
        self.pending_note = [0; 9];
        self.active_note = [0xff; 9];
        out.push(MidiEvent::AllNotesOff);
    }

    /// Starts playing an `MDRV` bytecode stream with an optional `*.MID` channel map.
    pub fn start_song(&mut self, bytes: &[u8], map: Option<&MidiChannelMap>) {
        self.song = bytes.to_vec();
        self.playing = !self.song.is_empty();
        self.cur_pos = 0;
        self.loop_pos = 0;
        self.delay = 0;
        self.stack.clear();
        self.slot_map = map.cloned().unwrap_or_default().slots;
        self.chan_midi_ch = [1; 9];
        self.active_note = [0xff; 9];
        self.pending_note = [0; 9];
        self.chan_vel = [0x7f; 9];
    }

    /// Exact port of `MDRV.C03` `0x342`: decodes MDRV note byte to MIDI note number.
    #[inline]
    pub fn decode_note(n: u8) -> u8 {
        let idx = (n & 0x1f) as usize;
        let base = MDRV_C03_NOTES.get(idx).copied().unwrap_or(0);
        let oct = (n >> 5) & 0x07;
        base.wrapping_add(oct.wrapping_mul(12))
    }

    /// Exact port of `MDRV.C03` `0x28c`: converts OPL2 attenuation `0..63` to MIDI velocity.
    #[inline]
    fn decode_vel(vol: u8) -> u8 {
        let inv = (!vol) & 0x3f;
        ((inv >> 1).wrapping_add(inv)) & 0x7f
    }

    fn send_note_off(&mut self, ch: usize, out: &mut Vec<MidiEvent>) {
        if (self.active_note[ch] & 0x80) == 0 {
            let note = self.active_note[ch] & 0x7f;
            let vel = self.chan_vel[ch] & 0x7f;
            let midi_ch = self.chan_midi_ch[ch] & 0x0f;
            self.active_note[ch] = 0xff;
            self.pending_note[ch] = 0;
            out.push(MidiEvent::NoteOff { ch: midi_ch, note, vel });
        }
    }

    /// Exact port of `MDRV.C03` `0x29f`.
    fn handle_note(&mut self, ch: usize, note_with_flag: u16, out: &mut Vec<MidiEvent>) {
        if (note_with_flag & 0x2000) != 0 {
            if (self.active_note[ch] & 0x80) == 0 {
                self.send_note_off(ch, out);
            }
            self.pending_note[ch] = (note_with_flag & 0x7f) as u8;
        } else {
            self.send_note_off(ch, out);
        }
    }

    /// Exact port of `MDRV.C03` `0x2f9`: switches song channel to the slot's MIDI channel & program.
    fn load_instrument(&mut self, ch: usize, slot: usize, out: &mut Vec<MidiEvent>) {
        let (midi_ch, prog) = self.slot_map[slot & 0x0f];
        if self.chan_midi_ch[ch] != midi_ch && (self.active_note[ch] & 0x80) == 0 {
            self.send_note_off(ch, out);
        }
        self.chan_midi_ch[ch] = midi_ch;
        if prog != 0xff {
            out.push(MidiEvent::ProgramChange { ch: midi_ch & 0x0f, prog: prog & 0x7f });
        }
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

    /// Executes one `MDRV.C03` sequencer tick (`0x38b..0x5a7`), appending any MIDI events to `out`.
    pub fn tick(&mut self, out: &mut Vec<MidiEvent>) {
        if !self.playing || self.song.is_empty() {
            return;
        }

        // Flush deferred Note Ons queued on the previous tick (0x3be..0x3fe)
        for ch in 0..9 {
            if self.pending_note[ch] != 0 {
                let note = self.pending_note[ch] & 0x7f;
                self.pending_note[ch] = 0;
                self.active_note[ch] = note;
                let midi_ch = self.chan_midi_ch[ch] & 0x0f;
                let vel = self.chan_vel[ch] & 0x7f;
                out.push(MidiEvent::NoteOn { ch: midi_ch, note, vel });
            }
        }

        if self.delay != 0 {
            self.delay -= 1;
            if self.delay != 0 {
                return;
            }
        }

        for _ in 0..512 {
            let Some(cmd) = self.read_u8() else {
                self.cur_pos = self.loop_pos;
                break;
            };
            let op = cmd >> 4;
            let lo = (cmd & 0x0f) as usize;

            match op {
                0x0 => {
                    let Some(note) = self.read_u8() else { break };
                    if lo < 9 {
                        let m = Self::decode_note(note) as u16;
                        self.handle_note(lo, m, out);
                    }
                }
                0x1 => {
                    let Some(note) = self.read_u8() else { break };
                    if lo < 9 {
                        let m = Self::decode_note(note) as u16;
                        self.handle_note(lo, m, out);
                        self.handle_note(lo, m | 0x2000, out);
                    }
                }
                0x2 => {
                    let Some(note) = self.read_u8() else { break };
                    if lo < 9 {
                        let m = Self::decode_note(note) as u16;
                        self.handle_note(lo, m | 0x2000, out);
                    }
                }
                0x3 => {
                    let Some(vol) = self.read_u8() else { break };
                    if lo < 9 {
                        self.chan_vel[lo] = Self::decode_vel(vol);
                    }
                }
                0x4..=0x6 => {
                    let _ = self.read_u8();
                }
                0x7 => {
                    let Some(slot) = self.read_u8() else { break };
                    if lo < 9 {
                        self.load_instrument(lo, slot as usize, out);
                    }
                }
                0x8 => match lo {
                    1 => {
                        let Some(cnt) = self.read_u8() else { break };
                        let Some(target) = self.read_u16() else { break };
                        if self.stack.len() < 16 {
                            let return_pos = self.cur_pos;
                            self.stack.push(CallFrame { return_pos, target_pos: target as usize, remaining: cnt as u16 });
                            self.cur_pos = target as usize;
                        }
                    }
                    2 => {
                        let Some(d) = self.read_u8() else { break };
                        self.delay = d;
                        break;
                    }
                    3 => {
                        let _ = self.read_u8();
                        self.cur_pos = (self.cur_pos + 11).min(self.song.len());
                    }
                    5 | 6 => {
                        let _ = self.read_u8();
                    }
                    _ => {}
                },
                0xE => {
                    self.loop_pos = self.cur_pos;
                }
                0xF => {
                    if let Some(top) = self.stack.last_mut() {
                        top.remaining = top.remaining.wrapping_sub(1);
                        if top.remaining == 0 {
                            let ret = top.return_pos;
                            self.stack.pop();
                            self.cur_pos = ret;
                        } else {
                            self.cur_pos = top.target_pos;
                        }
                    } else {
                        self.cur_pos = self.loop_pos;
                    }
                }
                _ => {}
            }
        }
    }
}

/// Active music backend inside `AudioMixer`.
pub enum MusicPlayer {
    Adlib(Box<MdrvSequencer>),
    Tandy(Box<TandySequencer>),
    Mt32(Box<Mt32Player>),
    Gm(Box<GmPlayer>),
}

impl MusicPlayer {
    pub fn new_adlib(sample_rate: u32) -> Self {
        Self::Adlib(Box::new(MdrvSequencer::new(sample_rate)))
    }

    pub fn new_tandy(sample_rate: u32) -> Self {
        Self::Tandy(Box::new(TandySequencer::new(sample_rate)))
    }

    pub fn new_mt32(roms: &Mt32RomSet, sample_rate: u32) -> std::result::Result<Self, String> {
        Ok(Self::Mt32(Box::new(Mt32Player::new(roms, sample_rate)?)))
    }

    pub fn new_gm(sf: &GmSoundFont, sample_rate: u32) -> std::result::Result<Self, String> {
        Ok(Self::Gm(Box::new(GmPlayer::new(sf, sample_rate)?)))
    }

    /// MT-32 sound-alike: the embedded CC0 MT-32-layout SoundFont, no ROMs needed.
    pub fn new_mt32_soundalike(sample_rate: u32) -> std::result::Result<Self, String> {
        Ok(Self::Gm(Box::new(GmPlayer::new_mt32_soundalike(sample_rate)?)))
    }

    pub fn device(&self) -> MusicDevice {
        match self {
            MusicPlayer::Adlib(_) => MusicDevice::Adlib,
            MusicPlayer::Tandy(_) => MusicDevice::Tandy,
            MusicPlayer::Mt32(_) => MusicDevice::Mt32,
            MusicPlayer::Gm(p) => match p.mode() {
                GmMode::GeneralMidi => MusicDevice::Gm,
                GmMode::Mt32SoundAlike => MusicDevice::Mt32,
            },
        }
    }

    pub fn start_song(&mut self, bytes: &[u8], midi_map: Option<&MidiChannelMap>) {
        match self {
            MusicPlayer::Adlib(s) => s.start_song(bytes),
            MusicPlayer::Tandy(s) => s.start_song(bytes),
            MusicPlayer::Mt32(s) => s.start_song(bytes, midi_map),
            MusicPlayer::Gm(s) => s.start_song(bytes, midi_map),
        }
    }

    pub fn stop(&mut self) {
        match self {
            MusicPlayer::Adlib(s) => s.stop(),
            MusicPlayer::Tandy(s) => s.stop(),
            MusicPlayer::Mt32(s) => s.stop(),
            MusicPlayer::Gm(s) => s.stop(),
        }
    }

    pub fn is_playing(&self) -> bool {
        match self {
            MusicPlayer::Adlib(s) => s.is_playing(),
            MusicPlayer::Tandy(s) => s.is_playing(),
            MusicPlayer::Mt32(s) => s.is_playing(),
            MusicPlayer::Gm(s) => s.is_playing(),
        }
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        match self {
            MusicPlayer::Adlib(s) => s.render_i16(out),
            MusicPlayer::Tandy(s) => s.render_i16(out),
            MusicPlayer::Mt32(s) => s.render_i16(out),
            MusicPlayer::Gm(s) => s.render_i16(out),
        }
    }
}

/// Combined music (AdLib / Tandy / MT-32) + PC speaker SFX mixer.
pub struct AudioMixer {
    pub music: MusicPlayer,
    pub sfx: SndDriver,
    pub music_enabled: bool,
    pub sfx_enabled: bool,
    pub music_volume: f32,
    pub sfx_volume: f32,
    music_scratch: Vec<i16>,
}

impl AudioMixer {
    pub fn new(snd_raw: &[u8], sample_rate: u32) -> Self {
        Self::with_player(MusicPlayer::new_adlib(sample_rate), snd_raw, sample_rate)
    }

    pub fn with_player(music: MusicPlayer, snd_raw: &[u8], sample_rate: u32) -> Self {
        Self { music, sfx: SndDriver::new(snd_raw, sample_rate), music_enabled: true, sfx_enabled: true, music_volume: 1.0, sfx_volume: 0.75, music_scratch: Vec::new() }
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        if self.music_enabled {
            self.music_scratch.resize(out.len(), 0);
            self.music.render_i16(&mut self.music_scratch);
        }
        for (i, s) in out.iter_mut().enumerate() {
            let m = if self.music_enabled { (self.music_scratch[i] as f32 / 32_768.0) * self.music_volume } else { 0.0 };
            let e = if self.sfx_enabled { self.sfx.next_sample_f32() * self.sfx_volume } else { 0.0 };
            let mixed = ((m + e) * 32_767.0).clamp(-32_768.0, 32_767.0);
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

    #[test]
    fn tandy_sequencer_deterministic_and_non_silent() {
        let song: Vec<u8> = vec![0x83, 0x00, 0x01, 0x10, 0xf0, 0x77, 0x00, 0x21, 0x00, 0xf0, 0x07, 0x00, 0x00, 0x70, 0x00, 0xE0, 0x10, 0x86, 0x82, 0x08, 0xF0];
        let mut a = TandySequencer::new(AUDIO_SAMPLE_RATE);
        let mut b = TandySequencer::new(AUDIO_SAMPLE_RATE);
        a.start_song(&song);
        b.start_song(&song);
        let mut buf_a = vec![0i16; 8820];
        let mut buf_b = vec![0i16; 8820];
        a.render_i16(&mut buf_a);
        b.render_i16(&mut buf_b);
        assert_eq!(buf_a, buf_b, "Tandy rendering must be deterministic");
        let peak = buf_a.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 1000, "Tandy sequencer should render audible audio, got peak={peak}");
    }

    #[test]
    fn mt32_sequencer_emits_expected_midi_stream() {
        let map = MidiChannelMap::parse_line("(2/4,3/104,10/1)").unwrap();
        assert_eq!(map.slots[0], (1, 3));
        assert_eq!(map.slots[1], (2, 103));
        assert_eq!(map.slots[2], (9, 0));

        // ch0 = slot 0 (MIDI ch 1, prog 3), vol = 0 (max), note on C4 (oct 4, idx 1), delay 2, note off
        let song: Vec<u8> = vec![0x70, 0x00, 0x30, 0x00, 0x10, 0x81, 0x82, 0x02, 0x00, 0x81, 0x82, 0x02];
        let mut seq = Mt32Sequencer::new();
        seq.start_song(&song, Some(&map));
        let mut evs = Vec::new();
        for _ in 0..6 {
            seq.tick(&mut evs);
        }
        assert!(evs.contains(&MidiEvent::ProgramChange { ch: 1, prog: 3 }), "expected ProgramChange, got {evs:?}");
        assert!(evs.contains(&MidiEvent::NoteOn { ch: 1, note: 60, vel: 94 }), "expected NoteOn C4, got {evs:?}");
        assert!(evs.contains(&MidiEvent::NoteOff { ch: 1, note: 60, vel: 94 }), "expected NoteOff C4, got {evs:?}");
    }

    #[test]
    fn device_selection_precedence_and_config_bb() {
        assert_eq!(MusicDevice::from_config_bb(b"Va388 "), Some(MusicDevice::Adlib));
        assert_eq!(MusicDevice::from_config_bb(b"Vt "), Some(MusicDevice::Tandy));
        assert_eq!(MusicDevice::from_config_bb(b"Vr "), Some(MusicDevice::Mt32));
        assert_eq!(MusicDevice::from_config_bb(b"Vc220 "), None);

        assert_eq!(resolve_music_device(Some(MusicDevice::Mt32), Some(MusicDevice::Tandy), Some(MusicDevice::Adlib)), MusicDevice::Mt32);
        assert_eq!(resolve_music_device(None, Some(MusicDevice::Tandy), Some(MusicDevice::Mt32)), MusicDevice::Tandy);
        assert_eq!(resolve_music_device(None, None, Some(MusicDevice::Mt32)), MusicDevice::Mt32);
        assert_eq!(resolve_music_device(None, None, None), MusicDevice::Adlib);
    }
}
