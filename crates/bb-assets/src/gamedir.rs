//! Case-insensitive discovery and validation of a user-supplied Bad Blood DOS folder.

use crate::{AssetError, Result};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Core files required to render the title screen and game worlds.
pub const REQUIRED_FILES: &[&str] = &["VPAL.C00", "VCELL.C00", "TIL.C00", "BLX.C00", "MAP.C00", "TYPE.C00", "VBBB.C00", "FON.C00"];

/// A validated Bad Blood DOS installation directory with case-insensitive lookup.
#[derive(Clone, Debug)]
pub struct GameDir {
    root: PathBuf,
    entries: HashMap<String, PathBuf>,
}

impl GameDir {
    /// Opens and validates a specific directory containing the original Bad Blood DOS files.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let root = path.as_ref().to_path_buf();
        let mut entries = HashMap::new();
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    entries.insert(name.to_ascii_uppercase(), p);
                }
            }
        }
        let dir = Self { root, entries };
        for &req in REQUIRED_FILES {
            if !dir.has_file(req) {
                return Err(AssetError::MissingFile { name: req.to_string(), searched: vec![dir.root.display().to_string()] });
            }
        }
        Ok(dir)
    }

    /// Candidate game directories, in search order:
    /// 1. `BB_GAME_DIR` environment variable
    /// 2. `badblood/` beside the AppImage file itself (directory of `$APPIMAGE`), when running as an AppImage
    /// 3. `gamedata/` beside the AppImage file itself, when running as an AppImage
    /// 4. `gamedata/` beside the executable
    /// 5. `badblood/` beside the executable
    /// 6. the executable's own directory
    /// 7. `~/.local/share/bad-blood-engine/gamedata` (Linux)
    ///
    /// For an AppImage, `current_exe()` points into the temporary mount, so the
    /// folder beside the AppImage comes from `$APPIMAGE`, never from the mount
    /// point or the shell's working directory.
    pub fn search_candidates() -> Vec<PathBuf> {
        let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
        let exe = std::env::current_exe().ok();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let env_dir = std::env::var_os("BB_GAME_DIR").map(PathBuf::from);
        let cwd = std::env::current_dir().ok();
        build_candidates(env_dir.as_deref(), appimage.as_deref(), exe.as_deref(), home.as_deref(), cwd.as_deref())
    }

    /// Searches candidate directories (see [`GameDir::search_candidates`]).
    /// An explicit `cli_path` (`--game-dir`) is used as-is and disables the search.
    pub fn discover(cli_path: Option<&Path>) -> Result<Self> {
        if let Some(p) = cli_path {
            return Self::open(p);
        }

        let mut searched = Vec::new();
        for cand in Self::search_candidates() {
            searched.push(cand.display().to_string());
            if let Ok(dir) = Self::open(&cand) {
                return Ok(dir);
            }
        }

        Err(AssetError::MissingFile {
            name: "Bad Blood DOS game files (pass --game-dir <path>, set BB_GAME_DIR, or put them in a 'badblood' or 'gamedata' folder beside the AppImage or executable)".into(),
            searched,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn has_file(&self, name: &str) -> bool {
        self.entries.contains_key(&name.to_ascii_uppercase())
    }

    pub fn path_of(&self, name: &str) -> Result<&Path> {
        self.entries.get(&name.to_ascii_uppercase()).map(PathBuf::as_path).ok_or_else(|| AssetError::MissingFile { name: name.to_string(), searched: vec![self.root.display().to_string()] })
    }

    pub fn read_file(&self, name: &str) -> Result<Vec<u8>> {
        let p = self.path_of(name)?;
        Ok(fs::read(p)?)
    }
}

/// Builds the ordered candidate list from explicit inputs (kept separate so it can be unit tested).
/// A relative `$APPIMAGE` path is resolved against `cwd`, which is only used for that resolution.
fn build_candidates(env_dir: Option<&Path>, appimage: Option<&Path>, exe: Option<&Path>, home: Option<&Path>, cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(d) = env_dir {
        if !d.as_os_str().is_empty() {
            candidates.push(d.to_path_buf());
        }
    }
    if let Some(app) = appimage {
        if !app.as_os_str().is_empty() {
            let app = if app.is_absolute() {
                app.to_path_buf()
            } else if let Some(c) = cwd {
                c.join(app)
            } else {
                app.to_path_buf()
            };
            if let Some(dir) = app.parent() {
                candidates.push(dir.join("badblood"));
                candidates.push(dir.join("gamedata"));
            }
        }
    }
    if let Some(exe_dir) = exe.and_then(Path::parent) {
        candidates.push(exe_dir.join("gamedata"));
        candidates.push(exe_dir.join("badblood"));
        candidates.push(exe_dir.to_path_buf());
    }
    if let Some(home) = home {
        if !home.as_os_str().is_empty() {
            candidates.push(home.join(".local/share/bad-blood-engine/gamedata"));
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_searches_badblood_beside_the_appimage_file() {
        let c = build_candidates(
            None,
            Some(Path::new("/home/player/games/bad-blood-engine-x86_64.AppImage")),
            Some(Path::new("/tmp/.mount_badblXYZ/usr/bin/bb")),
            Some(Path::new("/home/player")),
            Some(Path::new("/elsewhere")),
        );
        assert_eq!(
            c,
            vec![
                PathBuf::from("/home/player/games/badblood"),
                PathBuf::from("/home/player/games/gamedata"),
                PathBuf::from("/tmp/.mount_badblXYZ/usr/bin/gamedata"),
                PathBuf::from("/tmp/.mount_badblXYZ/usr/bin/badblood"),
                PathBuf::from("/tmp/.mount_badblXYZ/usr/bin"),
                PathBuf::from("/home/player/.local/share/bad-blood-engine/gamedata"),
            ]
        );
    }

    #[test]
    fn relative_appimage_path_is_resolved_against_cwd() {
        let c = build_candidates(None, Some(Path::new("./bb.AppImage")), None, None, Some(Path::new("/work")));
        assert_eq!(c, vec![PathBuf::from("/work/./badblood"), PathBuf::from("/work/./gamedata")]);
    }

    #[test]
    fn plain_binary_keeps_existing_locations_including_badblood_beside_exe() {
        let c = build_candidates(Some(Path::new("/data/bb")), None, Some(Path::new("/opt/bb/bin/bb")), Some(Path::new("/home/player")), None);
        assert_eq!(
            c,
            vec![
                PathBuf::from("/data/bb"),
                PathBuf::from("/opt/bb/bin/gamedata"),
                PathBuf::from("/opt/bb/bin/badblood"),
                PathBuf::from("/opt/bb/bin"),
                PathBuf::from("/home/player/.local/share/bad-blood-engine/gamedata"),
            ]
        );
    }
}
