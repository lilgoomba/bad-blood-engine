//! Origin Systems .SHP shape container and RLE span decoder.
//!
//! Used for Bad Blood's title/intro/credits/ending screens (TITLE0.SHP,
//! TITLE1.SHP, INTRO.SHP, END.SHP, CREDITS.SHP, CREDITS1.SHP),
//! the Populux TV-set HUD (VBBB.C00), and all sprite sheets (VPC.C00..02,
//! VPEP.C00..01, VMON.C00..26, VOBJ.C00, VBOT.C00, VEXP.C00, VMIS.C00).

use crate::{lzw, AssetError, Result};

/// A decoded indexed-color shape with its hotspot/bounds and transparency mask.
#[derive(Clone, Debug)]
pub struct Shape {
    pub width: usize,
    pub height: usize,
    pub origin_x: i16,
    pub origin_y: i16,
    pub pixels: Vec<u8>,
    pub opaque: Vec<bool>,
}

/// A collection of shapes decoded from an LZW-compressed .SHP or V*.C?? file.
#[derive(Clone, Debug)]
pub struct ShapeTable {
    raw: Vec<u8>,
    offsets: Vec<usize>,
}

impl ShapeTable {
    /// Decompresses an LZW-wrapped shape table and indexes its shape offset directory.
    pub fn from_lzw(compressed: &[u8]) -> Result<Self> {
        let raw = lzw::decompress(compressed)?;
        Self::from_raw(raw)
    }

    /// Parses an already-decompressed shape table.
    pub fn from_raw(raw: Vec<u8>) -> Result<Self> {
        if raw.len() < 8 {
            return Err(AssetError::InvalidFormat("shape table shorter than 8 bytes".into()));
        }
        let first_off = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
        if first_off < 8 || first_off > raw.len() || (first_off - 4) % 4 != 0 {
            return Err(AssetError::InvalidFormat(format!("invalid first shape offset {first_off:#x}")));
        }
        let count = (first_off - 4) / 4;
        let mut offsets = Vec::with_capacity(count);
        for i in 0..count {
            let p = 4 + i * 4;
            let off = u32::from_le_bytes([raw[p], raw[p + 1], raw[p + 2], raw[p + 3]]) as usize;
            if off + 8 > raw.len() {
                return Err(AssetError::InvalidFormat(format!("shape {i} offset {off:#x} out of bounds")));
            }
            offsets.push(off);
        }
        Ok(Self { raw, offsets })
    }

    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    /// Decodes a single shape by index into its own bounding buffer.
    pub fn decode(&self, index: usize) -> Result<Shape> {
        let off = *self.offsets.get(index).ok_or_else(|| AssetError::InvalidFormat(format!("shape index {index} out of range (len={})", self.offsets.len())))?;

        let x2 = i16::from_le_bytes([self.raw[off], self.raw[off + 1]]);
        let x1 = i16::from_le_bytes([self.raw[off + 2], self.raw[off + 3]]);
        let y1 = i16::from_le_bytes([self.raw[off + 4], self.raw[off + 5]]);
        let y2 = i16::from_le_bytes([self.raw[off + 6], self.raw[off + 7]]);

        let w = (x1 as i32 + x2 as i32 + 1).max(0) as usize;
        let h = (y1 as i32 + y2 as i32 + 1).max(0) as usize;
        if w == 0 || h == 0 || w > 1024 || h > 1024 {
            return Err(AssetError::InvalidFormat(format!("invalid shape {index} dimensions {w}x{h}")));
        }

        let mut pixels = vec![0u8; w * h];
        let mut opaque = vec![false; w * h];

        self.decode_spans(off + 8, x1 as i32, y1 as i32, |x, y, color| {
            if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                let idx = (y as usize) * w + (x as usize);
                pixels[idx] = color;
                opaque[idx] = true;
            }
        })?;

