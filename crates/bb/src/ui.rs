//! Authentic Bad Blood UI rendering: `VBOT.C00` bottle meter, `VWIN.C00`
//! riveted scrap-metal windows, and `BADB.EXE`/`INTRO.SHP` character selection.

use bb_assets::font::Font8x8;
use bb_assets::msg::{DialogueDb, VWinTiles};
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;

pub const SCREEN_W: usize = 320;
pub const SCREEN_H: usize = 200;

/// User-approved slightly larger game viewport inside the Populux TV frame.
pub const TV_X: usize = 16;
pub const TV_Y: usize = 16;
pub const TV_W: usize = 198;
pub const TV_H: usize = 118;

/// Character selection order matching `BADB.EXE` left-to-right portrait layout:
/// `(char_idx_in_vpc, pointing_hand_x)`.
/// - Slot 0: Dekker (`VPC.C00`, `char_idx = 0`, max HP 25, hand x = 63)
/// - Slot 1: Jakka  (`VPC.C02`, `char_idx = 2`, max HP 20, hand x = 108)
/// - Slot 2: Varigg (`VPC.C01`, `char_idx = 1`, max HP 30, hand x = 157)
pub const CHAR_SELECT_ORDER: [(usize, i32); 3] = [(0, 63), (2, 108), (1, 157)];

/// Draws the `VBOT.C00` health bottle gauge on the right side of the Populux TV,
/// using `GAME.EXE`'s exact `DS:0x334a` per-character lookup table (`0xe616`).
///
/// `VBOT.C00` shape `0` (empty dark glass) covers `y = 89..=89 + empty_rows`
/// and shape `1` (bright green liquid) covers `y = 90 + empty_rows..=184`.
pub fn draw_vbot_meter(rgb: &mut [u8], vbot: &ShapeTable, pal: &Palette, dialogue: &DialogueDb, char_idx: usize, hp: i32) {
    if vbot.len() < 2 {
        return;
    }
    const ANCHOR_X: i32 = 300;
    const ANCHOR_Y: i32 = 137;
    const TOP_Y: i32 = 89;
    const BOT_Y: i32 = 184;

    let empty_rows = dialogue.vbot_empty_rows(char_idx, hp).clamp(0, 95);
    let split_y = TOP_Y + empty_rows;

    if empty_rows > 0 {
        let h = (split_y.min(BOT_Y) - TOP_Y + 1).max(0);
        let _ = vbot.blit_rgb_clipped(0, pal, rgb, SCREEN_W, SCREEN_H, ANCHOR_X, ANCHOR_Y, 0, TOP_Y, SCREEN_W as i32, h);
    }
    if split_y < BOT_Y {
        let y0 = (split_y + 1).max(TOP_Y);
        let h = (BOT_Y - y0 + 1).max(0);
        let _ = vbot.blit_rgb_clipped(1, pal, rgb, SCREEN_W, SCREEN_H, ANCHOR_X, ANCHOR_Y, 0, y0, SCREEN_W as i32, h);
    }
}

/// Renders the authentic `BADB.EXE` character selection screen using `TITLE1.SHP`,
/// `INTRO.SHP` shape 29 (Dekker, Jakka, Varigg, Ressok), `INTRO.SHP` shape 35
/// (pointing hand cursor), and runtime prompt text from `BADB.EXE`.
pub fn render_char_select(rgb: &mut [u8], title1: Option<&ShapeTable>, intro: Option<&ShapeTable>, tpal: &Palette, intropal: &Palette, font: &Font8x8, dialogue: &DialogueDb, select_slot: usize) {
    rgb.fill(0);

    // 1. Desert plains backdrop (TITLE1.SHP with TITLEPAL.VGA)
    if let Some(bg) = title1 {
        let _ = bg.blit_rgb(0, tpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
    }

    // 2. Black backing rect + Portrait panel (INTRO.SHP shape 28 at (41, 10)) and pointing hand (shape 35)
    for y in 10..98 {
        for x in 41..280 {
            let off = (y * SCREEN_W + x) * 3;
            rgb[off] = 0;
            rgb[off + 1] = 0;
            rgb[off + 2] = 0;
        }
    }
    if let Some(intro_tbl) = intro {
        let _ = intro_tbl.blit_rgb(28, intropal, rgb, SCREEN_W, SCREEN_H, 41, 10);
        let (_, hand_x) = CHAR_SELECT_ORDER[select_slot % 3];
        let _ = intro_tbl.blit_rgb(35, intropal, rgb, SCREEN_W, SCREEN_H, hand_x, 89);
    }

    // 3. Runtime prompt text from BADB.EXE in dark blue (INTROPAL[72])
    let fg = intropal.rgb[72];
    let prompt = if !dialogue.char_select_prompt.is_empty() { dialogue.char_select_prompt.as_str() } else { "Select your character (Left/Right, Enter)." };
    let mut y = 108i32;
    // Line breaks follow the original BADB.EXE character-select screen.
    // The stored prompt has no usable line breaks, so the observed breaks are applied here.
    let _ = prompt;
    let lines = [
        "\"Hmmm,\"      Ressok      says",
        "thoughtfully, \"I hear smarts in",
        "what each of you says. Which tuff",
        "do I send?",
        "",
        "(Select the tuff that Ressok",
        "should send to avert the coming",
        "war.)",
    ];
    for line in lines {
        if line.is_empty() {
            y += 8;
            continue;
        }
        if y + 8 > SCREEN_H as i32 {
            break;
        }
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 8, y, line, fg, None);
        y += 9;
    }
}

