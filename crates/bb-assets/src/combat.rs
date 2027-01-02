//! Combat tables, weapon templates, damage math, and NPC/monster death rules
//! decoded directly from `GAME.EXE` and `GAM.099` at runtime.
//!
//! No original game text or asset bytes are hardcoded; tables are read from
//! the user's own `GAME.EXE` (`DGROUP_OFF = 0x15770`) and `GAM.xxx`.

use crate::gam::{ItemTemplateRaw, ItemTypeDef, NpcRecord, WorldItem};
use crate::gamedir::GameDir;
use crate::world::{Direction, StoryState};
use crate::{AssetError, Result};

const DGROUP_OFF: usize = 0x15770;
const DEATH_PROMPT_DS: usize = 0x01d5;
const EMPTY_SLOT_LABEL_DS: usize = 0x07e2;
const SAVE_NAME_PROMPT_DS: usize = 0x33f5;
const WARRIOR_MONSTERS_DS: usize = 0x07f4;
const WIMP_MONSTERS_DS: usize = 0x0bb4;
const CORPSE_TABLE_DS: usize = 0x113e;
const CORPSE_DELAYS_DS: usize = 0x114c;
const DROP_CHANCE_DS: usize = 0x115e;
const DROP_NOUNS_DS: usize = 0x1179;
const FALLBACK_WEIGHTS_DS: usize = 0x129b;
const FALLBACK_NOUNS_DS: usize = 0x129f;
const FACTIONS_DS: usize = 0x5f45;

/// Number of monster/player entries in `DS:0x07f4` / `DS:0x0bb4` (0..26 monsters, 27..28 extra, 29..31 players).
pub const NUM_MONSTER_STATS: usize = 32;
/// First player character entry in the monster stats table (29=Dekker, 30=Varigg, 31=Jakka).
pub const PLAYER_STATS_BASE: usize = 29;
/// Number of wilderness monster drop entries (`DS:0x115e`).
pub const NUM_DROP_MONSTERS: usize = 27;
/// Number of corpse animation entries at `GAME.EXE` `DS:0x113e` (7 pairs of `(start_frame, count)`).
pub const NUM_CORPSE_TYPES: usize = 7;
/// Number of corpse tick-delay entries at `GAME.EXE` `DS:0x114c`.
pub const NUM_CORPSE_DELAYS: usize = 6;

/// `VEXP.C00` shape index for a blood/hit impact (`GAME.EXE` `0x0dfac`).
pub const VEXP_HIT_SHAPE: usize = 0x14;
/// `VEXP.C00` frame count for a hit impact.
pub const VEXP_HIT_FRAMES: u8 = 2;
/// `VEXP.C00` shape index for a deflected/wall-spark impact (`GAME.EXE` `0x0df26`).
pub const VEXP_DEFLECT_SHAPE: usize = 0x16;
/// `VEXP.C00` frame count for a deflected/wall impact.
pub const VEXP_DEFLECT_FRAMES: u8 = 2;
/// `VEXP.C00` shape index for a bazooka/grenade explosion (`GAME.EXE` `0x0dff9`).
pub const VEXP_EXPLOSION_SHAPE: usize = 0x18;
/// `VEXP.C00` frame count for an explosion.
pub const VEXP_EXPLOSION_FRAMES: u8 = 6;

/// Decoded 39-byte weapon/attack template from `GAM+2198` (`DS:0x404e`, 29 entries).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponTemplate {
    /// `MSG.C00` message ID shown when out of ammo (`+0x02`, `-1` = none).
    pub out_of_ammo_msg_id: i16,
    /// Minimum / base damage (`+0x08`).
    pub damage_min: u8,
    /// Random damage variance `0..=damage_var` (`+0x09`).
    pub damage_var: u8,
    /// Range in 8x8 cells (`+0x0a`).
    pub range_cells: u8,
    /// Projectile speed in pixels per tick (`+0x0b`).
    pub speed_px: u8,
    /// True if firing consumes `loaded_ammo` (`+0x0e != 0`).
    pub uses_ammo: bool,
    /// Splash damage flag (`+0x0d`; `1` for bazooka template 7 and grenade template 8).
    pub splash_type: u8,
    /// Splash damage radius in world pixels (`+0x0c`; `30` px for bazooka 7, `38` px for grenade 8).
    pub splash_radius: u8,
    /// Base shape index in `VMIS.C00` (`+0x13`; `< 0` means invisible melee hitbox).
    pub vmis_base: i8,
    /// Shapes per facing direction in `VMIS.C00` (`+0x14`).
    pub vmis_stride: u8,
    /// Clip size / ammo added per pickup (`+0x15`).
    pub clip_size: u16,
    /// Loaded rounds remaining in weapon (`+0x17`).
    pub loaded_ammo: u16,
    /// Reserve ammo carried (`+0x1b`).
    pub reserve_ammo: u16,
    /// Directional muzzle/attack pixel offsets `(dx, dy)` for N, E, S, W (`+0x1d..+0x25`).
    pub muzzle_offsets: [(i8, i8); 4],
    /// Fire SFX ID (`+0x25`, `-1` = none).
    pub sfx_id: i16,
}

