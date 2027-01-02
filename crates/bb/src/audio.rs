//! SDL2 audio playback driver for Bad Blood music (AdLib OPL2 via `MDRV.C00`,
//! Tandy SN76489 via `MDRV.C02`, Roland MT-32 via `MDRV.C03` + `mt32-rs`, and
//! General MIDI via `MDRV.C03` + MT-32->GM mapping + `rustysynth`) and sound
//! effects (PC speaker via `SND.000`).
//!
//! Gracefully falls back to silence if `--no-sound` is set or if no audio
//! output device is available (e.g. headless CI or screenshot captures).

use bb_assets::audio::{resolve_music_device, write_wav, AudioAssets, AudioMixer, MdrvSequencer, MusicDevice, MusicPlayer, MusicTrack, SndDriver, TandySequencer, AUDIO_SAMPLE_RATE};
use bb_assets::gm::{default_soundfont_candidates, GmPlayer, GmSoundFont};
use bb_assets::mt32::{default_rom_dir_candidates, Mt32Player, Mt32RomSet};
use sdl2::audio::{AudioCallback, AudioDevice, AudioSpecDesired};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct MixerCallback {
    mixer: Arc<Mutex<AudioMixer>>,
}

impl AudioCallback for MixerCallback {
    type Channel = i16;

    fn callback(&mut self, out: &mut [i16]) {
        if let Ok(mut m) = self.mixer.lock() {
            m.render_i16(out);
        } else {
            out.fill(0);
        }
    }
}

/// Default settings file path: `~/.local/share/bad-blood-engine/settings.ini`.
pub fn default_settings_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(".local/share/bad-blood-engine/settings.ini"))
}

/// Reads the saved `music_device` from `settings.ini`, if present and valid.
pub fn load_saved_music_device(path: &Path) -> Option<MusicDevice> {
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("music_device=") {
            return MusicDevice::parse(val);
        }
    }
    None
}

/// Persists `music_device` to `settings.ini`.
pub fn save_music_device(path: &Path, device: MusicDevice) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut lines: Vec<String> = std::fs::read_to_string(path).unwrap_or_default().lines().filter(|l| !l.trim().starts_with("music_device=")).map(String::from).collect();
    lines.push(format!("music_device={}", device.as_str()));
    std::fs::write(path, lines.join("\n") + "\n")
}

/// Audio device configuration resolved from CLI flags, saved settings, and `CONFIG.BB`.
#[derive(Clone, Debug)]
pub struct AudioConfig {
    pub requested_device: MusicDevice,
    pub mt32_roms_dir: Option<PathBuf>,
    pub soundfont_path: Option<PathBuf>,
    pub game_dir: PathBuf,
    pub settings_path: Option<PathBuf>,
}

impl AudioConfig {
    pub fn resolve(cli_device: Option<MusicDevice>, mt32_roms_dir: Option<PathBuf>, soundfont_path: Option<PathBuf>, game_dir: PathBuf, config_bb_device: Option<MusicDevice>) -> Self {
        let settings_path = default_settings_path();
        let saved = settings_path.as_deref().and_then(load_saved_music_device);
        let requested_device = resolve_music_device(cli_device, saved, config_bb_device);
        Self { requested_device, mt32_roms_dir, soundfont_path, game_dir, settings_path }
    }
}

/// Outcome of selecting or switching the active music device.
#[derive(Clone, Debug)]
pub struct DeviceSwitchOutcome {
    pub active: MusicDevice,
    pub notice: String,
    pub fell_back: bool,
}

