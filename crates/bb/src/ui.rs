//! UI drawing primitives, word wrapping, `VBOT.C00` bottle HP meter,
//! Character Selection screen, and Populux TV CRT panels (Talk, Inventory, Examine, Use, Options).

use bb_assets::font::Font8x8;
use bb_assets::gam::DayPhase;
use bb_assets::gen::PLAYER_ANIM_SPEC;
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;
use bb_assets::world::Direction;

pub const SCREEN_W: usize = 320;
pub const SCREEN_H: usize = 200;

/// Inner CRT viewport of the Populux TV frame (kept at the slightly larger size by user preference).
pub const TV_X: usize = 16;
pub const TV_Y: usize = 16;
pub const TV_W: usize = 198;
pub const TV_H: usize = 118;

/// Exact `VBOT.C00` anchor & vertical range decoded from `GAME.EXE` (`0x0e635..0x0e70b`).
const VBOT_ANCHOR_X: i32 = 300;
const VBOT_ANCHOR_Y: i32 = 137;
const VBOT_TOP_Y: i32 = 89;
const VBOT_HEIGHT: i32 = 95;

/// Right-side Populux TV button highlight centers (T, I, E, U, O).
pub const BTN_COORDS: [(usize, usize); 5] = [
    (235, 75),  // T - Talk
    (235, 94),  // I - Inventory
    (235, 113), // E - Examine
    (235, 132), // U - Use
    (235, 151), // O - Options
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveButton {
    Talk = 0,
    Inventory = 1,
    Examine = 2,
    Use = 3,
    Options = 4,
}

/// Fills an RGB24 rectangle, clamped to framebuffer bounds.
#[allow(clippy::too_many_arguments)]
#[inline]
fn draw_txt(font: &Font8x8, rgb: &mut [u8], x: usize, y: usize, text: &str, fg: [u8; 3]) {
    font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, x as i32, y as i32, text, fg, None);
}

pub fn fill_rect(rgb: &mut [u8], w: usize, h: usize, x: usize, y: usize, rw: usize, rh: usize, color: [u8; 3]) {
    let x1 = (x + rw).min(w);
    let y1 = (y + rh).min(h);
    for py in y.min(h)..y1 {
        for px in x.min(w)..x1 {
            let idx = (py * w + px) * 3;
            rgb[idx] = color[0];
            rgb[idx + 1] = color[1];
            rgb[idx + 2] = color[2];
        }
    }
}

/// Draws a 1-pixel border rectangle.
#[allow(clippy::too_many_arguments)]
pub fn stroke_rect(rgb: &mut [u8], w: usize, h: usize, x: usize, y: usize, rw: usize, rh: usize, color: [u8; 3]) {
    if rw == 0 || rh == 0 {
        return;
    }
    fill_rect(rgb, w, h, x, y, rw, 1, color);
    fill_rect(rgb, w, h, x, y + rh - 1, rw, 1, color);
    fill_rect(rgb, w, h, x, y, 1, rh, color);
    fill_rect(rgb, w, h, x + rw - 1, y, 1, rh, color);
}

/// Draws a framed dark panel box inside the CRT or screen.
#[allow(clippy::too_many_arguments)]
pub fn draw_panel_box(rgb: &mut [u8], x: usize, y: usize, w: usize, h: usize, border: [u8; 3]) {
    fill_rect(rgb, SCREEN_W, SCREEN_H, x, y, w, h, [12, 14, 22]);
    stroke_rect(rgb, SCREEN_W, SCREEN_H, x, y, w, h, border);
    if w > 4 && h > 4 {
        stroke_rect(rgb, SCREEN_W, SCREEN_H, x + 1, y + 1, w - 2, h - 2, [38, 42, 58]);
    }
}

