//! Authentic Bad Blood UI rendering: `VBOT.C00` bottle meter, `VWIN.C00`
//! riveted scrap-metal windows, and `BADB.EXE`/`INTRO.SHP` character selection.

use bb_assets::font::{Font8x8, IntroFont};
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

/// Gameplay view layout. The classic Populux TV frame is the default; the other
/// two layouts are optional and remove the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewLayout {
    /// Original-style Populux TV frame with the bottle meter on the right.
    Classic,
    /// Optional QoL mode: no TV frame, the map fills the whole 320x200 screen,
    /// and a compact HUD (bottle meter plus a small status plate) is overlaid.
    FullViewHud,
    /// Debug frameless view with no HUD at all (`--no-hud`).
    Bare,
}

impl ViewLayout {
    /// Destination rectangle `(x, y, w, h)` of the playable map viewport.
    pub fn viewport(self) -> (usize, usize, usize, usize) {
        match self {
            ViewLayout::Classic => (TV_X, TV_Y, TV_W, TV_H),
            ViewLayout::FullViewHud | ViewLayout::Bare => (0, 0, SCREEN_W, SCREEN_H),
        }
    }

    /// `H` switches between the classic TV frame and the frameless full-view HUD.
    /// From the debug bare view it returns to the classic frame.
    pub fn toggled(self) -> ViewLayout {
        match self {
            ViewLayout::Classic => ViewLayout::FullViewHud,
            ViewLayout::FullViewHud | ViewLayout::Bare => ViewLayout::Classic,
        }
    }

    /// Frameless layouts keep the camera inside the map so the expanded view
    /// never shows black bands past the map edge. The classic view keeps the
    /// original centered camera.
    pub fn clamps_camera(self) -> bool {
        !matches!(self, ViewLayout::Classic)
    }
}

/// Top-left world pixel of a viewport of `view` pixels that is centered on
/// `center`, optionally clamped so it stays within `0..map_pixels`.
pub fn view_origin(center: i32, view: usize, map_pixels: i32, clamp: bool) -> i32 {
    let origin = center - (view as i32) / 2;
    if clamp {
        origin.clamp(0, (map_pixels - view as i32).max(0))
    } else {
        origin
    }
}

/// Character selection order matching `BADB.EXE` left-to-right portrait layout:
/// `(char_idx_in_vpc, pointing_hand_x)`.
/// - Slot 0: Dekker (`VPC.C00`, `char_idx = 0`, max HP 25, hand x = 63)
/// - Slot 1: Jakka  (`VPC.C02`, `char_idx = 2`, max HP 20, hand x = 103)
/// - Slot 2: Varigg (`VPC.C01`, `char_idx = 1`, max HP 30, hand x = 148)
pub const CHAR_SELECT_ORDER: [(usize, i32); 3] = [(0, 63), (2, 103), (1, 148)];

/// Draws the `VBOT.C00` health bottle gauge on the right side of the Populux TV,
/// using `GAME.EXE`'s exact `DS:0x334a` per-character lookup table (`0xe616`).
///
/// `VBOT.C00` shape `0` (empty dark glass) covers `y = 89..=89 + empty_rows`
/// and shape `1` (bright green liquid) covers `y = 90 + empty_rows..=184`.
pub fn draw_vbot_meter(rgb: &mut [u8], vbot: &ShapeTable, pal: &Palette, dialogue: &DialogueDb, char_idx: usize, hp: i32) {
    draw_vbot_meter_at(rgb, vbot, pal, dialogue, char_idx, hp, 0, 0);
}

/// Same bottle meter, shifted by `(dx, dy)` pixels from its classic position.
pub fn draw_vbot_meter_at(rgb: &mut [u8], vbot: &ShapeTable, pal: &Palette, dialogue: &DialogueDb, char_idx: usize, hp: i32, dx: i32, dy: i32) {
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
        let _ = vbot.blit_rgb_clipped(0, pal, rgb, SCREEN_W, SCREEN_H, ANCHOR_X + dx, ANCHOR_Y + dy, 0, TOP_Y + dy, SCREEN_W as i32, h);
    }
    if split_y < BOT_Y {
        let y0 = (split_y + 1).max(TOP_Y);
        let h = (BOT_Y - y0 + 1).max(0);
        let _ = vbot.blit_rgb_clipped(1, pal, rgb, SCREEN_W, SCREEN_H, ANCHOR_X + dx, ANCHOR_Y + dy, 0, y0 + dy, SCREEN_W as i32, h);
    }
}