fn build_player(
    requested: MusicDevice,
    mt32_roms: Option<&Mt32RomSet>,
    mt32_err: Option<&str>,
    gm_sf: Option<&GmSoundFont>,
    gm_err: Option<&str>,
    sample_rate: u32,
) -> (MusicPlayer, DeviceSwitchOutcome) {
    match requested {
        MusicDevice::Adlib => (MusicPlayer::new_adlib(sample_rate), DeviceSwitchOutcome { active: MusicDevice::Adlib, notice: "MUSIC: ADLIB".into(), fell_back: false }),
        MusicDevice::Tandy => (MusicPlayer::new_tandy(sample_rate), DeviceSwitchOutcome { active: MusicDevice::Tandy, notice: "MUSIC: TANDY".into(), fell_back: false }),
        MusicDevice::Mt32 => {
            if let Some(roms) = mt32_roms {
                match MusicPlayer::new_mt32(roms, sample_rate) {
                    Ok(p) => {
                        return (p, DeviceSwitchOutcome { active: MusicDevice::Mt32, notice: format!("MUSIC: ROLAND {}", roms.paths.kind), fell_back: false });
                    }
                    Err(e) => {
                        eprintln!("Failed to initialize Roland MT-32 emulator: {e}");
                    }
                }
            } else if let Some(err) = mt32_err {
                eprintln!("Roland MT-32 unavailable: {err}");
            }
            // No ROMs: play the built-in MT-32 sound-alike (embedded CC0 MT-32-layout bank).
            match MusicPlayer::new_mt32_soundalike(sample_rate) {
                Ok(p) => {
                    return (p, DeviceSwitchOutcome { active: MusicDevice::Mt32, notice: "MUSIC: MT-32 SOUND-ALIKE".into(), fell_back: false });
                }
                Err(e) => eprintln!("Failed to initialize MT-32 sound-alike: {e}"),
            }
            // Last resort: General MIDI if a SoundFont is available, otherwise AdLib.
            if let Some(sf) = gm_sf {
                if let Ok(p) = MusicPlayer::new_gm(sf, sample_rate) {
                    return (p, DeviceSwitchOutcome { active: MusicDevice::Gm, notice: "MT-32 UNAVAILABLE - USING GM".into(), fell_back: true });
                }
            }
            (MusicPlayer::new_adlib(sample_rate), DeviceSwitchOutcome { active: MusicDevice::Adlib, notice: "MT-32 UNAVAILABLE - USING ADLIB".into(), fell_back: true })
        }
        MusicDevice::Gm => {
            if let Some(sf) = gm_sf {
                match MusicPlayer::new_gm(sf, sample_rate) {
                    Ok(p) => {
                        return (p, DeviceSwitchOutcome { active: MusicDevice::Gm, notice: "MUSIC: GENERAL MIDI".into(), fell_back: false });
                    }
                    Err(e) => {
                        eprintln!("Failed to initialize General MIDI synth: {e}");
                    }
                }
            } else if let Some(err) = gm_err {
                eprintln!("General MIDI unavailable: {err}");
            }
            eprintln!("Falling back to AdLib music.");
            (MusicPlayer::new_adlib(sample_rate), DeviceSwitchOutcome { active: MusicDevice::Adlib, notice: "SOUNDFONT MISSING - USING ADLIB".into(), fell_back: true })
        }
    }
}

/// Live audio engine wrapping an optional SDL2 `AudioDevice`.
pub struct AudioEngine {
    _device: Option<AudioDevice<MixerCallback>>,
    mixer: Arc<Mutex<AudioMixer>>,
    current_track: Option<MusicTrack>,
    music_enabled: bool,
    sfx_enabled: bool,
    active_device: MusicDevice,
    /// Last requested device in the cycle (so Shift+M steps cleanly even after a fallback).
    cycle_device: MusicDevice,
    mt32_roms: Option<Mt32RomSet>,
    mt32_err: Option<String>,
    gm_sf: Option<GmSoundFont>,
    gm_err: Option<String>,
    settings_path: Option<PathBuf>,
    startup_notice: Option<String>,
}

impl AudioEngine {
    /// Initializes SDL2 audio playback if `enabled` is true and a device opens.
    /// Never fails or blocks in headless environments or when ROMs/SoundFonts are missing.
    pub fn new(sdl: &sdl2::Sdl, assets: &AudioAssets, config: &AudioConfig, enabled: bool) -> Self {
        let rom_dirs = default_rom_dir_candidates(config.mt32_roms_dir.as_deref(), Some(&config.game_dir));
        let (mt32_roms, mt32_err) = match Mt32RomSet::discover(&rom_dirs) {
            Ok(r) => (Some(r), None),
            Err(e) => (None, Some(e)),
        };

        let sf_cands = default_soundfont_candidates(config.soundfont_path.as_deref(), Some(&config.game_dir));
        let (gm_sf, gm_err) = match GmSoundFont::discover(&sf_cands) {
            Ok(sf) => (Some(sf), None),
            Err(e) => (None, Some(e)),
        };

        let (player, outcome) = build_player(config.requested_device, mt32_roms.as_ref(), mt32_err.as_deref(), gm_sf.as_ref(), gm_err.as_deref(), AUDIO_SAMPLE_RATE);
        let active_device = outcome.active;
        let startup_notice = if outcome.fell_back { Some(outcome.notice) } else { None };

        let mixer = Arc::new(Mutex::new(AudioMixer::with_player(player, &assets.snd_raw, AUDIO_SAMPLE_RATE)));
        if !enabled {
            if let Ok(mut m) = mixer.lock() {
                m.music_enabled = false;
                m.sfx_enabled = false;
            }
            return Self {
                _device: None,
                mixer,
                current_track: None,
                music_enabled: false,
                sfx_enabled: false,
                active_device,
                cycle_device: config.requested_device,
                mt32_roms,
                mt32_err,
                gm_sf,
                gm_err,
                settings_path: config.settings_path.clone(),
                startup_notice,
            };
        }

        let desired = AudioSpecDesired { freq: Some(AUDIO_SAMPLE_RATE as i32), channels: Some(1), samples: Some(1024) };
        let device = sdl.audio().ok().and_then(|sub| sub.open_playback(None, &desired, |_spec| MixerCallback { mixer: Arc::clone(&mixer) }).ok());

        if let Some(ref dev) = device {
            dev.resume();
        } else {
            eprintln!("Audio device unavailable; continuing silently.");
        }

        Self {
            _device: device,
            mixer,
            current_track: None,
            music_enabled: true,
            sfx_enabled: true,
            active_device,
            cycle_device: config.requested_device,
            mt32_roms,
            mt32_err,
            gm_sf,
            gm_err,
            settings_path: config.settings_path.clone(),
            startup_notice,
        }
    }

