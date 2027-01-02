//! Building/hut interior overlays (`BLD.000`, `HUT.000`), initial world state (`GAM.099`),
//! layer transitions (`C00` <-> `C01` <-> `C02`), and cell-level player movement/collision.
//!
//! All data layouts, collision bitmasks, and portal coordinates are decoded from `GAME.EXE`.

use crate::gamedir::GameDir;
use crate::map::{terrain, WorldMap, MAP_BLOCKS, NUM_TILES};
use crate::{AssetError, Result};

/// Minimum and maximum cell coordinates enforced by `GAME.EXE` `step_on_tile` (`cmp 2` / `cmp 0x3f9`).
pub const MIN_PLAYER_CELL: i32 = 2;
pub const MAX_PLAYER_CELL: i32 = 1017; // 0x3f9

/// Cardinal movement directions matching `GAME.EXE`'s `step_on_tile` jump table (`0287:0eb7`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    North = 0,
    East = 1,
    South = 2,
    West = 3,
}

/// One building entrance record from `BLD.000` (maps a 128x128 world block + layer to a hut interior).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildingEntrance {
    pub block_x: u16,
    pub block_y: u16,
    pub layer: u8,
    pub locked: bool,
    pub hut_idx: usize,
}

/// One hut/building interior tile grid from `BLD.000` metadata + `HUT.000` tile data.
#[derive(Clone, Debug)]
pub struct HutInterior {
    pub hut_idx: usize,
    pub origin_cell_x: usize,
    pub origin_cell_y: usize,
    pub width_tiles: usize,
    pub height_tiles: usize,
    pub floor_stride_tiles: usize,
    pub hut_data_id: usize,
    /// Tile indices (`0..1280`, or `0x00ff` for transparent fall-through to base map).
    pub tiles: Vec<u16>,
}

impl HutInterior {
    pub fn num_floors(&self) -> usize {
        self.tiles.len().checked_div(self.floor_stride_tiles).unwrap_or(1).max(1)
    }

    pub fn overlay(&self, floor: usize) -> HutOverlay<'_> {
        HutOverlay { hut: self, floor: floor.min(self.num_floors().saturating_sub(1)) }
    }
}

/// Borrowed view of an active building interior at a specific floor.
#[derive(Clone, Copy, Debug)]
pub struct HutOverlay<'a> {
    pub hut: &'a HutInterior,
    pub floor: usize,
}

impl HutOverlay<'_> {
    /// Returns the tile index (`0..1280`) covering world cell `(cx, cy)`, or `None` if
    /// outside the hut's bounds or marked transparent (`0x00ff`).
    #[inline]
    pub fn tile_at_cell(&self, cx: usize, cy: usize) -> Option<u16> {
        let lx = cx.checked_sub(self.hut.origin_cell_x)?;
        let ly = cy.checked_sub(self.hut.origin_cell_y)?;
        let w_cells = self.hut.width_tiles * 4;
        let h_cells = self.hut.height_tiles * 4;
        if lx >= w_cells || ly >= h_cells {
            return None;
        }
        let tile_off = self.floor * self.hut.floor_stride_tiles + (ly >> 2) * self.hut.width_tiles + (lx >> 2);
        let tile = *self.hut.tiles.get(tile_off)?;
        if tile == 0x00ff || (tile as usize) >= NUM_TILES {
            None
        } else {
            Some(tile)
        }
    }
}

/// All building entrances and hut interiors loaded from `BLD.000` and `HUT.000`.
#[derive(Clone, Debug, Default)]
pub struct BuildingData {
    pub entrances: Vec<BuildingEntrance>,
    pub huts: Vec<Option<HutInterior>>,
}

impl BuildingData {
    /// Loads `BLD.000` and `HUT.000` from the user's game directory.
    pub fn load(dir: &GameDir) -> Result<Self> {
        let bld = dir.read_file("BLD.000")?;
        let hut = dir.read_file("HUT.000")?;
        Self::parse(&bld, &hut)
    }