impl WeaponTemplate {
    pub fn from_raw(raw: &ItemTemplateRaw) -> Self {
        let b = &raw.raw;
        let out_of_ammo_msg_id = i16::from_le_bytes([b[2], b[3]]);
        let clip_size = u16::from_le_bytes([b[0x15], b[0x16]]);
        let loaded_ammo = u16::from_le_bytes([b[0x17], b[0x18]]);
        let reserve_ammo = u16::from_le_bytes([b[0x1b], b[0x1c]]);
        let muzzle_offsets = [(b[0x1d] as i8, b[0x1e] as i8), (b[0x1f] as i8, b[0x20] as i8), (b[0x21] as i8, b[0x22] as i8), (b[0x23] as i8, b[0x24] as i8)];
        let sfx_id = i16::from_le_bytes([b[0x25], b[0x26]]);
        Self {
            out_of_ammo_msg_id,
            damage_min: b[0x08],
            damage_var: b[0x09],
            range_cells: b[0x0a],
            speed_px: b[0x0b],
            uses_ammo: b[0x0e] != 0,
            splash_type: b[0x0d],
            splash_radius: b[0x0c],
            vmis_base: b[0x13] as i8,
            vmis_stride: b[0x14],
            clip_size,
            loaded_ammo,
            reserve_ammo,
            muzzle_offsets,
            sfx_id,
        }
    }

    /// Writes live ammo counters (`loaded_ammo` at `+0x17`, `reserve_ammo` at `+0x1b`)
    /// back into the raw 39-byte `GAM` template record, preserving all other bytes.
    pub fn write_into_raw(&self, raw: &mut ItemTemplateRaw) {
        raw.raw[0x17..0x19].copy_from_slice(&self.loaded_ammo.to_le_bytes());
        raw.raw[0x1b..0x1d].copy_from_slice(&self.reserve_ammo.to_le_bytes());
    }

    #[inline]
    pub fn is_melee(&self) -> bool {
        self.vmis_base < 0
    }

    /// Returns the `VMIS.C00` shape index for a projectile moving in `dir`, or `None` for melee.
    #[inline]
    pub fn vmis_shape(&self, dir: Direction) -> Option<usize> {
        if self.vmis_base < 0 {
            None
        } else {
            let idx = self.vmis_base as i32 + (dir as i32) * (self.vmis_stride as i32);
            (idx >= 0).then_some(idx as usize)
        }
    }

    /// Rolls raw weapon damage using `GAME.EXE` `0x0e28f`: `damage_min + (rng % (damage_var + 1))`.
    #[inline]
    pub fn roll_damage(&self, rng: u32) -> i32 {
        let span = self.damage_var as u32 + 1;
        self.damage_min as i32 + (rng % span) as i32
    }

    /// Returns true if this weapon can fire right now (unlimited ammo or loaded/reserve > 0).
    #[inline]
    pub fn can_fire(&self) -> bool {
        !self.uses_ammo || self.loaded_ammo > 0 || self.reserve_ammo > 0
    }

    /// Consumes one round if `uses_ammo` is set, auto-reloading from `reserve_ammo` if needed.
    /// Returns `false` if completely out of ammo.
    pub fn consume_ammo(&mut self) -> bool {
        if !self.uses_ammo {
            return true;
        }
        if self.loaded_ammo == 0 && self.reserve_ammo > 0 {
            let take = self.clip_size.max(1).min(self.reserve_ammo);
            self.loaded_ammo = take;
            self.reserve_ammo -= take;
        }
        if self.loaded_ammo == 0 {
            return false;
        }
        self.loaded_ammo -= 1;
        true
    }

    /// Applies `GAME.EXE` `0x03c70..0x03cf1` pickup ammo rules when picking up a weapon (`cat == 0`)
    /// or ammo item (`cat == 1`) whose `template_idx` matches `tmpl_idx`.
    pub fn apply_pickup(&mut self, category: u8, tmpl_idx: usize, rng: u32) {
        match category {
            0 => {
                // Weapon pickup: loads initial clip (grenade/tmpl 8 adds +2 reserve; laser/tmpl 11 adds 5..10)
                if tmpl_idx == 8 {
                    self.reserve_ammo = self.reserve_ammo.saturating_add(2);
                } else if tmpl_idx == 11 {
                    let add = 5 + (rng % 6) as u16;
                    self.loaded_ammo = self.loaded_ammo.saturating_add(add);
                } else if self.uses_ammo {
                    self.loaded_ammo = self.loaded_ammo.max(self.clip_size);
                }
            }
            1 => {
                // Ammo pickup: adds to reserve (laser/tmpl 11 adds 10..20 directly to loaded; bazooka/tmpl 7 adds +2)
                if tmpl_idx == 11 {
                    let add = 10 + (rng % 11) as u16;
                    self.loaded_ammo = self.loaded_ammo.saturating_add(add);
                } else if tmpl_idx == 7 {
                    self.reserve_ammo = self.reserve_ammo.saturating_add(2);
                } else {
                    self.reserve_ammo = self.reserve_ammo.saturating_add(self.clip_size.max(1));
                }
            }
            _ => {}
        }
    }

