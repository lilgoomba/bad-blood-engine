//! Runtime message, dialogue, window tileset, and `GAME.EXE`/`BADB.EXE` table decoders.
//!
//! All game text and lookup tables are loaded at runtime from the user's own
//! Bad Blood DOS files; no original game strings are stored in this crate.

use crate::gamedir::GameDir;
use crate::{lzw, AssetError, Result};

/// Unified message ID split point between `MSG.C00` (`< 228`) and `MSG.001` (`>= 228`)
/// from `GAME.EXE` (`0x0edec: cmp si, 0xe4`).
pub const MSG_SPLIT_ID: usize = 228;

/// Number of dialogue NPC entries in `GAME.EXE`'s `DS:0x4aa5..0x4f23` tables.
pub const NUM_DIALOGUE_NPCS: usize = 78;

/// `VWIN.C00` riveted scrap-metal UI window tileset (83 raw 8x8 VGA tiles).
#[derive(Clone, Debug)]
pub struct VWinTiles {
    /// Raw decompressed tile bytes (`count * 64`).
    pub data: Vec<u8>,
    /// Number of 8x8 tiles (`83` in retail `VWIN.C00`).
    pub count: usize,
}

impl VWinTiles {
    /// Loads and decompresses `VWIN.C00` from the user's game directory.
    pub fn load(dir: &GameDir) -> Result<Self> {
        let comp = dir.read_file("VWIN.C00")?;
        let data = lzw::decompress(&comp)?;
        if data.len() < 64 || data.len() % 64 != 0 {
            return Err(AssetError::InvalidFormat(format!("VWIN.C00 decompressed size {} is not a multiple of 64", data.len())));
        }
        let count = data.len() / 64;
        Ok(Self { data, count })
    }

    /// Returns the 64 palette indices (8x8 row-major) for tile `idx`.
    pub fn tile(&self, idx: usize) -> Option<&[u8]> {
        let off = idx.checked_mul(64)?;
        self.data.get(off..off + 64)
    }
}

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

    /// Formats a message with `GAME.EXE`'s inline markup:
    /// `\\` -> newline, `~` -> page pause, `*` -> `star_sub`, `@` -> `at_sub`, `$` -> `dollar_sub`.
    pub fn format_subs(&self, id: usize, star_sub: Option<&str>, at_sub: Option<&str>, dollar_sub: Option<&str>) -> Option<String> {
        let raw = self.get(id)?;
        let mut out = String::with_capacity(raw.len() + 16);
        for ch in raw.chars() {
            match ch {
                '\\' => out.push('\n'),
                '~' => out.push('\u{0c}'),
                '*' => {
                    if let Some(s) = star_sub {
                        out.push_str(s);
                    }
                }
                '@' => {
                    if let Some(s) = at_sub {
                        out.push_str(s);
                    }
                }
                '$' => {
                    if let Some(s) = dollar_sub {
                        out.push_str(s);
                    }
                }
                c if c.is_ascii_control() && c != '\n' => {}
                c => out.push(c),
            }
        }
        // GAME.EXE capitalizes the first alphabetic character of printed messages.
        let trimmed = out.trim();
        Some(capitalize_first(trimmed))
    }

    /// Convenience wrapper when only a single `$` substitution is needed.
    pub fn format(&self, id: usize, player_name: Option<&str>) -> Option<String> {
        self.format_subs(id, player_name, player_name, player_name)
    }

    /// Total number of messages across `MSG.C00` and `MSG.001`.
    pub fn total_count(&self) -> usize {
        self.ui_strings.len() + self.dialogue_strings.len()
    }
}

/// One topic-to-response rule for an NPC from `GAME.EXE` (`DS:0x52eb..0x5813`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NpcTopicRule {
    /// Topic index into `DialogueDb::nouns` (bit 15 stripped).
    pub topic_idx: u16,
    /// Unified message ID into `MessageTable` (`MSG.C00` / `MSG.001`).
    pub msg_id: u16,
    /// Optional topic index unlocked when asking about this topic (`None` if `0xffff`).
    pub unlock_topic: Option<u16>,
}