    pub fn parse(bld: &[u8], hut: &[u8]) -> Result<Self> {
        // BLD.000 layout (decoded from GAME.EXE 0x0188e..0x0195c):
        //   0x000..0x118: 140 x u16 block_x
        //   0x118..0x230: 140 x u16 block_y
        //   0x230..0x348: 140 x u16 layer
        //   0x348..0x460: 140 x u16 locked
        //   0x460..0x578: 140 x u16 hut_idx
        //   0x578..0x57a: u16 num_entrances
        //   0x57a..0x8fa: 64 x 14-byte hut metadata structs
        if bld.len() < 0x8fa {
            return Err(AssetError::InvalidFormat(format!("BLD.000 too short: {} bytes", bld.len())));
        }
        if hut.len() < 4 {
            return Err(AssetError::InvalidFormat(format!("HUT.000 too short: {} bytes", hut.len())));
        }

        let first_off = u32::from_le_bytes([hut[0], hut[1], hut[2], hut[3]]) as usize;
        if first_off < 4 || first_off > hut.len() || (first_off & 3) != 0 {
            return Err(AssetError::InvalidFormat(format!("HUT.000 invalid offset table header: {first_off}")));
        }
        let n_blobs = first_off / 4;
        let mut blob_offs = Vec::with_capacity(n_blobs);
        for i in 0..n_blobs {
            let off = u32::from_le_bytes([hut[i * 4], hut[i * 4 + 1], hut[i * 4 + 2], hut[i * 4 + 3]]) as usize;
            blob_offs.push(off);
        }

        let mut huts: Vec<Option<HutInterior>> = Vec::with_capacity(64);
        for h in 0..64 {
            let base = 0x57a + h * 14;
            let origin_cell_x = read_u16(bld, base) as usize;
            let origin_cell_y = read_u16(bld, base + 2) as usize;
            let _unk = read_u16(bld, base + 4);
            let width_tiles = read_u16(bld, base + 6) as usize;
            let height_tiles = read_u16(bld, base + 8) as usize;
            let floor_stride_tiles = read_u16(bld, base + 10) as usize;
            let hut_data_id = read_u16(bld, base + 12) as usize;

            if width_tiles == 0 || height_tiles == 0 || width_tiles >= 64 || height_tiles >= 64 || hut_data_id >= n_blobs {
                huts.push(None);
                continue;
            }
            let start = blob_offs[hut_data_id];
            let end = if hut_data_id + 1 < n_blobs { blob_offs[hut_data_id + 1] } else { hut.len() };
            if start >= end || end > hut.len() {
                huts.push(None);
                continue;
            }
            // GAME.EXE caps each hut read at 0x600 bytes (768 u16 tiles).
            let byte_len = (end - start).min(0x600);
            let n_tiles = byte_len / 2;
            let mut tiles = Vec::with_capacity(n_tiles);
            for i in 0..n_tiles {
                tiles.push(read_u16(hut, start + i * 2));
            }
            huts.push(Some(HutInterior { hut_idx: h, origin_cell_x, origin_cell_y, width_tiles, height_tiles, floor_stride_tiles, hut_data_id, tiles }));
        }

        let raw_count = (read_u16(bld, 0x578) as usize).min(140);
        let mut entrances = Vec::new();
        for i in 0..raw_count {
            let block_x = read_u16(bld, i * 2);
            let block_y = read_u16(bld, 0x118 + i * 2);
            let layer = read_u16(bld, 0x230 + i * 2);
            let locked = read_u16(bld, 0x348 + i * 2) != 0;
            let hut_idx = read_u16(bld, 0x460 + i * 2) as usize;
            if layer <= 2 && (block_x as usize) < MAP_BLOCKS && (block_y as usize) < MAP_BLOCKS && huts.get(hut_idx).and_then(|x| x.as_ref()).is_some() {
                entrances.push(BuildingEntrance { block_x, block_y, layer: layer as u8, locked, hut_idx });
            }
        }

        Ok(Self { entrances, huts })
    }

    pub fn hut(&self, hut_idx: usize) -> Option<&HutInterior> {
        self.huts.get(hut_idx).and_then(|h| h.as_ref())
    }

