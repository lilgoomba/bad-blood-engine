//! Save-game and initial world-state decoder for `GAM.000..002` and `GAM.099`.
//!
//! Layout decoded directly from `GAME.EXE`'s 71-entry save table at `DS:0x6006`
//! (exact file size: 14,655 bytes).
//!
//! Fields whose purpose has not been verified in `GAME.EXE` are explicitly preserved
//! as raw/unknown bytes rather than guessed.

use std::fs;
use std::path::{Path, PathBuf};

use crate::gamedir::GameDir;
use crate::world::Direction;
use crate::{AssetError, Result};

/// Exact byte length of `GAM.000`, `GAM.001`, `GAM.002`, and `GAM.099`.
pub const GAM_FILE_SIZE: usize = 14_655;
/// Number of player save slots in MS-DOS Bad Blood (`GAM.000`, `GAM.001`, `GAM.002`).
pub const NUM_SAVE_SLOTS: u8 = 3;
/// Maximum save-name length accepted by `GAME.EXE` `0x0e80:0x1d48` (`push 0x0c`).
pub const MAX_SAVE_NAME_LEN: usize = 12;

/// Number of item-type definitions at `GAM+16..628` (`DS:0x97ac`, 36 x 17 B).
pub const NUM_ITEM_TYPES: usize = 36;
/// Number of world item instances at `GAM+628..2198` (`DS:0x7dfb`, 157 x 10 B).
pub const NUM_WORLD_ITEMS: usize = 157;
/// Number of item/gear template records at `GAM+2198..3329` (`DS:0x404e`, 29 x 39 B).
pub const NUM_ITEM_TEMPLATES: usize = 29;
/// Number of active entity slots at `GAM+3335..4823` (`DS:0x842d`, 16 x 93 B).
pub const NUM_ACTIVE_ENTITIES: usize = 16;
/// Number of scheduled NPC records at `GAM+6159..13021` (`DS:0x17c4`, 146 x 47 B).
pub const NUM_NPCS: usize = 146;
/// Number of trigger/portal zones at `GAM+13227..13483` (`DS:0x3402`, 16 x 16 B).
pub const NUM_TRIGGERS: usize = 16;

/// Default phase countdown ticks reloaded by `GAME.EXE` (`0x08edb: mov [0x9c67], 0xc00`).
pub const PHASE_TICKS_PER_CYCLE: u32 = 0x0c00;

/// Time-of-day phase stored at `DS:0x9a17` (`GAM+13047`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayPhase {
    Dawn = 0,
    Day = 1,
    Dusk = 2,
    Night = 3,
}

impl DayPhase {
    pub fn from_u16(v: u16) -> Self {
        match v & 3 {
            0 => DayPhase::Dawn,
            1 => DayPhase::Day,
            2 => DayPhase::Dusk,
            _ => DayPhase::Night,
        }
    }

    pub fn next(self) -> Self {
        match self {
            DayPhase::Dawn => DayPhase::Day,
            DayPhase::Day => DayPhase::Dusk,
            DayPhase::Dusk => DayPhase::Night,
            DayPhase::Night => DayPhase::Dawn,
        }
    }

    /// Returns true during Dusk and Night (`day_phase / 2 != 0`), which selects
    /// the night half of `GEN.000`'s monster spawn table in `GAME.EXE` (`0x0837b`).
    pub fn is_night_spawns(self) -> bool {
        matches!(self, DayPhase::Dusk | DayPhase::Night)
    }

    /// Maps `(self, map_layer)` to the `VDAY.C0x` sky/horizon backdrop index (`0..=3`)
    /// using `GAME.EXE`'s `DS:0x01aa` lookup table `[1, 0, 1, 2, 3]`.
    ///
    /// - Dawn -> `VDAY.C01` (twilight/sunrise)
    /// - Day -> `VDAY.C00` (golden desert sky)
    /// - Dusk -> `VDAY.C01` (magenta/orange sunset)
    /// - Night -> `VDAY.C02` (starry midnight blue)
    /// - Underground (`layer == 2`) -> `VDAY.C03` (pitch black)
    pub fn vday_file_index(self, map_layer: u8) -> usize {
        if map_layer == 2 {
            3
        } else {
            const TABLE: [usize; 4] = [1, 0, 1, 2];
            TABLE[self as usize]
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DayPhase::Dawn => "DAWN",
            DayPhase::Day => "DAY",
            DayPhase::Dusk => "DUSK",
            DayPhase::Night => "NIGHT",
        }
    }
}