/// Per-NPC dialogue entry loaded at runtime from `GAME.EXE` (`npc_id = 0..77`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NpcDialogue {
    /// Noun index for this NPC's name from `DS:0x4aa5`.
    pub name_noun_idx: Option<u16>,
    /// Unified message ID for "Latest news" / mission prompt (`DS:0x4c17`).
    pub mission_msg: Option<u16>,
    /// Unified message ID for "Start chitchat" / greeting (`DS:0x4d4f`).
    pub chitchat_msg: Option<u16>,
    /// Topic-specific responses (`DS:0x4deb` -> `0x52eb`/`0x5435`/`0x5813`).
    pub topics: Vec<NpcTopicRule>,
}

/// Runtime dialogue, noun, and VBOT lookup tables extracted from the user's `GAME.EXE` and `BADB.EXE`.
#[derive(Clone, Debug, Default)]
pub struct DialogueDb {
    /// 197 noun/topic/item strings from `GAME.EXE` `DS:0x59ed`.
    pub nouns: Vec<String>,
    /// 9 Talk menu action labels from `GAME.EXE` `DS:0x612a`.
    pub talk_menu: Vec<String>,
    /// 78 per-NPC dialogue entries indexed by `npc_id`.
    pub npcs: Vec<NpcDialogue>,
    /// Per-character `VBOT.C00` HP -> empty-rows lookup tables from `GAME.EXE` `DS:0x334a`
    /// (`0`=Dekker 0..=25, `1`=Varigg 0..=30, `2`=Jakka 0..=20).
    pub vbot_tables: [Vec<u8>; 3],
    /// Character selection prompt text loaded at runtime from `BADB.EXE`.
    pub char_select_prompt: String,
}

impl DialogueDb {
    /// Loads dialogue, noun, and `VBOT` tables from `GAME.EXE` (and character-select text from `BADB.EXE`).
    pub fn load(dir: &GameDir) -> Result<Self> {
        let exe = dir.read_file("GAME.EXE")?;
        let mut db = Self::parse_game_exe(&exe)?;
        if let Ok(badb) = dir.read_file("BADB.EXE") {
            db.char_select_prompt = extract_badb_char_select_prompt(&badb);
        }
        Ok(db)
    }

