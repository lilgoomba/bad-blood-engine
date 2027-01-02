//! General MIDI (GM) SoundFont synthesizer backend and MT-32 -> GM translation.
//!
//! Plays the MIDI event stream emitted by `Mt32Sequencer` (`MDRV.C03`) through
//! `rustysynth` (MIT-licensed pure-Rust SoundFont 2 synthesizer), translating
//! Roland MT-32 patch numbers (from `*.MID`) and rhythm notes to General MIDI.

use crate::audio::{MidiChannelMap, MidiEvent, Mt32Sequencer, MDRV_TICK_HZ};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Standard 128-entry Roland MT-32 (0-based 0..127) to General MIDI (0-based 0..127)
/// program translation table, derived from the official Roland MT-32 patch list.
#[rustfmt::skip]
pub const MT32_TO_GM_PROGRAM: [u8; 128] = [
    // 0..7 Piano (Acou Piano 1-3, Elec Piano 1-4, Honkytonk)
      0,   1,   2,   4,   5,   4,   5,   3,
    // 8..15 Organ (Elec Org 1-4, Pipe Org 1-3, Accordion)
     16,  17,  18,  16,  19,  19,  20,  21,
    // 16..23 Keyboard (Harpsi 1-3, Clavi 1-3, Celesta 1-2)
      6,   6,   6,   7,   7,   7,   8,   8,
    // 24..31 Synth Brass (Syn Brass 1-4) & Synth Bass (Syn Bass 1-4)
     62,  63,  62,  63,  38,  39,  38,  39,
    // 32..39 Synth 1 (Fantasy, Harmo Pan, Chorale, Glasses, Soundtrack, Atmosphere, Warm Bell, Funny Vox)
     88,  89,  91,  98,  97,  99,  88,  85,
    // 40..47 Synth 2 (Echo Bell, Ice Rain, Oboe 2001, Echo Pan, Doctor Solo, Schooldaze, Bellsinger, Square Wave)
    102,  96,  68, 102,  81,  98,  53,  80,
    // 48..55 Strings (Str Sect 1-3, Pizzicato, Violin 1-2, Cello 1-2)
     48,  49,  48,  45,  40,  40,  42,  42,
    // 56..63 Strings/Guitar (Contrabass, Harp 1-2, Guitar 1-2, Elec Gtr 1-2, Sitar)
     43,  46,  46,  24,  25,  27,  29, 104,
    // 64..71 Bass (Acou Bass 1-2, Elec Bass 1-2, Slap Bass 1-2, Fretless 1-2)
     32,  32,  33,  34,  36,  37,  35,  35,
    // 72..79 Wind 1 & 2 (Flute 1-2, Piccolo 1-2, Recorder, Pan Pipes, Sax 1-2)
     73,  73,  72,  72,  74,  75,  65,  66,
    // 80..87 Wind 2 (Sax 3-4, Clarinet 1-2, Oboe, Engl Horn, Bassoon, Harmonica)
     67,  64,  71,  71,  68,  69,  70,  22,
    // 88..95 Brass (Trumpet 1-2, Trombone 1-2, Fr Horn 1-2, Tuba, Brs Sect 1)
     56,  59,  57,  57,  60,  60,  58,  61,
    // 96..103 Brass/Mallet (Brs Sect 2, Vibe 1-2, Syn Mallet, Windbell, Glock, Tube Bell, Xylophone)
     61,  11,  11,  12,  14,   9,  14,  13,
    // 104..111 Mallet/Special (Marimba, Koto, Sho, Shakuhachi, Whistle 1-2, Bottleblow, Breathpipe)
     12, 107, 109,  77,  78,  78,  76,  75,
    // 112..119 Percussion (Timpani, Melodic Tom, Deep Snare, Elec Perc 1-2, Taiko, Taiko Rim, Cymbal)
     47, 117, 118, 115, 118, 116, 116, 119,
    // 120..127 Percussion/Effects (Castanets, Triangle, Orche Hit, Telephone, Bird Tweet, One Note Jam, Water Bells, Jungle Tune)
    115, 112,  55, 124, 123,  55,  98, 127,
];