    /// Looks up the building entrance matching `(cell_x >> 4, cell_y >> 4, layer)`,
    /// mirroring `GAME.EXE` `0961:102d`.
    pub fn find_entrance_index(&self, layer: u8, cell_x: i32, cell_y: i32) -> Option<usize> {
        if cell_x < 0 || cell_y < 0 {
            return None;
        }
        let bx = (cell_x >> 4) as u16;
        let by = (cell_y >> 4) as u16;
        self.entrances.iter().position(|e| e.layer == layer && e.block_x == bx && e.block_y == by)
    }

    pub fn find_entrance(&self, layer: u8, cell_x: i32, cell_y: i32) -> Option<&BuildingEntrance> {
        if cell_x < 0 || cell_y < 0 {
            return None;
        }
        let bx = (cell_x >> 4) as u16;
        let by = (cell_y >> 4) as u16;
        self.entrances.iter().find(|e| e.layer == layer && e.block_x == bx && e.block_y == by)
    }
}

/// Initial player/world state from `GAM.099` (14,655 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InitialState {
    pub char_idx: usize,
    pub map_layer: u8,
    pub cell_x: i32,
    pub cell_y: i32,
    pub building_id: Option<usize>,
    pub floor: usize,
}

impl Default for InitialState {
    /// Original new-game starting state from `GAME.EXE` (`0287:19cc`) and `GAM.099`:
    /// C00 Overworld, cell (777, 390), inside Hut #4 (starting village hut).
    fn default() -> Self {
        Self { char_idx: 0, map_layer: 0, cell_x: 777, cell_y: 390, building_id: Some(4), floor: 0 }
    }
}

