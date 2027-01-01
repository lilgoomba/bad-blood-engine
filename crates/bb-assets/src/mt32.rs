//! Roland MT-32 / CM-32L ROM discovery and synthesizer wrapper.
//!
//! Uses `mt32-rs` (a pure-Rust LGPL-2.1-or-later port of Munt's `mt32emu`).
//! ROM images are copyrighted by Roland and are never bundled; players supply
//! their own `MT32_CONTROL.ROM` + `MT32_PCM.ROM` (or `CM32L_CONTROL.ROM` +
//! `CM32L_PCM.ROM`) files.

use crate::audio::{MidiChannelMap, MidiEvent, Mt32Sequencer, MDRV_TICK_HZ};
use mt32_rs::engine::Engine;
use std::path::{Path, PathBuf};

/// Discovered Roland MT-32 or CM-32L ROM pair on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mt32RomPaths {
    pub control: PathBuf,
    pub pcm: PathBuf,
    pub kind: &'static str,
}

/// Builds the ordered list of candidate directories to search for MT-32 ROMs.
///
/// Order:
/// 1. Explicit override (`--mt32-roms` or `BB_MT32_ROMS`)
/// 2. `roms/` next to the AppImage file (from `$APPIMAGE`)
/// 3. `roms/` next to the executable
/// 4. `roms/` inside the game directory
/// 5. `~/.local/share/bad-blood-engine/roms`
pub fn build_rom_dir_candidates(explicit: Option<&Path>, appimage: Option<&Path>, exe: Option<&Path>, game_dir: Option<&Path>, home: Option<&Path>, cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    };

    if let Some(p) = explicit {
        push_unique(p.to_path_buf());
    }
    if let Some(ai) = appimage {
        let abs = if ai.is_relative() { cwd.map(|c| c.join(ai)).unwrap_or_else(|| ai.to_path_buf()) } else { ai.to_path_buf() };
        if let Some(parent) = abs.parent() {
            push_unique(parent.join("roms"));
        }
    }
    if let Some(e) = exe {
        if let Some(parent) = e.parent() {
            push_unique(parent.join("roms"));
        }
    }
    if let Some(gd) = game_dir {
        push_unique(gd.join("roms"));
    }
    if let Some(h) = home {
        if !h.as_os_str().is_empty() {
            push_unique(h.join(".local/share/bad-blood-engine/roms"));
        }
    }
    dirs
}

/// Returns the default ROM search directories for the current process.
pub fn default_rom_dir_candidates(explicit_cli: Option<&Path>, game_dir: Option<&Path>) -> Vec<PathBuf> {
    let env_dir = std::env::var_os("BB_MT32_ROMS").filter(|s| !s.is_empty()).map(PathBuf::from);
    let appimage = std::env::var_os("APPIMAGE").filter(|s| !s.is_empty()).map(PathBuf::from);
    let exe = std::env::current_exe().ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let cwd = std::env::current_dir().ok();

    let mut dirs = Vec::new();
    if let Some(cli) = explicit_cli {
        dirs.push(cli.to_path_buf());
    }
    let rest = build_rom_dir_candidates(env_dir.as_deref(), appimage.as_deref(), exe.as_deref(), game_dir, home.as_deref(), cwd.as_deref());
    for d in rest {
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    dirs
}

/// Finds a matching control + PCM ROM pair inside a single directory (case-insensitive).
pub fn find_roms_in_dir(dir: &Path) -> Option<Mt32RomPaths> {
    let entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_ascii_lowercase();
            Some((name, e.path()))
        })
        .collect();

    let find_exact = |names: &[&str]| -> Option<PathBuf> {
        for wanted in names {
            if let Some((_, p)) = entries.iter().find(|(n, _)| n == wanted) {
                return Some(p.clone());
            }
        }
        None
    };

    let find_pred = |pred: &dyn Fn(&str) -> bool| -> Option<PathBuf> {
        let mut matches: Vec<&(String, PathBuf)> = entries.iter().filter(|(n, _)| pred(n)).collect();
        matches.sort_by(|a, b| a.0.cmp(&b.0));
        matches.first().map(|(_, p)| p.clone())
    };

    // 1. MT-32 ROM pair
    let mt32_ctrl = find_exact(&[
        "mt32_control.rom",
        "mt32_control.107",
        "mt32_control.204",
        "mt32_control.206",
        "mt32_control.207",
        "ctrl_mt32_1_07.rom",
        "ctrl_mt32_1_06.rom",
        "ctrl_mt32_1_05.rom",
        "ctrl_mt32_1_04.rom",
        "ctrl_mt32_2_04.rom",
        "ctrl_mt32_2_06.rom",
        "ctrl_mt32_2_07.rom",
        "ctrl_mt32_bluer.rom",
    ])
    .or_else(|| find_pred(&|n| n.contains("mt32") && (n.contains("control") || n.contains("ctrl"))));

    let mt32_pcm = find_exact(&["mt32_pcm.rom", "pcm_mt32.rom", "pcm_mt32_l.rom", "pcm_mt32_h.rom"]).or_else(|| find_pred(&|n| n.contains("mt32") && n.contains("pcm")));

    if let (Some(control), Some(pcm)) = (mt32_ctrl, mt32_pcm) {
        return Some(Mt32RomPaths { control, pcm, kind: "MT-32" });
    }

    // 2. CM-32L ROM pair
    let cm32l_ctrl = find_exact(&["cm32l_control.rom", "ctrl_cm32l_1_02.rom", "ctrl_cm32l_1_00.rom"]).or_else(|| find_pred(&|n| n.contains("cm32l") && (n.contains("control") || n.contains("ctrl"))));

    let cm32l_pcm = find_exact(&["cm32l_pcm.rom", "pcm_cm32l.rom"]).or_else(|| find_pred(&|n| n.contains("cm32l") && n.contains("pcm")));

    if let (Some(control), Some(pcm)) = (cm32l_ctrl, cm32l_pcm) {
        return Some(Mt32RomPaths { control, pcm, kind: "CM-32L" });
    }

    None
}