/// Draws an authentic `VWIN.C00` riveted scrap-metal window at 8x8 tile coordinates
/// `(tx, ty)` of size `(tw, th)` tiles (matching `GAME.EXE`'s window blitter).
pub fn draw_vwin_box(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, tx: usize, ty: usize, tw: usize, th: usize) {
    if tw < 2 || th < 2 {
        return;
    }
    const TOP_MID: [usize; 6] = [60, 45, 62, 41, 64, 36];
    const BOT_MID: [usize; 6] = [72, 50, 74, 48, 76, 71];
    const LEFT_MID: [usize; 6] = [77, 78, 79, 80, 81, 67];
    const RIGHT_MID: [usize; 6] = [65, 66, 67, 68, 69, 70];
    const FILL_TILES: [usize; 12] = [22, 22, 22, 0, 22, 8, 22, 9, 14, 15, 22, 20];

    for row in 0..th {
        for col in 0..tw {
            let tile_idx = if row == 0 {
                if col == 0 {
                    37
                } else if col == 1 && tw > 3 {
                    38
                } else if col + 1 == tw {
                    44
                } else if col + 2 == tw && tw > 3 {
                    43
                } else {
                    TOP_MID[(col.saturating_sub(2)) % TOP_MID.len()]
                }
            } else if row + 1 == th {
                if col == 0 {
                    51
                } else if col == 1 && tw > 3 {
                    52
                } else if col + 1 == tw {
                    54
                } else if col + 2 == tw && tw > 3 {
                    53
                } else {
                    BOT_MID[(col.saturating_sub(2)) % BOT_MID.len()]
                }
            } else if col == 0 {
                LEFT_MID[(row - 1) % LEFT_MID.len()]
            } else if col + 1 == tw {
                RIGHT_MID[(row - 1) % RIGHT_MID.len()]
            } else {
                let h = (tx + col).wrapping_mul(7) ^ (ty + row).wrapping_mul(13);
                FILL_TILES[h % FILL_TILES.len()]
            };

            blit_vwin_tile(rgb, vwin, pal, tile_idx, (tx + col) * 8, (ty + row) * 8);
        }
    }
}

fn blit_vwin_tile(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, tile_idx: usize, px: usize, py: usize) {
    let Some(tile) = vwin.tile(tile_idx) else { return };
    for y in 0..8 {
        let dy = py + y;
        if dy >= SCREEN_H {
            break;
        }
        for x in 0..8 {
            let dx = px + x;
            if dx >= SCREEN_W {
                break;
            }
            let c = pal.rgb[tile[y * 8 + x] as usize];
            let off = (dy * SCREEN_W + dx) * 3;
            rgb[off] = c[0];
            rgb[off + 1] = c[1];
            rgb[off + 2] = c[2];
        }
    }
}

/// Columns available for text inside the bottom message window, matching the
/// original's wrap of about 20 characters (`"the Plains. Some say"`).
pub const MSG_COLS: usize = 20;
/// Text rows in the bottom message window. When more text follows, five rows
/// are used and the sixth shows the red `more...` prompt.
pub const MSG_ROWS: usize = 6;

/// Capitalizes the first letter of each sentence, as `GAME.EXE` does when printing dialogue.
pub fn capitalize_sentences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cap = true;
    for c in text.chars() {
        if cap && c.is_ascii_alphabetic() {
            out.push(c.to_ascii_uppercase());
            cap = false;
        } else {
            out.push(c);
            if matches!(c, '.' | '!' | '?') {
                cap = true;
            }
        }
    }
    out
}