impl InitialState {
    /// Reads the starting state from `GAM.099` if present; falls back to `Default` otherwise.
    pub fn load_or_default(dir: &GameDir) -> Self {
        match dir.read_file("GAM.099") {
            Ok(raw) => Self::parse(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn parse(gam: &[u8]) -> Result<Self> {
        if gam.len() < 5860 {
            return Err(AssetError::InvalidFormat(format!("GAM.099 too short: {} bytes", gam.len())));
        }
        let char_idx = (read_u16(gam, 3333) as usize).min(2);
        let cell_x = read_i16(gam, 3341) as i32;
        let cell_y = read_i16(gam, 3343) as i32;
        let raw_bld = read_i16(gam, 3345);
        let floor = read_u16(gam, 3347) as usize;
        let map_layer = (read_u16(gam, 5857) as u8).min(2);
        let building_id = if raw_bld < 0 { None } else { Some(raw_bld as usize) };
        Ok(Self { char_idx, map_layer, cell_x, cell_y, building_id, floor })
    }
}

/// One layer-transition trigger zone decoded from `GAME.EXE` (`DS:0x3402` and `0287:23d3..2650`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerPortal {
    pub zone_id: u8,
    pub label: &'static str,
    pub src_layer: u8,
    pub src_building: Option<usize>,
    pub src_floor: usize,
    pub x1: i32,
    pub x2: i32,
    pub y1: i32,
    pub y2: i32,
    pub dst_layer: u8,
    pub dst_building: Option<usize>,
    pub dst_floor: usize,
    pub dst_x: i32,
    pub dst_y: i32,
    /// In the original DOS game, zones 2..5 start inactive in `GAM.099` until unlocked
    /// by story/NPC events, while zones 14 and 15 are always active.
    pub story_gated_in_dos: bool,
}

/// All six inter-layer portals between `C00` (Overworld), `C01` (Crater/Settlement),
/// and `C02` (Underground), extracted from `GAME.EXE`.
pub const LAYER_PORTALS: &[LayerPortal] = &[
    LayerPortal {
        zone_id: 2,
        label: "C00 -> Crater (C01)",
        src_layer: 0,
        src_building: None,
        src_floor: 0,
        x1: 76,
        x2: 82,
        y1: 619,
        y2: 622,
        dst_layer: 1,
        dst_building: None,
        dst_floor: 0,
        dst_x: 125,
        dst_y: 233,
        story_gated_in_dos: true,
    },
    LayerPortal {
        zone_id: 3,
        label: "C01 -> Overworld (C00)",
        src_layer: 1,
        src_building: None,
        src_floor: 0,
        x1: 119,
        x2: 131,
        y1: 235,
        y2: 240,
        dst_layer: 0,
        dst_building: None,
        dst_floor: 0,
        dst_x: 77,
        dst_y: 623,
        story_gated_in_dos: true,
    },
    LayerPortal {
        zone_id: 4,
        label: "Hut #27 -> Underground",
        src_layer: 0,
        src_building: Some(27),
        src_floor: 0,
        x1: 925,
        x2: 928,
        y1: 872,
        y2: 876,
        dst_layer: 2,
        dst_building: None,
        dst_floor: 0,
        dst_x: 983,
        dst_y: 942,
        story_gated_in_dos: true,
    },
    LayerPortal {
        zone_id: 15,
        label: "C02 -> Hut #27 (C00)",
        src_layer: 2,
        src_building: None,
        src_floor: 0,
        x1: 979,
        x2: 982,
        y1: 940,
        y2: 944,
        dst_layer: 0,
        dst_building: Some(27),
        dst_floor: 0,
        dst_x: 929,
        dst_y: 877,
        story_gated_in_dos: false,
    },
    LayerPortal {
        zone_id: 5,
        label: "Hut #46 -> Underground",
        src_layer: 1,
        src_building: Some(46),
        src_floor: 0,
        x1: 59,
        x2: 66,
        y1: 35,
        y2: 41,
        dst_layer: 2,
        dst_building: None,
        dst_floor: 0,
        dst_x: 692,
        dst_y: 675,
        story_gated_in_dos: true,
    },
    LayerPortal {
        zone_id: 14,
        label: "C02 -> Hut #46 (C01)",
        src_layer: 2,
        src_building: None,
        src_floor: 0,
        x1: 689,
        x2: 692,
        y1: 673,
        y2: 676,
        dst_layer: 1,
        dst_building: Some(46),
        dst_floor: 0,
        dst_x: 59,
        dst_y: 37,
        story_gated_in_dos: false,
    },
];

/// Returns the layer portal matching the player's current location, if any
/// (uses `x1 <= x < x2 && y1 <= y < y2` matching `GAME.EXE` `0x10956`).
pub fn find_layer_portal(layer: u8, building_id: Option<usize>, floor: usize, cell_x: i32, cell_y: i32) -> Option<&'static LayerPortal> {
    LAYER_PORTALS.iter().find(|p| p.src_layer == layer && p.src_building == building_id && p.src_floor == floor && cell_x >= p.x1 && cell_x < p.x2 && cell_y >= p.y1 && cell_y < p.y2)
}

/// Runtime story state for portals and locked doors.
#[derive(Clone, Debug)]
pub struct StoryState {
    /// `GAM+13227` zone active words, indexed by zone id. Nonzero means the zone fires.
    pub zone_active: [i16; 16],
    /// `DS:0x7798`. Set when the key item (noun `0x33`, item type 22) is picked up.
    pub has_key: bool,
    /// `DS:0x5f8e`. Entrance index that stays locked until event `0x800a`. `0xffff` means none.
    pub sealed_entrance: u16,
    /// `DS:0x2c79`. Entrance 80 stays locked unless this byte is `0xfe`.
    pub entrance80_flag: u8,
}

impl Default for StoryState {
    fn default() -> Self {
        Self { zone_active: [0; 16], has_key: false, sealed_entrance: 68, entrance80_flag: 0xff }
    }
}

impl StoryState {
    pub fn from_gam(gam: &[u8]) -> Self {
        let mut s = Self::default();
        if gam.len() >= 13227 + 256 {
            for z in 0..16 {
                let off = 13227 + z * 16 + 14;
                s.zone_active[z] = i16::from_le_bytes([gam[off], gam[off + 1]]);
            }
        }
        // DS:0x7798, saved at GAM+13211. Nonzero once the key (noun 0x33) has been picked up.
        if gam.len() >= 13213 {
            s.has_key = u16::from_le_bytes([gam[13211], gam[13212]]) != 0;
        }
        // DS:0x5f8e, saved at GAM+13219. Entrance that stays locked until event 10.
        if gam.len() >= 13221 {
            s.sealed_entrance = u16::from_le_bytes([gam[13219], gam[13220]]);
        }
        // DS:0x2c79 is roster 112's status byte (+0x25). Roster table starts at GAM+6159,
        // 47 bytes each. Death sets 0xff to 0xfe, which unlocks entrance 80.
        let roster112 = 6159 + 112 * 47 + 0x25;
        if gam.len() > roster112 {
            s.entrance80_flag = gam[roster112];
        }
        s
    }