/// Searches the candidate directories in order and returns the first ROM pair found.
pub fn locate_mt32_roms(candidates: &[PathBuf]) -> Option<Mt32RomPaths> {
    for dir in candidates {
        if let Some(pair) = find_roms_in_dir(dir) {
            return Some(pair);
        }
    }
    None
}

/// Loaded MT-32 / CM-32L ROM bytes, validated against `mt32-rs`.
#[derive(Clone)]
pub struct Mt32RomSet {
    pub paths: Mt32RomPaths,
    pub control_bytes: Vec<u8>,
    pub pcm_bytes: Vec<u8>,
}

impl Mt32RomSet {
    /// Loads and validates a ROM pair from disk.
    pub fn load(paths: Mt32RomPaths) -> Result<Self, String> {
        let control_bytes = std::fs::read(&paths.control).map_err(|e| format!("failed to read {}: {e}", paths.control.display()))?;
        let pcm_bytes = std::fs::read(&paths.pcm).map_err(|e| format!("failed to read {}: {e}", paths.pcm.display()))?;
        // Validate by opening a test Engine instance.
        let _ = Engine::open(&control_bytes, &pcm_bytes).map_err(|e| format!("invalid {} ROMs: {e}", paths.kind))?;
        Ok(Self { paths, control_bytes, pcm_bytes })
    }