    pub fn take_startup_notice(&mut self) -> Option<String> {
        self.startup_notice.take()
    }

    /// Switches music to `desired` if it differs from the currently playing track.
    pub fn sync_music(&mut self, assets: &AudioAssets, desired: Option<MusicTrack>) {
        if desired == self.current_track {
            return;
        }
        self.current_track = desired;
        self.restart_current_track(assets);
    }

    fn restart_current_track(&mut self, assets: &AudioAssets) {
        if let Ok(mut m) = self.mixer.lock() {
            match self.current_track.and_then(|t| assets.track_bytes(t).map(|b| (t, b))) {
                Some((t, bytes)) => {
                    let map = assets.track_midi_map(t);
                    m.music.start_song(bytes, map.as_ref());
                }
                None => m.music.stop(),
            }
        }
    }

    /// Cycles to the next music device (`AdLib -> Tandy -> MT-32 -> GM -> AdLib`),
    /// restarts the current track cleanly, persists the active choice, and returns
    /// a short in-game notification string.
    pub fn cycle_device(&mut self, assets: &AudioAssets) -> DeviceSwitchOutcome {
        let next = self.cycle_device.next();
        self.cycle_device = next;
        let (player, outcome) = build_player(next, self.mt32_roms.as_ref(), self.mt32_err.as_deref(), self.gm_sf.as_ref(), self.gm_err.as_deref(), AUDIO_SAMPLE_RATE);
        self.active_device = outcome.active;
        if let Ok(mut m) = self.mixer.lock() {
            m.music = player;
        }
        self.restart_current_track(assets);
        if let Some(ref p) = self.settings_path {
            let _ = save_music_device(p, outcome.active);
        }
        outcome
    }

    /// Triggers one `SND.000` sound effect (`0..38`).
    pub fn play_sfx(&self, sfx_id: u8) {
        if !self.sfx_enabled {
            return;
        }
        if let Ok(mut m) = self.mixer.lock() {
            m.sfx.play_sfx(sfx_id);
        }
    }

    /// Toggles music on/off (matches original `GAME.EXE` `M` key). Returns new state.
    pub fn toggle_music(&mut self) -> bool {
        self.music_enabled = !self.music_enabled;
        if let Ok(mut m) = self.mixer.lock() {
            m.music_enabled = self.music_enabled;
        }
        self.music_enabled
    }

    /// Toggles sound effects on/off (matches original `GAME.EXE` `S` toggle). Returns new state.
    pub fn toggle_sfx(&mut self) -> bool {
        self.sfx_enabled = !self.sfx_enabled;
        if let Ok(mut m) = self.mixer.lock() {
            m.sfx_enabled = self.sfx_enabled;
            m.sfx.set_muted(!self.sfx_enabled);
        }
        self.sfx_enabled
    }
}

/// Maps the attract sequence timestamp (ms) to the corresponding `TITLE.M` track.
pub fn attract_music_track(elapsed_ms: u32) -> Option<MusicTrack> {
    if elapsed_ms < 12_500 {
        Some(MusicTrack::Title(0))
    } else if elapsed_ms < 13_500 {
        None
    } else {
        Some(MusicTrack::Title(1))
    }
}

