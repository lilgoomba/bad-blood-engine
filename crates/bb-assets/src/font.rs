//! FON.C00 8x8 1-bpp bitmap font loader and blitter.
//!
//! Decompresses to 1,024 bytes: 128 ASCII glyphs (0x00..=0x7F), 8 bytes each,
//! MSB on the left.

use crate::{lzw, AssetError, Result};

/// 128-glyph 8x8 1-bpp bitmap font loaded from FON.C00.
#[derive(Clone, Debug)]
pub struct Font8x8 {
    glyphs: [[u8; 8]; 128],
}

impl Font8x8 {
    pub fn from_lzw(compressed: &[u8]) -> Result<Self> {
        let raw = lzw::decompress(compressed)?;
        if raw.len() < 1024 {
            return Err(AssetError::InvalidFormat(format!("font shorter than 1024 bytes ({})", raw.len())));
        }
        let mut glyphs = [[0u8; 8]; 128];
        for g in 0..128 {
            glyphs[g].copy_from_slice(&raw[g * 8..(g + 1) * 8]);
        }
        Ok(Self { glyphs })
    }

    /// Draws an ASCII string onto an RGB24 framebuffer at (x, y).
    pub fn draw_text_rgb(&self, dst: &mut [u8], dst_w: usize, dst_h: usize, x: i32, y: i32, text: &str, fg: [u8; 3], shadow: Option<[u8; 3]>) {
        let mut cx = x;
        for ch in text.bytes() {
            if ch < 128 {
                let rows = &self.glyphs[ch as usize];
                for (ry, &bits) in rows.iter().enumerate() {
                    for rx in 0..8 {
                        if (bits & (0x80 >> rx)) != 0 {
                            if let Some(sh) = shadow {
                                put_rgb(dst, dst_w, dst_h, cx + rx + 1, y + ry as i32 + 1, sh);
                            }
                            put_rgb(dst, dst_w, dst_h, cx + rx, y + ry as i32, fg);
                        }
                    }
                }
            }
            cx += 8;
        }
    }
}

#[inline]
fn put_rgb(dst: &mut [u8], dst_w: usize, dst_h: usize, x: i32, y: i32, rgb: [u8; 3]) {
    if x >= 0 && y >= 0 && (x as usize) < dst_w && (y as usize) < dst_h {
        let idx = ((y as usize) * dst_w + (x as usize)) * 3;
        dst[idx] = rgb[0];
        dst[idx + 1] = rgb[1];
        dst[idx + 2] = rgb[2];
    }
}

/// Proportional intro font from `BADBLOOD.SET`, used by `BADB.EXE`.
///
/// Layout:
/// - `u16` glyph height
/// - 256 width bytes at offset 4
/// - glyph offset low bytes at `0x104`, high bytes at `0x204`
/// - each glyph is `width * height` bytes, nonzero pixels are ink
#[derive(Clone, Debug)]
pub struct IntroFont {
    pub height: usize,
    widths: [u8; 256],
    offsets: [usize; 256],
    data: Vec<u8>,
}

impl IntroFont {
    pub fn parse(data: Vec<u8>) -> Result<Self> {
        if data.len() < 0x304 {
            return Err(AssetError::InvalidFormat("BADBLOOD.SET shorter than font header".into()));
        }
        let height = u16::from_le_bytes([data[0], data[1]]) as usize;
        if height == 0 || height > 64 {
            return Err(AssetError::InvalidFormat(format!("invalid intro font height {height}")));
        }
        let mut widths = [0u8; 256];
        widths.copy_from_slice(&data[4..4 + 256]);
        let mut offsets = [0usize; 256];
        for i in 0..256 {
            offsets[i] = data[0x104 + i] as usize | ((data[0x204 + i] as usize) << 8);
        }
        Ok(Self { height, widths, offsets, data })
    }

    pub fn width(&self, ch: u8) -> usize {
        self.widths[ch as usize] as usize
    }

    pub fn ink(&self, ch: u8, x: usize, y: usize) -> bool {
        let w = self.width(ch);
        if x >= w || y >= self.height {
            return false;
        }
        let off = self.offsets[ch as usize] + y * w + x;
        self.data.get(off).copied().unwrap_or(0) != 0
    }
}