/// Draws a subtle highlight ring around the active Populux TV button (T/I/E/U/O).
pub fn draw_button_highlight(rgb: &mut [u8], btn: ActiveButton) {
    let (cx, cy) = BTN_COORDS[btn as usize];
    let x = cx.saturating_sub(8);
    let y = cy.saturating_sub(7);
    stroke_rect(rgb, SCREEN_W, SCREEN_H, x, y, 17, 15, [255, 224, 96]);
}

/// Draws the `VBOT.C00` health bottle meter on the right side of the Populux TV HUD.
///
/// Matches `GAME.EXE` (`0x0e635..0x0e70b`):
/// - Anchored at `(300, 137)`, spanning `y = 89..184` (95 px).
/// - Shape 0 = dark empty glass above `y_split`.
/// - Shape 1 = bright glowing green liquid at and below `y_split`.
pub fn draw_vbot_meter(vbot: &ShapeTable, pal: &Palette, rgb: &mut [u8], hp: i32, max_hp: i32) {
    let max_h = max_hp.max(1);
    let clamped_hp = hp.clamp(0, max_h);
    let filled_px = (clamped_hp * VBOT_HEIGHT) / max_h;
    let empty_px = VBOT_HEIGHT - filled_px;
    let y_split = VBOT_TOP_Y + empty_px;

    if empty_px > 0 {
        let _ = vbot.blit_rgb_clipped(0, pal, rgb, SCREEN_W, SCREEN_H, VBOT_ANCHOR_X, VBOT_ANCHOR_Y, 280, VBOT_TOP_Y, 40, empty_px);
    }
    if filled_px > 0 {
        let _ = vbot.blit_rgb_clipped(1, pal, rgb, SCREEN_W, SCREEN_H, VBOT_ANCHOR_X, VBOT_ANCHOR_Y, 280, y_split, 40, filled_px);
    }
}

/// Word-wraps text into lines of at most `max_cols` characters, honoring explicit newlines.
pub fn wrap_text(text: &str, max_cols: usize) -> Vec<String> {
    let cols = max_cols.max(4);
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if cur.is_empty() {
                if word.len() <= cols {
                    cur.push_str(word);
                } else {
                    for chunk in word.as_bytes().chunks(cols) {
                        lines.push(String::from_utf8_lossy(chunk).into_owned());
                    }
                }
            } else if cur.len() + 1 + word.len() <= cols {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(cur);
                cur = word.to_string();
            }
        }
        if !cur.is_empty() || para.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

/// Truncates a string to at most `max_chars` ASCII characters with a trailing `..` if needed.
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else if max_chars <= 2 {
        s.chars().take(max_chars).collect()
    } else {
        let mut out: String = s.chars().take(max_chars - 2).collect();
        out.push_str("..");
        out
    }
}