/// Maps a story intro page (`0..29`) to the `INTRO.M` track chosen by `BADB.EXE`.
pub fn story_intro_music_track(page: usize) -> Option<MusicTrack> {
    let idx = match page {
        0..=1 => 0,
        2..=5 => 1,
        6..=7 => 2,
        8..=19 => 3,
        20..=22 => 4,
        23..=25 => 5,
        26..=27 => 6,
        _ => 7,
    };
    Some(MusicTrack::Intro(idx))
}

/// Maps an ending page (`0..45`) to the `ENDGAME.M` track chosen by `BADB.EXE`.
pub fn ending_music_track(page: usize) -> Option<MusicTrack> {
    match page {
        0..=5 => Some(MusicTrack::Ending(0)),
        6..=13 => Some(MusicTrack::Ending(1)),
        14..=25 => Some(MusicTrack::Ending(2)),
        26..=33 => Some(MusicTrack::Ending(3)),
        34..=41 => Some(MusicTrack::Ending(4)),
        42..=43 => Some(MusicTrack::Ending(5)),
        _ => None,
    }
}

fn render_music_wav(assets: &AudioAssets, device: MusicDevice, mt32_roms: Option<&Mt32RomSet>, gm_sf: Option<&GmSoundFont>, track: MusicTrack, secs: f32, out_path: &Path) -> std::io::Result<bool> {
    let Some(bytes) = assets.track_bytes(track) else {
        return Ok(false);
    };
    let len = (AUDIO_SAMPLE_RATE as f32 * secs) as usize;
    let mut buf = vec![0i16; len];
    match device {
        MusicDevice::Adlib => {
            let mut seq = MdrvSequencer::new(AUDIO_SAMPLE_RATE);
            seq.start_song(bytes);
            seq.render_i16(&mut buf);
        }
        MusicDevice::Tandy => {
            let mut seq = TandySequencer::new(AUDIO_SAMPLE_RATE);
            seq.start_song(bytes);
            seq.render_i16(&mut buf);
        }
        MusicDevice::Mt32 => {
            let map = assets.track_midi_map(track);
            if let Some(p) = mt32_roms.and_then(|roms| Mt32Player::new(roms, AUDIO_SAMPLE_RATE).ok()) {
                let mut p = p;
                p.start_song(bytes, map.as_ref());
                p.render_i16(&mut buf);
            } else {
                // No ROMs: the built-in MT-32 sound-alike.
                let Ok(mut p) = GmPlayer::new_mt32_soundalike(AUDIO_SAMPLE_RATE) else {
                    return Ok(false);
                };
                p.start_song(bytes, map.as_ref());
                p.render_i16(&mut buf);
            }
        }
        MusicDevice::Gm => {
            let Some(sf) = gm_sf else {
                return Ok(false);
            };
            let Ok(mut p) = GmPlayer::new(sf, AUDIO_SAMPLE_RATE) else {
                return Ok(false);
            };
            let map = assets.track_midi_map(track);
            p.start_song(bytes, map.as_ref());
            p.render_i16(&mut buf);
        }
    }
    write_wav(out_path, &buf, AUDIO_SAMPLE_RATE)?;
    Ok(true)
}

