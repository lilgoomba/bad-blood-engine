//! Underground machinery switches and map patch bytecode from `GAME.EXE` / `GAM.099`.
//!
//! Switch handler `0287:1198` looks at the cell immediately north of the player.
//! If that cell's TYPE word is `0x0100`, it finds the switch in `DS:0x3512` and
//! applies the listed patch records with argument 1. Patch records are a small
//! bytecode VM (`1090:0c2`). Active records whose VM returns nonzero copy the
//! source tile (`record+8`) onto the destination tile (`record+0xa`).

use crate::gamedir::GameDir;
use crate::map::WorldMap;
use crate::AssetError;
use crate::Result;

const DGROUP_OFF: usize = 0x15770;
const SWITCH_XY: usize = 0x3512;
const SWITCH_DIRS: usize = 0x3612;
const SWITCH_PATCHES: usize = 0x3697;
const PATCH_PTRS: usize = 0x3c07;
const SAVE_TABLE: usize = 0x6006;
const GAM_PATCHES: usize = 13483;

#[derive(Clone, Debug)]
struct PatchRecord {
    ds: u16,
    gam_off: usize,
    bytes: Vec<u8>,
}

impl PatchRecord {
    fn word(&self, index: usize) -> u16 {
        let off = index * 2;
        if off + 1 >= self.bytes.len() {
            return 0;
        }
        u16::from_le_bytes([self.bytes[off], self.bytes[off + 1]])
    }
    fn set_word(&mut self, index: usize, value: u16) {
        let off = index * 2;
        if off + 1 < self.bytes.len() {
            self.bytes[off..off + 2].copy_from_slice(&value.to_le_bytes());
        }
    }
}

#[derive(Clone, Debug)]
struct SwitchDef {
    x: i32,
    y: i32,
    layer: i16,
    patches: Vec<u8>,
    dirs: Vec<u8>,
}

/// Runtime switch/patch state loaded from the user's `GAME.EXE` and `GAM.099`.
#[derive(Clone, Debug, Default)]
pub struct Machinery {
    dgroup: Vec<u8>,
    records: Vec<PatchRecord>,
    by_ds: Vec<(u16, usize)>,
    switches: Vec<SwitchDef>,
    originals: [Vec<u16>; 3],
    loaded: bool,
}

fn cstr(dg: &[u8], off: usize) -> String {
    let end = dg[off..].iter().position(|&b| b == 0).map(|n| off + n).unwrap_or(dg.len());
    dg[off..end].iter().map(|&b| b as char).collect()
}

fn list_bytes(dg: &[u8], off: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = off;
    while i < dg.len() && dg[i] != 0xff && out.len() < 16 {
        out.push(dg[i]);
        i += 1;
    }
    out
}