    /// Discovers, loads, and validates MT-32 / CM-32L ROMs from the candidate directories.
    pub fn discover(candidates: &[PathBuf]) -> Result<Self, String> {
        let mut last_err: Option<String> = None;
        for dir in candidates {
            if let Some(paths) = find_roms_in_dir(dir) {
                match Self::load(paths) {
                    Ok(set) => return Ok(set),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        if let Some(err) = last_err {
            Err(err)
        } else {
            let searched = candidates.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
            Err(format!("MT-32 ROMs (MT32_CONTROL.ROM + MT32_PCM.ROM or CM32L equivalents) not found in: {searched}"))
        }
    }
}

/// Live Roland MT-32 player combining the `MDRV.C03` sequencer with `mt32-rs`
/// and a linear resampler from MT-32's native 32 kHz stereo output to `sample_rate` mono.
pub struct Mt32Player {
    seq: Mt32Sequencer,
    engine: Engine,
    native_rate: f64,
    out_rate: f64,
    tick_accum: f64,
    events: Vec<MidiEvent>,
    /// Linear resampling state (native 32 kHz mono samples).
    resample_phase: f64,
    prev_sample: f32,
    curr_sample: f32,
    has_sample: bool,
}

impl Mt32Player {
    pub fn new(roms: &Mt32RomSet, sample_rate: u32) -> Result<Self, String> {
        let engine = Engine::open(&roms.control_bytes, &roms.pcm_bytes)?;
        let native_rate = engine.output_sample_rate() as f64;
        Ok(Self {
            seq: Mt32Sequencer::new(),
            engine,
            native_rate,
            out_rate: sample_rate.max(8000) as f64,
            tick_accum: 0.0,
            events: Vec::with_capacity(64),
            resample_phase: 0.0,
            prev_sample: 0.0,
            curr_sample: 0.0,
            has_sample: false,
        })
    }

    pub fn start_song(&mut self, bytes: &[u8], map: Option<&MidiChannelMap>) {
        self.events.clear();
        self.seq.stop(&mut self.events);
        self.flush_events();
        self.engine.reset();
        self.seq.start_song(bytes, map);
        // Fire first tick immediately so notes start without a 1-tick delay.
        self.tick_accum = self.native_rate / MDRV_TICK_HZ;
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
        for ev in self.events.drain(..) {
            match ev {
                MidiEvent::AllNotesOff => {
                    for ch in 0..16u8 {
                        // CC 123 (All Notes Off)
                        let msg = (0xB0u32 | ch as u32) | (123u32 << 8);
                        self.engine.play_msg(msg);
                    }
                }
                other => {
                    self.engine.play_msg(other.to_short_msg());
                }
            }
        }
    }

    fn next_native_mono(&mut self) -> f32 {
        let samples_per_tick = self.native_rate / MDRV_TICK_HZ;
        self.tick_accum += 1.0;
        while self.tick_accum >= samples_per_tick {
            self.tick_accum -= samples_per_tick;
            self.seq.tick(&mut self.events);
            self.flush_events();
        }
        let mut frame = [(0i16, 0i16); 1];
        self.engine.render(&mut frame);
        (frame[0].0 as f32 + frame[0].1 as f32) * 0.5
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        if !self.has_sample {
            self.prev_sample = self.next_native_mono();
            self.curr_sample = self.next_native_mono();
            self.has_sample = true;
        }
        let ratio = self.native_rate / self.out_rate;
        for s in out.iter_mut() {
            while self.resample_phase >= 1.0 {
                self.resample_phase -= 1.0;
                self.prev_sample = self.curr_sample;
                self.curr_sample = self.next_native_mono();
            }
            let t = self.resample_phase as f32;
            let val = self.prev_sample + (self.curr_sample - self.prev_sample) * t;
            *s = val.clamp(-32_767.0, 32_767.0) as i16;
            self.resample_phase += ratio;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rom_dir_candidates_order_matches_spec() {
        let dirs = build_rom_dir_candidates(
            Some(Path::new("/override/roms")),
            Some(Path::new("/opt/games/bb.AppImage")),
            Some(Path::new("/tmp/.mount_xyz/usr/bin/bb")),
            Some(Path::new("/data/badblood")),
            Some(Path::new("/home/player")),
            Some(Path::new("/work")),
        );
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/override/roms"),
                PathBuf::from("/opt/games/roms"),
                PathBuf::from("/tmp/.mount_xyz/usr/bin/roms"),
                PathBuf::from("/data/badblood/roms"),
                PathBuf::from("/home/player/.local/share/bad-blood-engine/roms"),
            ]
        );
    }

    #[test]
    fn find_roms_case_insensitive_mt32_and_cm32l() {
        let tmp = std::env::temp_dir().join(format!("bb-mt32-test-{}", std::process::id()));
        let dir1 = tmp.join("mt32_mixed");
        let dir2 = tmp.join("cm32l_lower");
        let dir3 = tmp.join("empty");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&dir1).unwrap();
        std::fs::create_dir_all(&dir2).unwrap();
        std::fs::create_dir_all(&dir3).unwrap();

        std::fs::write(dir1.join("mt32_Control.ROM"), b"fake").unwrap();
        std::fs::write(dir1.join("MT32_pcm.rom"), b"fake").unwrap();
        std::fs::write(dir2.join("cm32l_control.rom"), b"fake").unwrap();
        std::fs::write(dir2.join("cm32l_pcm.rom"), b"fake").unwrap();

        let p1 = find_roms_in_dir(&dir1).expect("should find MT-32 pair");
        assert_eq!(p1.kind, "MT-32");
        let p2 = find_roms_in_dir(&dir2).expect("should find CM-32L pair");
        assert_eq!(p2.kind, "CM-32L");
        assert!(find_roms_in_dir(&dir3).is_none());

        // Candidate precedence: dir3 (empty) skipped, dir2 picked before dir1 when listed first
        let found = locate_mt32_roms(&[dir3.clone(), dir2.clone(), dir1.clone()]).unwrap();
        assert_eq!(found.kind, "CM-32L");

        // Invalid fake ROM bytes must fail cleanly without panicking
        assert!(Mt32RomSet::discover(std::slice::from_ref(&dir1)).is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