/// Screen bounds of the health bottle artwork inside the Populux frame (`VBBB.C00`).
const BOTTLE_TOP: i32 = 40;
const BOTTLE_BOTTOM: i32 = 183;
/// Where the bottle neck ends and the wide body (with its left outline) begins.
const BOTTLE_SHOULDER: i32 = 89;

fn is_light_outline(c: [u8; 3]) -> bool {
    matches!(c, [255, 255, 255] | [211, 211, 227] | [183, 183, 207] | [135, 135, 175])
}

/// Horizontal span `(left, right)` of the bottle artwork on each screen row,
/// derived at runtime from the frame image so the bottle can be lifted out of
/// the Populux frame and drawn on its own in the frameless full-view HUD.
fn bottle_row_spans(frame: &[u8]) -> Vec<(i32, i32, i32)> {
    let px = |x: i32, y: i32| -> [u8; 3] {
        let off = ((y as usize) * SCREEN_W + x as usize) * 3;
        [frame[off], frame[off + 1], frame[off + 2]]
    };
    let mut spans = Vec::new();
    let mut prev_left = 272;
    for y in BOTTLE_TOP..=BOTTLE_BOTTOM {
        let whites: Vec<i32> = (294..320).filter(|&x| px(x, y) == [255, 255, 255]).collect();
        let right = match whites.iter().max() {
            Some(&r) => r,
            None if y >= 180 => 315,
            None => continue,
        };
        let left = if y < 86 {
            // Neck: the bottle starts just right of the black gap beside the button panel.
            let mut x = right - 1;
            while x > 268 && px(x, y) != [0, 0, 0] {
                x -= 1;
            }
            if px(x, y) == [0, 0, 0] {
                x + 1
            } else {
                prev_left
            }
        } else if y < BOTTLE_SHOULDER {
            271
        } else {
            // Body: the left outline is the first light pixel from the left.
            (268..280).find(|&x| is_light_outline(px(x, y))).unwrap_or(prev_left)
        };
        prev_left = left;
        spans.push((y, left.min(right), right));
    }
    spans
}

/// Draws the health bottle for the frameless full-view HUD in the bottom-right
/// corner: the bottle artwork from the Populux frame (`VBBB.C00`, with the
/// current `VDAY` backdrop applied as in the classic view) masked to the bottle
/// outline, then the `VBOT.C00` liquid meter on top.
#[allow(clippy::too_many_arguments)]
pub fn draw_full_hud_bottle(rgb: &mut [u8], frame: &ShapeTable, vday: Option<&ShapeTable>, vbot: Option<&ShapeTable>, pal: &Palette, dialogue: &DialogueDb, char_idx: usize, hp: i32) {
    let mut base = vec![0u8; SCREEN_W * SCREEN_H * 3];
    let _ = frame.blit_rgb(0, pal, &mut base, SCREEN_W, SCREEN_H, 0, 0);
    let spans = bottle_row_spans(&base);
    if let Some(vday) = vday {
        let _ = vday.blit_rgb(0, pal, &mut base, SCREEN_W, SCREEN_H, 0, 0);
    }
    if let Some(vbot) = vbot {
        draw_vbot_meter_at(&mut base, vbot, pal, dialogue, char_idx, hp, 0, 0);
    }
    let Some((crop, mask, cw, ch)) = crop_bottle(&base, &spans) else { return };
    let (small, small_mask, sw, sh) = downscale_half(&crop, &mask, cw, ch);
    let (dx0, dy0) = corner_bottle_origin(sw, sh);
    for y in 0..sh {
        for x in 0..sw {
            if !small_mask[y * sw + x] {
                continue;
            }
            let dx = dx0 + x as i32;
            let dy = dy0 + y as i32;
            if dx < 0 || dy < 0 || dx >= SCREEN_W as i32 || dy >= SCREEN_H as i32 {
                continue;
            }
            let src = (y * sw + x) * 3;
            let dst = ((dy as usize) * SCREEN_W + dx as usize) * 3;
            rgb[dst..dst + 3].copy_from_slice(&small[src..src + 3]);
        }
    }
}