    /// Writes `zone_active`, `has_key` (`DS:0x7798`), `sealed_entrance` (`DS:0x5f8e`),
    /// and `entrance80_flag` (roster 112 status byte) back into a 14,655-byte `GAM` buffer.
    pub fn write_to_gam(&self, gam: &mut [u8]) {
        if gam.len() >= 13227 + 256 {
            for z in 0..16 {
                let off = 13227 + z * 16 + 14;
                gam[off..off + 2].copy_from_slice(&self.zone_active[z].to_le_bytes());
            }
        }
        if gam.len() >= 13213 {
            let v: u16 = if self.has_key { 1 } else { 0 };
            gam[13211..13213].copy_from_slice(&v.to_le_bytes());
        }
        if gam.len() >= 13221 {
            gam[13219..13221].copy_from_slice(&self.sealed_entrance.to_le_bytes());
        }
        let roster112 = 6159 + 112 * 47 + 0x25;
        if gam.len() > roster112 {
            gam[roster112] = self.entrance80_flag;
        }
    }

    pub fn zone_is_active(&self, zone_id: u8) -> bool {
        self.zone_active.get(zone_id as usize).copied().unwrap_or(0) != 0
    }

    /// Apply a dialogue/story event (`0x8000 | id`) that `GAME.EXE` handles in the event dispatcher.
    pub fn apply_event(&mut self, event_id: u16) {
        match event_id {
            5 => self.zone_active[2] = -1,
            6 => self.zone_active[0] = -1,
            7 => self.zone_active[3] = -1,
            10 => self.sealed_entrance = 0xffff,
            _ => {}
        }
    }
}

/// Mutable player world position (in 8x8 cell coordinates) and interior state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerPos {
    pub layer: u8,
    pub cell_x: i32,
    pub cell_y: i32,
    pub building_id: Option<usize>,
    pub floor: usize,
}

impl From<InitialState> for PlayerPos {
    fn from(s: InitialState) -> Self {
        Self { layer: s.map_layer, cell_x: s.cell_x, cell_y: s.cell_y, building_id: s.building_id, floor: s.floor }
    }
}

/// Outcome of attempting a single-cell player step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Moved,
    EnteredBuilding(usize),
    ExitedBuilding,
    ChangedFloor(usize),
    TransitionedLayer(&'static LayerPortal),
    Blocked {
        flags: u16,
        hazard_damage: u16,
    },
    LockedDoor(usize),
    /// Locked door opened because the player has the key. `GAME.EXE` shows MSG.C00 195.
    UnlockedWithKey(usize),
    OutOfBounds,
}

/// Attempts to move the player by 1 cell in `dir`, applying `GAME.EXE`'s exact cell collision,
/// building entry/exit, interior stairs, and inter-layer portal transitions.
pub fn try_step(pos: &mut PlayerPos, dir: Direction, maps: &[WorldMap; 3], buildings: &BuildingData) -> StepOutcome {
    try_step_story(pos, dir, maps, buildings, None)
}

/// Like [`try_step`], but applies story portal gating and key/lock rules when `story` is present.
pub fn try_step_story(pos: &mut PlayerPos, dir: Direction, maps: &[WorldMap; 3], buildings: &BuildingData, story: Option<&StoryState>) -> StepOutcome {
    try_step_full(pos, dir, maps, buildings, story, false)
}

/// Like [`try_step_story`], but with the player aboard the bote (`DS:0x77ce`).
/// `GAME.EXE` `0x039b5..0x039e1`: water (`TYPE == 0x40`) is passable only aboard, and
/// while aboard a cell whose terrain word is exactly `0` (plain land) blocks.
pub fn try_step_boat(pos: &mut PlayerPos, dir: Direction, maps: &[WorldMap; 3], buildings: &BuildingData, story: Option<&StoryState>, on_boat: bool) -> StepOutcome {
    try_step_full(pos, dir, maps, buildings, story, on_boat)
}

