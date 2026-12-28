//! Runtime message and dialogue decoders for `MSG.C00`, `MSG.001`, and `GAME.EXE`.
//!
//! All game text is loaded at runtime from the user's own Bad Blood DOS files;
//! no original game strings are stored in this crate.
//!
//! Layout decoded from `GAME.EXE`:
//! - `MSG.C00` (LZW-compressed): 228 null-terminated ASCII strings (IDs `0..=227`, `0x00..=0xe3`).
//! - `MSG.001` (uncompressed): 291 null-terminated ASCII strings (IDs `228..=518`, `0xe4..=0x206`).
//! - `GAME.EXE` `DGROUP` (`0x13f70`):
//!   - `DS:0x59ed`: 197 far-pointer strings (actions, monster names, item names, conversation topics).
//!   - `DS:0x612a`: 9 far-pointer Talk menu labels.
//!   - `DS:0x4c17` / `0x4d4f` / `0x4deb`: 78-entry per-NPC mission, chitchat, and topic-slice tables.

use crate::gamedir::GameDir;
use crate::{lzw, AssetError, Result};

/// Unified message ID split point between `MSG.C00` (`< 228`) and `MSG.001` (`>= 228`)
/// from `GAME.EXE` (`0x0edec: cmp si, 0xe4`).
pub const MSG_SPLIT_ID: usize = 228;

/// Number of dialogue NPC entries in `GAME.EXE`'s `DS:0x4b7b..0x4f23` tables.
pub const NUM_DIALOGUE_NPCS: usize = 78;

/// Unified runtime message table loaded from `MSG.C00` and `MSG.001`.
#[derive(Clone, Debug, Default)]
pub struct MessageTable {
    /// Strings `0..MSG_SPLIT_ID` from `MSG.C00`.
    pub ui_strings: Vec<String>,
    /// Strings `MSG_SPLIT_ID..` from `MSG.001`.
    pub dialogue_strings: Vec<String>,
}

impl MessageTable {
    /// Loads `MSG.C00` (LZW) and `MSG.001` (uncompressed) from the user's game directory.
    pub fn load(dir: &GameDir) -> Result<Self> {
        let msg0_comp = dir.read_file("MSG.C00")?;
        let msg0_raw = lzw::decompress(&msg0_comp)?;
        let msg1_raw = dir.read_file("MSG.001")?;
        Self::parse(&msg0_raw, &msg1_raw)
    }

    /// Parses decompressed `MSG.C00` and raw `MSG.001` null-terminated string buffers.
    pub fn parse(msg0_raw: &[u8], msg1_raw: &[u8]) -> Result<Self> {
        let ui_strings = split_null_terminated(msg0_raw);
        let dialogue_strings = split_null_terminated(msg1_raw);
        if ui_strings.is_empty() {
            return Err(AssetError::InvalidFormat("MSG.C00 contained no strings".into()));
        }
        Ok(Self { ui_strings, dialogue_strings })
    }

    /// Looks up a message by `GAME.EXE`'s unified message ID (`0..228` in `MSG.C00`, `>=228` in `MSG.001`).
    pub fn get(&self, id: usize) -> Option<&str> {
        if id < MSG_SPLIT_ID {
            self.ui_strings.get(id).map(String::as_str)
        } else {
            self.dialogue_strings.get(id - MSG_SPLIT_ID).map(String::as_str)
        }
    }

    /// Returns a display-cleaned message with `*` replaced by `subject` (if any).
    pub fn format(&self, id: usize, subject: Option<&str>) -> Option<String> {
        let raw = self.get(id)?;
        let cleaned: String = raw.chars().filter(|&c| c == '\n' || (c as u32) >= 0x20).collect();
        let trimmed = cleaned.trim().to_string();
        if let Some(sub) = subject {
            Some(trimmed.replace('*', sub))
        } else {
            Some(trimmed)
        }
    }

    pub fn total_len(&self) -> usize {
        self.ui_strings.len() + self.dialogue_strings.len()
    }
}