/// Margin between the scaled frameless-HUD bottle and the right/bottom screen edges.
pub const FULL_HUD_BOTTLE_MARGIN: i32 = 4;

/// Top-left screen position of a scaled bottle of the given size tucked into
/// the bottom-right corner with a small margin.
pub fn corner_bottle_origin(w: usize, h: usize) -> (i32, i32) {
    (SCREEN_W as i32 - FULL_HUD_BOTTLE_MARGIN - w as i32, SCREEN_H as i32 - FULL_HUD_BOTTLE_MARGIN - h as i32)
}

/// Cuts the bottle artwork (and its mask) out of a full-screen composite.
/// Returns the cropped pixels, the mask, and the crop width and height.
fn crop_bottle(base: &[u8], spans: &[(i32, i32, i32)]) -> Option<(Vec<u8>, Vec<bool>, usize, usize)> {
    let top = spans.iter().map(|s| s.0).min()?;
    let bottom = spans.iter().map(|s| s.0).max()?;
    let left = spans.iter().map(|s| s.1).min()?;
    let right = spans.iter().map(|s| s.2).max()?;
    let (w, h) = ((right - left + 1) as usize, (bottom - top + 1) as usize);
    let mut crop = vec![0u8; w * h * 3];
    let mut mask = vec![false; w * h];
    for &(y, l, r) in spans {
        for x in l..=r {
            let (cx, cy) = ((x - left) as usize, (y - top) as usize);
            let src = ((y as usize) * SCREEN_W + x as usize) * 3;
            crop[(cy * w + cx) * 3..(cy * w + cx) * 3 + 3].copy_from_slice(&base[src..src + 3]);
            mask[cy * w + cx] = true;
        }
    }
    Some((crop, mask, w, h))
}

fn is_bottle_highlight(c: [u8; 3]) -> bool {
    c[0] >= 200 && c[1] >= 200 && c[2] >= 200
}

fn is_bottle_liquid(c: [u8; 3]) -> bool {
    c[1] > c[0] + 30 && c[1] > c[2] + 30
}

/// Halves a masked bottle image. Each output pixel covers a 2x2 block: it is
/// opaque when at least two of the four source pixels belong to the bottle, and
/// its color prefers the white glass highlight, then the green liquid, so both
/// stay visible at half size; otherwise it takes the first bottle pixel.
pub fn downscale_half(img: &[u8], mask: &[bool], w: usize, h: usize) -> (Vec<u8>, Vec<bool>, usize, usize) {
    let (ow, oh) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = vec![0u8; ow * oh * 3];
    let mut out_mask = vec![false; ow * oh];
    for oy in 0..oh {
        for ox in 0..ow {
            let mut px = Vec::new();
            for (sx, sy) in [(2 * ox, 2 * oy), (2 * ox + 1, 2 * oy), (2 * ox, 2 * oy + 1), (2 * ox + 1, 2 * oy + 1)] {
                if sx < w && sy < h && mask[sy * w + sx] {
                    let o = (sy * w + sx) * 3;
                    px.push([img[o], img[o + 1], img[o + 2]]);
                }
            }
            if px.len() < 2 {
                continue;
            }
            let color = px.iter().find(|c| is_bottle_highlight(**c)).or_else(|| px.iter().find(|c| is_bottle_liquid(**c))).unwrap_or(&px[0]);
            out_mask[oy * ow + ox] = true;
            out[(oy * ow + ox) * 3..(oy * ow + ox) * 3 + 3].copy_from_slice(color);
        }
    }
    (out, out_mask, ow, oh)
}