/// Wraps a message into display lines (about 20 columns), preserving explicit newlines.
pub fn message_lines(text: &str) -> Vec<String> {
    let text = capitalize_sentences(text);
    let mut lines = Vec::new();
    for para in text.replace('\u{0c}', "\n").split('\n') {
        let wrapped = wrap_text(para, MSG_COLS);
        if wrapped.is_empty() {
            lines.push(String::new());
        } else {
            lines.extend(wrapped);
        }
    }
    lines
}

/// Splits wrapped lines into pages. A page holds 6 lines when it is the last
/// page, otherwise 5 lines plus the `more...` prompt.
pub fn message_pages(lines: &[String]) -> Vec<(usize, usize, bool)> {
    let mut pages = Vec::new();
    let mut i = 0usize;
    if lines.is_empty() {
        return pages;
    }
    while i < lines.len() {
        let remain = lines.len() - i;
        if remain <= MSG_ROWS {
            pages.push((i, lines.len(), false));
            break;
        }
        pages.push((i, i + MSG_ROWS - 1, true));
        i += MSG_ROWS - 1;
    }
    pages
}

/// Pages of a message. A `~` page pause (kept as U+000C by the message formatter)
/// ends the current page even when the window still has room.
pub fn message_page_ranges(text: &str) -> Vec<(Vec<String>, bool)> {
    let mut pages = Vec::new();
    let segments: Vec<&str> = text.split('\u{0c}').collect();
    for (si, seg) in segments.iter().enumerate() {
        let lines = message_lines(seg);
        let ranges = message_pages(&lines);
        if ranges.is_empty() {
            if si + 1 < segments.len() {
                pages.push((Vec::new(), true));
            }
            continue;
        }
        for (ri, (start, end, more)) in ranges.iter().enumerate() {
            let last_seg = si + 1 == segments.len();
            let more = *more || (!last_seg && ri + 1 == ranges.len());
            pages.push((lines[*start..*end].to_vec(), more));
        }
    }
    if pages.is_empty() {
        pages.push((Vec::new(), false));
    }
    pages
}

pub fn page_count(text: &str) -> usize {
    message_page_ranges(text).len().max(1)
}

/// Draws one page of a bottom-left `VWIN.C00` message window in black `FON.C00` text.
/// Long text pages instead of being clipped; a red `more...` marks a following page.
pub fn draw_vwin_message_box(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, font: &Font8x8, text: &str, page: usize) {
    let pages = message_page_ranges(text);
    let (shown_owned, more) = pages[page.min(pages.len() - 1)].clone();
    let shown = &shown_owned[..];
    let rows = shown.len() + usize::from(more);
    let max_len = shown.iter().map(|s| s.chars().count()).max().unwrap_or(8).max(if more { 7 } else { 0 });
    let tw = (max_len + 3).clamp(16, 23);
    let th = (rows + 2).clamp(4, 8);
    let ty = 25usize.saturating_sub(th);

    draw_vwin_box(rgb, vwin, pal, 1, ty, tw, th);
    let black = pal.rgb[0];
    let red = pal.rgb[54];
    for (i, line) in shown.iter().enumerate() {
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 16, ((ty + 1 + i) * 8) as i32, line, black, None);
    }
    if more {
        let label = "more...";
        let x = ((1 + tw / 2) * 8) as i32 - (label.len() as i32 * 8) / 2;
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, x, ((ty + 1 + shown.len()) * 8) as i32, label, red, None);
    }
}

/// Draws the original's small speech bubble (white oval, black outline, scribble
/// marks, tail toward the speaker) above a character at screen position `(sx, sy)`.
pub fn draw_speech_bubble(rgb: &mut [u8], pal: &Palette, sx: i32, sy: i32, player: bool) {
    let white = pal.rgb[15];
    let black = pal.rgb[0];
    let cx = if player { sx + 10 } else { sx - 6 };
    let cy = sy - 34;
    let rx = 16i32;
    let ry = 9i32;
    let put = |rgb: &mut [u8], x: i32, y: i32, c: [u8; 3]| {
        if x >= 0 && y >= 0 && (x as usize) < SCREEN_W && (y as usize) < SCREEN_H {
            let off = ((y as usize) * SCREEN_W + x as usize) * 3;
            rgb[off] = c[0];
            rgb[off + 1] = c[1];
            rgb[off + 2] = c[2];
        }
    };
    for y in -ry - 1..=ry + 1 {
        for x in -rx - 1..=rx + 1 {
            let nx = x as f32 / rx as f32;
            let ny = y as f32 / ry as f32;
            let d = nx * nx + ny * ny;
            if d <= 1.0 {
                put(rgb, cx + x, cy + y, white);
            } else if d <= 1.35 {
                put(rgb, cx + x, cy + y, black);
            }
        }
    }
    for (row, spans) in [(-4, &[(-9, -6), (-4, 2), (4, 8)][..]), (-1, &[(-11, -7), (-5, -1), (1, 6), (8, 11)][..]), (2, &[(-9, -3), (-1, 4), (6, 10)][..]), (5, &[(-6, -1), (1, 5)][..])] {
        for &(a, b) in spans {
            for x in a..=b {
                put(rgb, cx + x, cy + row, black);
            }
        }
    }
    let tail_dir = if player { -1 } else { 1 };
    for i in 0..7 {
        let tx = cx + tail_dir * (2 + i);
        let ty = cy + ry - 1 + i;
        put(rgb, tx, ty, white);
        put(rgb, tx - 1, ty, black);
        put(rgb, tx + 1, ty, black);
    }
}

