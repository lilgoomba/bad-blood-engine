//! SDL2 audio playback driver for Bad Blood music (AdLib OPL2 via `MDRV.C00`)
//! and sound effects (PC speaker via `SND.000`).
//!
//! Gracefully falls back to silence if `--no-sound` is set or if no audio
//! output device is available (e.g. headless CI or screenshot captures).

use bb_assets::audio::{write_wav, AudioAssets, AudioMixer, MdrvSequencer, MusicTrack, SndDriver, AUDIO_SAMPLE_RATE};
use sdl2::audio::{AudioCallback, AudioDevice, AudioSpecDesired};
use std::path::Path;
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

/// Live audio engine wrapping an optional SDL2 `AudioDevice`.
pub struct AudioEngine {
    _device: Option<AudioDevice<MixerCallback>>,
    mixer: Arc<Mutex<AudioMixer>>,
    current_track: Option<MusicTrack>,
    music_enabled: bool,
    sfx_enabled: bool,
}

impl AudioEngine {
    /// Initializes SDL2 audio playback if `enabled` is true and a device opens.
    /// Never fails or blocks in headless environments.
    pub fn new(sdl: &sdl2::Sdl, assets: &AudioAssets, enabled: bool) -> Self {
        let mixer = Arc::new(Mutex::new(AudioMixer::new(&assets.snd_raw, AUDIO_SAMPLE_RATE)));
        if !enabled {
            if let Ok(mut m) = mixer.lock() {
                m.music_enabled = false;
                m.sfx_enabled = false;
            }
            return Self { _device: None, mixer, current_track: None, music_enabled: false, sfx_enabled: false };
        }

        let desired = AudioSpecDesired { freq: Some(AUDIO_SAMPLE_RATE as i32), channels: Some(1), samples: Some(1024) };
        let device = sdl.audio().ok().and_then(|sub| sub.open_playback(None, &desired, |_spec| MixerCallback { mixer: Arc::clone(&mixer) }).ok());

        if let Some(ref dev) = device {
            dev.resume();
        } else {
            eprintln!("Audio device unavailable; continuing silently.");
        }

        Self { _device: device, mixer, current_track: None, music_enabled: true, sfx_enabled: true }
    }

    /// Switches music to `desired` if it differs from the currently playing track.
    pub fn sync_music(&mut self, assets: &AudioAssets, desired: Option<MusicTrack>) {
        if desired == self.current_track {
            return;
        }
        self.current_track = desired;
        if let Ok(mut m) = self.mixer.lock() {
            match desired.and_then(|t| assets.track_bytes(t)) {
                Some(bytes) => m.music.start_song(bytes),
                None => m.music.stop(),
            }
        }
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
///
/// `BADB.EXE` starts `TITLE.M` track 0 at the Origin logo/farm, stops it around
/// the explosion flash, and starts `TITLE.M` track 1 for the Bad Blood logo,
/// desert credits, and Begin/Continue menu.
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
        _ => None, // Page 44 ("THE END.") stops music
    }
}

/// Renders offline WAV samples for music tracks and SFX into `out_dir` (no audio device required).
pub fn dump_wav_samples(assets: &AudioAssets, out_dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(out_dir)?;

    let music_jobs: &[(&str, MusicTrack, f32)] = &[
        ("title_0_farm.wav", MusicTrack::Title(0), 10.0),
        ("title_1_theme.wav", MusicTrack::Title(1), 15.0),
        ("overworld_mus_c00.wav", MusicTrack::Overworld, 15.0),
        ("crater_mus_c01.wav", MusicTrack::Crater, 15.0),
        ("underground_mus_c02.wav", MusicTrack::Underground, 15.0),
        ("intro_0.wav", MusicTrack::Intro(0), 10.0),
        ("ending_0.wav", MusicTrack::Ending(0), 10.0),
    ];

    for &(name, track, secs) in music_jobs {
        if let Some(bytes) = assets.track_bytes(track) {
            let mut seq = MdrvSequencer::new(AUDIO_SAMPLE_RATE);
            seq.start_song(bytes);
            let mut buf = vec![0i16; (AUDIO_SAMPLE_RATE as f32 * secs) as usize];
            seq.render_i16(&mut buf);
            write_wav(&out_dir.join(name), &buf, AUDIO_SAMPLE_RATE)?;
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