/// Draws the compact status plate of the frameless full-view HUD in the
/// top-left corner with `FON.C00`: one line per entry, light text on black.
pub fn draw_full_hud_status(rgb: &mut [u8], font: &Font8x8, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let cols = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let w = (cols * 8 + 4).min(SCREEN_W);
    let h = (lines.len() * 8 + 3).min(SCREEN_H);
    for y in 0..h {
        for x in 0..w {
            let off = (y * SCREEN_W + x) * 3;
            rgb[off] = 0;
            rgb[off + 1] = 0;
            rgb[off + 2] = 0;
        }
    }
    for (i, line) in lines.iter().enumerate() {
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 2, 2 + (i as i32) * 8, line, [255, 232, 160], None);
    }
}

/// Renders the `BADB.EXE` character selection screen.
///
/// The backdrop is `CREDITS1.SHP` shape 0 with `INTROPAL.VGA`. The prompt is
/// loaded at runtime from `BADB.EXE` and drawn with the proportional font in
/// `BADBLOOD.SET`, justified inside the original text window.
/// The portrait lineup is `INTRO.SHP` shape 28 at (41, 10) and the pointing hand
/// is `INTRO.SHP` shape 35.
pub fn render_char_select(rgb: &mut [u8], credits1: Option<&ShapeTable>, intro: Option<&ShapeTable>, intropal: &Palette, font: Option<&IntroFont>, prompt: &[u8], select_slot: usize) {
    rgb.fill(0);

    // 1. Desert backdrop (CREDITS1.SHP + INTROPAL.VGA)
    if let Some(bg) = credits1 {
        let _ = bg.blit_rgb(0, intropal, rgb, SCREEN_W, SCREEN_H, 0, 0);
    }

    // 2. Black backing rect + portrait panel (INTRO.SHP shape 28 at (41, 10)) and pointing hand (shape 35)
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
        let _ = intro_tbl.blit_rgb(35, intropal, rgb, SCREEN_W, SCREEN_H, hand_x, 90);
    }

    // 3. Prompt text from BADB.EXE, justified by the original BADB layout.
    if let Some(font) = font {
        draw_intro_prompt(rgb, font, prompt, intropal.rgb[72]);
    }
}

/// Text window used by `BADB.EXE` for the character-select prompt.
const PROMPT_LEFT: i32 = 8;
const PROMPT_RIGHT: i32 = 311;
const PROMPT_TOP: i32 = 100;

fn draw_intro_prompt(rgb: &mut [u8], font: &IntroFont, text: &[u8], color: [u8; 3]) {
    draw_intro_paragraph(rgb, font, text, color, PROMPT_TOP);
}

/// Draws one justified `BADB.EXE` paragraph starting at `top` and returns the
/// y coordinate of the next free text line.
pub fn draw_intro_paragraph(rgb: &mut [u8], font: &IntroFont, text: &[u8], color: [u8; 3], top: i32) -> i32 {
    let height = font.height as i32;
    let mut pos = 0usize;
    let mut x = PROMPT_LEFT;
    let mut y = top;
    while pos < text.len() {
        let start = pos;
        let mut si = pos;
        let mut brk: Option<usize> = None;
        let mut cx = x;
        let mut reason = 2u8; // 0 newline, 1 wrap, 2 end
        while si < text.len() {
            let c = text[si];
            if c == 0 || c == b'\n' {
                reason = 0;
                break;
            }
            if c == b' ' {
                brk = Some(si);
            }
            si += 1;
            cx += font.width(c) as i32;
            if cx >= PROMPT_RIGHT {
                reason = 1;
                break;
            }
        }
        let (end, next, last) = match reason {
            0 => (si, si + 1, true),
            1 => {
                let end = brk.unwrap_or(si);
                (end, end, false)
            }
            _ => (text.len(), text.len(), true),
        };
        let line = &text[start..end.min(text.len())];
        let lead = line.iter().take_while(|&&c| c == b' ').count();
        let spaces = line[lead..].iter().filter(|&&c| c == b' ').count();
        let lw: i32 = line.iter().map(|&c| font.width(c) as i32).sum();
        let avail = PROMPT_RIGHT - x + 1;
        let do_just = !last && spaces > 0;
        let gap = (avail - lw).max(0) as usize;
        let extra = if do_just { gap / spaces } else { 0 };
        let mut rem = if do_just { gap % spaces } else { 0 };
        let mut dx = x;
        for (i, &c) in line.iter().enumerate() {
            blit_intro_glyph(rgb, font, c, dx, y, color);
            dx += font.width(c) as i32;
            if c == b' ' && do_just && i >= lead {
                dx += extra as i32;
                if rem > 0 {
                    dx += 1;
                    rem -= 1;
                }
            }
        }
        y += height;
        x = PROMPT_LEFT;
        pos = next;
        if reason == 1 {
            while pos < text.len() && text[pos] == b' ' {
                pos += 1;
            }
        }
        if y > SCREEN_H as i32 {
            break;
        }
    }
    y
}