/// Renders the Character Selection screen (Vartak / Jak / Dekker) using `VPC.C00..02` sprites.
#[allow(clippy::too_many_arguments)]
pub fn render_char_select(font: &Font8x8, vpal: &Palette, vday_sky: Option<&ShapeTable>, pcs: &[Option<ShapeTable>; 3], selected: usize, tick: usize, rgb: &mut [u8]) {
    rgb.fill(10);
    if let Some(sky) = vday_sky {
        let _ = sky.blit_rgb(0, vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
    }
    draw_panel_box(rgb, 14, 14, 292, 172, [216, 176, 80]);

    draw_txt(font, rgb, 68, 22, "SELECT YOUR CHARACTER", [255, 228, 112]);
    draw_txt(font, rgb, 42, 34, "WHO WILL VENTURE ONTO THE PLAINS?", [192, 204, 224]);

    const CARDS: [(&str, &str, &str, &str); 3] = [("VARTAK", "VARIGG", "HP: 25", "STRONG"), ("JAK", "JAKKA", "HP: 25", "TOUGH"), ("DEKKER", "DEKKER", "HP: 25", "AGILE")];
    const WALK_SEQ: [usize; 4] = [0, 1, 2, 1];

    for (i, &(name, alt, hp_lbl, trait_lbl)) in CARDS.iter().enumerate() {
        let cx = 24 + i * 92;
        let cy = 50;
        let cw = 86;
        let ch = 104;
        let is_sel = i == selected;
        let border = if is_sel { [255, 224, 96] } else { [80, 88, 112] };
        let bg = if is_sel { [28, 34, 52] } else { [16, 18, 28] };
        fill_rect(rgb, SCREEN_W, SCREEN_H, cx, cy, cw, ch, bg);
        stroke_rect(rgb, SCREEN_W, SCREEN_H, cx, cy, cw, ch, border);
        if is_sel {
            stroke_rect(rgb, SCREEN_W, SCREEN_H, cx + 1, cy + 1, cw - 2, ch - 2, [200, 152, 48]);
        }

        // Character sprite (South-facing walk cycle when selected, neutral when idle)
        if let Some(tbl) = &pcs[i] {
            let frame = if is_sel { WALK_SEQ[(tick / 10) % 4] } else { 1 };
            let shape_idx = PLAYER_ANIM_SPEC.shape_index(Direction::South, frame).min(tbl.len().saturating_sub(1));
            let _ = tbl.blit_rgb_clipped(shape_idx, vpal, rgb, SCREEN_W, SCREEN_H, (cx + cw / 2) as i32, (cy + 34) as i32, cx as i32, cy as i32, cw as i32, ch as i32);
        }

        let name_x = cx + (cw.saturating_sub(name.len() * 8)) / 2;
        draw_txt(font, rgb, name_x, cy + 56, name, if is_sel { [255, 232, 128] } else { [200, 208, 220] });

        let alt_lbl = format!("({alt})");
        let alt_x = cx + (cw.saturating_sub(alt_lbl.len() * 8)) / 2;
        draw_txt(font, rgb, alt_x, cy + 68, &alt_lbl, [144, 160, 184]);

        let hp_x = cx + (cw.saturating_sub(hp_lbl.len() * 8)) / 2;
        draw_txt(font, rgb, hp_x, cy + 82, hp_lbl, [120, 224, 128]);

        let tr_x = cx + (cw.saturating_sub(trait_lbl.len() * 8)) / 2;
        draw_txt(font, rgb, tr_x, cy + 92, trait_lbl, [176, 196, 224]);
    }

    font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 28, 166, "ARROWS/1-3: PICK  ENT: PLAY", [224, 216, 160], None);
}

/// Renders a compact notification banner at the bottom of the CRT (e.g. "no one is close enough").
pub fn draw_crt_notice(font: &Font8x8, rgb: &mut [u8], text: &str, vx: usize, vy: usize, vw: usize, vh: usize) {
    let max_cols = (vw.saturating_sub(12)) / 8;
    let lines = wrap_text(text, max_cols);
    let show_lines = lines.len().min(3);
    let box_h = show_lines * 10 + 8;
    let bx = vx + 2;
    let bw = vw.saturating_sub(4);
    let by = vy + vh.saturating_sub(box_h + 2);
    draw_panel_box(rgb, bx, by, bw, box_h, [216, 176, 80]);
    for (i, line) in lines.iter().take(show_lines).enumerate() {
        draw_txt(font, rgb, bx + 5, by + 5 + i * 10, &line.to_ascii_uppercase(), [255, 232, 160]);
    }
}