/// Translates a 0-based Roland MT-32 program number (`0..127`) to a 0-based GM program.
#[inline]
pub fn mt32_to_gm_program(mt32_prog: u8) -> u8 {
    MT32_TO_GM_PROGRAM[(mt32_prog & 0x7f) as usize]
}

/// Translates a Roland MT-32 rhythm-channel (MIDI ch 10 / 0-based ch 9) note to a GM drum note.
///
/// The MT-32 default rhythm map (keys 35..81) was the basis for the General MIDI
/// percussion map, so most keys match directly; a few MT-32-specific keys are
/// remapped to their closest GM equivalents.
#[inline]
pub fn mt32_to_gm_drum_note(note: u8) -> u8 {
    match note & 0x7f {
        // MT-32 Rim Shot / Hand Clap / Snare / Toms / Cymbals (35..81) largely align with GM.
        // Map any out-of-range low/high percussion hits into standard GM bass/snare/cymbal keys.
        n if (35..=81).contains(&n) => n,
        n if n < 35 => 36, // Acoustic/Electric Bass Drum
        _ => 49,           // Crash Cymbal 1
    }
}

/// Translates a single `MidiEvent` from MT-32 patch/drum conventions to General MIDI.
#[inline]
pub fn map_mt32_event_to_gm(ev: MidiEvent) -> MidiEvent {
    match ev {
        MidiEvent::ProgramChange { ch, prog } => {
            if (ch & 0x0f) == 9 {
                // GM percussion channel uses bank/program 0 (Standard Kit).
                MidiEvent::ProgramChange { ch: 9, prog: 0 }
            } else {
                MidiEvent::ProgramChange { ch: ch & 0x0f, prog: mt32_to_gm_program(prog) }
            }
        }
        MidiEvent::NoteOn { ch, note, vel } if (ch & 0x0f) == 9 => MidiEvent::NoteOn { ch: 9, note: mt32_to_gm_drum_note(note), vel },
        MidiEvent::NoteOff { ch, note, vel } if (ch & 0x0f) == 9 => MidiEvent::NoteOff { ch: 9, note: mt32_to_gm_drum_note(note), vel },
        other => other,
    }
}

/// Builds the ordered list of candidate SoundFont file or directory paths.
///
/// Order:
/// 1. Explicit file/dir (`--soundfont` or `BB_SOUNDFONT`)
/// 2. `soundfonts/` next to the AppImage file (from `$APPIMAGE`)
/// 3. `soundfonts/` next to the executable
/// 4. Bundled AppImage SoundFont dir (`<exe_dir>/../share/bad-blood-engine/soundfonts`)
/// 5. `soundfonts/` inside the game directory
/// 6. `~/.local/share/bad-blood-engine/soundfonts`
/// 7. System SoundFont dir (`/usr/share/sounds/sf2`)
pub fn build_soundfont_candidates(explicit: Option<&Path>, appimage: Option<&Path>, exe: Option<&Path>, game_dir: Option<&Path>, home: Option<&Path>, cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };

    if let Some(p) = explicit {
        push_unique(p.to_path_buf());
    }
    if let Some(ai) = appimage {
        let abs = if ai.is_relative() { cwd.map(|c| c.join(ai)).unwrap_or_else(|| ai.to_path_buf()) } else { ai.to_path_buf() };
        if let Some(parent) = abs.parent() {
            push_unique(parent.join("soundfonts"));
        }
    }
    if let Some(e) = exe {
        if let Some(parent) = e.parent() {
            push_unique(parent.join("soundfonts"));
            // AppImage layout: AppDir/usr/bin/bb -> AppDir/usr/share/bad-blood-engine/soundfonts
            if let Some(usr_dir) = parent.parent() {
                push_unique(usr_dir.join("share/bad-blood-engine/soundfonts"));
            }
        }
    }
    if let Some(gd) = game_dir {
        push_unique(gd.join("soundfonts"));
    }
    if let Some(h) = home {
        if !h.as_os_str().is_empty() {
            push_unique(h.join(".local/share/bad-blood-engine/soundfonts"));
        }
    }
    #[cfg(unix)]
    push_unique(PathBuf::from("/usr/share/sounds/sf2"));

    out
}

