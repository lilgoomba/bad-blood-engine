//! Monster encounter/spawn generator table (`GEN.000`) and entity sprite animation
//! parameters decoded from `GAME.EXE` (`DS:0x0bb4`, `0x08360..0x08577`).
//!
//! Note on `THG.DAT`: `GAME.EXE`, `BADB.EXE`, and `BADBLOOD.EXE` never reference
//! `THG.DAT`. It is an external release artifact ("The Humble Guys") rather than a
//! Bad Blood game data file.

use crate::gamedir::GameDir;
use crate::world::Direction;
use crate::{AssetError, Result};

/// Exact byte length of `GEN.000`: `80 * 26` (2,080 B) + `40 * 22` (880 B) = 2,960 B.
pub const GEN_FILE_SIZE: usize = 2_960;
/// Number of geographic encounter regions in `GEN.000`.
pub const NUM_SPAWN_REGIONS: usize = 40;
/// Number of monster types per encounter probability row (`VMON.C00..C25`).
pub const NUM_SPAWN_MONSTER_TYPES: usize = 26;

/// One geographic monster-spawn region from `GEN.000 + 0x820` (22 bytes each).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnRegion {
    pub x_min: i16,
    pub y_min: i16,
    pub x_max: i16,
    pub y_max: i16,
    /// Spawn chance weight during Dawn/Day (`+8`).
    pub day_spawn_chance: i16,
    /// Spawn chance weight during Dusk/Night (`+10`).
    pub night_spawn_chance: i16,
    /// Max concurrent monsters during Dawn/Day (`+12`).
    pub day_max_monsters: i16,
    /// Max concurrent monsters during Dusk/Night (`+14`).
    pub night_max_monsters: i16,
    /// Map layer (`+16`: `0`=Overworld, `1`=Crater, `2`=Underground).
    pub layer: u8,
    /// Remaining unverified words (`+18..22`).
    pub unknown_tail: [i16; 2],
}

impl SpawnRegion {
    /// Returns true if `(layer, cell_x, cell_y)` falls inside this region
    /// using `GAME.EXE`'s exact half-open bounds check (`0725:12c1` at `0x0852a`).
    #[inline]
    pub fn contains(&self, layer: u8, cell_x: i32, cell_y: i32) -> bool {
        self.layer == layer && cell_x >= self.x_min as i32 && cell_x < self.x_max as i32 && cell_y >= self.y_min as i32 && cell_y < self.y_max as i32
    }
}

/// Decoded `GEN.000` monster encounter/spawn table.
#[derive(Clone, Debug)]
pub struct MonsterGenTable {
    /// Day/Dawn spawn percentage weights per region (`[region][monster_type]`).
    pub day_weights: [[u8; NUM_SPAWN_MONSTER_TYPES]; NUM_SPAWN_REGIONS],
    /// Dusk/Night spawn percentage weights per region (`[region][monster_type]`).
    pub night_weights: [[u8; NUM_SPAWN_MONSTER_TYPES]; NUM_SPAWN_REGIONS],
    /// 40 geographic bounding boxes and spawn limits.
    pub regions: Vec<SpawnRegion>,
}

impl MonsterGenTable {
    pub fn load(dir: &GameDir) -> Result<Self> {
        let raw = dir.read_file("GEN.000")?;
        Self::parse(&raw)
    }

    pub fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() != GEN_FILE_SIZE {
            return Err(AssetError::InvalidFormat(format!("GEN.000 size {} does not match expected {}", raw.len(), GEN_FILE_SIZE)));
        }
        let mut day_weights = [[0u8; NUM_SPAWN_MONSTER_TYPES]; NUM_SPAWN_REGIONS];
        let mut night_weights = [[0u8; NUM_SPAWN_MONSTER_TYPES]; NUM_SPAWN_REGIONS];
        for r in 0..NUM_SPAWN_REGIONS {
            let d_off = r * NUM_SPAWN_MONSTER_TYPES;
            let n_off = (r + NUM_SPAWN_REGIONS) * NUM_SPAWN_MONSTER_TYPES;
            day_weights[r].copy_from_slice(&raw[d_off..d_off + NUM_SPAWN_MONSTER_TYPES]);
            night_weights[r].copy_from_slice(&raw[n_off..n_off + NUM_SPAWN_MONSTER_TYPES]);
        }