    /// True if this weapon deals area splash damage on impact (`GAME.EXE` `0x0dbd8`: `+0x10 == 1`).
    #[inline]
    pub fn has_splash(&self) -> bool {
        self.splash_type == 1 && self.splash_radius > 0
    }

    /// True if template index triggers a 6-frame `VEXP.C00` explosion (`GAME.EXE` `0x0dfed`: bazooka 7, grenade 8).
    #[inline]
    pub fn is_explosive(tmpl_idx: usize) -> bool {
        tmpl_idx == 7 || tmpl_idx == 8
    }

    /// Number of rounds fired per trigger pull (`GAME.EXE` `0x03449`: Oozee template 10 fires a 3-round burst).
    #[inline]
    pub fn burst_count(tmpl_idx: usize) -> u8 {
        if tmpl_idx == 10 {
            3
        } else {
            1
        }
    }
}

/// One 30-byte monster/character combat stats record from `GAME.EXE` `DS:0x07f4` (Warrior) or `DS:0x0bb4` (Wimp).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterCombatStats {
    pub max_hp: u8,
    pub defense: u8,
    pub speed: u8,
    pub attack_cooldown: u8,
    pub weapon_template: u8,
    pub corpse_anim_idx: u8,
}

impl Default for MonsterCombatStats {
    fn default() -> Self {
        Self { max_hp: 10, defense: 1, speed: 3, attack_cooldown: 15, weapon_template: 0, corpse_anim_idx: 0 }
    }
}

impl MonsterCombatStats {
    fn parse(raw: &[u8]) -> Self {
        Self { max_hp: raw[0x01], defense: raw[0x02], speed: raw[0x04], attack_cooldown: raw[0x09], weapon_template: raw[0x0f], corpse_anim_idx: raw[0x1a] }
    }
}

/// Runtime combat tables loaded from the user's `GAME.EXE`.
#[derive(Clone, Debug)]
pub struct CombatTables {
    pub warrior: [MonsterCombatStats; NUM_MONSTER_STATS],
    pub wimp: [MonsterCombatStats; NUM_MONSTER_STATS],
    pub factions: [u8; NUM_MONSTER_STATS],
    /// Corpse animation `(start_frame, frame_count)` pairs from `GAME.EXE` `DS:0x113e`.
    pub corpse_table: [(u8, u8); NUM_CORPSE_TYPES],
    /// Corpse per-frame tick delays indexed by remaining `frames_left` from `GAME.EXE` `DS:0x114c`.
    pub corpse_delays: [u8; NUM_CORPSE_DELAYS],
    pub drop_chance: [u8; NUM_DROP_MONSTERS],
    pub drop_nouns: [[u8; 10]; NUM_DROP_MONSTERS],
    pub fallback_weights: [u8; 4],
    pub fallback_nouns: [u8; 4],
    /// Player death prompt loaded from `GAME.EXE` `DS:0x01d5`.
    pub death_prompt: String,
    /// Save-name input prompt loaded from `GAME.EXE` `DS:0x33f5` (`"Save Name: "`).
    pub save_name_prompt: String,
    /// Empty save-slot placeholder loaded from `GAME.EXE` `DS:0x07e2` (`"..."`).
    pub empty_slot_label: String,
}