/// Returns the default SoundFont search candidates for the current process.
pub fn default_soundfont_candidates(explicit_cli: Option<&Path>, game_dir: Option<&Path>) -> Vec<PathBuf> {
    let env_sf = std::env::var_os("BB_SOUNDFONT").filter(|s| !s.is_empty()).map(PathBuf::from);
    let appimage = std::env::var_os("APPIMAGE").filter(|s| !s.is_empty()).map(PathBuf::from);
    let exe = std::env::current_exe().ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let cwd = std::env::current_dir().ok();

    let mut out = Vec::new();
    if let Some(cli) = explicit_cli {
        out.push(cli.to_path_buf());
    }
    for p in build_soundfont_candidates(env_sf.as_deref(), appimage.as_deref(), exe.as_deref(), game_dir, home.as_deref(), cwd.as_deref()) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Finds the first `.sf2` file inside `path` (if `path` is a file, returns it directly).
pub fn find_sf2_in_path(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(path)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_ascii_lowercase();
            if name.ends_with(".sf2") {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    // Prefer sf_gmbank.sf2 or default-gm.sf2 if present in a shared dir
    for preferred in ["sf_gmbank.sf2", "default-gm.sf2"] {
        if let Some((_, p)) = files.iter().find(|(n, _)| n == preferred) {
            return Some(p.clone());
        }
    }
    files.first().map(|(_, p)| p.clone())
}

/// Loaded SoundFont 2 bank ready for `rustysynth`.
#[derive(Clone)]
pub struct GmSoundFont {
    pub path: PathBuf,
    pub font: Arc<SoundFont>,
}

impl GmSoundFont {
    /// Loads a `.sf2` file from disk.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("failed to read SoundFont {}: {e}", path.display()))?;
        Self::from_bytes(bytes, path.to_path_buf())
    }

    /// Parses SoundFont bytes already in memory (used for the embedded MT-32 sound-alike bank).
    pub fn from_bytes(bytes: Vec<u8>, path: PathBuf) -> Result<Self, String> {
        let mut cur = Cursor::new(bytes);
        let font = SoundFont::new(&mut cur).map_err(|e| format!("invalid SoundFont {}: {e}", path.display()))?;
        Ok(Self { path: path.to_path_buf(), font: Arc::new(font) })
    }

    /// Searches candidate files/directories and loads the first valid `.sf2` SoundFont.
    pub fn discover(candidates: &[PathBuf]) -> Result<Self, String> {
        let mut last_err: Option<String> = None;
        for cand in candidates {
            if let Some(sf2_path) = find_sf2_in_path(cand) {
                match Self::load(&sf2_path) {
                    Ok(sf) => return Ok(sf),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        if let Some(err) = last_err {
            Err(err)
        } else {
            let searched = candidates.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
            Err(format!("No General MIDI .sf2 SoundFont found in: {searched}"))
        }
    }
}

/// Live General MIDI player combining `Mt32Sequencer` (`MDRV.C03`), MT-32 -> GM
/// patch translation, and `rustysynth::Synthesizer`.
/// Which instrument convention a [`GmPlayer`] uses.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GmMode {
    /// Plain General MIDI: MT-32 program numbers translated with [`MT32_TO_GM_PROGRAM`],
    /// rhythm notes mapped to the GM drum kit, SoundFont defaults for effects.
    GeneralMidi,
    /// MT-32 sound-alike: the SoundFont's bank 0 holds the MT-32's own (pre-GM) program
    /// order and bank 128 the MT-32 rhythm layout, so programs and rhythm notes are sent
    /// unchanged. Tuned output gain and reverb send approximate the MT-32's default
    /// reverb (Room, time 5, level 3).
    Mt32SoundAlike,
}

/// Output gain of the MT-32 sound-alike, matching the real MT-32's loudness.
pub const MT32_SOUNDALIKE_GAIN: f32 = 1.6;
/// CC 91 (reverb send) for every channel of the MT-32 sound-alike (GM default is 40).
pub const MT32_SOUNDALIKE_REVERB_SEND: i32 = 80;
/// CC 93 (chorus send) for the MT-32 sound-alike. The MT-32 has no chorus.
pub const MT32_SOUNDALIKE_CHORUS_SEND: i32 = 0;

/// The embedded MT-32 sound-alike SoundFont: a subset of "MT Retro Dreams" by
/// Yingchun Soul (CC0 1.0), keeping the MT-32 programs and rhythm keys Bad Blood uses.
pub const MT32_SOUNDALIKE_SF2: &[u8] = include_bytes!("../soundfonts/mt32_soundalike.sf2");

/// Loads the embedded MT-32 sound-alike SoundFont.
pub fn load_mt32_soundalike_font() -> Result<GmSoundFont, String> {
    GmSoundFont::from_bytes(MT32_SOUNDALIKE_SF2.to_vec(), PathBuf::from("<embedded mt32_soundalike.sf2>"))
}

pub struct GmPlayer {
    mode: GmMode,
    seq: Mt32Sequencer,
    synth: Synthesizer,
    sample_rate: f64,
    tick_accum: f64,
    events: Vec<MidiEvent>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl GmPlayer {
    pub fn new(sf: &GmSoundFont, sample_rate: u32) -> Result<Self, String> {
        Self::with_mode(sf, sample_rate, GmMode::GeneralMidi)
    }

    /// Creates a player that renders the MT-32 sound-alike from the embedded bank.
    pub fn new_mt32_soundalike(sample_rate: u32) -> Result<Self, String> {
        let sf = load_mt32_soundalike_font()?;
        Self::with_mode(&sf, sample_rate, GmMode::Mt32SoundAlike)
    }

    pub fn with_mode(sf: &GmSoundFont, sample_rate: u32, mode: GmMode) -> Result<Self, String> {
        let sr = sample_rate.max(8000);
        let settings = SynthesizerSettings::new(sr as i32);
        let synth = Synthesizer::new(&sf.font, &settings).map_err(|e| format!("failed to init GM synthesizer: {e}"))?;
        let mut p = Self { mode, seq: Mt32Sequencer::new(), synth, sample_rate: sr as f64, tick_accum: 0.0, events: Vec::with_capacity(64), left: Vec::new(), right: Vec::new() };
        p.apply_mode_setup();
        Ok(p)
    }

    pub fn mode(&self) -> GmMode {
        self.mode
    }

    fn apply_mode_setup(&mut self) {
        if self.mode == GmMode::Mt32SoundAlike {
            for ch in 0..16 {
                self.synth.process_midi_message(ch, 0xB0, 91, MT32_SOUNDALIKE_REVERB_SEND);
                self.synth.process_midi_message(ch, 0xB0, 93, MT32_SOUNDALIKE_CHORUS_SEND);
            }
        }
    }

    pub fn start_song(&mut self, bytes: &[u8], map: Option<&MidiChannelMap>) {
        self.events.clear();
        self.seq.stop(&mut self.events);
        self.flush_events();
        self.synth.reset();
        self.apply_mode_setup();
        self.seq.start_song(bytes, map);
        self.tick_accum = self.sample_rate / MDRV_TICK_HZ;
    }

    pub fn stop(&mut self) {
        self.events.clear();
        self.seq.stop(&mut self.events);
        self.flush_events();
    }

    pub fn is_playing(&self) -> bool {
        self.seq.is_playing()
    }

    fn flush_events(&mut self) {
        for raw_ev in self.events.drain(..) {
            let ev = match self.mode {
                GmMode::GeneralMidi => map_mt32_event_to_gm(raw_ev),
                // The sound-alike bank is laid out like the MT-32 itself.
                GmMode::Mt32SoundAlike => raw_ev,
            };
            match ev {
                MidiEvent::NoteOn { ch, note, vel } => {
                    self.synth.note_on(ch as i32, note as i32, vel as i32);
                }
                MidiEvent::NoteOff { ch, note, .. } => {
                    self.synth.note_off(ch as i32, note as i32);
                }
                MidiEvent::ProgramChange { ch, prog } => {
                    self.synth.process_midi_message(ch as i32, 0xC0, prog as i32, 0);
                }
                MidiEvent::AllNotesOff => {
                    self.synth.note_off_all(false);
                }
            }
        }
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        if out.is_empty() {
            return;
        }
        let samples_per_tick = self.sample_rate / MDRV_TICK_HZ;
        let mut pos = 0;
        while pos < out.len() {
            while self.tick_accum >= samples_per_tick {
                self.tick_accum -= samples_per_tick;
                self.seq.tick(&mut self.events);
                self.flush_events();
            }
            let to_next = (samples_per_tick - self.tick_accum).ceil().max(1.0) as usize;
            let chunk = to_next.min(out.len() - pos);
            self.left.resize(chunk, 0.0);
            self.right.resize(chunk, 0.0);
            self.synth.render(&mut self.left[..chunk], &mut self.right[..chunk]);
            let gain = match self.mode {
                GmMode::GeneralMidi => 1.0,
                GmMode::Mt32SoundAlike => MT32_SOUNDALIKE_GAIN,
            };
            for i in 0..chunk {
                let mono = (self.left[i] + self.right[i]) * 0.5 * gain;
                out[pos + i] = (mono * 32_767.0).clamp(-32_767.0, 32_767.0) as i16;
            }
            self.tick_accum += chunk as f64;
            pos += chunk;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mt32_to_gm_maps_all_bad_blood_patches_sensibly() {
        // Every program used in TITLE.MID, INTRO.MID, ENDGAME.MID, GAME.MID (0-based):
        assert_eq!(mt32_to_gm_program(59), 24); // MT-32 #60 Guitar 1 -> GM Nylon Guitar
        assert_eq!(mt32_to_gm_program(3), 4); // MT-32 #4 Elec Piano 1 -> GM Electric Piano 1
        assert_eq!(mt32_to_gm_program(103), 13); // MT-32 #104 Xylophone -> GM Xylophone
        assert_eq!(mt32_to_gm_program(109), 78); // MT-32 #110 Whistle 2 -> GM Whistle
        assert_eq!(mt32_to_gm_program(26), 62); // MT-32 #27 Syn Brass 3 -> GM SynthBrass 1
        assert_eq!(mt32_to_gm_program(113), 117); // MT-32 #114 Melodic Tom -> GM Melodic Tom

        // Drum channel (0-based ch 9) always selects GM Standard Kit (prog 0)
        assert_eq!(map_mt32_event_to_gm(MidiEvent::ProgramChange { ch: 9, prog: 5 }), MidiEvent::ProgramChange { ch: 9, prog: 0 });
        assert_eq!(map_mt32_event_to_gm(MidiEvent::NoteOn { ch: 9, note: 38, vel: 90 }), MidiEvent::NoteOn { ch: 9, note: 38, vel: 90 });
    }

    #[test]
    fn embedded_mt32_soundalike_bank_has_mt32_layout() {
        let sf = load_mt32_soundalike_font().expect("embedded MT-32 sound-alike bank parses");
        let presets: Vec<(i32, i32, String)> = sf.font.get_presets().iter().map(|p| (p.get_bank_number(), p.get_patch_number(), p.get_name().trim().to_string())).collect();
        // MT-32 program numbers used by Bad Blood's *.MID maps, in the MT-32's own order.
        for (prog, name) in [(3, "Elec Piano 1"), (26, "SynBrass 3"), (59, "Guitar 1"), (103, "Xylophone"), (109, "Whistle 2"), (113, "Melodic Tom")] {
            assert!(presets.iter().any(|(b, p, n)| *b == 0 && *p == prog && n.starts_with(name)), "missing MT-32 program {prog} ({name}); have {presets:?}");
        }
        assert!(presets.iter().any(|(b, p, _)| *b == 128 && *p == 0), "missing MT-32 rhythm set at 128:0");
        assert!(MT32_SOUNDALIKE_SF2.len() < 12 * 1024 * 1024, "sound-alike bank should stay small");
    }

    #[test]
    fn mt32_soundalike_renders_audible_audio_without_any_files() {
        let mut p = GmPlayer::new_mt32_soundalike(44_100).unwrap();
        assert_eq!(p.mode(), GmMode::Mt32SoundAlike);
        let map = MidiChannelMap::parse_line("(2/60,3/104,4/110,5/114,10/1)").unwrap();
        let song: Vec<u8> = vec![0x70, 0x00, 0x30, 0x00, 0x10, 0x81, 0x82, 0x10, 0x00, 0x81, 0x82, 0x04];
        p.start_song(&song, Some(&map));
        let mut buf = vec![0i16; 22_050];
        p.render_i16(&mut buf);
        let peak = buf.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 500, "sound-alike should render audible audio, got peak={peak}");
    }

    #[test]
    fn soundfont_candidates_order_matches_spec() {
        let dirs = build_soundfont_candidates(
            Some(Path::new("/override/custom.sf2")),
            Some(Path::new("/opt/games/bb.AppImage")),
            Some(Path::new("/tmp/.mount_xyz/usr/bin/bb")),
            Some(Path::new("/data/badblood")),
            Some(Path::new("/home/player")),
            Some(Path::new("/work")),
        );
        assert_eq!(dirs[0], PathBuf::from("/override/custom.sf2"));
        assert_eq!(dirs[1], PathBuf::from("/opt/games/soundfonts"));
        assert_eq!(dirs[2], PathBuf::from("/tmp/.mount_xyz/usr/bin/soundfonts"));
        assert_eq!(dirs[3], PathBuf::from("/tmp/.mount_xyz/usr/share/bad-blood-engine/soundfonts"));
        assert_eq!(dirs[4], PathBuf::from("/data/badblood/soundfonts"));
        assert_eq!(dirs[5], PathBuf::from("/home/player/.local/share/bad-blood-engine/soundfonts"));
    }

    #[test]
    fn gm_player_renders_non_silent_audio_when_system_sf2_present() {
        let sys_sf2 = Path::new("/usr/share/sounds/sf2/sf_GMbank.sf2");
        if !sys_sf2.is_file() {
            return;
        }
        let sf = GmSoundFont::load(sys_sf2).expect("load sf_GMbank.sf2");
        let map = MidiChannelMap::parse_line("(2/60)").unwrap();
        let song: Vec<u8> = vec![0x70, 0x00, 0x30, 0x00, 0x10, 0x81, 0x82, 0x10, 0x00, 0x81, 0x82, 0x04];
        let mut a = GmPlayer::new(&sf, 44_100).unwrap();
        let mut b = GmPlayer::new(&sf, 44_100).unwrap();
        a.start_song(&song, Some(&map));
        b.start_song(&song, Some(&map));
        let mut buf_a = vec![0i16; 11_025];
        let mut buf_b = vec![0i16; 11_025];
        a.render_i16(&mut buf_a);
        b.render_i16(&mut buf_b);
        assert_eq!(buf_a, buf_b, "GM rendering must be deterministic");
        let peak = buf_a.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 500, "GM player should render audible audio, got peak={peak}");
    }
}