        let mut regions = Vec::with_capacity(NUM_SPAWN_REGIONS);
        for r in 0..NUM_SPAWN_REGIONS {
            let off = 0x820 + r * 22;
            regions.push(SpawnRegion {
                x_min: read_i16(raw, off),
                y_min: read_i16(raw, off + 2),
                x_max: read_i16(raw, off + 4),
                y_max: read_i16(raw, off + 6),
                day_spawn_chance: read_i16(raw, off + 8),
                night_spawn_chance: read_i16(raw, off + 10),
                day_max_monsters: read_i16(raw, off + 12),
                night_max_monsters: read_i16(raw, off + 14),
                layer: read_i16(raw, off + 16).clamp(0, 2) as u8,
                unknown_tail: [read_i16(raw, off + 18), read_i16(raw, off + 20)],
            });
        }

        Ok(Self { day_weights, night_weights, regions })
    }

    /// Finds the first region covering `(layer, cell_x, cell_y)`, matching `GAME.EXE` `0725:12c1`.
    pub fn region_at(&self, layer: u8, cell_x: i32, cell_y: i32) -> Option<(usize, &SpawnRegion)> {
        self.regions.iter().enumerate().find(|(_, reg)| reg.contains(layer, cell_x, cell_y))
    }

    /// Selects a monster type (`0..25`) from a region's weighted table given a roll in `0..=99`,
    /// matching `GAME.EXE` `0x0838c..0x083d3`.
    pub fn pick_monster_type(&self, region_idx: usize, is_night: bool, roll_0_to_99: u8) -> Option<u8> {
        let weights = if is_night { self.night_weights.get(region_idx)? } else { self.day_weights.get(region_idx)? };
        let mut rem = (roll_0_to_99 % 100) as i32;
        for (m, &w) in weights.iter().enumerate() {
            rem -= w as i32;
            if rem < 0 {
                return Some(m as u8);
            }
        }
        None
    }
}

/// Directional sprite animation parameters from `GAME.EXE`'s `DS:0x0bb4` entity table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityAnimSpec {
    pub walk_frames: usize,
    pub dir_stride: usize,
    pub base_hp: u8,
    pub base_damage: u8,
}

impl EntityAnimSpec {
    /// Computes the shape index for a given facing direction and animation step.
    #[inline]
    pub fn shape_index(&self, facing: Direction, anim_step: usize) -> usize {
        let base = (facing as usize) * self.dir_stride;
        let frame = anim_step % self.walk_frames.max(1);
        base + frame
    }
}

/// Player character sprite animation spec (`VPC.C00..02`, `DS:0x0bb4 + 29*30`).
/// Four directions x 14-shape stride, with 3 walk frames per direction (index 1 = neutral).
pub const PLAYER_ANIM_SPEC: EntityAnimSpec = EntityAnimSpec { walk_frames: 3, dir_stride: 14, base_hp: 25, base_damage: 2 };

/// Monster sprite animation specs (`VMON.C00..C26`), extracted verbatim from `GAME.EXE` `DS:0x0bb4`.
pub const MONSTER_ANIM_SPECS: [EntityAnimSpec; 27] = [
    EntityAnimSpec { walk_frames: 4, dir_stride: 0, base_hp: 8, base_damage: 1 },   // 00
    EntityAnimSpec { walk_frames: 4, dir_stride: 0, base_hp: 8, base_damage: 1 },   // 01
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 10, base_damage: 2 },  // 02
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 10, base_damage: 2 },  // 03
    EntityAnimSpec { walk_frames: 2, dir_stride: 3, base_hp: 6, base_damage: 3 },   // 04
    EntityAnimSpec { walk_frames: 3, dir_stride: 5, base_hp: 5, base_damage: 4 },   // 05
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 14, base_damage: 2 },  // 06
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 14, base_damage: 2 },  // 07
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 12, base_damage: 3 },  // 08
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 12, base_damage: 3 },  // 09
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 8, base_damage: 3 },   // 10
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 8, base_damage: 3 },   // 11
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 12, base_damage: 2 },  // 12
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 12, base_damage: 2 },  // 13
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 8, base_damage: 3 },   // 14
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 8, base_damage: 2 },   // 15
    EntityAnimSpec { walk_frames: 3, dir_stride: 5, base_hp: 10, base_damage: 2 },  // 16
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 10, base_damage: 2 },  // 17
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 5, base_damage: 2 },   // 18
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 5, base_damage: 1 },   // 19
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 9, base_damage: 3 },   // 20
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 6, base_damage: 2 },   // 21
    EntityAnimSpec { walk_frames: 3, dir_stride: 5, base_hp: 15, base_damage: 2 },  // 22
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 12, base_damage: 2 },  // 23
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 12, base_damage: 2 },  // 24
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 15, base_damage: 3 },  // 25
    EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 100, base_damage: 4 }, // 26
];