/// One topic -> response mapping for an NPC, decoded from `GAME.EXE` (`DS:0x4deb`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopicResponse {
    /// Topic string index into `DialogueDb::nouns` (`DS:0x52eb & 0x7fff`).
    pub topic_id: usize,
    /// Unified message ID into `MessageTable` (`DS:0x5435`).
    pub msg_id: usize,
    /// Optional new topic ID unlocked when this response is heard (`DS:0x5813`).
    pub unlock_topic: Option<usize>,
}

/// One greeting/chitchat or mission/news line for an NPC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NpcLine {
    /// Base unified message ID (`DS:0x512b` or `DS:0x4f23`).
    pub base_msg_id: usize,
    /// If true, `GAME.EXE` indexes by `base_idx + char_idx` (Varigg/Jakka/Dekker variants).
    pub per_character: bool,
    /// Optional topic unlocked when this line is spoken.
    pub unlock_topic: Option<usize>,
}

/// Per-NPC dialogue links decoded at runtime from `GAME.EXE`.
#[derive(Clone, Debug, Default)]
pub struct NpcDialogue {
    pub npc_id: usize,
    pub chitchat: Option<NpcLine>,
    pub mission: Option<NpcLine>,
    pub topics: Vec<TopicResponse>,
}

/// Runtime dialogue and noun database loaded from the user's `GAME.EXE`.
#[derive(Clone, Debug, Default)]
pub struct DialogueDb {
    /// 197 nouns/item names/topics from `DS:0x59ed`.
    pub nouns: Vec<String>,
    /// Talk menu labels from `DS:0x612a`.
    pub talk_menu: Vec<String>,
    /// 78 per-NPC dialogue records (`npc_id = 0..77`).
    pub npcs: Vec<NpcDialogue>,
    /// Character-specific chitchat/mission message lookup tables for `per_character` lines.
    chitchat_msgs: Vec<u16>,
    chitchat_unlocks: Vec<i16>,
    mission_msgs: Vec<u16>,
    mission_unlocks: Vec<i16>,
}

impl DialogueDb {
    /// Loads the dialogue & noun tables at runtime from the user's `GAME.EXE`.
    pub fn load(dir: &GameDir) -> Result<Self> {
        let exe = dir.read_file("GAME.EXE")?;
        Self::parse_game_exe(&exe)
    }