/// One item-type definition from `GAM+16..628` (`DS:0x97ac`, 36 x 17 bytes).
/// Indexed by `WorldItem::item_type` (`0..35`), corresponding to `VOBJ.C00` shapes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTypeDef {
    /// Item category (`+0`, used in `GAME.EXE` `0x03c73`).
    pub category: u8,
    /// Unknown byte at `+1`.
    pub unknown_01: u8,
    /// Index into `item_templates` (`+2`, `0..28`, `GAME.EXE` `0x03c56`).
    pub template_idx: u8,
    /// Unverified bytes at `+3..5`.
    pub unknown_03: [u8; 2],
    /// Noun index into `GAME.EXE` `DS:0x59ed` (`+5..7`).
    pub noun_idx: u16,
    /// Maximum stack/carry quantity (`+7..9`).
    pub max_qty: u16,
    /// Quantity currently carried by the player (`+9..11`).
    pub carried_qty: u16,
    /// Unified `MSG.C00` examine description message ID (`+11..13`).
    pub examine_msg_id: u16,
    /// Unified `MSG.C00` use description message ID (`+13..15`).
    pub use_msg_id: u16,
    /// Remaining unverified word (`+15..17`).
    pub unknown_tail: [u8; 2],
}

/// One world/inventory item record from `GAM+628..2198` (`DS:0x7dfb`, 157 x 10 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldItem {
    /// `0xff` = lying on the ground in the world; `0xfe` = removed/consumed;
    /// other values = held by player or an NPC.
    pub owner: u8,
    /// Quantity, charges, or flags (`+1`).
    pub flags_or_qty: u8,
    /// Item type index (`0..35`), also used as the shape index in `VOBJ.C00`.
    pub item_type: u8,
    /// Building/hut ID (`-1` = outdoors).
    pub building_id: Option<usize>,
    /// Floor inside building (`0` = ground floor).
    pub floor: u8,
    /// Map layer (`0` = C00, `1` = C01, `2` = C02).
    pub layer: u8,
    /// World X coordinate in 8x8 cells.
    pub cell_x: i16,
    /// World Y coordinate in 8x8 cells.
    pub cell_y: i16,
}

impl WorldItem {
    /// Returns true if this item is currently placed on the ground in the world.
    #[inline]
    pub fn is_on_ground(&self) -> bool {
        self.owner == 0xff
    }
}

/// Raw 39-byte item/weapon/gear template from `GAM+2198..3329` (`DS:0x404e`, 29 x 39 B).
/// Individual combat/stat subfields are left unparsed until Phase 3 gameplay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTemplateRaw {
    pub raw: [u8; 39],
}

/// One active entity slot from `GAM+3335..4823` (`DS:0x842d`, 16 x 93 bytes).
/// Slot 0 is always the player character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveEntity {
    /// `0` = inactive, `1` = active, `3` = special/dead.
    pub active_state: u16,
    pub cell_x: i16,
    pub cell_y: i16,
    pub building_id: Option<usize>,
    pub floor: u8,
    /// Monster definition index (`+0x0e`; `29` for player, `0..26` for VMON, `<0` for VPEP).
    pub monster_type: i8,
    /// Sprite dispatch mode (`+0x0f`: `1`=VPEP, `3`=Player VPC, `4`=VMON NPC, `0/2`=Monster).
    pub sprite_mode: u8,
    /// NPC roster index (`+0x18`, `0..145`).
    pub npc_id: u8,
    /// Faction/attitude byte (`+0x19`).
    pub attitude: u8,
    /// Facing direction (`+0x34`).
    pub facing: Direction,
    /// Hit points (`+0x3e`).
    pub hp: i16,
    /// Map layer (`+0x57`).
    pub layer: u8,
    /// Full raw 93-byte slot for unverified fields.
    pub raw: [u8; 93],
}

/// One time-of-day schedule waypoint for an NPC (9 bytes inside the 47-byte NPC record).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NpcSchedule {
    pub cell_x: i16,
    pub cell_y: i16,
    pub layer: u8,
    pub floor: u8,
    pub building_id: Option<usize>,
    /// Wander radius in cells (`0` = stationary).
    pub wander_radius: u8,
    /// Nonzero = special pose/sleeping shape index in `VPEP.C0x` (e.g. 44, 45, 52 at night).
    pub pose_shape: u8,
}