impl Default for CombatTables {
    fn default() -> Self {
        let mut warrior = [MonsterCombatStats::default(); NUM_MONSTER_STATS];
        warrior[PLAYER_STATS_BASE] = MonsterCombatStats { max_hp: 25, defense: 2, speed: 2, attack_cooldown: 0, weapon_template: 0, corpse_anim_idx: 5 };
        warrior[PLAYER_STATS_BASE + 1] = MonsterCombatStats { max_hp: 30, defense: 4, speed: 2, attack_cooldown: 0, weapon_template: 1, corpse_anim_idx: 5 };
        warrior[PLAYER_STATS_BASE + 2] = MonsterCombatStats { max_hp: 20, defense: 1, speed: 2, attack_cooldown: 10, weapon_template: 2, corpse_anim_idx: 5 };
        let mut wimp = warrior;
        wimp[PLAYER_STATS_BASE].defense = 3;
        wimp[PLAYER_STATS_BASE + 1].defense = 5;
        wimp[PLAYER_STATS_BASE + 2].defense = 2;
        let mut factions = [0u8; NUM_MONSTER_STATS];
        for (i, f) in factions.iter_mut().enumerate() {
            *f = i as u8;
        }
        Self {
            warrior,
            wimp,
            factions,
            corpse_table: [(16, 4), (20, 4), (12, 4), (8, 3), (18, 4), (56, 4), (0, 1)],
            corpse_delays: [0, 10, 1, 2, 3, 3],
            drop_chance: [0; NUM_DROP_MONSTERS],
            drop_nouns: [[0xff; 10]; NUM_DROP_MONSTERS],
            fallback_weights: [15, 40, 30, 15],
            fallback_nouns: [40, 42, 41, 43],
            death_prompt: String::new(),
            save_name_prompt: "Save Name: ".to_string(),
            empty_slot_label: "...".to_string(),
        }
    }
}

impl CombatTables {
    /// Loads all combat tables from `GAME.EXE` in `dir`.
    pub fn load(dir: &GameDir) -> Result<Self> {
        let exe = dir.read_file("GAME.EXE")?;
        Self::parse_exe(&exe)
    }

    pub fn parse_exe(exe: &[u8]) -> Result<Self> {
        if exe.len() < DGROUP_OFF + FACTIONS_DS + NUM_MONSTER_STATS {
            return Err(AssetError::InvalidFormat("GAME.EXE too small for combat tables".into()));
        }
        let dg = &exe[DGROUP_OFF..];

        let mut warrior = [MonsterCombatStats::default(); NUM_MONSTER_STATS];
        let mut wimp = [MonsterCombatStats::default(); NUM_MONSTER_STATS];
        for i in 0..NUM_MONSTER_STATS {
            warrior[i] = MonsterCombatStats::parse(&dg[WARRIOR_MONSTERS_DS + i * 30..WARRIOR_MONSTERS_DS + (i + 1) * 30]);
            wimp[i] = MonsterCombatStats::parse(&dg[WIMP_MONSTERS_DS + i * 30..WIMP_MONSTERS_DS + (i + 1) * 30]);
        }

        let mut factions = [0u8; NUM_MONSTER_STATS];
        factions.copy_from_slice(&dg[FACTIONS_DS..FACTIONS_DS + NUM_MONSTER_STATS]);

        let mut corpse_table = [(0u8, 1u8); NUM_CORPSE_TYPES];
        for i in 0..NUM_CORPSE_TYPES {
            corpse_table[i] = (dg[CORPSE_TABLE_DS + i * 2], dg[CORPSE_TABLE_DS + i * 2 + 1]);
        }
        let mut corpse_delays = [0u8; NUM_CORPSE_DELAYS];
        corpse_delays.copy_from_slice(&dg[CORPSE_DELAYS_DS..CORPSE_DELAYS_DS + NUM_CORPSE_DELAYS]);

        let mut drop_chance = [0u8; NUM_DROP_MONSTERS];
        drop_chance.copy_from_slice(&dg[DROP_CHANCE_DS..DROP_CHANCE_DS + NUM_DROP_MONSTERS]);

        let mut drop_nouns = [[0xffu8; 10]; NUM_DROP_MONSTERS];
        for m in 0..NUM_DROP_MONSTERS {
            let off = DROP_NOUNS_DS + m * 10;
            drop_nouns[m].copy_from_slice(&dg[off..off + 10]);
        }

        let mut fallback_weights = [0u8; 4];
        fallback_weights.copy_from_slice(&dg[FALLBACK_WEIGHTS_DS..FALLBACK_WEIGHTS_DS + 4]);
        let mut fallback_nouns = [0u8; 4];
        fallback_nouns.copy_from_slice(&dg[FALLBACK_NOUNS_DS..FALLBACK_NOUNS_DS + 4]);

        let read_z = |off: usize, fallback: &str| -> String {
            if off >= dg.len() {
                return fallback.to_string();
            }
            let end = dg[off..].iter().position(|&b| b == 0).unwrap_or(0);
            if end == 0 {
                fallback.to_string()
            } else {
                String::from_utf8_lossy(&dg[off..off + end]).to_string()
            }
        };
        let death_prompt = read_z(DEATH_PROMPT_DS, "");
        let save_name_prompt = read_z(SAVE_NAME_PROMPT_DS, "Save Name: ");
        let empty_slot_label = read_z(EMPTY_SLOT_LABEL_DS, "...");

        Ok(Self { warrior, wimp, factions, corpse_table, corpse_delays, drop_chance, drop_nouns, fallback_weights, fallback_nouns, death_prompt, save_name_prompt, empty_slot_label })
    }