/// Renders a scrollable menu panel (Inventory, Examine, Use, Options) inside the viewport.
#[allow(clippy::too_many_arguments)]
pub fn draw_menu_panel(font: &Font8x8, rgb: &mut [u8], title: &str, subtitle: &str, items: &[String], selected: usize, footer: &str, vx: usize, vy: usize, vw: usize, vh: usize) {
    let bx = vx + 2;
    let by = vy + 2;
    let bw = vw.saturating_sub(4);
    let bh = vh.saturating_sub(4);
    draw_panel_box(rgb, bx, by, bw, bh, [216, 176, 80]);

    let max_cols = (bw.saturating_sub(12)) / 8;
    draw_txt(font, rgb, bx + 5, by + 4, &truncate_chars(&title.to_ascii_uppercase(), max_cols), [255, 224, 96]);
    fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, by + 13, bw.saturating_sub(6), 1, [96, 84, 52]);

    let mut y = by + 16;
    if !subtitle.is_empty() {
        draw_txt(font, rgb, bx + 5, y, &truncate_chars(&subtitle.to_ascii_uppercase(), max_cols), [160, 200, 232]);
        y += 11;
    }

    let list_h = (by + bh).saturating_sub(y + 14);
    let max_vis = (list_h / 10).max(1);
    let scroll = if selected >= max_vis { selected + 1 - max_vis } else { 0 };

    if items.is_empty() {
        draw_txt(font, rgb, bx + 5, y + 4, "(NONE)", [160, 164, 180]);
    } else {
        for (vis_i, item) in items.iter().skip(scroll).take(max_vis).enumerate() {
            let idx = scroll + vis_i;
            let row_y = y + vis_i * 10;
            let is_sel = idx == selected;
            if is_sel {
                fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, row_y.saturating_sub(1), bw.saturating_sub(6), 9, [48, 64, 96]);
            }
            let prefix = if is_sel { "> " } else { "  " };
            let line = format!("{prefix}{}", item.to_ascii_uppercase());
            let fg = if is_sel { [255, 240, 144] } else { [216, 220, 232] };
            draw_txt(font, rgb, bx + 4, row_y, &truncate_chars(&line, max_cols), fg);
        }
    }

    fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, by + bh - 13, bw.saturating_sub(6), 1, [64, 68, 88]);
    draw_txt(font, rgb, bx + 5, by + bh - 10, &truncate_chars(&footer.to_ascii_uppercase(), max_cols), [168, 176, 200]);
}

/// Renders the Inventory panel with `VOBJ.C00` item icons alongside carried items.
#[allow(clippy::too_many_arguments)]
pub fn draw_inventory_panel(
    font: &Font8x8,
    vpal: &Palette,
    vobj: Option<&ShapeTable>,
    rgb: &mut [u8],
    char_name: &str,
    hp: i32,
    max_hp: i32,
    day_phase: DayPhase,
    items: &[(u8, String)],
    selected: usize,
    vx: usize,
    vy: usize,
    vw: usize,
    vh: usize,
) {
    let bx = vx + 2;
    let by = vy + 2;
    let bw = vw.saturating_sub(4);
    let bh = vh.saturating_sub(4);
    draw_panel_box(rgb, bx, by, bw, bh, [216, 176, 80]);

    let max_cols = (bw.saturating_sub(12)) / 8;
    let header = format!("{char_name}  HP:{hp}/{max_hp}  {}", day_phase.label());
    draw_txt(font, rgb, bx + 5, by + 4, &truncate_chars(&header, max_cols), [255, 224, 96]);
    fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, by + 13, bw.saturating_sub(6), 1, [96, 84, 52]);

    let y = by + 16;
    let list_h = (by + bh).saturating_sub(y + 14);
    let row_h = 14usize;
    let max_vis = (list_h / row_h).max(1);
    let scroll = if selected >= max_vis { selected + 1 - max_vis } else { 0 };

    if items.is_empty() {
        draw_txt(font, rgb, bx + 5, y + 6, "NOT CARRYING ANYTHING.", [176, 180, 196]);
    } else {
        for (vis_i, (item_type, name)) in items.iter().skip(scroll).take(max_vis).enumerate() {
            let idx = scroll + vis_i;
            let row_y = y + vis_i * row_h;
            let is_sel = idx == selected;
            if is_sel {
                fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, row_y, bw.saturating_sub(6), row_h - 1, [48, 64, 96]);
            }
            if let Some(tbl) = vobj {
                let shape_idx = (*item_type as usize).min(tbl.len().saturating_sub(1));
                let _ = tbl.blit_rgb_clipped(shape_idx, vpal, rgb, SCREEN_W, SCREEN_H, (bx + 12) as i32, (row_y + 7) as i32, (bx + 3) as i32, row_y as i32, 18, row_h as i32);
            }
            let fg = if is_sel { [255, 240, 144] } else { [216, 220, 232] };
            let text_cols = (bw.saturating_sub(28)) / 8;
            draw_txt(font, rgb, bx + 23, row_y + 3, &truncate_chars(&name.to_ascii_uppercase(), text_cols), fg);
        }
    }

    fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, by + bh - 13, bw.saturating_sub(6), 1, [64, 68, 88]);
    draw_txt(font, rgb, bx + 5, by + bh - 10, &truncate_chars("ENT:USE D:DROP ESC:OUT", max_cols), [168, 176, 200]);
}

