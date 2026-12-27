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