/// One scheduled NPC record from `GAM+6159..13021` (`DS:0x17c4`, 146 x 47 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NpcRecord {
    /// Four schedule slots indexed by `DayPhase` (`0`=Dawn, `1`=Day, `2`=Dusk, `3`=Night).
    pub schedule: [NpcSchedule; 4],
    /// Faction / attitude (`+0x24`).
    pub faction: u8,
    /// Respawn timer (`+0x25`): `0` or `-1` means alive/present; `> 0` means absent for N phases.
    pub respawn_timer: i8,
    /// NPC roster ID (`+0x26`).
    pub npc_id: u8,
    /// Starting shape index in `VPEP.C0x` (`+0x27`, used when `monster_type < 0`).
    pub vpep_start_shape: u8,
    /// Number of animation frames in `VPEP.C0x` (`+0x28`, typically 1 or 3).
    pub vpep_frame_count: u8,
    /// Unverified metadata byte (`+0x29`).
    pub unknown_29: u8,
    /// Default facing direction (`+0x2a`).
    pub default_facing: Direction,
    /// If `>= 0`, this NPC uses `VMON.C{monster_type:02d}` instead of `VPEP.C0x` (`+0x2b`).
    pub monster_type: i8,
    /// Remaining unverified metadata bytes (`+0x2c..0x2f`).
    pub unknown_tail: [u8; 3],
}

impl NpcRecord {
    /// Returns true if this NPC is currently alive/eligible to spawn (`GAME.EXE` `0x07e71`).
    #[inline]
    pub fn is_present(&self) -> bool {
        self.respawn_timer == 0 || self.respawn_timer == -1
    }

    #[inline]
    pub fn schedule_for(&self, phase: DayPhase) -> NpcSchedule {
        self.schedule[phase as usize]
    }
}

/// One trigger/portal zone record from `GAM+13227..13483` (`DS:0x3402`, 16 x 16 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerZone {
    pub raw: [u8; 16],
}

/// Decoded `GAM.000..002` or `GAM.099` world state.
#[derive(Clone, Debug)]
pub struct GameState {
    pub save_name: String,
    pub known_topics: Vec<u16>,
    pub item_types: Vec<ItemTypeDef>,
    pub world_items: Vec<WorldItem>,
    pub item_templates: Vec<ItemTemplateRaw>,
    pub char_idx: usize,
    pub active_entities: Vec<ActiveEntity>,
    pub map_layer: u8,
    pub on_boat: bool,
    pub npcs: Vec<NpcRecord>,
    pub day_phase: DayPhase,
    /// Remaining ticks in the current day/night phase (`GAM+13049..13053`, `DS:0x9c67`).
    pub phase_ticks_left: u32,
    pub phase_clock_raw: u16,
    /// Wimp Mode flag (`GAM+13223..13225`, `DS:0x5d3b`).
    pub wimp_mode: bool,
    pub triggers: Vec<TriggerZone>,
    /// Unverified story flags and dynamic map-patch bytes from `GAM+4823..6159`
    /// and `GAM+13483..14655` preserved verbatim until Phase 3.
    pub unknown_mid_state: Vec<u8>,
    pub unknown_patch_records: Vec<u8>,
    /// Exact 14,655-byte raw `GAM` buffer used as the base for lossless serialization.
    pub raw: Vec<u8>,
}

impl GameState {
    /// Loads `GAM.{slot:03}` (e.g. `0`, `1`, `2`, or `99`) from the user's game directory.
    pub fn load(dir: &GameDir, slot: u8) -> Result<Self> {
        let name = format!("GAM.{slot:03}");
        let raw = dir.read_file(&name)?;
        Self::parse(&raw)
    }

    /// Loads the new-game template `GAM.099`.
    pub fn load_initial(dir: &GameDir) -> Result<Self> {
        Self::load(dir, 99)
    }

    /// Parses a 14,655-byte `GAM.xxx` save buffer.
    pub fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() != GAM_FILE_SIZE {
            return Err(AssetError::InvalidFormat(format!("GAM file size {} does not match expected {}", raw.len(), GAM_FILE_SIZE)));
        }

        // [0] GAM+0..16: save slot name (null-terminated ASCII)
        let name_end = raw[0..16].iter().position(|&b| b == 0).unwrap_or(16);
        let save_name = String::from_utf8_lossy(&raw[0..name_end]).to_string();

        // [1] GAM+16..628: 36 x 17-byte item type definitions (DS:0x97ac)
        let mut item_types = Vec::with_capacity(NUM_ITEM_TYPES);
        for i in 0..NUM_ITEM_TYPES {
            let off = 16 + i * 17;
            item_types.push(ItemTypeDef {
                category: raw[off],
                unknown_01: raw[off + 1],
                template_idx: raw[off + 2],
                unknown_03: [raw[off + 3], raw[off + 4]],
                noun_idx: read_u16(raw, off + 5),
                max_qty: read_u16(raw, off + 7),
                carried_qty: read_u16(raw, off + 9),
                examine_msg_id: read_u16(raw, off + 11),
                use_msg_id: read_u16(raw, off + 13),
                unknown_tail: [raw[off + 15], raw[off + 16]],
            });
        }