/// Renders offline WAV samples for music tracks and SFX into `out_dir` (no audio device required).
///
/// If `explicit_device` is given, renders the track set for that device (falling back cleanly
/// if MT-32 ROMs or a GM SoundFont are unavailable). Otherwise renders AdLib, Tandy, GM (when
/// a SoundFont is available), and MT-32 (when ROMs are available) samples alongside SFX.
pub fn dump_wav_samples(
    assets: &AudioAssets,
    out_dir: &Path,
    explicit_device: Option<MusicDevice>,
    mt32_roms_dir: Option<&Path>,
    soundfont_path: Option<&Path>,
    game_dir: &Path,
) -> std::io::Result<()> {
    std::fs::create_dir_all(out_dir)?;

    let rom_dirs = default_rom_dir_candidates(mt32_roms_dir, Some(game_dir));
    let mt32_roms = Mt32RomSet::discover(&rom_dirs).ok();
    let sf_cands = default_soundfont_candidates(soundfont_path, Some(game_dir));
    let gm_sf = GmSoundFont::discover(&sf_cands).ok();

    let music_jobs: &[(&str, MusicTrack, f32)] = &[
        ("title_0_farm.wav", MusicTrack::Title(0), 10.0),
        ("title_1_theme.wav", MusicTrack::Title(1), 15.0),
        ("overworld_mus_c00.wav", MusicTrack::Overworld, 15.0),
        ("crater_mus_c01.wav", MusicTrack::Crater, 15.0),
        ("underground_mus_c02.wav", MusicTrack::Underground, 15.0),
        ("intro_0.wav", MusicTrack::Intro(0), 10.0),
        ("ending_0.wav", MusicTrack::Ending(0), 10.0),
    ];

    if let Some(req) = explicit_device {
        let (_, outcome) = build_player(req, mt32_roms.as_ref(), None, gm_sf.as_ref(), None, AUDIO_SAMPLE_RATE);
        let active = outcome.active;
        let prefix = if active == MusicDevice::Adlib { String::new() } else { format!("{}_", active.as_str()) };
        for &(name, track, secs) in music_jobs {
            let fname = format!("{prefix}{name}");
            render_music_wav(assets, active, mt32_roms.as_ref(), gm_sf.as_ref(), track, secs, &out_dir.join(fname))?;
        }
    } else {
        // Default: render AdLib full set + Tandy/GM/MT-32 representative sets when available
        for &(name, track, secs) in music_jobs {
            render_music_wav(assets, MusicDevice::Adlib, None, None, track, secs, &out_dir.join(name))?;
        }
        let multi_jobs = &music_jobs[..3];
        for &(name, track, secs) in multi_jobs {
            render_music_wav(assets, MusicDevice::Tandy, None, None, track, secs, &out_dir.join(format!("tandy_{name}")))?;
        }
        if gm_sf.is_some() {
            for &(name, track, secs) in multi_jobs {
                render_music_wav(assets, MusicDevice::Gm, None, gm_sf.as_ref(), track, secs, &out_dir.join(format!("gm_{name}")))?;
            }
        }
        if mt32_roms.is_some() {
            for &(name, track, secs) in multi_jobs {
                render_music_wav(assets, MusicDevice::Mt32, mt32_roms.as_ref(), None, track, secs, &out_dir.join(format!("mt32_{name}")))?;
            }
        }
    }

    let sfx_jobs: &[(&str, u8, f32)] = &[
        ("sfx_01_footstep.wav", bb_assets::audio::SFX_STEP_OUTDOOR, 0.4),
        ("sfx_05_bump.wav", bb_assets::audio::SFX_BUMP, 0.5),
        ("sfx_15_hit.wav", bb_assets::audio::SFX_HIT, 0.6),
        ("sfx_16_deflect.wav", bb_assets::audio::SFX_DEFLECT, 0.6),
        ("sfx_18_oozee.wav", 18, 0.6),
        ("sfx_19_explosion.wav", bb_assets::audio::SFX_EXPLOSION, 1.2),
        ("sfx_20_gun.wav", 20, 0.6),
        ("sfx_25_teleport.wav", bb_assets::audio::SFX_TELEPORT, 1.2),
        ("sfx_35_pickup.wav", bb_assets::audio::SFX_PICKUP, 0.6),
    ];

    for &(name, id, secs) in sfx_jobs {
        let mut snd = SndDriver::new(&assets.snd_raw, AUDIO_SAMPLE_RATE);
        snd.play_sfx(id);
        let mut buf = vec![0i16; (AUDIO_SAMPLE_RATE as f32 * secs) as usize];
        snd.render_i16(&mut buf);
        write_wav(&out_dir.join(name), &buf, AUDIO_SAMPLE_RATE)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mt32_without_roms_uses_builtin_soundalike() {
        let (player, outcome) = build_player(MusicDevice::Mt32, None, Some("no roms"), None, None, AUDIO_SAMPLE_RATE);
        assert_eq!(outcome.active, MusicDevice::Mt32);
        assert!(!outcome.fell_back);
        assert_eq!(outcome.notice, "MUSIC: MT-32 SOUND-ALIKE");
        assert_eq!(player.device(), MusicDevice::Mt32);
    }

    #[test]
    fn settings_round_trip_persists_music_device() {
        let tmp = std::env::temp_dir().join(format!("bb-settings-test-{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(load_saved_music_device(&tmp), None);
        save_music_device(&tmp, MusicDevice::Tandy).unwrap();
        assert_eq!(load_saved_music_device(&tmp), Some(MusicDevice::Tandy));
        save_music_device(&tmp, MusicDevice::Gm).unwrap();
        assert_eq!(load_saved_music_device(&tmp), Some(MusicDevice::Gm));
        let _ = std::fs::remove_file(&tmp);
    }
}