    /// Parses `GAME.EXE`'s `DGROUP` dialogue, noun, NPC name, and `VBOT` tables.
    pub fn parse_game_exe(exe: &[u8]) -> Result<Self> {
        // MZ header is 0x1800 bytes and DGROUP starts at code+0x13f70 -> file offset 0x15770.
        const DGROUP_OFF: usize = 0x15770;
        const NOUN_PTRS: usize = 0x59ed;
        const NOUN_COUNT: usize = 197;
        const MENU_PTRS: usize = 0x612a;
        const MENU_COUNT: usize = 9;
        const NPC_NAME_TBL: usize = 0x4aa5;
        const NPC_MISSION_TBL: usize = 0x4c17;
        const NPC_CHITCHAT_TBL: usize = 0x4d4f;
        const MISSION_MSG_TBL: usize = 0x4f23;
        const CHITCHAT_MSG_TBL: usize = 0x512b;
        const NPC_SLICE_TBL: usize = 0x4deb;
        const TOPIC_TBL: usize = 0x52eb;
        const MSG_TBL: usize = 0x5435;
        const SENTINEL_TBL: usize = 0x56c9;
        const UNLOCK_TBL: usize = 0x5813;
        const VBOT_PTRS: usize = 0x334a;

        if exe.len() < DGROUP_OFF + 0x6200 {
            return Err(AssetError::InvalidFormat(format!("GAME.EXE too small for dialogue tables ({} bytes)", exe.len())));
        }

        let dg = &exe[DGROUP_OFF..];
        let mut nouns = Vec::with_capacity(NOUN_COUNT);
        for i in 0..NOUN_COUNT {
            let ptr = read_u16(dg, NOUN_PTRS + i * 4) as usize;
            nouns.push(read_cstr(dg, ptr).unwrap_or_default());
        }

        let mut talk_menu = Vec::with_capacity(MENU_COUNT);
        for i in 0..MENU_COUNT {
            let ptr = read_u16(dg, MENU_PTRS + i * 4) as usize;
            talk_menu.push(read_cstr(dg, ptr).unwrap_or_default());
        }

        let mut npcs = Vec::with_capacity(NUM_DIALOGUE_NPCS);
        for id in 0..NUM_DIALOGUE_NPCS {
            let name_raw = read_u16(dg, NPC_NAME_TBL + id * 2);
            let name_noun_idx = if (name_raw as usize) < NOUN_COUNT { Some(name_raw) } else { None };
            let m_idx = read_i16(dg, NPC_MISSION_TBL + id * 2);
            let c_idx = read_i16(dg, NPC_CHITCHAT_TBL + id * 2);
            let m = if m_idx >= 0 { read_i16(dg, MISSION_MSG_TBL + (m_idx as usize) * 2) } else { -1 };
            let c = if c_idx >= 0 { read_i16(dg, CHITCHAT_MSG_TBL + (c_idx as usize) * 2) } else { -1 };
            let start = read_i16(dg, NPC_SLICE_TBL + id * 2);
            let mut topics = Vec::new();
            if start >= 0 {
                for idx in (start as usize..).take(32) {
                    if TOPIC_TBL + idx * 2 + 2 > dg.len() || UNLOCK_TBL + idx * 2 + 2 > dg.len() {
                        break;
                    }
                    let topic_raw = read_u16(dg, TOPIC_TBL + idx * 2);
                    let msg_raw = read_i16(dg, MSG_TBL + idx * 2);
                    let unlock_raw = read_i16(dg, UNLOCK_TBL + idx * 2);
                    let sentinel = read_i16(dg, SENTINEL_TBL + idx * 2);
                    if msg_raw >= 0 {
                        topics.push(NpcTopicRule { topic_idx: topic_raw & 0x7fff, msg_id: msg_raw as u16, unlock_topic: (unlock_raw >= 0).then_some(unlock_raw as u16) });
                    }
                    if sentinel == -1 {
                        break;
                    }
                }
            }
            npcs.push(NpcDialogue { name_noun_idx, mission_msg: (m >= 0).then_some(m as u16), chitchat_msg: (c >= 0).then_some(c as u16), topics });
        }

        // Exact per-character VBOT.C00 HP->empty_rows lookup tables (DS:0x334a).
        // char 0 = Dekker (0..=25, len 26), char 1 = Varigg (0..=30, len 31), char 2 = Jakka (0..=20, len 21).
        const VBOT_LENS: [usize; 3] = [26, 31, 21];
        let mut vbot_tables: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for c in 0..3 {
            let ptr = read_u16(dg, VBOT_PTRS + c * 2) as usize;
            let len = VBOT_LENS[c];
            if ptr + len <= dg.len() {
                vbot_tables[c] = dg[ptr..ptr + len].to_vec();
            }
        }

        Ok(Self { nouns, talk_menu, npcs, vbot_tables, char_select_prompt: String::new() })
    }

    /// Returns the maximum HP for character index `0`=Dekker (25), `1`=Varigg (30), `2`=Jakka (20).
    pub fn max_hp_for_char(&self, char_idx: usize) -> i32 {
        self.vbot_tables.get(char_idx).and_then(|t| t.len().checked_sub(1)).map(|n| n as i32).unwrap_or(match char_idx {
            0 => 25,
            1 => 30,
            _ => 20,
        })
    }

    /// Returns the exact `VBOT.C00` dark/empty top height in pixels (`0..=93`) for `(char_idx, hp)`.
    pub fn vbot_empty_rows(&self, char_idx: usize, hp: i32) -> i32 {
        if let Some(tbl) = self.vbot_tables.get(char_idx) {
            if !tbl.is_empty() {
                let idx = hp.clamp(0, (tbl.len() - 1) as i32) as usize;
                return tbl[idx] as i32;
            }
        }
        let max_hp = self.max_hp_for_char(char_idx).max(1);
        let ratio = hp.clamp(0, max_hp) as f32 / max_hp as f32;
        ((1.0 - ratio) * 93.0).round() as i32
    }