pub(crate) fn blit_intro_glyph(rgb: &mut [u8], font: &IntroFont, ch: u8, x: i32, y: i32, color: [u8; 3]) {
    let w = font.width(ch);
    for gy in 0..font.height {
        for gx in 0..w {
            if !font.ink(ch, gx, gy) {
                continue;
            }
            let px = x + gx as i32;
            let py = y + gy as i32;
            if px >= 0 && py >= 0 && (px as usize) < SCREEN_W && (py as usize) < SCREEN_H {
                let off = ((py as usize) * SCREEN_W + px as usize) * 3;
                rgb[off] = color[0];
                rgb[off + 1] = color[1];
                rgb[off + 2] = color[2];
            }
        }
    }
}

/// Draws an authentic `VWIN.C00` riveted scrap-metal window at 8x8 tile coordinates
/// `(tx, ty)` of size `(tw, th)` tiles (matching `GAME.EXE`'s window blitter).
pub fn draw_vwin_box(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, tx: usize, ty: usize, tw: usize, th: usize, transparent: bool) {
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

            let interior = row > 0 && row + 1 < th && col > 0 && col + 1 < tw;
            if transparent && interior {
                darken_tile(rgb, (tx + col) * 8, (ty + row) * 8);
            } else {
                blit_vwin_tile(rgb, vwin, pal, tile_idx, (tx + col) * 8, (ty + row) * 8);
            }
        }
    }
}

/// Share of the live game world kept under a transparent text box (percent).
/// The rest is black, i.e. the box is about 62% black.
pub const TRANSPARENT_BOX_KEEP_PERCENT: u16 = 38;

/// Darkens one 8x8 interior tile of a transparent text box by alpha-blending
/// black over whatever the game world drew there.
fn darken_tile(rgb: &mut [u8], px: usize, py: usize) {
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
            let off = (dy * SCREEN_W + dx) * 3;
            for c in 0..3 {
                rgb[off + c] = (rgb[off + c] as u16 * TRANSPARENT_BOX_KEEP_PERCENT / 100) as u8;
            }
        }
    }
}

/// Text colors for a window: black (and the original red highlight) on the
/// opaque stone fill, or light colors on the optional dark transparent fill.
struct WindowTextColors {
    normal: [u8; 3],
    highlight: [u8; 3],
}

fn window_text_colors(pal: &Palette, transparent: bool) -> WindowTextColors {
    if transparent {
        WindowTextColors { normal: [255, 232, 160], highlight: [255, 96, 96] }
    } else {
        WindowTextColors { normal: pal.rgb[0], highlight: pal.rgb[54] }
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
pub fn draw_vwin_message_box(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, font: &Font8x8, text: &str, page: usize, transparent: bool) {
    let pages = message_page_ranges(text);
    let (shown_owned, more) = pages[page.min(pages.len() - 1)].clone();
    let shown = &shown_owned[..];
    let rows = shown.len() + usize::from(more);
    let max_len = shown.iter().map(|s| s.chars().count()).max().unwrap_or(8).max(if more { 7 } else { 0 });
    let tw = (max_len + 3).clamp(16, 23);
    let th = (rows + 2).clamp(4, 8);
    let ty = 25usize.saturating_sub(th);

    draw_vwin_box(rgb, vwin, pal, 1, ty, tw, th, transparent);
    let colors = window_text_colors(pal, transparent);
    let black = colors.normal;
    let red = colors.highlight;
    for (i, line) in shown.iter().enumerate() {
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 16, ((ty + 1 + i) * 8) as i32, line, black, None);
    }
    if more {
        let label = "more...";
        let x = ((1 + tw / 2) * 8) as i32 - (label.len() as i32 * 8) / 2;
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, x, ((ty + 1 + shown.len()) * 8) as i32, label, red, None);
    }
}