fn try_step_full(pos: &mut PlayerPos, dir: Direction, maps: &[WorldMap; 3], buildings: &BuildingData, story: Option<&StoryState>, on_boat: bool) -> StepOutcome {
    let map = &maps[pos.layer as usize];
    let overlay = pos.building_id.and_then(|id| buildings.hut(id)).map(|h| h.overlay(pos.floor));

    // Bounds and 2-cell footprint probes matching GAME.EXE step_on_tile (0x0372f..0x037ba, 0x039e1..0x039fd)
    let (new_x, new_y, probes, exit_cell) = match dir {
        Direction::North => {
            if pos.cell_y < MIN_PLAYER_CELL {
                return StepOutcome::OutOfBounds;
            }
            (pos.cell_x, pos.cell_y - 1, [(pos.cell_x, pos.cell_y - 1), (pos.cell_x + 1, pos.cell_y - 1)], None)
        }
        Direction::South => {
            if pos.cell_y >= MAX_PLAYER_CELL {
                return StepOutcome::OutOfBounds;
            }
            let exit = pos.building_id.map(|_| (pos.cell_x, pos.cell_y));
            (pos.cell_x, pos.cell_y + 1, [(pos.cell_x, pos.cell_y + 2), (pos.cell_x + 1, pos.cell_y + 1)], exit)
        }
        Direction::West => {
            if pos.cell_x < MIN_PLAYER_CELL {
                return StepOutcome::OutOfBounds;
            }
            (pos.cell_x - 1, pos.cell_y, [(pos.cell_x - 2, pos.cell_y), (pos.cell_x - 2, pos.cell_y + 1)], None)
        }
        Direction::East => {
            if pos.cell_x >= MAX_PLAYER_CELL {
                return StepOutcome::OutOfBounds;
            }
            let exit = pos.building_id.map(|_| (pos.cell_x, pos.cell_y));
            (pos.cell_x + 1, pos.cell_y, [(pos.cell_x + 2, pos.cell_y), (pos.cell_x + 2, pos.cell_y + 1)], exit)
        }
    };

    let mut entered_bld: Option<usize> = None;
    let mut exited_bld = false;
    let mut floor_delta: i32 = 0;

    for (px, py) in probes {
        let Some(flags) = map.cell_type_at(px, py, overlay.as_ref()) else {
            return StepOutcome::Blocked { flags: terrain::SOLID, hazard_damage: 0 };
        };

        let dmg = terrain::hazard_damage(flags);
        if dmg > 0 {
            return StepOutcome::Blocked { flags, hazard_damage: dmg };
        }
        if on_boat {
            if (flags & (terrain::SOLID | terrain::IMPASSABLE)) != 0 {
                return StepOutcome::Blocked { flags, hazard_damage: 0 };
            }
            if (flags & terrain::WATER) == 0 && flags == 0 {
                return StepOutcome::Blocked { flags, hazard_damage: 0 };
            }
        } else if terrain::blocks_foot(flags) {
            return StepOutcome::Blocked { flags, hazard_damage: 0 };
        }

        // Building entrance: outdoors moving North or West onto TYPE & 0x08 (GAME.EXE 0x03862..0x038d3)
        if (flags & terrain::BLD_ENTER) != 0 && pos.building_id.is_none() && matches!(dir, Direction::North | Direction::West) {
            let Some(ent) = buildings.find_entrance(pos.layer, px, py) else {
                return StepOutcome::Blocked { flags, hazard_damage: 0 };
            };
            let ent_idx = buildings.find_entrance_index(pos.layer, px, py);
            let mut opened_with_key = false;
            let locked = if let (Some(story), Some(ei)) = (story, ent_idx) {
                if ei as u16 == story.sealed_entrance || (ei == 80 && story.entrance80_flag != 0xfe) || (!story.has_key && ent.locked) {
                    true
                } else {
                    opened_with_key = story.has_key && ent.locked;
                    false
                }
            } else {
                ent.locked
            };
            if locked {
                return StepOutcome::LockedDoor(ent.hut_idx);
            }
            entered_bld = Some(ent.hut_idx);
            if opened_with_key {
                entered_bld = Some(ent.hut_idx | 0x4000_0000);
            }
        }

        // Building exit: indoors stepping South or East off a TYPE & 0x10 cell (GAME.EXE 0x038d7..0x0392a)
        if let Some((ex, ey)) = exit_cell {
            if let Some(exit_flags) = map.cell_type_at(ex, ey, overlay.as_ref()) {
                if (exit_flags & terrain::BLD_EXIT) != 0 && (flags & terrain::BLD_EXIT) == 0 {
                    exited_bld = true;
                }
            }
        }

        // Interior stairs up/down (GAME.EXE 0x0392e..0x03966)
        if pos.building_id.is_some() {
            if (flags & terrain::STAIRS_UP) != 0 {
                floor_delta = 1;
            } else if (flags & terrain::STAIRS_DOWN) != 0 {
                floor_delta = -1;
            }
        }
    }

    pos.cell_x = new_x;
    pos.cell_y = new_y;

    let mut outcome = StepOutcome::Moved;
    if let Some(raw) = entered_bld {
        let opened_with_key = raw & 0x4000_0000 != 0;
        let hut_idx = raw & !0x4000_0000;
        pos.building_id = Some(hut_idx);
        pos.floor = 0;
        outcome = if opened_with_key { StepOutcome::UnlockedWithKey(hut_idx) } else { StepOutcome::EnteredBuilding(hut_idx) };
    } else if exited_bld {
        pos.building_id = None;
        pos.floor = 0;
        outcome = StepOutcome::ExitedBuilding;
    } else if floor_delta != 0 {
        if let Some(hut) = pos.building_id.and_then(|id| buildings.hut(id)) {
            let max_floor = hut.num_floors().saturating_sub(1) as i32;
            let next = (pos.floor as i32 + floor_delta).clamp(0, max_floor) as usize;
            if next != pos.floor {
                pos.floor = next;
                outcome = StepOutcome::ChangedFloor(next);
            }
        }
    }

    // Check inter-layer portal triggers (GAME.EXE 0x10956..0x109be)
    if let Some(portal) = find_layer_portal(pos.layer, pos.building_id, pos.floor, pos.cell_x, pos.cell_y) {
        if story.is_some_and(|s| !s.zone_is_active(portal.zone_id)) {
            return outcome;
        }
        pos.layer = portal.dst_layer;
        pos.building_id = portal.dst_building;
        pos.floor = portal.dst_floor;
        pos.cell_x = portal.dst_x;
        pos.cell_y = portal.dst_y;
        return StepOutcome::TransitionedLayer(portal);
    }

    outcome
}