    #[inline]
    pub fn stats(&self, monster_type: usize, wimp_mode: bool) -> MonsterCombatStats {
        let tbl = if wimp_mode { &self.wimp } else { &self.warrior };
        tbl.get(monster_type).copied().unwrap_or_default()
    }

    #[inline]
    pub fn player_stats(&self, char_idx: usize, wimp_mode: bool) -> MonsterCombatStats {
        self.stats(PLAYER_STATS_BASE + char_idx.min(2), wimp_mode)
    }

    #[inline]
    pub fn faction_of(&self, monster_type: usize) -> u8 {
        self.factions.get(monster_type).copied().unwrap_or(monster_type as u8)
    }

    /// Replicates `GAME.EXE` `0x07649` random loot drop on monster death.
    /// Returns the `item_type` index into `item_types` (and `VOBJ.C00`) if an item drops.
    pub fn roll_monster_drop(&self, monster_type: usize, item_types: &[ItemTypeDef], r_chance: u32, r_slot: u32, r_fallback: u32) -> Option<u8> {
        if monster_type >= NUM_DROP_MONSTERS {
            return None;
        }
        let chance = self.drop_chance[monster_type] as u32;
        if (r_chance % 100) >= chance {
            return None;
        }
        let raw_noun = self.drop_nouns[monster_type][(r_slot % 10) as usize] as i8;
        let noun = match raw_noun {
            -2 => 0x1fu16,
            -1 => {
                let mut roll = (r_fallback % 100) as i32;
                let mut idx = 0usize;
                while idx < 3 {
                    roll -= self.fallback_weights[idx] as i32;
                    if roll < 0 {
                        break;
                    }
                    idx += 1;
                }
                self.fallback_nouns[idx] as u16
            }
            n if n >= 0 => n as u16,
            _ => return None,
        };
        item_types.iter().position(|d| d.noun_idx == noun).map(|i| i as u8)
    }

    /// Returns `(start_frame, frame_count)` for `corpse_anim_idx` from `DS:0x113e`.
    #[inline]
    pub fn corpse_spec(&self, corpse_anim_idx: u8) -> (usize, u8) {
        let (start, count) = self.corpse_table.get(corpse_anim_idx as usize).copied().unwrap_or((0, 1));
        (start as usize, count.max(1))
    }

    /// Returns tick delay for a given `frames_left` from `DS:0x114c`.
    #[inline]
    pub fn corpse_delay(&self, frames_left: u8) -> u8 {
        self.corpse_delays.get(frames_left as usize).copied().unwrap_or(1)
    }

    /// Creates a new `CorpseAnim` starting at the species' death animation (`GAME.EXE` `0x07340..0x0738f`).
    #[inline]
    pub fn start_corpse_anim(&self, corpse_anim_idx: u8) -> CorpseAnim {
        let (start_frame, count) = self.corpse_spec(corpse_anim_idx);
        CorpseAnim { current_frame: start_frame, frames_left: count, tick_delay: self.corpse_delay(count) }
    }
}

/// Active death/corpse animation state (`GAME.EXE` `active_state == 3`, `0x07340..0x073b5`).
///
/// Each frame stays visible for `corpse_delays[frames_left]` ticks (in original DOS: `[0, 10, 1, 2, 3, 3]`,
/// so a 4-frame death plays frames quickly at delays 3, 2, 1 and lingers 10 ticks on the final corpse frame),
/// after which the entity is removed (`active_state = 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CorpseAnim {
    pub current_frame: usize,
    pub frames_left: u8,
    pub tick_delay: u8,
}

impl CorpseAnim {
    /// Advances the death animation by one combat tick (`GAME.EXE` `0x072e1` & `0x07392..0x073b5`).
    /// Returns `true` while the corpse should remain visible, or `false` once the animation finishes
    /// and the body should be removed.
    pub fn step(&mut self, tables: &CombatTables) -> bool {
        if self.frames_left == 0 {
            return false;
        }
        if self.tick_delay > 0 {
            self.tick_delay -= 1;
            return true;
        }
        self.current_frame += 1;
        self.frames_left -= 1;
        self.tick_delay = tables.corpse_delay(self.frames_left);
        self.frames_left > 0
    }
}

/// Axis-aligned splash damage bounding box in world pixels (`GAME.EXE` `0x0dc17..0x0dc70`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplashBox {
    pub x_min: i32,
    pub x_max: i32,
    pub y_min: i32,
    pub y_max: i32,
}

/// Computes the world-pixel splash bounding box centered at `(cx, cy)` with `radius_px`,
/// clamped to `0..=0x2000` (`GAME.EXE` `0x0dc17..0x0dc70`).
#[inline]
pub fn splash_box(cx: i32, cy: i32, radius_px: i32) -> SplashBox {
    const MAP_MAX: i32 = 0x2000;
    SplashBox { x_min: (cx - radius_px).max(0), x_max: (cx + radius_px).min(MAP_MAX), y_min: (cy - radius_px).max(0), y_max: (cy + radius_px).min(MAP_MAX) }
}