    /// Parses `GAME.EXE`'s `DGROUP` (`0x13f70`) dialogue and string pointer tables.
    pub fn parse_game_exe(exe: &[u8]) -> Result<Self> {
        if exe.len() < 0x20 || &exe[0..2] != b"MZ" {
            return Err(AssetError::InvalidFormat("GAME.EXE missing MZ header".into()));
        }
        let hdr_para = u16::from_le_bytes([exe[8], exe[9]]) as usize;
        let img_start = hdr_para * 16;
        const DGROUP_OFF: usize = 0x13f70;
        const DGROUP_SEG: u16 = 0x13f7;

        let ds_start = img_start + DGROUP_OFF;
        if exe.len() < ds_start + 0x6900 {
            return Err(AssetError::InvalidFormat("GAME.EXE image too small for v2.3 DGROUP tables".into()));
        }
        let ds = &exe[ds_start..];

        // 1. Master noun/item/topic far-pointer table at DS:0x59ed
        let mut nouns = Vec::new();
        for i in 0..400usize {
            let p = 0x59ed + i * 4;
            if p + 4 > ds.len() {
                break;
            }
            let off = read_u16(ds, p) as usize;
            let seg = read_u16(ds, p + 2);
            if seg != DGROUP_SEG || off >= ds.len() {
                break;
            }
            nouns.push(read_cstr(ds, off));
        }

        // 2. Talk menu labels at DS:0x612a (9 entries)
        let mut talk_menu = Vec::new();
        for i in 0..9usize {
            let p = 0x612a + i * 4;
            let off = read_u16(ds, p) as usize;
            let seg = read_u16(ds, p + 2);
            if seg == DGROUP_SEG && off < ds.len() {
                talk_menu.push(read_cstr(ds, off));
            }
        }

        // 3. Raw lookup arrays for chitchat (0x512b/0x519b/0x520b) and mission (0x4f23/0x4f85/0x4fe7)
        let chitchat_msgs = read_u16_slice(ds, 0x512b, 56);
        let chitchat_unlocks = read_i16_slice(ds, 0x519b, 56);
        let chitchat_per_char = read_i16_slice(ds, 0x520b, 56);

        let mission_msgs = read_u16_slice(ds, 0x4f23, 49);
        let mission_unlocks = read_i16_slice(ds, 0x4f85, 49);
        let mission_per_char = read_i16_slice(ds, 0x4fe7, 49);

        // 4. Per-NPC dialogue descriptors (78 NPCs)
        let mut npcs = Vec::with_capacity(NUM_DIALOGUE_NPCS);
        for id in 0..NUM_DIALOGUE_NPCS {
            let chit_idx = read_i16(ds, 0x4d4f + id * 2);
            let chitchat = if chit_idx >= 0 && (chit_idx as usize) < chitchat_msgs.len() {
                let ci = chit_idx as usize;
                let u = chitchat_unlocks[ci];
                Some(NpcLine { base_msg_id: ci, per_character: chitchat_per_char[ci] != -1, unlock_topic: if u >= 0 { Some((u & 0x7fff) as usize) } else { None } })
            } else {
                None
            };

            let miss_idx = read_i16(ds, 0x4c17 + id * 2);
            let mission = if miss_idx >= 0 && (miss_idx as usize) < mission_msgs.len() {
                let mi = miss_idx as usize;
                let u = mission_unlocks[mi];
                Some(NpcLine { base_msg_id: mi, per_character: mission_per_char[mi] != -1, unlock_topic: if u >= 0 { Some((u & 0x7fff) as usize) } else { None } })
            } else {
                None
            };

            // Topic->response slice starting at DS:0x4deb[id], terminated when DS:0x56c9[ti] == -1
            let mut topics = Vec::new();
            let start = read_i16(ds, 0x4deb + id * 2);
            if start >= 0 {
                for ti in (start as usize..).take(32) {
                    if 0x5813 + ti * 2 + 2 > ds.len() {
                        break;
                    }
                    let topic_raw = read_u16(ds, 0x52eb + ti * 2);
                    let msg_id = read_u16(ds, 0x5435 + ti * 2) as usize;
                    let unlock_raw = read_i16(ds, 0x5813 + ti * 2);
                    let cont = read_i16(ds, 0x56c9 + ti * 2);
                    let topic_id = (topic_raw & 0x7fff) as usize;
                    if topic_id > 0 && topic_id < nouns.len() {
                        topics.push(TopicResponse { topic_id, msg_id, unlock_topic: if unlock_raw != -1 { Some((unlock_raw as u16 & 0x7fff) as usize) } else { None } });
                    }
                    if cont == -1 {
                        break;
                    }
                }
            }

            npcs.push(NpcDialogue { npc_id: id, chitchat, mission, topics });
        }

        Ok(Self { nouns, talk_menu, npcs, chitchat_msgs, chitchat_unlocks, mission_msgs, mission_unlocks })
    }

    /// Formats a noun entry from `DS:0x59ed`, resolving Bad Blood's `&singular&plural` syntax
    /// (e.g. `"batter&y&ies"` -> `"battery"` or `"batteries"`).
    pub fn noun(&self, idx: usize, plural: bool) -> Option<String> {
        let raw = self.nouns.get(idx)?;
        Some(resolve_plural(raw, plural))
    }

