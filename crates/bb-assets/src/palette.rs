//! 256-color VGA palette loaders for Bad Blood.
//!
//! Bad Blood stores 8-bit RGB palettes in two formats:
//! - VPAL.C00: LZW-compressed raw 768-byte RGB table (256 x 3 bytes).
//! - TITLEPAL.VGA / INTROPAL.VGA: IFF FORM/PBM files containing a 768-byte CMAP chunk.

use crate::{lzw, AssetError, Result};

/// A 256-entry 8-bit RGB palette.
#[derive(Clone, Debug)]
pub struct Palette {
    pub rgb: [[u8; 3]; 256],
}

impl Palette {
    /// Builds a palette from 768 raw RGB bytes.
    pub fn from_raw_rgb(data: &[u8]) -> Result<Self> {
        if data.len() < 768 {
            return Err(AssetError::InvalidFormat(format!("palette too short: {} bytes (expected 768)", data.len())));
        }
        let mut rgb = [[0u8; 3]; 256];
        for i in 0..256 {
            rgb[i] = [data[i * 3], data[i * 3 + 1], data[i * 3 + 2]];
        }
        Ok(Self { rgb })
    }

    /// Loads an LZW-compressed gameplay palette (VPAL.C00).
    pub fn from_lzw(compressed: &[u8]) -> Result<Self> {
        let raw = lzw::decompress(compressed)?;
        Self::from_raw_rgb(&raw)
    }

    /// Loads the CMAP chunk from an IFF FORM/PBM palette file (TITLEPAL.VGA, INTROPAL.VGA).
    pub fn from_iff_pbm(data: &[u8]) -> Result<Self> {
        if data.len() < 12 || &data[0..4] != b"FORM" || &data[8..12] != b"PBM " {
            return Err(AssetError::InvalidFormat("not an IFF FORM/PBM palette file".into()));
        }
        let mut pos = 12;
        while pos + 8 <= data.len() {
            let tag = &data[pos..pos + 4];
            let len = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
            pos += 8;
            if pos + len > data.len() {
                return Err(AssetError::InvalidFormat("truncated IFF chunk".into()));
            }
            if tag == b"CMAP" {
                return Self::from_raw_rgb(&data[pos..pos + len]);
            }
            pos += len + (len & 1);
        }
        Err(AssetError::InvalidFormat("IFF PBM file has no CMAP chunk".into()))
    }

    #[inline]
    pub fn color(&self, idx: u8) -> [u8; 3] {
        self.rgb[idx as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iff_cmap() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"FORM");
        buf.extend_from_slice(&(4u32 + 8 + 768).to_be_bytes());
        buf.extend_from_slice(b"PBM ");
        buf.extend_from_slice(b"CMAP");
        buf.extend_from_slice(&768u32.to_be_bytes());
        for i in 0..256u16 {
            buf.push(i as u8);
            buf.push((255 - i) as u8);
            buf.push((i / 2) as u8);
        }
        let pal = Palette::from_iff_pbm(&buf).expect("valid IFF palette");
        assert_eq!(pal.color(0), [0, 255, 0]);
        assert_eq!(pal.color(255), [255, 0, 127]);
    }
}