        // [2] GAM+628..2198: 157 x 10-byte world item table (DS:0x7dfb)
        let mut world_items = Vec::with_capacity(NUM_WORLD_ITEMS);
        for i in 0..NUM_WORLD_ITEMS {
            let off = 628 + i * 10;
            let bld_raw = raw[off + 3] as i8;
            world_items.push(WorldItem {
                owner: raw[off],
                flags_or_qty: raw[off + 1],
                item_type: raw[off + 2],
                building_id: if bld_raw >= 0 { Some(bld_raw as usize) } else { None },
                floor: raw[off + 4],
                layer: raw[off + 5],
                cell_x: read_i16(raw, off + 6),
                cell_y: read_i16(raw, off + 8),
            });
        }

        // [3] GAM+2198..3329: 29 x 39-byte item/gear templates (DS:0x404e)
        let mut item_templates = Vec::with_capacity(NUM_ITEM_TEMPLATES);
        for i in 0..NUM_ITEM_TEMPLATES {
            let off = 2198 + i * 39;
            let mut buf = [0u8; 39];
            buf.copy_from_slice(&raw[off..off + 39]);
            item_templates.push(ItemTemplateRaw { raw: buf });
        }

        // [6] GAM+3333..3335: playable character index (0=Vartak, 1=Jak, 2=Dekker)
        let char_idx = (read_u16(raw, 3333) as usize).min(2);

        // [7] GAM+3335..4823: 16 x 93-byte active entity slots (DS:0x842d)
        let mut active_entities = Vec::with_capacity(NUM_ACTIVE_ENTITIES);
        for i in 0..NUM_ACTIVE_ENTITIES {
            let off = 3335 + i * 93;
            let mut slot = [0u8; 93];
            slot.copy_from_slice(&raw[off..off + 93]);
            let bld_raw = read_i16(&slot, 10);
            active_entities.push(ActiveEntity {
                active_state: read_u16(&slot, 0),
                cell_x: read_i16(&slot, 6),
                cell_y: read_i16(&slot, 8),
                building_id: if bld_raw >= 0 { Some(bld_raw as usize) } else { None },
                floor: read_u16(&slot, 12) as u8,
                monster_type: slot[0x0e] as i8,
                sprite_mode: slot[0x0f],
                npc_id: slot[0x18],
                attitude: slot[0x19],
                facing: dir_from_u16(read_u16(&slot, 0x34)),
                hp: read_i16(&slot, 0x3e),
                layer: slot[0x57],
                raw: slot,
            });
        }

        // [13] GAM+5857..5859: map layer (0..=2)
        let map_layer = (read_u16(raw, 5857) as u8).min(2);
        // [16] GAM+5863..5865: watercraft flag
        let on_boat = read_u16(raw, 5863) != 0;

        // [19] GAM+6159..13021: 146 x 47-byte NPC roster (DS:0x17c4)
        let mut npcs = Vec::with_capacity(NUM_NPCS);
        for i in 0..NUM_NPCS {
            let off = 6159 + i * 47;
            let mut sched = [NpcSchedule { cell_x: 0, cell_y: 0, layer: 0, floor: 0, building_id: None, wander_radius: 0, pose_shape: 0 }; 4];
            for (p, s) in sched.iter_mut().enumerate() {
                let so = off + p * 9;
                let bld_raw = raw[so + 6] as i8;
                *s = NpcSchedule {
                    cell_x: read_i16(raw, so),
                    cell_y: read_i16(raw, so + 2),
                    layer: raw[so + 4],
                    floor: raw[so + 5],
                    building_id: if bld_raw >= 0 { Some(bld_raw as usize) } else { None },
                    wander_radius: raw[so + 7],
                    pose_shape: raw[so + 8],
                };
            }
            let meta = &raw[off + 36..off + 47];
            npcs.push(NpcRecord {
                schedule: sched,
                faction: meta[0],
                respawn_timer: meta[1] as i8,
                npc_id: meta[2],
                vpep_start_shape: meta[3],
                vpep_frame_count: meta[4].max(1),
                unknown_29: meta[5],
                default_facing: dir_from_u16(meta[6] as u16),
                monster_type: meta[7] as i8,
                unknown_tail: [meta[8], meta[9], meta[10]],
            });
        }

        // [23] GAM+13047..13049: day/night phase (0..3)
        let day_phase = DayPhase::from_u16(read_u16(raw, 13047));
        // [24] GAM+13049..13053: phase countdown ticks (DS:0x9c67)
        let phase_ticks_raw = u32::from_le_bytes([raw[13049], raw[13050], raw[13051], raw[13052]]);
        let phase_ticks_left = if phase_ticks_raw == 0 { PHASE_TICKS_PER_CYCLE } else { phase_ticks_raw };
        // [25] GAM+13053..13055: clock/timer base (DS:0x4b7b)
        let phase_clock_raw = read_u16(raw, 13053);
        // [33] GAM+13223..13225: Wimp Mode flag (DS:0x5d3b)
        let wimp_mode = read_u16(raw, 13223) != 0;