/// Draws a single-line `VWIN.C00` text-input box (e.g. `"Save Name: "` + editable text
/// with a highlighted cursor), preserving exact user casing.
pub fn draw_vwin_input_box(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, font: &Font8x8, prompt: &str, value: &str, transparent: bool) {
    let hint = "Enter: save  Esc: cancel";
    let full_len = (prompt.chars().count() + value.chars().count() + 1).max(hint.chars().count());
    let tw = (full_len + 2).clamp(26, 36);
    let th = 4usize;
    let ty = 19usize;
    let tx = 1usize;

    draw_vwin_box(rgb, vwin, pal, tx, ty, tw, th, transparent);
    let colors = window_text_colors(pal, transparent);
    let x0 = ((tx + 1) * 8) as i32;
    let y0 = ((ty + 1) * 8) as i32;
    let text = format!("{prompt}{value}");
    font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, x0, y0, &text, colors.normal, None);
    let cursor_x = x0 + (text.chars().count() as i32) * 8;
    font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, cursor_x, y0, "_", colors.highlight, None);
    font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, x0, y0 + 8, hint, colors.normal, None);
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
pub fn draw_vwin_inventory(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, font: &Font8x8, lines: &[String], page: usize, transparent: bool) {
    let start = page.saturating_mul(6).min(lines.len().saturating_sub(1));
    let lines = &lines[start..];
    let visible = lines.len().min(6);
    let tw = 33usize;
    let th = (visible + 2).clamp(3, 8);
    let ty = 17usize; // y = 136

    draw_vwin_box(rgb, vwin, pal, 0, ty, tw, th, transparent);
    let black = window_text_colors(pal, transparent).normal;
    for (i, line) in lines.iter().take(visible).enumerate() {
        font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 8, ((ty + 1 + i) * 8) as i32, line, black, None);
    }
}