impl Machinery {
    pub fn load(dir: &GameDir, maps: &[WorldMap; 3]) -> Result<Self> {
        let exe = dir.read_file("GAME.EXE")?;
        let gam = dir.read_file("GAM.099")?;
        if exe.len() < DGROUP_OFF + 0x6100 || gam.len() < GAM_PATCHES + 32 {
            return Err(AssetError::InvalidFormat("GAME.EXE or GAM.099 too small for switch tables".into()));
        }
        let dg = exe[DGROUP_OFF..].to_vec();
        let mut records = Vec::new();
        let mut gam_off = 0usize;
        for i in 0..80 {
            let ds = u16::from_le_bytes([dg[SAVE_TABLE + i * 4], dg[SAVE_TABLE + i * 4 + 1]]);
            let sz = u16::from_le_bytes([dg[SAVE_TABLE + i * 4 + 2], dg[SAVE_TABLE + i * 4 + 3]]) as usize;
            if ds == 0x6006 {
                break;
            }
            if (0x370a..=0x3e28).contains(&ds) && gam_off + sz <= gam.len() && ds as usize + sz <= dg.len() {
                let mut bytes = gam[gam_off..gam_off + sz].to_vec();
                // Loader fixup restores the runtime script pointer from GAME.EXE.
                if bytes.len() >= 8 {
                    bytes[6..8].copy_from_slice(&dg[ds as usize + 6..ds as usize + 8]);
                }
                records.push(PatchRecord { ds, gam_off, bytes });
            }
            gam_off += sz;
        }
        let by_ds = records.iter().enumerate().map(|(i, r)| (r.ds, i)).collect();
        let mut switches = Vec::new();
        for s in 0..30 {
            let x = i16::from_le_bytes([dg[SWITCH_XY + s * 6], dg[SWITCH_XY + s * 6 + 1]]) as i32;
            let y = i16::from_le_bytes([dg[SWITCH_XY + s * 6 + 2], dg[SWITCH_XY + s * 6 + 3]]) as i32;
            let layer = i16::from_le_bytes([dg[SWITCH_XY + s * 6 + 4], dg[SWITCH_XY + s * 6 + 5]]);
            if x < 0 {
                break;
            }
            let pp = u16::from_le_bytes([dg[SWITCH_PATCHES + s * 2], dg[SWITCH_PATCHES + s * 2 + 1]]) as usize;
            let dp = u16::from_le_bytes([dg[SWITCH_DIRS + s * 2], dg[SWITCH_DIRS + s * 2 + 1]]) as usize;
            switches.push(SwitchDef { x, y, layer, patches: list_bytes(&dg, pp), dirs: list_bytes(&dg, dp) });
        }
        Ok(Self { dgroup: dg, records, by_ds, switches, originals: [maps[0].tiles.clone(), maps[1].tiles.clone(), maps[2].tiles.clone()], loaded: true })
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Reloads all patch records from a 14,655-byte `GAM` buffer, restoring the
    /// runtime script pointer at `+6..8` from `GAME.EXE` just like `GAME.EXE`'s loader.
    pub fn load_from_gam(&mut self, gam: &[u8]) {
        if !self.loaded {
            return;
        }
        for rec in &mut self.records {
            let sz = rec.bytes.len();
            if rec.gam_off + sz <= gam.len() {
                rec.bytes.copy_from_slice(&gam[rec.gam_off..rec.gam_off + sz]);
                if rec.bytes.len() >= 8 && (rec.ds as usize) + 8 <= self.dgroup.len() {
                    rec.bytes[6..8].copy_from_slice(&self.dgroup[rec.ds as usize + 6..rec.ds as usize + 8]);
                }
            }
        }
    }

    /// Writes all live patch records back into a 14,655-byte `GAM` buffer at their
    /// exact `DS:0x6006` offsets (`GAM+13483..14655`).
    pub fn write_to_gam(&self, gam: &mut [u8]) {
        if !self.loaded {
            return;
        }
        for rec in &self.records {
            let sz = rec.bytes.len();
            if rec.gam_off + sz <= gam.len() {
                gam[rec.gam_off..rec.gam_off + sz].copy_from_slice(&rec.bytes);
            }
        }
    }

    /// Restores the unmodified map tile data captured at load time before re-applying
    /// saved patch records.
    pub fn restore_originals(&self, maps: &mut [WorldMap; 3]) {
        if !self.loaded {
            return;
        }
        for l in 0..3 {
            if self.originals[l].len() == maps[l].tiles.len() {
                maps[l].tiles.copy_from_slice(&self.originals[l]);
            }
        }
    }

    fn record_index(&self, ds: u16) -> Option<usize> {
        self.by_ds.iter().find(|(d, _)| *d == ds).map(|(_, i)| *i)
    }

    fn patch_list_record(&self, list_index: u8) -> Option<usize> {
        let off = PATCH_PTRS + list_index as usize * 2;
        if off + 1 >= self.dgroup.len() {
            return None;
        }
        let ds = u16::from_le_bytes([self.dgroup[off], self.dgroup[off + 1]]);
        self.record_index(ds)
    }

    /// Apply a patch record. `arg == 0` starts at `record+0x12`, otherwise `record+0x14`.
    pub fn apply_record(&mut self, index: usize, arg: u16) {
        let Some(rec) = self.records.get(index) else { return };
        let pc = if arg == 0 { rec.word(9) } else { rec.word(10) };
        self.records[index].set_word(2, pc);
        self.run_vm(index);
    }

    pub fn apply_ds(&mut self, ds: u16, arg: u16) {
        if let Some(i) = self.record_index(ds) {
            self.apply_record(i, arg);
        }
    }

    fn run_vm(&mut self, index: usize) -> u16 {
        let script = self.records[index].word(3) as usize;
        let mut si = self.records[index].word(2) as usize;
        let mut stop = 0u16;
        let mut left = 0u16;
        let mut right = 0u16;
        let mut steps = 0;
        let dg = self.dgroup.clone();
        while stop == 0 && steps < 400 {
            steps += 1;
            if script + si + 1 >= dg.len() {
                break;
            }
            let op = dg[script + si];
            si += 1;
            let arg = dg[script + si];
            si += 1;
            if op > 0x13 {
                continue;
            }
            let rec = &mut self.records[index];
            match op {
                0 => {
                    rec.set_word(0, 0);
                    rec.set_word(2, 0);
                    stop += 1;
                }
                1 => {
                    si = si.saturating_sub(1);
                    rec.set_word(2, si as u16);
                    stop += 1;
                }
                2 => rec.set_word(arg as usize, rec.word(arg as usize).wrapping_add(1)),
                3 => rec.set_word(arg as usize, rec.word(arg as usize).wrapping_sub(1)),
                4 => match arg {
                    0 => {
                        let dest = dg[script + si] as usize;
                        si += 1;
                        let val = u16::from_le_bytes([dg[script + si], dg[script + si + 1]]);
                        si += 3;
                        rec.set_word(dest, val);
                    }
                    1 => {
                        let dest = dg[script + si] as usize;
                        si += 1;
                        let src = dg[script + si] as usize;
                        si += 1;
                        rec.set_word(dest, rec.word(src));
                    }
                    2 => {
                        let dest = dg[script + si] as usize;
                        si += 1;
                        rec.set_word(dest, 1);
                    }
                    3 => {
                        let dest = dg[script + si] as usize;
                        si += 1;
                        rec.set_word(dest, 0);
                    }
                    _ => {}
                },
                5 => match arg {
                    0 => {
                        left = u16::from_le_bytes([dg[script + si], dg[script + si + 1]]);
                        si += 2;
                        let reg = dg[script + si] as usize;
                        si += 1;
                        right = rec.word(reg);
                    }
                    1 => {
                        let reg = dg[script + si] as usize;
                        si += 1;
                        left = rec.word(reg);
                        let reg = dg[script + si] as usize;
                        si += 1;
                        right = rec.word(reg);
                    }
                    2 => {
                        let reg = dg[script + si] as usize;
                        si += 1;
                        right = rec.word(reg);
                        left = u16::from_le_bytes([dg[script + si], dg[script + si + 1]]);
                        si += 2;
                    }
                    _ => {}
                },
                6 => {
                    let l = left as i16;
                    let r = right as i16;
                    let ok = match arg {
                        0 => l < r,
                        1 => l <= r,
                        2 => l == r,
                        3 => l != r,
                        4 => l >= r,
                        5 => l > r,
                        _ => true,
                    };
                    if !ok {
                        si += 2;
                    }
                }
                7 => {
                    si = si.saturating_sub(1);
                    rec.set_word(7, (si + 2) as u16);
                    si = u16::from_le_bytes([dg[script + si], dg[script + si + 1]]) as usize;
                }
                8 => si = rec.word(7) as usize,
                9 => {
                    rec.set_word(8, 1);
                    si = si.saturating_sub(1);
                }
                10 => stop += 1,
                11 => {
                    rec.set_word(0, 1);
                    rec.set_word(2, 0);
                    stop += 1;
                }
                13 => {
                    let slot = arg as usize;
                    if rec.word(slot) == 0 {
                        si += 2;
                    } else {
                        rec.set_word(slot, rec.word(slot).wrapping_sub(1));
                        if rec.word(slot) != 0 {
                            si = u16::from_le_bytes([dg[script + si], dg[script + si + 1]]) as usize;
                        } else {
                            si += 2;
                        }
                    }
                }
                15 | 16 => {
                    let cnt = dg[script + si];
                    si += 1;
                    let cur = rec.word(arg as usize);
                    let next = if op == 15 { cur.wrapping_shl(cnt as u32) } else { cur.wrapping_shr(cnt as u32) };
                    rec.set_word(arg as usize, next);
                }
                17..=19 => {
                    let dest = dg[script + si] as usize;
                    si += 1;
                    let val = if arg == 0 {
                        let v = u16::from_le_bytes([dg[script + si], dg[script + si + 1]]);
                        si += 2;
                        v
                    } else if arg == 1 {
                        let src = dg[script + si] as usize;
                        si += 1;
                        rec.word(src)
                    } else {
                        0
                    };
                    let cur = rec.word(dest);
                    let next = match op {
                        17 => cur ^ val,
                        18 => cur & val,
                        _ => cur | val,
                    };
                    rec.set_word(dest, next);
                }
                _ => {}
            }
        }
        self.records[index].word(8)
    }

    fn copy_tile(map: &mut WorldMap, src: u16, dst: u16) {
        let src = src as usize;
        let dst = dst as usize;
        if (src + 1) * 16 <= map.tiles.len() && (dst + 1) * 16 <= map.tiles.len() && src != dst {
            let chunk = map.tiles[src * 16..src * 16 + 16].to_vec();
            map.tiles[dst * 16..dst * 16 + 16].copy_from_slice(&chunk);
        }
    }

    /// Evaluate active patch records and copy tiles, matching the per-frame apply pass.
    pub fn tick(&mut self, maps: &mut [WorldMap; 3]) {
        if !self.loaded {
            return;
        }
        for i in 0..self.records.len() {
            if self.records[i].word(0) == 0 {
                continue;
            }
            let layer = self.records[i].word(1) as usize;
            if layer > 2 {
                continue;
            }
            self.records[i].word(8);
            let ret = self.run_vm(i);
            if ret == 0 {
                continue;
            }
            let src = self.records[i].word(4);
            let dst = self.records[i].word(5);
            Self::copy_tile(&mut maps[layer], src, dst);
        }
    }

    /// If the cell north of the player is a `TYPE == 0x0100` switch, activate it.
    /// Returns the original message text, if a switch was under consideration.
    pub fn try_activate(&mut self, maps: &[WorldMap; 3], layer: u8, cell_x: i32, cell_y: i32, building: Option<usize>) -> Option<String> {
        if !self.loaded || building.is_some() || layer > 2 {
            return None;
        }
        let ny = cell_y - 1;
        let map = &maps[layer as usize];
        let cell = map.cell_at(cell_x, ny)?;
        let ty = *map.tile_types.get(cell as usize)?;
        if ty != 0x0100 {
            return None;
        }
        let found = self.switches.iter().position(|s| s.x == cell_x && s.y == ny && s.layer == layer as i16);
        let Some(si) = found else {
            return Some(cstr(&self.dgroup, 0x671));
        };
        let patches = self.switches[si].patches.clone();
        let dirs = self.switches[si].dirs.clone();
        for p in patches {
            if let Some(ri) = self.patch_list_record(p) {
                self.apply_record(ri, 1);
            }
        }
        Some(self.compose_message(&dirs))
    }

    fn compose_message(&self, dirs: &[u8]) -> String {
        let mut out = cstr(&self.dgroup, 0x63b);
        let mut first = true;
        for &d in dirs {
            if !first {
                out.push_str(&cstr(&self.dgroup, 0x663));
            }
            first = false;
            if d & 8 != 0 {
                out.push_str(&cstr(&self.dgroup, 0x668));
            }
            let name_ptr = u16::from_le_bytes([self.dgroup[0x4d0 + (d as usize & 7) * 2], self.dgroup[0x4d0 + (d as usize & 7) * 2 + 1]]) as usize;
            out.push_str(&cstr(&self.dgroup, name_ptr));
        }
        out
    }

    pub fn restore_original_tiles(&self, maps: &mut [WorldMap; 3]) {
        for (map, orig) in maps.iter_mut().zip(self.originals.iter()) {
            if map.tiles.len() == orig.len() {
                map.tiles.copy_from_slice(orig);
            }
        }
    }
}