        // [35] GAM+13227..13483: 16 x 16-byte trigger/portal zones (DS:0x3402)
        let mut triggers = Vec::with_capacity(NUM_TRIGGERS);
        for i in 0..NUM_TRIGGERS {
            let off = 13227 + i * 16;
            let mut buf = [0u8; 16];
            buf.copy_from_slice(&raw[off..off + 16]);
            triggers.push(TriggerZone { raw: buf });
        }

        let mut known_topics = Vec::new();
        let mut toff = 5345;
        while toff + 2 <= 5445 {
            let v = read_u16(raw, toff);
            if v == 0xffff || v == 0 {
                break;
            }
            known_topics.push(v & 0x7fff);
            toff += 2;
        }

        Ok(Self {
            save_name,
            known_topics,
            item_types,
            world_items,
            item_templates,
            char_idx,
            active_entities,
            map_layer,
            on_boat,
            npcs,
            day_phase,
            phase_ticks_left,
            phase_clock_raw,
            wimp_mode,
            triggers,
            unknown_mid_state: raw[4823..6159].to_vec(),
            unknown_patch_records: raw[13483..14655].to_vec(),
            raw: raw.to_vec(),
        })
    }

    /// Convenience accessor for the player's active entity slot (slot 0).
    pub fn player(&self) -> &ActiveEntity {
        &self.active_entities[0]
    }

    /// Serializes this `GameState` back into an exact 14,655-byte MS-DOS `GAM.00x` buffer.
    ///
    /// Starts from `self.raw` (when present) so every unverified field is preserved verbatim,
    /// then patches all decoded fields at their exact `GAME.EXE` `DS:0x6006` save-table offsets.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = if self.raw.len() == GAM_FILE_SIZE { self.raw.clone() } else { vec![0u8; GAM_FILE_SIZE] };

        // [0] GAM+0..16: save slot name (null-terminated ASCII, max 15 chars + NUL)
        out[0..16].fill(0);
        let name_bytes = self.save_name.as_bytes();
        let nlen = name_bytes.len().min(15);
        out[0..nlen].copy_from_slice(&name_bytes[..nlen]);

        // [1] GAM+16..628: 36 x 17-byte item type definitions (DS:0x97ac)
        for (i, it) in self.item_types.iter().take(NUM_ITEM_TYPES).enumerate() {
            let off = 16 + i * 17;
            out[off] = it.category;
            out[off + 1] = it.unknown_01;
            out[off + 2] = it.template_idx;
            out[off + 3..off + 5].copy_from_slice(&it.unknown_03);
            write_u16(&mut out, off + 5, it.noun_idx);
            write_u16(&mut out, off + 7, it.max_qty);
            write_u16(&mut out, off + 9, it.carried_qty);
            write_u16(&mut out, off + 11, it.examine_msg_id);
            write_u16(&mut out, off + 13, it.use_msg_id);
            out[off + 15..off + 17].copy_from_slice(&it.unknown_tail);
        }

        // [2] GAM+628..2198: 157 x 10-byte world item instances (DS:0x7dfb)
        for (i, wi) in self.world_items.iter().take(NUM_WORLD_ITEMS).enumerate() {
            let off = 628 + i * 10;
            out[off] = wi.owner;
            out[off + 1] = wi.flags_or_qty;
            out[off + 2] = wi.item_type;
            out[off + 3] = wi.building_id.map_or(-1i8, |b| b as i8) as u8;
            out[off + 4] = wi.floor;
            out[off + 5] = wi.layer;
            write_i16(&mut out, off + 6, wi.cell_x);
            write_i16(&mut out, off + 8, wi.cell_y);
        }

        // [3] GAM+2198..3329: 29 x 39-byte item/weapon templates (DS:0x404e)
        for (i, tmpl) in self.item_templates.iter().take(NUM_ITEM_TEMPLATES).enumerate() {
            let off = 2198 + i * 39;
            out[off..off + 39].copy_from_slice(&tmpl.raw);
        }

        // [6] GAM+3333..3335 & [28] GAM+13213..13215: active character index (DS:0x777c, DS:0xaace)
        let char_u16 = (self.char_idx.min(2)) as u16;
        write_u16(&mut out, 3333, char_u16);
        write_u16(&mut out, 13213, char_u16);

        // [7] GAM+3335..4823: 16 x 93-byte active entity slots (DS:0x842d)
        for (i, ent) in self.active_entities.iter().take(NUM_ACTIVE_ENTITIES).enumerate() {
            let off = 3335 + i * 93;
            let mut slot = ent.raw;
            write_u16(&mut slot, 0, ent.active_state);
            write_i16(&mut slot, 6, ent.cell_x);
            write_i16(&mut slot, 8, ent.cell_y);
            write_i16(&mut slot, 10, ent.building_id.map_or(-1i16, |b| b as i16));
            write_u16(&mut slot, 12, ent.floor as u16);
            slot[0x0e] = ent.monster_type as u8;
            slot[0x0f] = ent.sprite_mode;
            slot[0x18] = ent.npc_id;
            slot[0x19] = ent.attitude;
            write_u16(&mut slot, 0x34, dir_to_u16(ent.facing));
            write_i16(&mut slot, 0x3e, ent.hp);
            slot[0x57] = ent.layer;
            out[off..off + 93].copy_from_slice(&slot);
        }

        // [11] GAM+5343..5345: known_topics count (DS:0x5d43)
        // [12] GAM+5345..5857: known_topics list (DS:0x5d45, up to 50 u16 entries + 0xffff)
        let topic_count = self.known_topics.len().min(50);
        write_u16(&mut out, 5343, topic_count as u16);
        out[5345..5447].fill(0);
        for (i, &t) in self.known_topics.iter().take(topic_count).enumerate() {
            write_u16(&mut out, 5345 + i * 2, t & 0x7fff);
        }
        write_u16(&mut out, 5345 + topic_count * 2, 0xffff);

        // [13] GAM+5857..5859 & [17] GAM+5865..5867: map layer (DS:0x79a3)
        let layer_u16 = self.map_layer.min(2) as u16;
        write_u16(&mut out, 5857, layer_u16);
        write_u16(&mut out, 5865, layer_u16);

        // [16] GAM+5863..5865: watercraft flag (DS:0x77ce)
        write_u16(&mut out, 5863, if self.on_boat { 1 } else { 0 });

        // [19] GAM+6159..13021: 146 x 47-byte NPC roster (DS:0x17c4)
        for (i, npc) in self.npcs.iter().take(NUM_NPCS).enumerate() {
            let off = 6159 + i * 47;
            for (p, s) in npc.schedule.iter().enumerate() {
                let so = off + p * 9;
                write_i16(&mut out, so, s.cell_x);
                write_i16(&mut out, so + 2, s.cell_y);
                out[so + 4] = s.layer;
                out[so + 5] = s.floor;
                out[so + 6] = s.building_id.map_or(-1i8, |b| b as i8) as u8;
                out[so + 7] = s.wander_radius;
                out[so + 8] = s.pose_shape;
            }
            let mo = off + 36;
            out[mo] = npc.faction;
            out[mo + 1] = npc.respawn_timer as u8;
            out[mo + 2] = npc.npc_id;
            out[mo + 3] = npc.vpep_start_shape;
            out[mo + 4] = npc.vpep_frame_count;
            out[mo + 5] = npc.unknown_29;
            out[mo + 6] = dir_to_u16(npc.default_facing) as u8;
            out[mo + 7] = npc.monster_type as u8;
            out[mo + 8..mo + 11].copy_from_slice(&npc.unknown_tail);
        }

        // [23] GAM+13047..13049: day/night phase (DS:0x9a17)
        write_u16(&mut out, 13047, self.day_phase as u16);
        // [24] GAM+13049..13053: phase countdown ticks (DS:0x9c67)
        out[13049..13053].copy_from_slice(&self.phase_ticks_left.to_le_bytes());
        // [25] GAM+13053..13055: clock/timer base (DS:0x4b7b)
        write_u16(&mut out, 13053, self.phase_clock_raw);
        // [33] GAM+13223..13225: Wimp Mode flag (DS:0x5d3b)
        write_u16(&mut out, 13223, if self.wimp_mode { 1 } else { 0 });

        // [35] GAM+13227..13483: 16 x 16-byte trigger/portal zones (DS:0x3402)
        for (i, trig) in self.triggers.iter().take(NUM_TRIGGERS).enumerate() {
            let off = 13227 + i * 16;
            out[off..off + 16].copy_from_slice(&trig.raw);
        }

        out
    }
}