/// Returns `true` if an entity centered at `(ex, ey)` with half-extents `(half_w, half_h)`
/// overlaps `box_` (`GAME.EXE` `0x0dce1` rect intersection).
#[inline]
pub fn splash_overlaps(box_: SplashBox, ex: i32, ey: i32, half_w: i32, half_h: i32) -> bool {
    ex + half_w >= box_.x_min && ex - half_w <= box_.x_max && ey + half_h >= box_.y_min && ey - half_h <= box_.y_max
}

/// Exact `GAME.EXE` `0x0dc7c..0x0dd7d` + `0x0df10..0x0df62` splash damage calculation for
/// bazooka (template 7) and grenade (template 8) explosions:
/// - No distance falloff inside the splash box.
/// - In Wimp Mode (`wimp_mode == true`), the player (`is_player == true`) is skipped completely.
/// - In Warrior Mode, splash raw damage against the player is capped at `defense + 5`
///   (so net damage to the player is at most 5 HP per explosion).
/// - Against non-player targets, raw damage is capped at `defense + target_hp` (splash never overkills/pierces).
/// - Standard armor deflection applies: if `capped <= defense`, returns `None`.
#[inline]
pub fn compute_splash_damage(raw_damage: i32, defense: i32, target_hp: i32, is_player: bool, wimp_mode: bool) -> Option<i32> {
    if is_player && wimp_mode {
        return None;
    }
    let cap = if is_player { defense + 5 } else { defense + target_hp.max(0) };
    let capped = raw_damage.min(cap);
    compute_damage(capped, defense)
}

/// Exact `GAME.EXE` `0x0d9f4..0x0da43` + `0x0dec2..0x0dfe5` piercing/overkill continuation calculation:
/// - Bazooka (template 7) and Grenade (template 8) never pierce (`0x0d9f8`, `0x0dfa1`).
/// - On impact (`0x0d9f4..0x0da43`), non-explosive shots cap `proj.raw_damage` to
///   `target_hp_before + defense` whenever `raw_damage - defense > target_hp_before`.
/// - During damage resolution (`0x0dec2..0x0df83`), `eff_defense` is `0` if `armor_bypass`
///   (`entity[+0x0f] == 1`) is set, otherwise `defense`.
/// - For normal targets (`armor_bypass == false`), the pre-cap makes `leftover == 0`, so the
///   cloned projectile despawns on the next tick at `0x0e496` (`raw_damage <= 0`) and shots do
///   not pierce through killed targets. Only when `armor_bypass == true` can `leftover > 0`
///   continue along the remaining range.
#[inline]
pub fn compute_overkill_pierce(raw_damage: i32, defense: i32, target_hp_before: i32, tmpl_idx: usize, armor_bypass: bool) -> Option<i32> {
    if tmpl_idx == 7 || tmpl_idx == 8 {
        return None;
    }
    let hp = target_hp_before.max(0);
    let capped_raw = if raw_damage > defense && raw_damage - defense > hp { hp + defense } else { raw_damage };
    let eff_defense = if armor_bypass { 0 } else { defense };
    let net = compute_damage(capped_raw, eff_defense)?;
    let leftover = net - hp;
    (leftover > 0).then_some(leftover)
}

/// Default innate weapon `item_type` for each playable character:
/// 0 = Dekker (item 6, tmpl 0 fist), 1 = Varigg (item 7, tmpl 1 fist), 2 = Jakka (item 8, tmpl 2 eye beam).
#[inline]
pub fn default_weapon_for_char(char_idx: usize) -> u8 {
    match char_idx {
        0 => 6,
        1 => 7,
        _ => 8,
    }
}

/// Exact `GAME.EXE` `0x0df10..0x0df62` damage calculation:
/// returns `None` if `raw_damage <= defense` (deflected), otherwise `Some(raw_damage - defense)`.
#[inline]
pub fn compute_damage(raw_damage: i32, defense: i32) -> Option<i32> {
    if raw_damage <= defense {
        None
    } else {
        Some(raw_damage - defense)
    }
}