/// Returns true if moving to `(target_x, target_y)` collides with any active entity
/// located at one of `occupied_cells` (within 1 cell in both X and Y, matching
/// `GAME.EXE`'s sprite-box entity collision at `0a90:0d98`).
#[inline]
pub fn collides_with_entity(target_x: i32, target_y: i32, occupied_cells: &[(i32, i32)]) -> bool {
    occupied_cells.iter().any(|&(ex, ey)| (target_x - ex).abs() <= 1 && (target_y - ey).abs() <= 1)
}

/// Computes the target cell of stepping one cell in `dir` from `(cell_x, cell_y)`.
#[inline]
pub fn step_delta(dir: Direction) -> (i32, i32) {
    match dir {
        Direction::North => (0, -1),
        Direction::East => (1, 0),
        Direction::South => (0, 1),
        Direction::West => (-1, 0),
    }
}

fn read_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_i16(buf: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([buf[off], buf[off + 1]])
}

/// Bote item noun (`GAME.EXE` use switch noun `0x31`, item type 29).
pub const BOTE_NOUN: u16 = 0x31;

/// Result of using the bote (`GAME.EXE` `0x02f18..0x02fd2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoteUse {
    /// Boarded: `on_boat` becomes 1, show item type `+13` message.
    Boarded,
    /// Left the bote: `on_boat` becomes 0, show item type `+15` message.
    Left,
    /// Not aboard and no water (`TYPE == 0x40`) within 2 cells, or indoors: "No Water Near".
    NoWaterNear,
    /// Aboard and no plain land (`TYPE == 0`) within 2 cells: "No Land Near".
    NoLandNear,
}