/// Summary metadata for one save slot (`GAM.000`..`GAM.002`), used by slot pickers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveSlotSummary {
    pub slot: u8,
    pub save_name: String,
    pub char_idx: usize,
    pub day_phase: DayPhase,
    pub map_layer: u8,
    pub hp: i16,
    pub from_user_dir: bool,
}

/// Writable user save directory with read-only fallback to original DOS `GAM.00x`
/// files in the user's game directory.
#[derive(Clone, Debug)]
pub struct SaveStore {
    dir: PathBuf,
}

impl SaveStore {
    /// Creates a `SaveStore` backed by an explicit directory (e.g. `--save-dir`).
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Default writable user save directory:
    /// `$XDG_DATA_HOME/bad-blood-engine/saves` or `~/.local/share/bad-blood-engine/saves`.
    pub fn default_dir() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            let trimmed = xdg.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("bad-blood-engine").join("saves");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join(".local").join("share").join("bad-blood-engine").join("saves");
            }
        }
        PathBuf::from("saves")
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn slot_path(&self, slot: u8) -> PathBuf {
        self.dir.join(format!("GAM.{slot:03}"))
    }

    /// Reads raw `GAM.{slot:03}` bytes, checking the writable user save directory first
    /// and falling back to original DOS `GAM.{slot:03}` in `game_dir`.
    pub fn read_slot(&self, game_dir: &GameDir, slot: u8) -> Result<(Vec<u8>, bool)> {
        let user_path = self.slot_path(slot);
        if user_path.is_file() {
            let bytes = fs::read(&user_path)?;
            if bytes.len() == GAM_FILE_SIZE {
                return Ok((bytes, true));
            }
        }
        let name = format!("GAM.{slot:03}");
        let bytes = game_dir.read_file(&name)?;
        Ok((bytes, false))
    }

    /// Writes a 14,655-byte `GAM.{slot:03}` save file into the writable user save directory.
    /// Never modifies `game_dir`.
    pub fn write_slot(&self, slot: u8, bytes: &[u8]) -> Result<PathBuf> {
        if bytes.len() != GAM_FILE_SIZE {
            return Err(AssetError::InvalidFormat(format!("GAM save size {} does not match expected {}", bytes.len(), GAM_FILE_SIZE)));
        }
        fs::create_dir_all(&self.dir)?;
        let path = self.slot_path(slot);
        fs::write(&path, bytes)?;
        Ok(path)
    }

    /// Returns metadata for slot `0..3` if a valid `GAM.00x` exists in the user save
    /// directory or the game directory.
    pub fn slot_summary(&self, game_dir: &GameDir, slot: u8) -> Option<SaveSlotSummary> {
        let (bytes, from_user_dir) = self.read_slot(game_dir, slot).ok()?;
        let gs = GameState::parse(&bytes).ok()?;
        Some(SaveSlotSummary { slot, save_name: gs.save_name.clone(), char_idx: gs.char_idx, day_phase: gs.day_phase, map_layer: gs.map_layer, hp: gs.player().hp, from_user_dir })
    }

    /// Returns true if any save slot (`0..NUM_SAVE_SLOTS`) exists.
    pub fn any_save_exists(&self, game_dir: &GameDir) -> bool {
        (0..NUM_SAVE_SLOTS).any(|s| self.slot_summary(game_dir, s).is_some())
    }
}

