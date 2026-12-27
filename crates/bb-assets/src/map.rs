//! 4-level hierarchical world map decoder for Bad Blood (MAP.C0x -> BLX.C0x -> TIL.C0x -> VCELL.C0x).
//!
//! Each of Bad Blood's three map layers (00 Overworld, 01 Interiors/Settlements,
//! 02 Underground/Caves) shares the same geometry:
//! - VCELL.C0x: 1,280 cells of 8x8 VGA pixels (81,920 bytes).
//! - TIL.C0x: 1,280 tiles of 4x4 cell indices (u16 LE, 40,960 bytes) => 32x32 px per tile.
//! - TYPE.C0x: 1,280 per-cell terrain attribute bitmasks (u16 LE, 2,560 bytes), indexed by cell ID.
//! - BLX.C0x: 768 blocks of 4x4 tile indices (u16 LE, 24,576 bytes) => 128x128 px per block.
//! - MAP.C0x: 64x64 block indices (u16 LE, 8,192 bytes) => 256x256 tiles = 1,024x1,024 cells = 8,192x8,192 px.

use crate::gamedir::GameDir;
use crate::palette::Palette;
use crate::world::HutOverlay;
use crate::{lzw, AssetError, Result};

pub const CELL_SIZE: usize = 8;
pub const CELLS_PER_TILE_SIDE: usize = 4;
pub const TILE_SIZE: usize = CELL_SIZE * CELLS_PER_TILE_SIDE;
pub const TILES_PER_BLOCK_SIDE: usize = 4;
pub const BLOCK_SIZE: usize = TILE_SIZE * TILES_PER_BLOCK_SIDE;
pub const MAP_BLOCKS: usize = 64;
pub const MAP_TILES: usize = MAP_BLOCKS * TILES_PER_BLOCK_SIDE;
pub const MAP_CELLS: usize = MAP_TILES * CELLS_PER_TILE_SIDE;
pub const MAP_PIXELS: usize = MAP_BLOCKS * BLOCK_SIZE;

pub const NUM_CELLS: usize = 1280;
pub const NUM_TILES: usize = 1280;
pub const NUM_BLOCKS: usize = 768;

/// Terrain attribute bitmasks stored in `TYPE.C00..C02` (one `u16` per 8x8 cell).
///
/// Decoded directly from `GAME.EXE` (player step/collision at `0287:0e86`,
/// entity collision at `0a90:0b5d3`, projectile hit check at `0c9b:0f08`,
/// and machinery switch handler at `0287:1198`).
pub mod terrain {
    /// Normal passable ground.
    pub const PASSABLE: u16 = 0x0000;
    /// Solid wall or tall obstacle (blocks movement and projectiles).
    pub const SOLID: u16 = 0x0001;
    /// Stairs up inside a multi-floor building overlay.
    pub const STAIRS_UP: u16 = 0x0002;
    /// Stairs down inside a multi-floor building overlay.
    pub const STAIRS_DOWN: u16 = 0x0004;
    /// Building or hut entrance trigger (paired with `BLD.000` / `HUT.000`).
    pub const BLD_ENTER: u16 = 0x0008;
    /// Building or hut exit threshold (returns to outdoors when stepped off).
    pub const BLD_EXIT: u16 = 0x0010;
    /// Impassable low obstacle/furniture (blocks movement, not projectiles).
    pub const IMPASSABLE: u16 = 0x0020;
    /// Water cell (impassable on foot unless in watercraft).
    pub const WATER: u16 = 0x0040;
    /// Present on 14 cells in `TYPE.C00`; not tested by `GAME.EXE` collision.
    pub const UNUSED_80: u16 = 0x0080;
    /// Interactive machinery switch (`TYPE.C02`, 3 cells).
    pub const SWITCH: u16 = 0x0100;
    /// Minor hazard (blocks movement and deals 2 HP damage).
    pub const HAZARD_MINOR: u16 = 0x0200;
    /// Major hazard (blocks movement and deals 5 HP damage).
    pub const HAZARD_MAJOR: u16 = 0x0400;

    /// Returns true if a player on foot cannot step onto a cell with these flags.
    #[inline]
    pub const fn blocks_foot(flags: u16) -> bool {
        (flags & (SOLID | IMPASSABLE | WATER | HAZARD_MINOR | HAZARD_MAJOR)) != 0
    }

