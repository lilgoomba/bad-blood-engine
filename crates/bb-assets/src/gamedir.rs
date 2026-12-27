//! Case-insensitive discovery and validation of a user-supplied Bad Blood DOS folder.

use crate::{AssetError, Result};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Core files required to render the title screen and game worlds.
pub const REQUIRED_FILES: &[&str] = &[
    "VPAL.C00",
    "VCELL.C00",
    "TIL.C00",
    "BLX.C00",
    "MAP.C00",
    "TYPE.C00",
    "VBBB.C00",
    "FON.C00",
];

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
                return Err(AssetError::MissingFile {
                    name: req.to_string(),
                    searched: vec![dir.root.display().to_string()],
                });
            }
        }
        Ok(dir)
    }

    /// Searches candidate directories in order:
    /// 1. Explicit cli_path (--game-dir)
    /// 2. BB_GAME_DIR environment variable
    /// 3. gamedata/ or badblood/ next to the executable (portable builds)
    /// 4. ~/.local/share/bad-blood-engine/gamedata (Linux)
    pub fn discover(cli_path: Option<&Path>) -> Result<Self> {
        if let Some(p) = cli_path {
            return Self::open(p);
        }

        let mut candidates = Vec::new();
        if let Ok(env_dir) = std::env::var("BB_GAME_DIR") {
            if !env_dir.is_empty() {
                candidates.push(PathBuf::from(env_dir));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                candidates.push(exe_dir.join("gamedata"));
                candidates.push(exe_dir.join("badblood"));
                candidates.push(exe_dir.to_path_buf());
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(PathBuf::from(home).join(".local/share/bad-blood-engine/gamedata"));
        }

        let mut searched = Vec::new();
        for cand in candidates {
            searched.push(cand.display().to_string());
            if let Ok(dir) = Self::open(&cand) {
                return Ok(dir);
            }
        }

        Err(AssetError::MissingFile {
            name: "Bad Blood DOS game files (pass --game-dir <path> or set BB_GAME_DIR)".into(),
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
        self.entries
            .get(&name.to_ascii_uppercase())
            .map(PathBuf::as_path)
            .ok_or_else(|| AssetError::MissingFile {
                name: name.to_string(),
                searched: vec![self.root.display().to_string()],
            })
    }

    pub fn read_file(&self, name: &str) -> Result<Vec<u8>> {
        let p = self.path_of(name)?;
        Ok(fs::read(p)?)
    }
}