/// Draws `GAME.EXE`'s classic two-box bottom UI:
/// - Prompt box on the bottom-left (`x = 8..`, `y = 136..`) in black text.
/// - Choice menu box on the bottom-right (`y = 136..`) with black text and
///   **red** (`VPAL[54]`) highlighted selection.
pub fn draw_vwin_prompt_and_menu(rgb: &mut [u8], vwin: &VWinTiles, pal: &Palette, font: &Font8x8, prompt: &str, items: &[String], selected: usize, transparent: bool) {
    let colors = window_text_colors(pal, transparent);
    let black = colors.normal;
    let red = colors.highlight;

    // 1. Left prompt box
    let p_lines = wrap_text(prompt, 19);
    let p_vis = p_lines.len().clamp(1, 4);
    let p_tw = 21usize;
    let p_th = (p_vis + 2).clamp(3, 6);
    draw_vwin_box(rgb, vwin, pal, 1, 17, p_tw, p_th, transparent);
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

    draw_vwin_box(rgb, vwin, pal, m_tx, m_ty, m_tw, m_th, transparent);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_layout_is_the_tv_viewport() {
        assert_eq!(ViewLayout::Classic.viewport(), (16, 16, 198, 118));
        assert!(!ViewLayout::Classic.clamps_camera());
    }

    #[test]
    fn frameless_layouts_fill_the_screen() {
        assert_eq!(ViewLayout::FullViewHud.viewport(), (0, 0, 320, 200));
        assert_eq!(ViewLayout::Bare.viewport(), (0, 0, 320, 200));
        assert!(ViewLayout::FullViewHud.clamps_camera());
        assert!(ViewLayout::Bare.clamps_camera());
    }

    #[test]
    fn h_toggles_between_classic_and_full_view_hud() {
        assert_eq!(ViewLayout::Classic.toggled(), ViewLayout::FullViewHud);
        assert_eq!(ViewLayout::FullViewHud.toggled(), ViewLayout::Classic);
        assert_eq!(ViewLayout::Bare.toggled(), ViewLayout::Classic);
        assert_eq!(ViewLayout::Classic.toggled().toggled(), ViewLayout::Classic);
    }

    #[test]
    fn clamped_origin_stays_inside_the_map() {
        // Centered in the middle of the map: same as the unclamped origin.
        assert_eq!(view_origin(4000, 320, 8192, true), 4000 - 160);
        // Near the top-left edge the view stops at 0 instead of going negative.
        assert_eq!(view_origin(20, 320, 8192, true), 0);
        assert_eq!(view_origin(20, 200, 8192, true), 0);
        // Near the bottom-right edge the view stops at map_pixels - view.
        assert_eq!(view_origin(8180, 320, 8192, true), 8192 - 320);
        assert_eq!(view_origin(8180, 200, 8192, true), 8192 - 200);
        // Classic keeps the original centered (possibly negative) origin.
        assert_eq!(view_origin(20, 198, 8192, false), 20 - 99);
    }

    #[test]
    fn half_scale_keeps_highlight_and_liquid_and_silhouette() {
        // 4x4 bottle: left column outside the mask, white highlight, green liquid.
        let w = 4;
        let h = 4;
        let mut img = vec![0u8; w * h * 3];
        let mut mask = vec![false; w * h];
        for y in 0..h {
            for x in 1..w {
                mask[y * w + x] = true;
                let c = if x == 1 {
                    [255, 255, 255]
                } else if y >= 2 {
                    [0, 170, 0]
                } else {
                    [0, 60, 0]
                };
                img[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&c);
            }
        }
        let (out, out_mask, ow, oh) = downscale_half(&img, &mask, w, h);
        assert_eq!((ow, oh), (2, 2));
        // Output column 0 covers source x 0 (outside) and x 1 (highlight): two of
        // four pixels are masked, so it is opaque and keeps the highlight.
        assert!(out_mask.iter().all(|&m| m));
        // A block with a single masked pixel is dropped, keeping the silhouette tight.
        let mut lone = vec![false; w * h];
        lone[0] = true;
        let (_, lone_mask, _, _) = downscale_half(&img, &lone, w, h);
        assert!(!lone_mask[0]);
        let px = |i: usize| [out[i * 3], out[i * 3 + 1], out[i * 3 + 2]];
        assert_eq!(px(0), [255, 255, 255]);
        assert_eq!(px(2), [255, 255, 255]);
        // Right column, lower block: green liquid wins over the dark glass.
        assert_eq!(px(3), [0, 170, 0]);
        // Odd sizes round up.
        let (_, _, ow, oh) = downscale_half(&[0; 3 * 3 * 3], &[true; 9], 3, 3);
        assert_eq!((ow, oh), (2, 2));
    }

    #[test]
    fn scaled_bottle_is_tucked_into_the_bottom_right_corner() {
        let (x, y) = corner_bottle_origin(25, 72);
        assert_eq!(SCREEN_W as i32 - (x + 25), FULL_HUD_BOTTLE_MARGIN);
        assert_eq!(SCREEN_H as i32 - (y + 72), FULL_HUD_BOTTLE_MARGIN);
        assert!((3..=4).contains(&FULL_HUD_BOTTLE_MARGIN));
    }

    #[test]
    fn transparent_boxes_use_light_text_and_keep_opaque_colors() {
        let pal = Palette { rgb: [[0; 3]; 256] };
        let opaque = window_text_colors(&pal, false);
        assert_eq!(opaque.normal, pal.rgb[0]);
        assert_eq!(opaque.highlight, pal.rgb[54]);
        let clear = window_text_colors(&pal, true);
        assert_eq!(clear.normal, [255, 232, 160]);
        assert_ne!(clear.highlight, clear.normal);
        assert_eq!(TRANSPARENT_BOX_KEEP_PERCENT, 38);
    }
}