/// Renders the NPC Talk / Conversation panel (top: word-wrapped NPC dialogue from MSG.C00/MSG.001;
/// bottom: selectable conversation options & topics).
#[allow(clippy::too_many_arguments)]
pub fn draw_talk_panel(font: &Font8x8, rgb: &mut [u8], speaker: &str, speech: &str, speech_scroll: usize, options: &[String], selected: usize, vx: usize, vy: usize, vw: usize, vh: usize) {
    let bx = vx + 2;
    let by = vy + 2;
    let bw = vw.saturating_sub(4);
    let bh = vh.saturating_sub(4);
    draw_panel_box(rgb, bx, by, bw, bh, [216, 176, 80]);

    let max_cols = (bw.saturating_sub(12)) / 8;
    let title = format!("TALK: {}", speaker.to_ascii_uppercase());
    draw_txt(font, rgb, bx + 5, by + 4, &truncate_chars(&title, max_cols), [255, 224, 96]);
    fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, by + 13, bw.saturating_sub(6), 1, [96, 84, 52]);

    // Upper half: NPC response text (up to 5 wrapped lines inside the 118px TV CRT)
    let lines = wrap_text(speech, max_cols);
    let speech_rows = if bh >= 140 { 8 } else { 5 };
    let max_scroll = lines.len().saturating_sub(speech_rows);
    let sc = speech_scroll.min(max_scroll);

    for (i, line) in lines.iter().skip(sc).take(speech_rows).enumerate() {
        draw_txt(font, rgb, bx + 5, by + 16 + i * 9, &line.to_ascii_uppercase(), [232, 236, 244]);
    }
    if lines.len() > speech_rows {
        let more = if sc < max_scroll { "[SPACE:MORE]" } else { "[PGUP:TOP]" };
        draw_txt(font, rgb, bx + bw.saturating_sub(more.len() * 8 + 4), by + 4, more, [144, 216, 240]);
    }

    // Lower half: selectable conversation topics/actions
    let menu_y = by + 16 + speech_rows * 9 + 3;
    fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, menu_y - 2, bw.saturating_sub(6), 1, [72, 84, 112]);

    let avail_h = (by + bh).saturating_sub(menu_y + 11);
    let max_vis = (avail_h / 9).max(1);
    let opt_scroll = if selected >= max_vis { selected + 1 - max_vis } else { 0 };

    for (vis_i, opt) in options.iter().skip(opt_scroll).take(max_vis).enumerate() {
        let idx = opt_scroll + vis_i;
        let row_y = menu_y + vis_i * 9;
        let is_sel = idx == selected;
        if is_sel {
            fill_rect(rgb, SCREEN_W, SCREEN_H, bx + 3, row_y, bw.saturating_sub(6), 9, [48, 64, 96]);
        }
        let line = format!("{}{}", if is_sel { "> " } else { "  " }, opt.to_ascii_uppercase());
        let fg = if is_sel { [255, 240, 144] } else { [184, 204, 228] };
        draw_txt(font, rgb, bx + 4, row_y, &truncate_chars(&line, max_cols), fg);
    }

    draw_txt(font, rgb, bx + 5, by + bh - 10, &truncate_chars("UP/DN:PICK ENT:ASK ESC", max_cols), [152, 168, 192]);
}