        Ok(Shape { width: w, height: h, origin_x: x1, origin_y: y1, pixels, opaque })
    }

    /// Blits a shape directly onto an indexed framebuffer at anchor (anchor_x, anchor_y).
    pub fn blit_onto(&self, index: usize, dst: &mut [u8], dst_w: usize, dst_h: usize, anchor_x: i32, anchor_y: i32) -> Result<()> {
        let off = *self.offsets.get(index).ok_or_else(|| AssetError::InvalidFormat(format!("shape index {index} out of range (len={})", self.offsets.len())))?;

        self.decode_spans(off + 8, anchor_x, anchor_y, |x, y, color| {
            if x >= 0 && y >= 0 && (x as usize) < dst_w && (y as usize) < dst_h {
                dst[(y as usize) * dst_w + (x as usize)] = color;
            }
        })
    }

    /// Blits a shape directly onto an RGB24 framebuffer using the given palette.
    pub fn blit_rgb(&self, index: usize, pal: &crate::palette::Palette, dst: &mut [u8], dst_w: usize, dst_h: usize, anchor_x: i32, anchor_y: i32) -> Result<()> {
        let off = *self.offsets.get(index).ok_or_else(|| AssetError::InvalidFormat(format!("shape index {index} out of range (len={})", self.offsets.len())))?;

        self.decode_spans(off + 8, anchor_x, anchor_y, |x, y, color| {
            if x >= 0 && y >= 0 && (x as usize) < dst_w && (y as usize) < dst_h {
                let rgb = pal.color(color);
                let idx = ((y as usize) * dst_w + (x as usize)) * 3;
                dst[idx] = rgb[0];
                dst[idx + 1] = rgb[1];
                dst[idx + 2] = rgb[2];
            }
        })
    }

    /// Blits a shape onto an RGB24 framebuffer, clipped to the rectangle
    /// `(clip_x, clip_y, clip_w, clip_h)`.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rgb_clipped(
        &self,
        index: usize,
        pal: &crate::palette::Palette,
        dst: &mut [u8],
        dst_w: usize,
        dst_h: usize,
        anchor_x: i32,
        anchor_y: i32,
        clip_x: i32,
        clip_y: i32,
        clip_w: i32,
        clip_h: i32,
    ) -> Result<()> {
        let off = *self.offsets.get(index).ok_or_else(|| AssetError::InvalidFormat(format!("shape index {index} out of range (len={})", self.offsets.len())))?;
        let x_min = clip_x.max(0);
        let y_min = clip_y.max(0);
        let x_max = (clip_x + clip_w).min(dst_w as i32);
        let y_max = (clip_y + clip_h).min(dst_h as i32);

        self.decode_spans(off + 8, anchor_x, anchor_y, |x, y, color| {
            if x >= x_min && x < x_max && y >= y_min && y < y_max {
                let rgb = pal.color(color);
                let idx = ((y as usize) * dst_w + (x as usize)) * 3;
                dst[idx] = rgb[0];
                dst[idx + 1] = rgb[1];
                dst[idx + 2] = rgb[2];
            }
        })
    }

    fn decode_spans<F>(&self, mut p: usize, base_x: i32, base_y: i32, mut put: F) -> Result<()>
    where
        F: FnMut(i32, i32, u8),
    {
        let data = &self.raw;
        while p + 2 <= data.len() {
            let key = u16::from_le_bytes([data[p], data[p + 1]]);
            p += 2;
            if key == 0 {
                break;
            }
            if p + 4 > data.len() {
                return Err(AssetError::InvalidFormat("truncated shape span header".into()));
            }
            let xoff = i16::from_le_bytes([data[p], data[p + 1]]) as i32;
            let yoff = i16::from_le_bytes([data[p + 2], data[p + 3]]) as i32;
            p += 4;

            let length = (key >> 1) as usize;
            let is_rle = (key & 1) != 0;
            let mut x = base_x + xoff;
            let y = base_y + yoff;

            if !is_rle {
                if p + length > data.len() {
                    return Err(AssetError::InvalidFormat("truncated literal shape span".into()));
                }
                for _ in 0..length {
                    put(x, y, data[p]);
                    p += 1;
                    x += 1;
                }
            } else {
                let mut rem = length;
                while rem > 0 {
                    if p >= data.len() {
                        return Err(AssetError::InvalidFormat("truncated RLE subpacket".into()));
                    }
                    let cnt = data[p];
                    p += 1;
                    let n = (cnt >> 1) as usize;
                    if n == 0 {
                        return Err(AssetError::InvalidFormat("zero-length RLE subpacket".into()));
                    }
                    if (cnt & 1) != 0 {
                        if p >= data.len() {
                            return Err(AssetError::InvalidFormat("truncated RLE repeat byte".into()));
                        }
                        let c = data[p];
                        p += 1;
                        for _ in 0..n {
                            put(x, y, c);
                            x += 1;
                        }
                    } else {
                        if p + n > data.len() {
                            return Err(AssetError::InvalidFormat("truncated RLE literal run".into()));
                        }
                        for _ in 0..n {
                            put(x, y, data[p]);
                            p += 1;
                            x += 1;
                        }
                    }
                    rem = rem.saturating_sub(n);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_minimal_rle_shape() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&0u32.to_le_bytes());
        raw.extend_from_slice(&8u32.to_le_bytes());
        raw.extend_from_slice(&3i16.to_le_bytes());
        raw.extend_from_slice(&0i16.to_le_bytes());
        raw.extend_from_slice(&0i16.to_le_bytes());
        raw.extend_from_slice(&1i16.to_le_bytes());
        raw.extend_from_slice(&4u16.to_le_bytes());
        raw.extend_from_slice(&1i16.to_le_bytes());
        raw.extend_from_slice(&0i16.to_le_bytes());
        raw.extend_from_slice(&[7, 8]);
        raw.extend_from_slice(&7u16.to_le_bytes());
        raw.extend_from_slice(&0i16.to_le_bytes());
        raw.extend_from_slice(&1i16.to_le_bytes());
        raw.extend_from_slice(&[7, 9]);
        raw.extend_from_slice(&0u16.to_le_bytes());

        let total = raw.len() as u32;
        raw[0..4].copy_from_slice(&total.to_le_bytes());

        let tbl = ShapeTable::from_raw(raw).expect("valid table");
        assert_eq!(tbl.len(), 1);
        let shp = tbl.decode(0).expect("valid shape");
        assert_eq!((shp.width, shp.height), (4, 2));
        assert_eq!(shp.pixels, vec![0, 7, 8, 0, 9, 9, 9, 0]);
        assert_eq!(shp.opaque, vec![false, true, true, false, true, true, true, false]);
    }
}
