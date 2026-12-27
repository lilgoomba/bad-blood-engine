//! 4-level hierarchical world map decoder for Bad Blood (MAP.C0x -> BLX.C0x -> TIL.C0x -> VCELL.C0x).
//!
//! Each of Bad Blood's three map layers (00 Overworld, 01 Interiors/Settlements,
//! 02 Underground/Caves) shares the same geometry:
//! - VCELL.C0x: 1,280 cells of 8x8 VGA pixels (81,920 bytes).
//! - TIL.C0x: 1,280 tiles of 4x4 cell indices (u16 LE, 40,960 bytes) => 32x32 px per tile.
//! - TYPE.C0x: 1,280 terrain attribute words (u16 LE, 2,560 bytes).
//! - BLX.C0x: 768 blocks of 4x4 tile indices (u16 LE, 24,576 bytes) => 128x128 px per block.
//! - MAP.C0x: 64x64 block indices (u16 LE, 8,192 bytes) => 256x256 tiles = 8,192x8,192 px.

use crate::gamedir::GameDir;
use crate::palette::Palette;
use crate::{lzw, AssetError, Result};

pub const CELL_SIZE: usize = 8;
pub const CELLS_PER_TILE_SIDE: usize = 4;
pub const TILE_SIZE: usize = CELL_SIZE * CELLS_PER_TILE_SIDE;
pub const TILES_PER_BLOCK_SIDE: usize = 4;
pub const BLOCK_SIZE: usize = TILE_SIZE * TILES_PER_BLOCK_SIDE;
pub const MAP_BLOCKS: usize = 64;
pub const MAP_TILES: usize = MAP_BLOCKS * TILES_PER_BLOCK_SIDE;
pub const MAP_PIXELS: usize = MAP_BLOCKS * BLOCK_SIZE;

pub const NUM_CELLS: usize = 1280;
pub const NUM_TILES: usize = 1280;
pub const NUM_BLOCKS: usize = 768;

/// One complete Bad Blood map layer (0 = Overworld, 1 = Interiors, 2 = Underground).
#[derive(Clone, Debug)]
pub struct WorldMap {
    pub layer: u8,
    pub map_blocks: Vec<u16>,
    pub blocks: Vec<u16>,
    pub tiles: Vec<u16>,
    pub cells: Vec<u8>,
    pub tile_types: Vec<u16>,
}

impl WorldMap {
    /// Loads map layer 0, 1, or 2 from the user's game directory.
    pub fn load(dir: &GameDir, layer: u8) -> Result<Self> {
        if layer > 2 {
            return Err(AssetError::InvalidFormat(format!("map layer {layer} out of range (expected 0..=2)")));
        }
        let ext = format!("C{layer:02}");
        let map_raw = lzw::decompress(&dir.read_file(&format!("MAP.{ext}"))?)?;
        let blx_raw = lzw::decompress(&dir.read_file(&format!("BLX.{ext}"))?)?;
        let til_raw = lzw::decompress(&dir.read_file(&format!("TIL.{ext}"))?)?;
        let vcell_raw = lzw::decompress(&dir.read_file(&format!("VCELL.{ext}"))?)?;
        let type_raw = lzw::decompress(&dir.read_file(&format!("TYPE.{ext}"))?)?;

        let map_blocks = read_u16_vec(&map_raw, MAP_BLOCKS * MAP_BLOCKS, "MAP")?;
        let blocks = read_u16_vec(&blx_raw, NUM_BLOCKS * 16, "BLX")?;
        let tiles = read_u16_vec(&til_raw, NUM_TILES * 16, "TIL")?;
        let tile_types = read_u16_vec(&type_raw, NUM_TILES, "TYPE")?;

        if vcell_raw.len() < NUM_CELLS * 64 {
            return Err(AssetError::InvalidFormat(format!("VCELL.{ext} too short: {} bytes", vcell_raw.len())));
        }

        Ok(Self {
            layer,
            map_blocks,
            blocks,
            tiles,
            cells: vcell_raw,
            tile_types,
        })
    }

    #[inline]
    pub fn tile_at(&self, tx: usize, ty: usize) -> Option<u16> {
        if tx >= MAP_TILES || ty >= MAP_TILES {
            return None;
        }
        let bx = tx >> 2;
        let by = ty >> 2;
        let blk = self.map_blocks[by * MAP_BLOCKS + bx] as usize;
        if blk >= NUM_BLOCKS {
            return None;
        }
        let ltx = tx & 3;
        let lty = ty & 3;
        let tile = self.blocks[blk * 16 + lty * 4 + ltx];
        if (tile as usize) < NUM_TILES { Some(tile) } else { None }
    }

    #[inline]
    pub fn pixel_at(&self, wx: i32, wy: i32) -> u8 {
        if wx < 0 || wy < 0 || wx >= MAP_PIXELS as i32 || wy >= MAP_PIXELS as i32 {
            return 0;
        }
        let ux = wx as usize;
        let uy = wy as usize;
        let Some(tile) = self.tile_at(ux >> 5, uy >> 5) else {
            return 0;
        };
        let cx = (ux >> 3) & 3;
        let cy = (uy >> 3) & 3;
        let cell = self.tiles[tile as usize * 16 + cy * 4 + cx] as usize;
        if cell >= NUM_CELLS {
            return 0;
        }
        let px = ux & 7;
        let py = uy & 7;
        self.cells[cell * 64 + py * 8 + px]
    }

    /// Renders a world viewport rectangle starting at world pixel (cam_x, cam_y)
    /// into an RGB24 buffer at (dst_x, dst_y, view_w, view_h).
    pub fn render_viewport_rgb(
        &self,
        pal: &Palette,
        cam_x: i32,
        cam_y: i32,
        dst: &mut [u8],
        dst_w: usize,
        dst_h: usize,
        dst_x: usize,
        dst_y: usize,
        view_w: usize,
        view_h: usize,
    ) {
        let max_y = view_h.min(dst_h.saturating_sub(dst_y));
        let max_x = view_w.min(dst_w.saturating_sub(dst_x));
        for vy in 0..max_y {
            let wy = cam_y + vy as i32;
            let row_base = (dst_y + vy) * dst_w + dst_x;
            for vx in 0..max_x {
                let c = self.pixel_at(cam_x + vx as i32, wy);
                let rgb = pal.color(c);
                let off = (row_base + vx) * 3;
                dst[off] = rgb[0];
                dst[off + 1] = rgb[1];
                dst[off + 2] = rgb[2];
            }
        }
    }
}

fn read_u16_vec(raw: &[u8], count: usize, label: &str) -> Result<Vec<u16>> {
    if raw.len() < count * 2 {
        return Err(AssetError::InvalidFormat(format!("{label} too short: {} bytes (expected {})", raw.len(), count * 2)));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(u16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]));
    }
    Ok(out)
}
