//! Animated overworld water.
//!
//! VCELL.C00 stores placeholder digit art in the eight water cells 524..=527
//! and 540..=543. GAME.EXE replaces their pixels at runtime: eight animation
//! records listed at DS:0x3fee run the patch bytecode VM once per main-loop
//! pass and, when the script has enabled copying, blit one of the water frames
//! (569..=575 for the blue set, 553..=559 for the olive set) over the
//! destination cell. The four cells of each set run the same script with
//! different phase offsets, so neighbouring water cells ripple out of step.

use crate::gamedir::GameDir;
use crate::map::WorldMap;
use crate::{AssetError, Result};

const DGROUP_OFF: usize = 0x15770;
const WATER_LIST: usize = 0x3fee;
const WATER_RECORDS: usize = 8;
const RECORD_WORDS: usize = 18;

#[derive(Clone, Debug)]
struct WaterRecord {
    words: [u16; RECORD_WORDS],
}

/// Runtime state of the eight water animation records.
#[derive(Clone, Debug, Default)]
pub struct WaterAnim {
    dgroup: Vec<u8>,
    records: Vec<WaterRecord>,
    rng: [u16; 2],
    loaded: bool,
}

fn word(dg: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([dg[off], dg[off + 1]])
}

impl WaterAnim {
    /// Loads the water animation records and their shared script from GAME.EXE.
    pub fn load(dir: &GameDir) -> Result<Self> {
        let exe = dir.read_file("GAME.EXE")?;
        if exe.len() < DGROUP_OFF + 0x4100 {
            return Err(AssetError::InvalidFormat("GAME.EXE too small for water animation tables".into()));
        }
        let dg = exe[DGROUP_OFF..].to_vec();
        let mut records = Vec::new();
        for i in 0..WATER_RECORDS {
            let p = word(&dg, WATER_LIST + i * 2) as usize;
            if p + RECORD_WORDS * 2 > dg.len() {
                return Err(AssetError::InvalidFormat("water animation record out of range".into()));
            }
            let mut words = [0u16; RECORD_WORDS];
            for (k, w) in words.iter_mut().enumerate() {
                *w = word(&dg, p + k * 2);
            }
            records.push(WaterRecord { words });
        }
        let mut anim = Self { dgroup: dg, records, rng: [0x1234, 0x5678], loaded: true };
        // Before the player sees the map the original has already run many
        // passes; run ahead until every placeholder has received a water frame.
        for _ in 0..64 {
            if anim.records.iter().all(|r| r.words[8] != 0) {
                break;
            }
            anim.step(None);
        }
        Ok(anim)
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Runs one main-loop pass of the water animation on the overworld.
    pub fn tick(&mut self, maps: &mut [WorldMap; 3]) {
        if !self.loaded {
            return;
        }
        let mut cells = std::mem::take(&mut maps[0].cells);
        self.step(Some(&mut cells));
        maps[0].cells = cells;
    }

    /// Copies the current water frames into the placeholder cells without advancing.
    pub fn apply(&self, maps: &mut [WorldMap; 3]) {
        if !self.loaded {
            return;
        }
        for i in 0..self.records.len() {
            if self.records[i].words[8] != 0 {
                self.copy(i, &mut maps[0].cells);
            }
        }
    }

    /// Destination cell, current source frame, and whether copying has started.
    pub fn current_frames(&self) -> Vec<(u16, u16, bool)> {
        self.records.iter().map(|r| (r.words[4], r.words[5], r.words[8] != 0)).collect()
    }

    fn step(&mut self, mut cells: Option<&mut Vec<u8>>) {
        for i in 0..self.records.len() {
            if self.records[i].words[0] == 0 || self.records[i].words[1] != 0 {
                continue;
            }
            let ret = self.run_vm(i);
            if ret != 0 {
                if let Some(c) = cells.as_deref_mut() {
                    self.copy(i, c);
                }
            }
        }
    }

    fn copy(&self, i: usize, cells: &mut [u8]) {
        let src = self.records[i].words[5] as usize * 64;
        let dst = self.records[i].words[4] as usize * 64;
        if src + 64 <= cells.len() && dst + 64 <= cells.len() && src != dst {
            let frame: [u8; 64] = cells[src..src + 64].try_into().unwrap();
            cells[dst..dst + 64].copy_from_slice(&frame);
        }
    }

    /// Port of the random routine at GAME.EXE 0x12a72: returns 0..=limit.
    fn random(&mut self, limit: u16) -> u16 {
        if limit == 0 {
            return 0;
        }
        let mut mask = 0xffffu16;
        let mut a = limit;
        loop {
            let cf = a >> 15;
            a <<= 1;
            if cf != 0 {
                break;
            }
            mask >>= 1;
        }
        loop {
            let (mut lo, mut hi) = (self.rng[0], self.rng[1]);
            let cf = hi >> 15;
            hi = (hi << 1) | (lo >> 15);
            lo <<= 1;
            if cf != 0 {
                lo ^= 0xb400;
            }
            self.rng = [lo, hi];
            let r = hi & mask;
            if r <= limit {
                return r;
            }
        }
    }

    fn run_vm(&mut self, idx: usize) -> u16 {
        let script = self.records[idx].words[3] as usize;
        let mut si = self.records[idx].words[2] as usize;
        let mut left = 0u16;
        let mut right = 0u16;
        let dg = std::mem::take(&mut self.dgroup);
        let b = |i: usize| -> u8 { dg.get(script + i).copied().unwrap_or(0) };
        let w = |i: usize| -> u16 { u16::from_le_bytes([b(i), b(i + 1)]) };
        let mut steps = 0;
        loop {
            steps += 1;
            if steps > 4000 {
                break;
            }
            let op = b(si);
            si += 1;
            let arg = b(si) as usize;
            si += 1;
            if op > 0x13 {
                continue;
            }
            let rec = &mut self.records[idx].words;
            match op {
                0 => {
                    rec[0] = 0;
                    rec[2] = 0;
                    break;
                }
                1 => {
                    si -= 1;
                    rec[2] = si as u16;
                    break;
                }
                2 => rec[(arg).min(17)] = rec[(arg).min(17)].wrapping_add(1),
                3 => rec[(arg).min(17)] = rec[(arg).min(17)].wrapping_sub(1),
                4 => match arg {
                    0 => {
                        let dst = (b(si) as usize).min(17);
                        si += 1;
                        let v = w(si);
                        si += 2;
                        rec[dst] = v;
                    }
                    1 => {
                        let dst = (b(si) as usize).min(17);
                        si += 1;
                        let src = (b(si) as usize).min(17);
                        si += 1;
                        rec[dst] = rec[src];
                    }
                    2 => {
                        let dst = (b(si) as usize).min(17);
                        si += 1;
                        rec[dst] = 1;
                    }
                    3 => {
                        let dst = (b(si) as usize).min(17);
                        si += 1;
                        rec[dst] = 0;
                    }
                    _ => {}
                },
                5 => match arg {
                    0 => {
                        left = w(si);
                        si += 2;
                        right = rec[(b(si) as usize).min(17)];
                        si += 1;
                    }
                    1 => {
                        left = rec[(b(si) as usize).min(17)];
                        si += 1;
                        right = rec[(b(si) as usize).min(17)];
                        si += 1;
                    }
                    2 => {
                        right = rec[(b(si) as usize).min(17)];
                        si += 1;
                        left = w(si);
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
                        6 => true,
                        _ => false,
                    };
                    if ok {
                        si = w(si) as usize;
                    } else {
                        si += 2;
                    }
                }
                7 => {
                    si -= 1;
                    rec[7] = (si + 2) as u16;
                    si = w(si) as usize;
                }
                8 => si = rec[7] as usize,
                9 => {
                    rec[8] = 1;
                    si -= 1;
                }
                10 => break,
                11 => {
                    rec[0] = 1;
                    rec[2] = 0;
                    break;
                }
                12 => {
                    let dst = (b(si) as usize).min(17);
                    si += 1;
                    let (limit, add) = match arg {
                        0 => {
                            let l = w(si);
                            si += 2;
                            let a = w(si);
                            si += 2;
                            (l, a)
                        }
                        1 => {
                            let l = w(si);
                            si += 2;
                            let a = rec[(b(si) as usize).min(17)];
                            si += 1;
                            (l, a)
                        }
                        2 => {
                            let l = rec[(b(si) as usize).min(17)];
                            si += 1;
                            let a = w(si);
                            si += 2;
                            (l, a)
                        }
                        _ => {
                            let l = rec[(b(si) as usize).min(17)];
                            si += 1;
                            let a = rec[(b(si) as usize).min(17)];
                            si += 1;
                            (l, a)
                        }
                    };
                    let r = self.random(limit);
                    self.records[idx].words[dst] = r.wrapping_add(add);
                }
                13 => {
                    if rec[(arg).min(17)] == 0 {
                        si += 2;
                    } else {
                        rec[(arg).min(17)] -= 1;
                        if rec[(arg).min(17)] != 0 {
                            si = w(si) as usize;
                        } else {
                            si += 2;
                        }
                    }
                }
                15 | 16 => {
                    let cnt = b(si) as u32;
                    si += 1;
                    rec[(arg).min(17)] = if op == 15 { rec[(arg).min(17)].wrapping_shl(cnt) } else { rec[(arg).min(17)].wrapping_shr(cnt) };
                }
                17..=19 => {
                    let dst = (b(si) as usize).min(17);
                    si += 1;
                    let v = match arg {
                        0 => {
                            let v = w(si);
                            si += 2;
                            v
                        }
                        1 => {
                            let v = rec[(b(si) as usize).min(17)];
                            si += 1;
                            v
                        }
                        _ => 0,
                    };
                    match op {
                        17 => rec[dst] ^= v,
                        18 => rec[dst] &= v,
                        _ => rec[dst] |= v,
                    }
                }
                _ => {}
            }
        }
        self.dgroup = dg;
        self.records[idx].words[8]
    }
}