/// Applies `GAME.EXE` `0x07456..0x07517` & `0x075f0` NPC death effects:
/// - Marks `npc_records[npc_idx].respawn_timer = -2` (`0xfe` = dead) if it was `-1` (`0xff`).
/// - Drops all `world_items` owned by `npc_idx` onto the ground (`owner = 0xff`) at the NPC's exact location.
///   (This automatically drops roster 88's key, `noun_idx == 0x33` / item type 22.)
/// - If `npc_idx == 112`, sets `story.entrance80_flag = 0xfe` to unlock entrance 80.
/// - If `(npc_idx == 88 || npc_idx == 112) && char_idx == 1`, sets `story.zone_active[3] = -2`.
///
/// Returns the number of world items dropped.
pub fn apply_npc_death(
    npc_idx: usize,
    cell_x: i16,
    cell_y: i16,
    building_id: Option<usize>,
    floor: u8,
    layer: u8,
    char_idx: usize,
    npc_records: &mut [NpcRecord],
    world_items: &mut [WorldItem],
    story: &mut StoryState,
) -> usize {
    if let Some(rec) = npc_records.get_mut(npc_idx) {
        if rec.respawn_timer == -1 {
            rec.respawn_timer = -2; // 0xfe = dead
        } else {
            rec.respawn_timer = 5;
        }
    }

    let mut dropped = 0usize;
    for item in world_items.iter_mut() {
        if item.owner as usize == npc_idx {
            item.cell_x = cell_x;
            item.cell_y = cell_y;
            item.building_id = building_id;
            item.floor = floor;
            item.layer = layer;
            item.owner = 0xff;
            dropped += 1;
        }
    }

    if npc_idx == 112 {
        story.entrance80_flag = 0xfe;
    }
    if (npc_idx == 88 || npc_idx == 112) && char_idx == 1 {
        story.zone_active[3] = -2;
    }

    dropped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gam::NpcSchedule;

    fn dummy_npc() -> NpcRecord {
        let s = NpcSchedule { cell_x: 0, cell_y: 0, layer: 0, floor: 0, building_id: None, wander_radius: 0, pose_shape: 0 };
        NpcRecord {
            schedule: [s; 4],
            faction: 0,
            respawn_timer: -1,
            npc_id: 0,
            vpep_start_shape: 0,
            vpep_frame_count: 1,
            unknown_29: 0,
            default_facing: Direction::South,
            monster_type: -1,
            unknown_tail: [0; 3],
        }
    }

    #[test]
    fn damage_deflects_at_or_below_defense_and_subtracts_above() {
        assert_eq!(compute_damage(4, 4), None);
        assert_eq!(compute_damage(2, 4), None);
        assert_eq!(compute_damage(5, 4), Some(1));
        assert_eq!(compute_damage(12, 2), Some(10));
    }

    #[test]
    fn weapon_template_ammo_and_burst_rules() {
        let mut raw = [0u8; 39];
        raw[0x08] = 6; // min dmg
        raw[0x09] = 10; // var
        raw[0x0a] = 7; // range
        raw[0x0b] = 6; // speed
        raw[0x0e] = 1; // uses_ammo
        raw[0x13] = 0; // vmis_base
        raw[0x14] = 1; // vmis_stride
        raw[0x15..0x17].copy_from_slice(&6u16.to_le_bytes()); // clip
        let mut w = WeaponTemplate::from_raw(&ItemTemplateRaw { raw });

        assert!(!w.is_melee());
        assert_eq!(w.vmis_shape(Direction::South), Some(2));
        assert_eq!(w.roll_damage(0), 6);
        assert_eq!(w.roll_damage(10), 16);
        assert!(!w.can_fire());
        assert!(!w.consume_ammo());

        // Picking up weapon loads its clip; picking up ammo adds to reserve
        w.apply_pickup(0, 6, 0);
        assert_eq!(w.loaded_ammo, 6);
        w.apply_pickup(1, 6, 0);
        assert_eq!(w.reserve_ammo, 6);
        for _ in 0..6 {
            assert!(w.consume_ammo());
        }
        assert_eq!(w.loaded_ammo, 0);
        // Auto-reloads from reserve on next shot
        assert!(w.consume_ammo());
        assert_eq!(w.loaded_ammo, 5);
        assert_eq!(w.reserve_ammo, 0);

        assert_eq!(WeaponTemplate::burst_count(10), 3);
        assert_eq!(WeaponTemplate::burst_count(6), 1);
        assert!(WeaponTemplate::is_explosive(7));
        assert!(WeaponTemplate::is_explosive(8));
        assert!(!WeaponTemplate::is_explosive(6));
    }

    #[test]
    fn npc_death_drops_roster_88_key_and_unlocks_roster_112_entrance_80() {
        let mut npcs = vec![dummy_npc(); 146];
        let mut world_items = vec![WorldItem { owner: 88, flags_or_qty: 1, item_type: 22, building_id: None, floor: 0, layer: 0, cell_x: 0, cell_y: 0 }];
        let mut story = StoryState::default();
        assert_eq!(story.entrance80_flag, 0xff);

        let dropped = apply_npc_death(88, 120, 80, Some(12), 0, 1, 0, &mut npcs, &mut world_items, &mut story);
        assert_eq!(dropped, 1);
        assert_eq!(npcs[88].respawn_timer, -2);
        assert!(world_items[0].is_on_ground());
        assert_eq!((world_items[0].cell_x, world_items[0].cell_y, world_items[0].building_id, world_items[0].layer), (120, 80, Some(12), 1));

        let dropped2 = apply_npc_death(112, 50, 60, None, 0, 0, 0, &mut npcs, &mut world_items, &mut story);
        assert_eq!(dropped2, 0);
        assert_eq!(npcs[112].respawn_timer, -2);
        assert_eq!(story.entrance80_flag, 0xfe);
    }

    #[test]
    fn splash_box_and_damage_rules_match_game_exe() {
        // Radius 16 px centered at (100, 100) -> [84..=116] x [84..=116]
        let b = splash_box(100, 100, 16);
        assert_eq!(b, SplashBox { x_min: 84, x_max: 116, y_min: 84, y_max: 116 });
        assert!(splash_overlaps(b, 100, 100, 11, 12));
        assert!(splash_overlaps(b, 127, 100, 11, 12)); // 127 - 11 = 116 == x_max
        assert!(!splash_overlaps(b, 128, 100, 11, 12)); // 128 - 11 = 117 > x_max

        // Clamped at map edges
        let edge = splash_box(4, 0x1ff8, 16);
        assert_eq!(edge.x_min, 0);
        assert_eq!(edge.y_max, 0x2000);

        // Player skipped in Wimp Mode
        assert_eq!(compute_splash_damage(30, 3, 20, true, true), None);
        // Player capped at defense + 5 -> net 5 HP in Warrior Mode
        assert_eq!(compute_splash_damage(30, 3, 20, true, false), Some(5));
        // Deflected if raw_damage <= defense
        assert_eq!(compute_splash_damage(3, 3, 20, true, false), None);
        // Non-player capped at defense + hp (no overkill), full damage up to cap, no distance falloff
        assert_eq!(compute_splash_damage(30, 4, 10, false, false), Some(10));
        assert_eq!(compute_splash_damage(12, 4, 20, false, false), Some(8));
        assert_eq!(compute_splash_damage(4, 4, 20, false, false), None);
    }

    #[test]
    fn overkill_pierce_continuation_rules() {
        // Normal target (armor_bypass=false): 0x0da40 caps raw to hp+def (14), so leftover is 0 -> stops
        assert_eq!(compute_overkill_pierce(20, 4, 10, 6, false), None);
        // Exact lethal -> 0 leftover -> stops
        assert_eq!(compute_overkill_pierce(14, 4, 10, 6, false), None);
        // Non-lethal -> stops
        assert_eq!(compute_overkill_pierce(10, 4, 10, 6, false), None);
        // Deflected -> stops
        assert_eq!(compute_overkill_pierce(4, 4, 10, 6, false), None);
        // Armor-bypass target (entity[+0x0f] == 1 at 0x0dec2): capped raw 14 - 0 eff_def - 10 hp = 4 leftover
        assert_eq!(compute_overkill_pierce(20, 4, 10, 6, true), Some(4));
        // Bazooka (7) and Grenade (8) never pierce (GAME.EXE 0x0d9f8, 0x0dfa1)
        assert_eq!(compute_overkill_pierce(35, 4, 5, 7, true), None);
        assert_eq!(compute_overkill_pierce(35, 4, 5, 8, true), None);
    }

    #[test]
    fn corpse_anim_state_transitions() {
        let tables = CombatTables::default();
        // Type 0: start_frame=16, count=4, delays=[0, 10, 1, 2, 3, 3]
        let mut anim = tables.start_corpse_anim(0);
        assert_eq!(anim, CorpseAnim { current_frame: 16, frames_left: 4, tick_delay: 3 });

        // Frame 16 stays for 3 countdown ticks + 1 advance tick
        for _ in 0..3 {
            assert!(anim.step(&tables));
            assert_eq!(anim.current_frame, 16);
        }
        assert!(anim.step(&tables));
        assert_eq!(anim, CorpseAnim { current_frame: 17, frames_left: 3, tick_delay: 2 });

        // Frame 17: 2 countdown ticks + 1 advance
        for _ in 0..2 {
            assert!(anim.step(&tables));
            assert_eq!(anim.current_frame, 17);
        }
        assert!(anim.step(&tables));
        assert_eq!(anim, CorpseAnim { current_frame: 18, frames_left: 2, tick_delay: 1 });

        // Frame 18: 1 countdown tick + 1 advance
        assert!(anim.step(&tables));
        assert_eq!(anim.current_frame, 18);
        assert!(anim.step(&tables));
        assert_eq!(anim, CorpseAnim { current_frame: 19, frames_left: 1, tick_delay: 10 });

        // Final corpse frame 19 lingers for 10 ticks, then returns false (body removed)
        for _ in 0..10 {
            assert!(anim.step(&tables));
            assert_eq!(anim.current_frame, 19);
        }
        assert!(!anim.step(&tables));
        assert_eq!(anim.frames_left, 0);
        assert!(!anim.step(&tables));
    }
}