    /// Returns the damage dealt if the player bumps into a hazard cell.
    #[inline]
    pub const fn hazard_damage(flags: u16) -> u16 {
        if (flags & HAZARD_MINOR) != 0 {
            2
        } else if (flags & HAZARD_MAJOR) != 0 {
            5
        } else {
            0
        }
    }
}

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

        Ok(Self { layer, map_blocks, blocks, tiles, cells: vcell_raw, tile_types })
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
        if (tile as usize) < NUM_TILES {
            Some(tile)
        } else {
            None
        }
    }

    /// Resolves the 8x8 cell index (`0..1280`) at world cell coordinates `(cx, cy)`,
    /// taking an optional active building/hut interior overlay into account
    /// (matches `GAME.EXE` `0961:0a8c`).
    #[inline]
    pub fn cell_at_with_overlay(&self, cx: i32, cy: i32, overlay: Option<&HutOverlay<'_>>) -> Option<u16> {
        if cx < 0 || cy < 0 || cx >= MAP_CELLS as i32 || cy >= MAP_CELLS as i32 {
            return None;
        }
        let ucx = cx as usize;
        let ucy = cy as usize;
        let tile = overlay.and_then(|ov| ov.tile_at_cell(ucx, ucy)).or_else(|| self.tile_at(ucx >> 2, ucy >> 2))?;
        if (tile as usize) >= NUM_TILES {
            return None;
        }
        let cell = self.tiles[tile as usize * 16 + (ucy & 3) * 4 + (ucx & 3)];
        if (cell as usize) < NUM_CELLS {
            Some(cell)
        } else {
            None
        }
    }

    /// Resolves the 8x8 cell index (`0..1280`) on the base map (no building overlay).
    #[inline]
    pub fn cell_at(&self, cx: i32, cy: i32) -> Option<u16> {
        self.cell_at_with_overlay(cx, cy, None)
    }

    /// Returns the `TYPE.C0x` terrain attribute word for the 8x8 cell at `(cx, cy)`.
    /// Out-of-bounds or empty-block cells return `None`.
    #[inline]
    pub fn cell_type_at(&self, cx: i32, cy: i32, overlay: Option<&HutOverlay<'_>>) -> Option<u16> {
        let cell = self.cell_at_with_overlay(cx, cy, overlay)?;
        self.tile_types.get(cell as usize).copied()
    }

    #[inline]
    pub fn pixel_at_with_overlay(&self, wx: i32, wy: i32, overlay: Option<&HutOverlay<'_>>) -> u8 {
        if wx < 0 || wy < 0 || wx >= MAP_PIXELS as i32 || wy >= MAP_PIXELS as i32 {
            return 0;
        }
        let ux = wx as usize;
        let uy = wy as usize;
        let Some(cell) = self.cell_at_with_overlay((ux >> 3) as i32, (uy >> 3) as i32, overlay) else {
            return 0;
        };
        let px = ux & 7;
        let py = uy & 7;
        self.cells[cell as usize * 64 + py * 8 + px]
    }

    #[inline]
    pub fn pixel_at(&self, wx: i32, wy: i32) -> u8 {
        self.pixel_at_with_overlay(wx, wy, None)
    }

    /// Renders a world viewport rectangle starting at world pixel (cam_x, cam_y)
    /// into an RGB24 buffer at (dst_x, dst_y, view_w, view_h).
    pub fn render_viewport_rgb(&self, pal: &Palette, cam_x: i32, cam_y: i32, dst: &mut [u8], dst_w: usize, dst_h: usize, dst_x: usize, dst_y: usize, view_w: usize, view_h: usize) {
        self.render_viewport_with_overlay_rgb(pal, cam_x, cam_y, None, dst, dst_w, dst_h, dst_x, dst_y, view_w, view_h);
    }

    /// Renders a world viewport rectangle with an optional active building/hut overlay.
    pub fn render_viewport_with_overlay_rgb(
        &self,
        pal: &Palette,
        cam_x: i32,
        cam_y: i32,
        overlay: Option<&HutOverlay<'_>>,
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
                let c = self.pixel_at_with_overlay(cam_x + vx as i32, wy, overlay);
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