    /// Returns a display name for an item type (`0..35`), falling back gracefully if unavailable.
    pub fn item_name(&self, item_type: u8) -> String {
        // Item nouns occupy DS:0x59ed indices 32..68 in GAME.EXE
        self.noun(32 + item_type as usize, false).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("item #{item_type}"))
    }

    /// Returns a display name for a monster type (`0..26`).
    pub fn monster_name(&self, monster_type: u8) -> String {
        self.noun(9 + monster_type as usize, false).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("creature #{monster_type}"))
    }

    /// Resolves an NPC's chitchat/greeting `(msg_id, unlock_topic)` for a given playable character (`0..=2`).
    pub fn chitchat_for(&self, npc_id: usize, char_idx: usize) -> Option<(usize, Option<usize>)> {
        let line = self.npcs.get(npc_id)?.chitchat?;
        let idx = line.base_msg_id + if line.per_character { char_idx.min(2) } else { 0 };
        let msg_id = *self.chitchat_msgs.get(idx)? as usize;
        let u = *self.chitchat_unlocks.get(idx)?;
        let unlock = if u >= 0 { Some((u & 0x7fff) as usize) } else { None };
        Some((msg_id, unlock))
    }

    /// Resolves an NPC's mission/news `(msg_id, unlock_topic)` for a given playable character (`0..=2`).
    pub fn mission_for(&self, npc_id: usize, char_idx: usize) -> Option<(usize, Option<usize>)> {
        let line = self.npcs.get(npc_id)?.mission?;
        let idx = line.base_msg_id + if line.per_character { char_idx.min(2) } else { 0 };
        let msg_id = *self.mission_msgs.get(idx)? as usize;
        let u = *self.mission_unlocks.get(idx)?;
        let unlock = if u >= 0 { Some((u & 0x7fff) as usize) } else { None };
        Some((msg_id, unlock))
    }

    /// Looks up an NPC's response for a specific topic ID.
    pub fn topic_response(&self, npc_id: usize, topic_id: usize) -> Option<TopicResponse> {
        self.npcs.get(npc_id)?.topics.iter().copied().find(|t| t.topic_id == topic_id)
    }

    /// Returns all topic IDs an NPC has specific responses for.
    pub fn npc_topics(&self, npc_id: usize) -> &[TopicResponse] {
        self.npcs.get(npc_id).map_or(&[], |n| n.topics.as_slice())
    }
}

/// Resolves Bad Blood's `&singular&plural` markup in noun strings.
pub fn resolve_plural(raw: &str, plural: bool) -> String {
    let mut parts = raw.split('&');
    let head = parts.next().unwrap_or("");
    let Some(sing) = parts.next() else {
        return raw.to_string();
    };
    let plur = parts.next().unwrap_or("");
    let tail = parts.next().unwrap_or("");
    if plural {
        format!("{head}{plur}{tail}")
    } else {
        format!("{head}{sing}{tail}")
    }
}

fn split_null_terminated(raw: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for slice in raw.split(|&b| b == 0) {
        if slice.is_empty() && !out.is_empty() {
            continue;
        }
        let s: String = slice.iter().map(|&b| b as char).collect();
        out.push(s);
    }
    // Remove trailing empty terminator if present
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

fn read_cstr(buf: &[u8], off: usize) -> String {
    let end = buf[off..].iter().position(|&b| b == 0).map_or(buf.len(), |n| off + n);
    buf[off..end].iter().map(|&b| b as char).collect()
}

#[inline]
fn read_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn read_i16(buf: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_u16_slice(buf: &[u8], off: usize, count: usize) -> Vec<u16> {
    (0..count).map(|i| read_u16(buf, off + i * 2)).collect()
}

fn read_i16_slice(buf: &[u8], off: usize, count: usize) -> Vec<i16> {
    (0..count).map(|i| read_i16(buf, off + i * 2)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_message_tables_and_formats_placeholder() {
        let mut msg0 = Vec::new();
        for i in 0..MSG_SPLIT_ID {
            msg0.extend_from_slice(format!("ui_{i} *").as_bytes());
            msg0.push(0);
        }
        let msg1 = b"hello plains\0second line\0";
        let tbl = MessageTable::parse(&msg0, msg1).expect("valid msg tables");
        assert_eq!(tbl.ui_strings.len(), MSG_SPLIT_ID);
        assert_eq!(tbl.dialogue_strings.len(), 2);
        assert_eq!(tbl.format(3, Some("Innok")).as_deref(), Some("ui_3 Innok"));
        assert_eq!(tbl.get(MSG_SPLIT_ID), Some("hello plains"));
        assert_eq!(tbl.get(MSG_SPLIT_ID + 1), Some("second line"));
    }

    #[test]
    fn resolves_plural_markup() {
        assert_eq!(resolve_plural("batter&y&ies", false), "battery");
        assert_eq!(resolve_plural("batter&y&ies", true), "batteries");
        assert_eq!(resolve_plural("knife", false), "knife");
    }
}