/// `GAME.EXE` `0x0300d`: scans the 5x5 cell window centered on `(cx, cy)` (y outer, x inner)
/// for a terrain word exactly equal to `want`.
pub fn terrain_exact_near(pos: &PlayerPos, maps: &[WorldMap; 3], buildings: &BuildingData, want: u16) -> bool {
    let map = &maps[pos.layer as usize];
    let overlay = pos.building_id.and_then(|id| buildings.hut(id)).map(|h| h.overlay(pos.floor));
    for y in (pos.cell_y - 2)..=(pos.cell_y + 2) {
        for x in (pos.cell_x - 2)..=(pos.cell_x + 2) {
            if map.cell_type_at(x, y, overlay.as_ref()) == Some(want) {
                return true;
            }
        }
    }
    false
}

/// Applies the bote use rules. The player is not moved; only the aboard flag changes.
pub fn use_bote(pos: &PlayerPos, maps: &[WorldMap; 3], buildings: &BuildingData, on_boat: bool) -> BoteUse {
    if on_boat {
        if terrain_exact_near(pos, maps, buildings, 0) {
            BoteUse::Left
        } else {
            BoteUse::NoLandNear
        }
    } else if pos.building_id.is_none() && terrain_exact_near(pos, maps, buildings, terrain::WATER) {
        BoteUse::Boarded
    } else {
        BoteUse::NoWaterNear
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_flags_block_expected_bits() {
        assert!(!terrain::blocks_foot(terrain::PASSABLE));
        assert!(!terrain::blocks_foot(terrain::BLD_ENTER));
        assert!(!terrain::blocks_foot(terrain::BLD_EXIT));
        assert!(!terrain::blocks_foot(terrain::STAIRS_UP));
        assert!(!terrain::blocks_foot(terrain::STAIRS_DOWN));
        assert!(terrain::blocks_foot(terrain::SOLID));
        assert!(terrain::blocks_foot(terrain::IMPASSABLE));
        assert!(terrain::blocks_foot(terrain::WATER));
        assert!(terrain::blocks_foot(terrain::HAZARD_MINOR | terrain::IMPASSABLE));
        assert!(terrain::blocks_foot(terrain::HAZARD_MAJOR | terrain::IMPASSABLE));
        assert_eq!(terrain::hazard_damage(terrain::HAZARD_MINOR | terrain::IMPASSABLE), 2);
        assert_eq!(terrain::hazard_damage(terrain::HAZARD_MAJOR | terrain::IMPASSABLE), 5);
        assert_eq!(terrain::hazard_damage(terrain::SOLID), 0);
    }

    #[test]
    fn layer_portals_match_exact_bounds() {
        // Zone 2: C00 -> C01 at [76..82, 619..622)
        assert_eq!(find_layer_portal(0, None, 0, 75, 619), None);
        assert_eq!(find_layer_portal(0, None, 0, 76, 619).map(|p| p.dst_layer), Some(1));
        assert_eq!(find_layer_portal(0, None, 0, 82, 619), None);
        // Zone 3: C01 -> C00 at [119..131, 235..240)
        assert_eq!(find_layer_portal(1, None, 0, 125, 235).map(|p| p.dst_layer), Some(0));
        // Zone 4 / 15: C00 Hut #27 <-> C02
        assert_eq!(find_layer_portal(0, Some(27), 0, 926, 873).map(|p| p.dst_layer), Some(2));
        assert_eq!(find_layer_portal(0, None, 0, 926, 873), None);
        assert_eq!(find_layer_portal(2, None, 0, 980, 941).map(|p| (p.dst_layer, p.dst_building)), Some((0, Some(27))));
        // Zone 5 / 14: C01 Hut #46 <-> C02
        assert_eq!(find_layer_portal(1, Some(46), 0, 60, 36).map(|p| p.dst_layer), Some(2));
        assert_eq!(find_layer_portal(2, None, 0, 690, 674).map(|p| (p.dst_layer, p.dst_building)), Some((1, Some(46))));
    }
}