#[inline]
fn read_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn read_i16(buf: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn write_u16(buf: &mut [u8], off: usize, v: u16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn write_i16(buf: &mut [u8], off: usize, v: i16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn dir_to_u16(d: Direction) -> u16 {
    match d {
        Direction::North => 0,
        Direction::East => 1,
        Direction::South => 2,
        Direction::West => 3,
    }
}

#[inline]
fn dir_from_u16(v: u16) -> Direction {
    match v & 3 {
        0 => Direction::North,
        1 => Direction::East,
        2 => Direction::South,
        _ => Direction::West,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_phase_cycles_and_maps_vday_indices() {
        assert_eq!(DayPhase::Dawn.vday_file_index(0), 1);
        assert_eq!(DayPhase::Day.vday_file_index(0), 0);
        assert_eq!(DayPhase::Dusk.vday_file_index(0), 1);
        assert_eq!(DayPhase::Night.vday_file_index(0), 2);
        // Underground always uses VDAY.C03
        assert_eq!(DayPhase::Day.vday_file_index(2), 3);
        assert_eq!(DayPhase::Night.vday_file_index(2), 3);

        assert_eq!(DayPhase::Night.next(), DayPhase::Dawn);
        assert!(!DayPhase::Dawn.is_night_spawns());
        assert!(!DayPhase::Day.is_night_spawns());
        assert!(DayPhase::Dusk.is_night_spawns());
        assert!(DayPhase::Night.is_night_spawns());
    }

    #[test]
    fn parses_synthetic_gam_file() {
        let mut buf = vec![0u8; GAM_FILE_SIZE];
        buf[0..5].copy_from_slice(b"Start");
        // Put one ground item at index 4: type 11, bld 2, floor 0, layer 0, cell (777, 409)
        let ioff = 628 + 4 * 10;
        buf[ioff] = 0xff;
        buf[ioff + 1] = 1;
        buf[ioff + 2] = 11;
        buf[ioff + 3] = 2;
        buf[ioff + 4] = 0;
        buf[ioff + 5] = 0;
        buf[ioff + 6..ioff + 8].copy_from_slice(&777i16.to_le_bytes());
        buf[ioff + 8..ioff + 10].copy_from_slice(&409i16.to_le_bytes());
        // Player slot 0 at cell (777, 390), bld 4, hp 25
        buf[3335..3337].copy_from_slice(&1u16.to_le_bytes());
        buf[3335 + 6..3335 + 8].copy_from_slice(&777i16.to_le_bytes());
        buf[3335 + 8..3335 + 10].copy_from_slice(&390i16.to_le_bytes());
        buf[3335 + 10..3335 + 12].copy_from_slice(&4i16.to_le_bytes());
        buf[3335 + 0x3e..3335 + 0x40].copy_from_slice(&25i16.to_le_bytes());
        // Day phase = Night (3)
        buf[13047..13049].copy_from_slice(&3u16.to_le_bytes());

        let gs = GameState::parse(&buf).expect("valid GAM");
        assert_eq!(gs.save_name, "Start");
        assert_eq!(gs.player().cell_x, 777);
        assert_eq!(gs.player().cell_y, 390);
        assert_eq!(gs.player().building_id, Some(4));
        assert_eq!(gs.player().hp, 25);
        assert_eq!(gs.day_phase, DayPhase::Night);
        assert!(gs.world_items[4].is_on_ground());
        assert_eq!(gs.world_items[4].item_type, 11);
        assert_eq!(gs.world_items[4].building_id, Some(2));
        assert_eq!((gs.world_items[4].cell_x, gs.world_items[4].cell_y), (777, 409));
    }

    #[test]
    fn rejects_wrong_size_gam() {
        assert!(GameState::parse(&[0u8; 100]).is_err());
    }

    #[test]
    fn round_trip_serialization_preserves_fields_and_unknown_bytes() {
        let mut buf = vec![0u8; GAM_FILE_SIZE];
        buf[5000] = 0xab; // unverified mid-state byte
        buf[14000] = 0xcd; // unverified patch byte
        let mut gs = GameState::parse(&buf).expect("valid GAM");
        gs.save_name = "ZeroTown".into();
        gs.char_idx = 1;
        gs.map_layer = 2;
        gs.on_boat = true;
        gs.day_phase = DayPhase::Dusk;
        gs.phase_ticks_left = 1234;
        gs.wimp_mode = true;
        gs.known_topics = vec![0x77, 0x12, 0x34];
        gs.active_entities[0].active_state = 1;
        gs.active_entities[0].cell_x = 512;
        gs.active_entities[0].cell_y = 256;
        gs.active_entities[0].building_id = Some(46);
        gs.active_entities[0].floor = 1;
        gs.active_entities[0].facing = Direction::West;
        gs.active_entities[0].hp = 19;
        gs.active_entities[0].layer = 2;
        gs.active_entities[0].raw[0x59] = 5;
        gs.item_types[3].carried_qty = 4;
        gs.world_items[10] = WorldItem { owner: 0xff, flags_or_qty: 2, item_type: 22, building_id: None, floor: 0, layer: 1, cell_x: 333, cell_y: 444 };
        gs.npcs[88].respawn_timer = -2; // 0xfe dead

        let out = gs.to_bytes();
        assert_eq!(out.len(), GAM_FILE_SIZE);
        assert_eq!(out[5000], 0xab);
        assert_eq!(out[14000], 0xcd);

        let gs2 = GameState::parse(&out).expect("re-parse");
        assert_eq!(gs2.save_name, "ZeroTown");
        assert_eq!(gs2.char_idx, 1);
        assert_eq!(gs2.map_layer, 2);
        assert!(gs2.on_boat);
        assert_eq!(gs2.day_phase, DayPhase::Dusk);
        assert_eq!(gs2.phase_ticks_left, 1234);
        assert!(gs2.wimp_mode);
        assert_eq!(gs2.known_topics, vec![0x77, 0x12, 0x34]);
        assert_eq!((gs2.player().cell_x, gs2.player().cell_y), (512, 256));
        assert_eq!(gs2.player().building_id, Some(46));
        assert_eq!(gs2.player().floor, 1);
        assert_eq!(gs2.player().facing, Direction::West);
        assert_eq!(gs2.player().hp, 19);
        assert_eq!(gs2.player().raw[0x59], 5);
        assert_eq!(gs2.item_types[3].carried_qty, 4);
        assert_eq!(gs2.world_items[10], gs.world_items[10]);
        assert_eq!(gs2.npcs[88].respawn_timer, -2);
        assert!(!gs2.npcs[88].is_present());
    }
}
