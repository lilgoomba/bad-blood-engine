//! Asset decoders and world-map loaders for the MS-DOS release of
//! Origin Systems' *Bad Blood* (1990).
//!
//! No original game files are bundled in this crate. Callers supply a path to
//! their own DOS installation via `gamedir::GameDir`.

pub mod audio;
pub mod combat;
pub mod font;
pub mod gam;
pub mod gamedir;
pub mod gen;
pub mod gm;
pub mod lzw;
pub mod machinery;
pub mod map;
pub mod msg;
pub mod mt32;
pub mod opl2;
pub mod palette;
pub mod shape;
pub mod sn76489;
pub mod story;
pub mod water;
pub mod world;

use std::fmt;
use std::io;

/// Errors returned while locating or decoding Bad Blood DOS assets.
#[derive(Debug)]
pub enum AssetError {
    Io(io::Error),
    MissingFile { name: String, searched: Vec<String> },
    InvalidFormat(String),
    Lzw(String),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssetError::Io(e) => write!(f, "I/O error: {e}"),
            AssetError::MissingFile { name, searched } => {
                write!(f, "required game file '{name}' not found (searched: {})", searched.join(", "))
            }
            AssetError::InvalidFormat(msg) => write!(f, "invalid asset format: {msg}"),
            AssetError::Lzw(msg) => write!(f, "LZW decompression error: {msg}"),
        }
    }
}

impl std::error::Error for AssetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AssetError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for AssetError {
    fn from(e: io::Error) -> Self {
        AssetError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, AssetError>;