/// Returns the animation spec for a monster type (`0..=26`), defaulting to stride 4 / 3 walk frames.
pub fn monster_anim_spec(monster_type: u8) -> EntityAnimSpec {
    MONSTER_ANIM_SPECS.get(monster_type as usize).copied().unwrap_or(EntityAnimSpec { walk_frames: 3, dir_stride: 4, base_hp: 10, base_damage: 2 })
}

/// Returns which `VPEP.C0x` file (`0` or `1`) is used on a given map layer
/// (`GAME.EXE` `DS:0x03c6` = `[0, 1, 1]`).
pub fn vpep_file_index(map_layer: u8) -> usize {
    if map_layer == 0 {
        0
    } else {
        1
    }
}

#[inline]
fn read_i16(buf: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([buf[off], buf[off + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_gen_file_and_picks_monster() {
        let mut raw = vec![0u8; GEN_FILE_SIZE];
        // Region 0 day weights: 30% monster 2, 70% monster 5
        raw[2] = 30;
        raw[5] = 70;
        // Region 0 night weights: 100% monster 9
        raw[NUM_SPAWN_REGIONS * NUM_SPAWN_MONSTER_TYPES + 9] = 100;
        // Region 0 bounds: x=[10..50), y=[20..60), layer=0
        let roff = 0x820;
        raw[roff..roff + 2].copy_from_slice(&10i16.to_le_bytes());
        raw[roff + 2..roff + 4].copy_from_slice(&20i16.to_le_bytes());
        raw[roff + 4..roff + 6].copy_from_slice(&50i16.to_le_bytes());
        raw[roff + 6..roff + 8].copy_from_slice(&60i16.to_le_bytes());
        raw[roff + 12..roff + 14].copy_from_slice(&4i16.to_le_bytes());
        raw[roff + 14..roff + 16].copy_from_slice(&6i16.to_le_bytes());

        let gen = MonsterGenTable::parse(&raw).expect("valid GEN.000");
        let (idx, reg) = gen.region_at(0, 25, 35).expect("inside region 0");
        assert_eq!(idx, 0);
        assert_eq!(reg.day_max_monsters, 4);
        assert!(gen.region_at(0, 50, 35).is_none()); // half-open x_max
        assert_eq!(gen.pick_monster_type(0, false, 0), Some(2));
        assert_eq!(gen.pick_monster_type(0, false, 29), Some(2));
        assert_eq!(gen.pick_monster_type(0, false, 30), Some(5));
        assert_eq!(gen.pick_monster_type(0, true, 50), Some(9));
    }

    #[test]
    fn player_and_monster_shape_indices_match_game_exe() {
        assert_eq!(PLAYER_ANIM_SPEC.shape_index(Direction::North, 0), 0);
        assert_eq!(PLAYER_ANIM_SPEC.shape_index(Direction::East, 1), 15);
        assert_eq!(PLAYER_ANIM_SPEC.shape_index(Direction::South, 1), 29);
        assert_eq!(PLAYER_ANIM_SPEC.shape_index(Direction::West, 2), 44);
        assert_eq!(monster_anim_spec(0).shape_index(Direction::South, 2), 2);
        assert_eq!(monster_anim_spec(8).shape_index(Direction::South, 1), 9);
    }
}