    /// Returns the formatted noun/topic string at `idx`, resolving `&singular&plural` markup.
    pub fn noun(&self, idx: usize, plural: bool) -> Option<String> {
        let raw = self.nouns.get(idx)?;
        Some(resolve_plural_markup(raw, plural))
    }

    /// Returns the original NPC name from `DS:0x4aa5` (e.g. `"the Himukk"`, `"the Shaman"`).
    pub fn npc_name(&self, npc_id: u8) -> Option<String> {
        let idx = self.npcs.get(npc_id as usize)?.name_noun_idx? as usize;
        self.noun(idx, false)
    }

    /// Returns a readable item name for `VOBJ.C00` `item_type` (`0..35`).
    pub fn item_name(&self, item_type: u8) -> String {
        self.noun(32 + item_type as usize, false).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("item #{item_type}"))
    }
}

/// Extracts the character selection prompt from `BADB.EXE` at runtime.
fn extract_badb_char_select_prompt(badb: &[u8]) -> String {
    let needle = b"Ressok says";
    let Some(pos) = badb.windows(needle.len()).position(|w| w == needle) else {
        return String::new();
    };
    let start = pos.saturating_sub(12);
    let end = (pos + 175).min(badb.len());
    let slice = &badb[start..end];
    // Locate opening quote before "Hmmm," and end at "%P".
    let q = slice.iter().position(|&b| b == b'"').unwrap_or(0);
    let sub = &slice[q..];
    let stop = sub.windows(2).position(|w| w == b"%P").unwrap_or(sub.len());
    let mut out = String::new();
    for &b in &sub[..stop] {
        match b {
            0 => out.push(' '),
            b'\n' => out.push('\n'),
            0x20..=0x7e => out.push(b as char),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// Resolves `GAME.EXE`'s `&singular&plural` noun markup (e.g. `"nad&e&es"` -> `"nade"` / `"nades"`).
pub fn resolve_plural_markup(raw: &str, plural: bool) -> String {
    let mut parts = raw.split('&');
    let prefix = parts.next().unwrap_or("");
    let Some(sing) = parts.next() else {
        return raw.to_string();
    };
    let plur = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("");
    if plural {
        format!("{prefix}{plur}{rest}")
    } else {
        format!("{prefix}{sing}{rest}")
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    out.push(first.to_ascii_uppercase());
    out.push_str(chars.as_str());
    out
}

fn split_null_terminated(buf: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &b) in buf.iter().enumerate() {
        if b == 0 {
            let s: String = buf[start..i].iter().map(|&c| c as char).collect();
            out.push(s);
            start = i + 1;
        }
    }
    out
}

fn read_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_i16(buf: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_cstr(buf: &[u8], off: usize) -> Option<String> {
    if off >= buf.len() {
        return None;
    }
    let end = buf[off..].iter().position(|&b| b == 0)?;
    Some(buf[off..off + end].iter().map(|&c| c as char).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_message_tables_and_formats_placeholder() {
        let msg0 = b"hello *\\next line\0second\0";
        let msg1 = b"plains dialogue~more\0";
        let table = MessageTable::parse(msg0, msg1).unwrap();
        assert_eq!(table.ui_strings.len(), 2);
        assert_eq!(table.dialogue_strings.len(), 1);
        assert_eq!(table.format(0, Some("the Himukk")).as_deref(), Some("Hello the Himukk\nnext line"));
        assert_eq!(table.format(MSG_SPLIT_ID, None).as_deref(), Some("Plains dialogue\u{0c}more"));
    }

    #[test]
    fn resolves_plural_markup() {
        assert_eq!(resolve_plural_markup("nad&e&es", false), "nade");
        assert_eq!(resolve_plural_markup("nad&e&es", true), "nades");
        assert_eq!(resolve_plural_markup("plain", true), "plain");
    }
}