/// Draws the authentic bottom-left `VWIN.C00` Inventory window (`x = 0..264, y = 136..`)
/// matching `GAME.EXE`'s "Here is your arsenal... / You are also carrying..." layout.
pub fn draw_vwin_inventory(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, font: &Font8x8, lines: &[String], page: usize) {
    let start = page.saturating_mul(6).min(lines.len().saturating_sub(1));
    let lines = &lines[start..];
    let visible = lines.len().min(6);
    let tw = 33usize;
    let th = (visible + 2).clamp(3, 8);
    let ty = 17usize; // y = 136

    draw_vwin_box(rgb, vwin, pal, 0, ty, tw, th);
    let black = pal.rgb[0];
    for (i, line) in lines.iter().take(visible).enumerate() {
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 8, ((ty + 1 + i) * 8) as i32, line, black, None);
    }
}

/// Draws `GAME.EXE`'s classic two-box bottom UI:
/// - Prompt box on the bottom-left (`x = 8..`, `y = 136..`) in black text.
/// - Choice menu box on the bottom-right (`y = 136..`) with black text and
///   **red** (`VPAL[54]`) highlighted selection.
pub fn draw_vwin_prompt_and_menu(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, font: &Font8x8, prompt: &str, items: &[String], selected: usize) {
    let black = pal.rgb[0];
    let red = pal.rgb[54];

    // 1. Left prompt box
    let p_lines = wrap_text(prompt, 19);
    let p_vis = p_lines.len().clamp(1, 4);
    let p_tw = 21usize;
    let p_th = (p_vis + 2).clamp(3, 6);
    draw_vwin_box(rgb, vwin, pal, 1, 17, p_tw, p_th);
    for (i, line) in p_lines.iter().take(p_vis).enumerate() {
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 16, ((18 + i) * 8) as i32, line, black, None);
    }

    // 2. Right choice menu box
    let max_vis = 6usize;
    let total = items.len();
    let scroll = if selected >= max_vis { selected + 1 - max_vis } else { 0 };
    let shown = total.saturating_sub(scroll).min(max_vis);
    let max_item_w = items.iter().skip(scroll).take(shown).map(|s| s.len()).max().unwrap_or(8);
    let m_tw = (max_item_w + 2).clamp(11, 18);
    let m_tx = 39usize.saturating_sub(m_tw);
    let m_th = (shown + 2).clamp(3, 8);
    let m_ty = if 17 + m_th > 25 { 25 - m_th } else { 17 };

    draw_vwin_box(rgb, vwin, pal, m_tx, m_ty, m_tw, m_th);
    for i in 0..shown {
        let idx = scroll + i;
        let fg = if idx == selected { red } else { black };
        let mut label = items[idx].clone();
        if idx == selected {
            let mut ch = label.chars();
            if let Some(c) = ch.next() {
                label = format!("{}{}", c.to_ascii_uppercase(), ch.as_str());
            }
        }
        let clipped: String = label.chars().take(m_tw.saturating_sub(2)).collect();
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, ((m_tx + 1) * 8) as i32, ((m_ty + 1 + i) * 8) as i32, &clipped, fg, None);
    }
}

/// Simple word-wrapper to `max_cols` characters per line.
pub fn wrap_text(text: &str, max_cols: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            if word.len() > max_cols {
                lines.push(word.chars().take(max_cols).collect());
            } else {
                cur.push_str(word);
            }
        } else if cur.len() + 1 + word.len() <= max_cols {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(std::mem::take(&mut cur));
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}
