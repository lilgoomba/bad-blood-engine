//! BADB.EXE attract sequence: Origin logo, farm, sunset, title, credits, menu.

use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;

const SCREEN_W: usize = 320;
const SCREEN_H: usize = 200;

#[derive(Clone, Copy)]
enum Pal {
    Title,
    Intro,
}

#[derive(Clone, Copy)]
enum Pic {
    Credits(usize, i32, i32),
    Title0(usize),
    Title1(usize),
    Credits1,
}

struct Scene {
    start_ms: u32,
    pal: Pal,
    pics: &'static [Pic],
    fade_in_ms: u32,
    fade_out_ms: u32,
    fade_to_white: bool,
}

// Timing is taken from a 4 fps DOSBox capture of BADB.EXE, scaled to milliseconds.
const SCENES: &[Scene] = &[
    Scene { start_ms: 1500, pal: Pal::Title, pics: &[Pic::Credits(0, 160, 100)], fade_in_ms: 750, fade_out_ms: 750, fade_to_white: false },
    Scene { start_ms: 4750, pal: Pal::Title, pics: &[Pic::Title0(0)], fade_in_ms: 750, fade_out_ms: 750, fade_to_white: true },
    Scene { start_ms: 8500, pal: Pal::Title, pics: &[Pic::Title0(1), Pic::Title0(2)], fade_in_ms: 1000, fade_out_ms: 0, fade_to_white: false },
    Scene { start_ms: 9750, pal: Pal::Title, pics: &[Pic::Title0(1), Pic::Title0(2)], fade_in_ms: 0, fade_out_ms: 0, fade_to_white: false },
    Scene { start_ms: 10500, pal: Pal::Title, pics: &[Pic::Title0(1), Pic::Title0(2), Pic::Title0(3)], fade_in_ms: 0, fade_out_ms: 0, fade_to_white: false },
    Scene { start_ms: 11000, pal: Pal::Title, pics: &[Pic::Title0(1), Pic::Title0(2), Pic::Title0(3), Pic::Title0(4)], fade_in_ms: 0, fade_out_ms: 0, fade_to_white: false },
    Scene { start_ms: 11500, pal: Pal::Title, pics: &[Pic::Title0(1), Pic::Title0(2), Pic::Title0(3), Pic::Title0(4), Pic::Title0(5)], fade_in_ms: 0, fade_out_ms: 0, fade_to_white: false },
    Scene {
        start_ms: 12000,
        pal: Pal::Title,
        pics: &[Pic::Title0(1), Pic::Title0(2), Pic::Title0(3), Pic::Title0(4), Pic::Title0(5), Pic::Title0(6)],
        fade_in_ms: 0,
        fade_out_ms: 0,
        fade_to_white: false,
    },
    Scene {
        start_ms: 12500,
        pal: Pal::Title,
        pics: &[Pic::Title0(1), Pic::Title0(2), Pic::Title0(3), Pic::Title0(4), Pic::Title0(5), Pic::Title0(6), Pic::Title0(7)],
        fade_in_ms: 0,
        fade_out_ms: 750,
        fade_to_white: false,
    },
    Scene { start_ms: 13500, pal: Pal::Intro, pics: &[Pic::Credits1, Pic::Credits(1, 160, 90)], fade_in_ms: 750, fade_out_ms: 500, fade_to_white: false },
    Scene { start_ms: 16250, pal: Pal::Title, pics: &[Pic::Title1(0)], fade_in_ms: 750, fade_out_ms: 0, fade_to_white: false },
    Scene { start_ms: 21750, pal: Pal::Title, pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Credits(4, 160, 55)], fade_in_ms: 0, fade_out_ms: 0, fade_to_white: false },
    Scene { start_ms: 27250, pal: Pal::Title, pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Title1(2), Pic::Credits(5, 160, 54)], fade_in_ms: 0, fade_out_ms: 0, fade_to_white: false },
    Scene { start_ms: 32750, pal: Pal::Title, pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Title1(2), Pic::Title1(3), Pic::Credits(3, 160, 55)], fade_in_ms: 0, fade_out_ms: 0, fade_to_white: false },
    Scene {
        start_ms: 38250,
        pal: Pal::Title,
        pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Title1(2), Pic::Title1(3), Pic::Title1(4), Pic::Credits(7, 160, 55)],
        fade_in_ms: 0,
        fade_out_ms: 0,
        fade_to_white: false,
    },
    Scene {
        start_ms: 43750,
        pal: Pal::Title,
        pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Title1(2), Pic::Title1(3), Pic::Title1(4), Pic::Title1(5)],
        fade_in_ms: 0,
        fade_out_ms: 0,
        fade_to_white: false,
    },
    Scene {
        start_ms: 49250,
        pal: Pal::Title,
        pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Title1(2), Pic::Title1(3), Pic::Title1(4), Pic::Title1(5), Pic::Title1(6), Pic::Credits(6, 160, 55)],
        fade_in_ms: 0,
        fade_out_ms: 0,
        fade_to_white: false,
    },
    Scene {
        start_ms: 54750,
        pal: Pal::Title,
        pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Title1(2), Pic::Title1(3), Pic::Title1(4), Pic::Title1(5), Pic::Title1(6), Pic::Title1(7)],
        fade_in_ms: 0,
        fade_out_ms: 0,
        fade_to_white: false,
    },
    Scene {
        start_ms: 60250,
        pal: Pal::Title,
        pics: &[Pic::Title1(0), Pic::Title1(1), Pic::Title1(2), Pic::Title1(3), Pic::Title1(4), Pic::Title1(5), Pic::Title1(6), Pic::Title1(7), Pic::Title1(8), Pic::Credits(8, 160, 55)],
        fade_in_ms: 0,
        fade_out_ms: 0,
        fade_to_white: false,
    },
    Scene {
        start_ms: 65750,
        pal: Pal::Title,
        pics: &[
            Pic::Title1(0),
            Pic::Title1(1),
            Pic::Title1(2),
            Pic::Title1(3),
            Pic::Title1(4),
            Pic::Title1(5),
            Pic::Title1(6),
            Pic::Title1(7),
            Pic::Title1(8),
            Pic::Title1(9),
            Pic::Credits(9, 160, 55),
        ],
        fade_in_ms: 0,
        fade_out_ms: 750,
        fade_to_white: false,
    },
    Scene { start_ms: 73000, pal: Pal::Intro, pics: &[Pic::Credits1, Pic::Credits(1, 160, 60), Pic::Credits(2, 160, 150)], fade_in_ms: 750, fade_out_ms: 0, fade_to_white: false },
];

pub const MENU_START_MS: u32 = 73000;
pub const MENU_HOLD_MS: u32 = 24000;
pub const LOOP_MS: u32 = MENU_START_MS + MENU_HOLD_MS + 1000;

pub struct IntroAssets<'a> {
    pub title0: Option<&'a ShapeTable>,
    pub title1: Option<&'a ShapeTable>,
    pub credits: Option<&'a ShapeTable>,
    pub credits1: Option<&'a ShapeTable>,
    pub titlepal: &'a Palette,
    pub intropal: &'a Palette,
}

fn dac_to_rgb(v6: u8) -> u8 {
    (v6 << 2) | (v6 >> 4)
}

fn expand(c: [u8; 3]) -> [u8; 3] {
    [dac_to_rgb(c[0] >> 2), dac_to_rgb(c[1] >> 2), dac_to_rgb(c[2] >> 2)]
}

fn blit_indexed(dst: &mut [u8], table: &ShapeTable, index: usize, x: i32, y: i32) {
    let _ = table.blit_onto(index, dst, SCREEN_W, SCREEN_H, x, y);
}

pub fn render(assets: &IntroAssets<'_>, elapsed_ms: u32, rgb: &mut [u8]) {
    rgb.fill(0);
    let t = elapsed_ms % LOOP_MS;
    if t >= MENU_START_MS + MENU_HOLD_MS {
        return;
    }
    let mut chosen = None;
    for (i, scene) in SCENES.iter().enumerate() {
        if t >= scene.start_ms {
            chosen = Some(i);
        }
    }
    let Some(si) = chosen else { return };
    let scene = &SCENES[si];
    let next_start = SCENES.get(si + 1).map(|s| s.start_ms).unwrap_or(MENU_START_MS + MENU_HOLD_MS);

    let mut idx = vec![0u8; SCREEN_W * SCREEN_H];
    for pic in scene.pics {
        match *pic {
            Pic::Credits(n, x, y) => {
                if let Some(c) = assets.credits {
                    blit_indexed(&mut idx, c, n, x, y);
                }
            }
            Pic::Title0(n) => {
                if let Some(c) = assets.title0 {
                    blit_indexed(&mut idx, c, n, 0, 0);
                }
            }
            Pic::Title1(n) => {
                if let Some(c) = assets.title1 {
                    blit_indexed(&mut idx, c, n, 0, 0);
                }
            }
            Pic::Credits1 => {
                if let Some(c) = assets.credits1 {
                    blit_indexed(&mut idx, c, 0, 0, 0);
                }
            }
        }
    }

    let pal = match scene.pal {
        Pal::Title => assets.titlepal,
        Pal::Intro => assets.intropal,
    };

    let local = t - scene.start_ms;
    let mut level = 255u32;
    let mut white = false;
    if scene.fade_in_ms > 0 && local < scene.fade_in_ms {
        level = local * 255 / scene.fade_in_ms;
    }
    let until_next = next_start.saturating_sub(t);
    if scene.fade_out_ms > 0 && until_next < scene.fade_out_ms {
        level = until_next * 255 / scene.fade_out_ms;
        white = scene.fade_to_white;
    }

    for i in 0..SCREEN_W * SCREEN_H {
        let src = idx[i];
        let mapped = src;
        let mut col = expand(pal.color(mapped));
        if level < 255 {
            for ch in &mut col {
                if white {
                    let c = *ch as u32;
                    *ch = (c + (255 - c) * (255 - level) / 255) as u8;
                } else {
                    *ch = ((*ch as u32) * level / 255) as u8;
                }
            }
        }
        let o = i * 3;
        rgb[o] = col[0];
        rgb[o + 1] = col[1];
        rgb[o + 2] = col[2];
    }
}

pub fn on_menu(elapsed_ms: u32) -> bool {
    let t = elapsed_ms % LOOP_MS;
    (MENU_START_MS..MENU_START_MS + MENU_HOLD_MS).contains(&t)
}

// ---------------------------------------------------------------------------
// Story intro (`BADB.EXE`, after "1. Begin game", before character selection).
// ---------------------------------------------------------------------------

/// Milliseconds per fire-animation frame. `BADB.EXE` waits four delays of 30
/// units between frames, which measures about half a second in DOSBox.
pub const STORY_ANIM_FRAME_MS: u32 = 500;

/// Pages shown before the selection prompt hands off to character selection.
pub const STORY_PAGE_COUNT: usize = 29;

#[derive(Clone, Copy)]
enum Op {
    /// Redraw the desert backdrop (`CREDITS1.SHP`).
    Backdrop,
    /// Draw an `INTRO.SHP` shape at (x, y).
    Draw(usize, i32, i32),
    /// Restore the picture without text and move the text cursor to the top of the window.
    ClearText,
    /// Append one paragraph from `BADB.EXE`.
    Para(usize),
    /// Text window at the top of the screen (picture below) or at the bottom.
    TextTop(bool),
    /// Wait for a key. `Some(base)` animates fire frames `base..base+8`.
    Wait(Option<usize>),
    /// Reset the persistent fire-animation counter.
    ResetAnim,
}

const PANEL_X: i32 = 0x29;
const PANEL_TOP: i32 = 0x0a;
const PANEL_BOTTOM: i32 = 0x64;

/// Cutscene script reconstructed from the `BADB.EXE` story routine.
const STORY_OPS: &[Op] = &[
    Op::Backdrop,
    Op::Draw(0, PANEL_X, PANEL_TOP),
    Op::ClearText,
    Op::Para(0),
    Op::Wait(Some(1)),
    Op::Para(1),
    Op::Wait(Some(1)),
    Op::Draw(9, PANEL_X, PANEL_TOP),
    Op::ClearText,
    Op::Para(2),
    Op::Wait(Some(1)),
    Op::Para(3),
    Op::Wait(Some(1)),
    Op::Draw(10, PANEL_X, PANEL_TOP),
    Op::ClearText,
    Op::Para(4),
    Op::Wait(Some(1)),
    Op::Para(5),
    Op::Wait(Some(1)),
    Op::TextTop(true),
    Op::Backdrop,
    Op::Draw(11, PANEL_X, PANEL_BOTTOM),
    Op::Draw(12, PANEL_X, PANEL_BOTTOM),
    Op::ClearText,
    Op::Para(6),
    Op::Wait(None),
    Op::Draw(11, PANEL_X, PANEL_BOTTOM),
    Op::Para(7),
    Op::Wait(None),
    Op::Draw(12, PANEL_X, PANEL_BOTTOM),
    Op::ClearText,
    Op::Para(8),
    Op::Wait(None),
    Op::Para(9),
    Op::Wait(None),
    Op::ClearText,
    Op::Para(10),
    Op::Wait(None),
    Op::Draw(13, PANEL_X, PANEL_BOTTOM),
    Op::Para(11),
    Op::Wait(None),
    Op::Para(12),
    Op::Wait(None),
    Op::Draw(14, PANEL_X, PANEL_BOTTOM),
    Op::Para(13),
    Op::Wait(None),
    Op::Draw(15, PANEL_X, PANEL_BOTTOM),
    Op::ClearText,
    Op::Para(14),
    Op::Wait(None),
    Op::Para(15),
    Op::Wait(None),
    Op::TextTop(false),
    Op::Backdrop,
    Op::Draw(16, PANEL_X, PANEL_TOP),
    Op::Draw(36, 0x55, 0x5f),
    Op::Draw(38, 0xe6, 0x5f),
    Op::ClearText,
    Op::Para(16),
    Op::ResetAnim,
    Op::Wait(Some(17)),
    Op::ClearText,
    Op::Draw(39, 0x55, 0x5f),
    Op::Para(17),
    Op::Wait(Some(17)),
    Op::Draw(36, 0x55, 0x5f),
    Op::Draw(40, 0xa1, 0x5f),
    Op::Para(18),
    Op::Wait(Some(17)),
    Op::Draw(37, 0xa1, 0x5f),
    Op::Draw(41, 0xe6, 0x5f),
    Op::Para(19),
    Op::Wait(Some(17)),
    Op::Draw(25, PANEL_X, PANEL_TOP),
    Op::Draw(38, 0xe6, 0x5f),
    Op::ClearText,
    Op::Para(20),
    Op::Wait(Some(17)),
    Op::Draw(39, 0x55, 0x5f),
    Op::Para(21),
    Op::Wait(Some(17)),
    Op::Para(22),
    Op::Wait(Some(17)),
    Op::Draw(36, 0x55, 0x5f),
    Op::Draw(26, PANEL_X, PANEL_TOP),
    Op::ClearText,
    Op::Para(23),
    Op::Wait(Some(17)),
    Op::Draw(40, 0xa1, 0x5f),
    Op::Para(24),
    Op::Wait(Some(17)),
    Op::Para(25),
    Op::Wait(Some(17)),
    Op::Draw(37, 0xa1, 0x5f),
    Op::Draw(27, PANEL_X, PANEL_TOP),
    Op::ClearText,
    Op::Para(26),
    Op::Wait(Some(17)),
    Op::Draw(41, 0xe6, 0x5f),
    Op::Para(27),
    Op::Wait(Some(17)),
    Op::Para(28),
    Op::Wait(Some(17)),
];

struct StoryPage {
    paragraphs: Vec<usize>,
    text_top: bool,
    anim: Option<usize>,
}

fn story_pages() -> Vec<StoryPage> {
    let mut pages = Vec::new();
    let mut paragraphs: Vec<usize> = Vec::new();
    let mut text_top = false;
    for op in STORY_OPS {
        match *op {
            Op::Backdrop => {}
            Op::Draw(_, _, _) => {}
            Op::ClearText => paragraphs.clear(),
            Op::Para(p) => paragraphs.push(p),
            Op::TextTop(top) => text_top = top,
            Op::Wait(anim) => pages.push(StoryPage { paragraphs: paragraphs.clone(), text_top, anim }),
            Op::ResetAnim => {}
        }
    }
    pages
}

/// Number of story pages before character selection.
pub fn story_page_count() -> usize {
    story_pages().len()
}

pub struct StoryAssets<'a> {
    pub intro: Option<&'a ShapeTable>,
    pub credits1: Option<&'a ShapeTable>,
    pub intropal: &'a Palette,
    pub font: Option<&'a bb_assets::font::IntroFont>,
    pub text: &'a bb_assets::story::StoryText,
}

/// Persistent story picture. Fire frames are painted onto the panel and stay
/// there until an opaque redraw covers them, matching BADB.EXE.
pub struct StoryPlayback {
    picture: Vec<u8>,
    page: usize,
    next_op: usize,
    counter: usize,
    drawn_frames: u32,
    ready: bool,
}

impl Default for StoryPlayback {
    fn default() -> Self {
        Self::new()
    }
}

impl StoryPlayback {
    pub fn new() -> Self {
        Self { picture: vec![0; SCREEN_W * SCREEN_H * 3], page: 0, next_op: 0, counter: 0, drawn_frames: 0, ready: false }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    fn apply_until_wait(&mut self, assets: &StoryAssets<'_>) {
        let pal = assets.intropal;
        while self.next_op < STORY_OPS.len() {
            let op = STORY_OPS[self.next_op];
            self.next_op += 1;
            match op {
                Op::Backdrop => {
                    self.picture.fill(0);
                    if let Some(bg) = assets.credits1 {
                        let _ = bg.blit_rgb(0, pal, &mut self.picture, SCREEN_W, SCREEN_H, 0, 0);
                    }
                }
                Op::Draw(shape, x, y) => {
                    if let Some(intro) = assets.intro {
                        let _ = intro.blit_rgb(shape, pal, &mut self.picture, SCREEN_W, SCREEN_H, x, y);
                    }
                }
                Op::ResetAnim => self.counter = 0,
                Op::Wait(_) => break,
                Op::ClearText | Op::Para(_) | Op::TextTop(_) => {}
            }
        }
    }

    fn draw_anim_frames(&mut self, assets: &StoryAssets<'_>, base: usize, count: u32) {
        let Some(intro) = assets.intro else {
            return;
        };
        let pal = assets.intropal;
        for _ in 0..count {
            let frame = base + self.counter;
            let _ = intro.blit_rgb(frame, pal, &mut self.picture, SCREEN_W, SCREEN_H, PANEL_X, PANEL_TOP);
            self.counter = (self.counter + 1) % 8;
        }
    }

    fn page_anim(page: usize) -> Option<usize> {
        story_pages().get(page).and_then(|p| p.anim)
    }

    /// Bring the picture to the requested page.
    ///
    /// elapsed_ms is time spent on the current page. When simulate_previous
    /// is set, each earlier animated page is treated as having lasted elapsed_ms
    /// as well, so a screenshot of a later page still has the accumulated fire.
    pub fn sync(&mut self, assets: &StoryAssets<'_>, page: usize, elapsed_ms: u32, simulate_previous: bool) {
        let page = page.min(STORY_PAGE_COUNT - 1);
        if !self.ready || page < self.page || simulate_previous {
            self.reset();
            self.apply_until_wait(assets);
            self.ready = true;
            self.page = 0;
            self.drawn_frames = 0;
            if simulate_previous {
                while self.page < page {
                    if let Some(base) = Self::page_anim(self.page) {
                        let frames = elapsed_ms / STORY_ANIM_FRAME_MS;
                        self.draw_anim_frames(assets, base, frames);
                    }
                    self.apply_until_wait(assets);
                    self.page += 1;
                    self.drawn_frames = 0;
                }
            } else {
                while self.page < page {
                    self.apply_until_wait(assets);
                    self.page += 1;
                    self.drawn_frames = 0;
                }
            }
        } else if page > self.page {
            while self.page < page {
                self.apply_until_wait(assets);
                self.page += 1;
                self.drawn_frames = 0;
            }
        }

        if let Some(base) = Self::page_anim(self.page) {
            let want = elapsed_ms / STORY_ANIM_FRAME_MS;
            if want > self.drawn_frames {
                self.draw_anim_frames(assets, base, want - self.drawn_frames);
                self.drawn_frames = want;
            }
        }
    }

    /// Replay recorded dwell times for pages before the current page, then
    /// animate the current page for elapsed_ms.
    pub fn sync_recorded(&mut self, assets: &StoryAssets<'_>, page: usize, dwells: &[u32], elapsed_ms: u32) {
        let page = page.min(STORY_PAGE_COUNT - 1);
        self.reset();
        self.apply_until_wait(assets);
        self.ready = true;
        self.page = 0;
        self.drawn_frames = 0;
        while self.page < page {
            if let Some(base) = Self::page_anim(self.page) {
                let dwell = dwells.get(self.page).copied().unwrap_or(0);
                self.draw_anim_frames(assets, base, dwell / STORY_ANIM_FRAME_MS);
            }
            self.apply_until_wait(assets);
            self.page += 1;
            self.drawn_frames = 0;
        }
        if let Some(base) = Self::page_anim(self.page) {
            let want = elapsed_ms / STORY_ANIM_FRAME_MS;
            if want > self.drawn_frames {
                self.draw_anim_frames(assets, base, want - self.drawn_frames);
                self.drawn_frames = want;
            }
        }
    }

    /// Copy the picture and draw the current page's narration.
    pub fn compose(&self, assets: &StoryAssets<'_>, page: usize, rgb: &mut [u8]) {
        rgb.copy_from_slice(&self.picture);
        let pages = story_pages();
        let Some(scene) = pages.get(page.min(pages.len().saturating_sub(1))) else {
            return;
        };
        if let Some(font) = assets.font {
            let mut y = if scene.text_top { 8 } else { 100 };
            for &p in &scene.paragraphs {
                y = crate::ui::draw_intro_paragraph(rgb, font, assets.text.paragraph(p), assets.intropal.rgb[72], y);
            }
        }
    }
}

#[cfg(test)]
mod story_tests {
    use super::*;

    #[test]
    fn story_has_twenty_nine_pages_before_selection() {
        let pages = story_pages();
        assert_eq!(pages.len(), STORY_PAGE_COUNT);
        assert_eq!(story_page_count(), 29);
        assert!(pages[0].anim.is_some());
        assert!(pages[6].anim.is_none());
        assert!(pages[16].anim.is_some());
        assert!(pages[6].text_top);
        assert!(!pages[0].text_top);
        assert_eq!(pages[0].paragraphs, vec![0]);
        assert_eq!(pages[1].paragraphs, vec![0, 1]);
        assert_eq!(pages[28].paragraphs, vec![26, 27, 28]);
    }

    #[test]
    fn fire_counter_resets_before_warrior_circle() {
        let resets = STORY_OPS.iter().filter(|op| matches!(op, Op::ResetAnim)).count();
        assert_eq!(resets, 1);
    }
}

// ---------------------------------------------------------------------------
// Ending (`BADB.EXE`, launched by `GAME.EXE` as `badb.exe STREBOR <char>` when
// story event 8 fires: asking Equitus, dialogue NPC 75, for the latest news).
// ---------------------------------------------------------------------------

/// Pages in the ending, one narration paragraph each, ending with "THE END.".
pub const ENDING_PAGE_COUNT: usize = 45;

/// Story event that ends the game (`GAME.EXE` event dispatcher case 8 at `0x4a66`).
pub const ENDING_EVENT: u16 = 8;

#[derive(Clone, Copy)]
enum EndOp {
    /// Redraw the desert backdrop (`CREDITS1.SHP`).
    Backdrop,
    /// Draw an `END.SHP` shape at (x, y).
    Draw(usize, i32, i32),
    /// Draw the hero overlay: `END.SHP` shape `base + char`.
    Hero(usize, i32, i32),
    /// Draw the hero overlay: `END.SHP` shape `base + 2 * char`.
    Hero2(usize, i32, i32),
    /// Save the top picture panel (x 0x29..0x117, y 0x0a..0x61).
    SavePanel,
    /// Paste the saved panel with its top at y.
    RestorePanel(i32),
    /// Restore the picture without text.
    ClearText,
    /// Text cursor y for the next paragraph.
    TextY(i32),
    /// Text cursor x (8 normally, 0 on the final page).
    TextX(i32),
    /// Show ending paragraph.
    Para(usize),
    /// Wait for a key.
    Wait,
}

const END_OPS: &[EndOp] = &[
    EndOp::Backdrop,
    EndOp::Draw(0, PANEL_X, PANEL_TOP),
    EndOp::TextY(100),
    EndOp::Para(0),
    EndOp::Wait,
    EndOp::Para(1),
    EndOp::Wait,
    EndOp::Para(2),
    EndOp::Wait,
    EndOp::Draw(1, PANEL_X, PANEL_TOP),
    EndOp::Para(3),
    EndOp::Wait,
    EndOp::ClearText,
    EndOp::Para(4),
    EndOp::Wait,
    EndOp::Para(5),
    EndOp::Wait,
    EndOp::Para(6),
    EndOp::Wait,
    EndOp::Draw(2, PANEL_X, PANEL_TOP),
    EndOp::ClearText,
    EndOp::Para(7),
    EndOp::Wait,
    EndOp::Para(8),
    EndOp::Wait,
    EndOp::Para(9),
    EndOp::Wait,
    EndOp::Draw(3, PANEL_X, PANEL_TOP),
    EndOp::Hero(14, 0xa1, 0x26),
    EndOp::ClearText,
    EndOp::Para(10),
    EndOp::Wait,
    EndOp::Para(11),
    EndOp::Wait,
    EndOp::Para(12),
    EndOp::Wait,
    EndOp::Para(13),
    EndOp::Wait,
    EndOp::Backdrop,
    EndOp::Draw(4, PANEL_X, 0x6e),
    EndOp::Hero(17, 0x70, 0xaa),
    EndOp::TextY(8),
    EndOp::Para(14),
    EndOp::Wait,
    EndOp::Para(15),
    EndOp::Wait,
    EndOp::Para(16),
    EndOp::Wait,
    EndOp::Para(17),
    EndOp::Wait,
    EndOp::Para(18),
    EndOp::Wait,
    EndOp::Backdrop,
    EndOp::Draw(5, PANEL_X, PANEL_TOP),
    EndOp::TextY(100),
    EndOp::ClearText,
    EndOp::Para(19),
    EndOp::Wait,
    EndOp::Draw(6, PANEL_X, PANEL_TOP),
    EndOp::Para(20),
    EndOp::Wait,
    EndOp::Draw(7, PANEL_X, PANEL_TOP),
    EndOp::Para(21),
    EndOp::Wait,
    EndOp::SavePanel,
    EndOp::Backdrop,
    EndOp::RestorePanel(0x6e),
    EndOp::TextY(8),
    EndOp::Para(22),
    EndOp::Wait,
    EndOp::Para(23),
    EndOp::Wait,
    EndOp::Para(24),
    EndOp::Wait,
    EndOp::Para(25),
    EndOp::Wait,
    EndOp::Backdrop,
    EndOp::Draw(8, PANEL_X, PANEL_TOP),
    EndOp::Hero(20, 0x80, 0x3f),
    EndOp::TextY(100),
    EndOp::ClearText,
    EndOp::Para(26),
    EndOp::Wait,
    EndOp::Para(27),
    EndOp::Wait,
    EndOp::Para(28),
    EndOp::Wait,
    EndOp::Draw(9, PANEL_X, PANEL_TOP),
    EndOp::ClearText,
    EndOp::Para(29),
    EndOp::Wait,
    EndOp::Para(30),
    EndOp::Wait,
    EndOp::Draw(10, PANEL_X, PANEL_TOP),
    EndOp::ClearText,
    EndOp::Para(31),
    EndOp::Wait,
    EndOp::Draw(11, PANEL_X, PANEL_TOP),
    EndOp::Hero(23, 0x69, 0x5e),
    EndOp::ClearText,
    EndOp::Para(32),
    EndOp::Wait,
    EndOp::Draw(11, PANEL_X, PANEL_TOP),
    EndOp::Draw(12, PANEL_X, PANEL_TOP),
    EndOp::SavePanel,
    EndOp::Hero2(26, 0x7b, 0x5f),
    EndOp::Para(33),
    EndOp::Wait,
    EndOp::Para(34),
    EndOp::Wait,
    EndOp::ClearText,
    EndOp::Para(35),
    EndOp::Wait,
    EndOp::Para(36),
    EndOp::Wait,
    EndOp::Para(37),
    EndOp::Wait,
    EndOp::RestorePanel(PANEL_TOP),
    EndOp::Hero2(27, 0x7b, 0x5f),
    EndOp::Para(38),
    EndOp::Wait,
    EndOp::RestorePanel(PANEL_TOP),
    EndOp::Hero2(26, 0x7b, 0x5f),
    EndOp::ClearText,
    EndOp::Para(39),
    EndOp::Wait,
    EndOp::Para(40),
    EndOp::Wait,
    EndOp::Para(41),
    EndOp::Wait,
    EndOp::Backdrop,
    EndOp::Draw(13, PANEL_X, 0x38),
    EndOp::TextY(2),
    EndOp::Para(42),
    EndOp::Wait,
    EndOp::TextY(0x94),
    EndOp::Para(43),
    EndOp::Wait,
    EndOp::Backdrop,
    EndOp::TextX(0),
    EndOp::TextY(0x5a),
    EndOp::Para(44),
    EndOp::Wait,
];

#[derive(Clone, Copy)]
struct EndText {
    para: usize,
    x: i32,
    y: i32,
}

#[derive(Clone)]
struct EndPage {
    texts: Vec<EndText>,
}

fn ending_pages() -> Vec<EndPage> {
    let mut pages = Vec::new();
    let mut texts: Vec<EndText> = Vec::new();
    let mut x = 8;
    let mut y = 100;
    for op in END_OPS {
        match *op {
            EndOp::ClearText | EndOp::Backdrop => texts.clear(),
            EndOp::TextY(v) => y = v,
            EndOp::TextX(v) => x = v,
            EndOp::Para(p) => texts.push(EndText { para: p, x, y }),
            EndOp::Wait => pages.push(EndPage { texts: texts.clone() }),
            _ => {}
        }
    }
    pages
}

pub fn ending_page_count() -> usize {
    ending_pages().len()
}

pub struct EndingAssets<'a> {
    pub end: Option<&'a ShapeTable>,
    pub credits1: Option<&'a ShapeTable>,
    pub intropal: &'a Palette,
    pub font: Option<&'a bb_assets::font::IntroFont>,
    pub text: &'a bb_assets::story::EndingText,
    pub char_idx: usize,
}

const PANEL_RECT: (i32, i32, i32, i32) = (0x29, 0x0a, 0x117, 0x61);

/// Renders ending pages by replaying the `BADB.EXE` ending script up to the page.
pub struct EndingPlayback;

impl EndingPlayback {
    pub fn new() -> Self {
        Self
    }

    fn copy_rect(src: &[u8], dst: &mut [u8], sx: i32, sy: i32, dx: i32, dy: i32, w: i32, h: i32) {
        for row in 0..h {
            for col in 0..w {
                let (x0, y0, x1, y1) = (sx + col, sy + row, dx + col, dy + row);
                if x0 < 0 || y0 < 0 || x1 < 0 || y1 < 0 || x0 >= SCREEN_W as i32 || x1 >= SCREEN_W as i32 || y0 >= SCREEN_H as i32 || y1 >= SCREEN_H as i32 {
                    continue;
                }
                let s = ((y0 as usize) * SCREEN_W + x0 as usize) * 3;
                let d = ((y1 as usize) * SCREEN_W + x1 as usize) * 3;
                dst[d..d + 3].copy_from_slice(&src[s..s + 3]);
            }
        }
    }

    fn draw(&self, assets: &EndingAssets<'_>, shape: usize, x: i32, y: i32, picture: &mut [u8]) {
        if let Some(end) = assets.end {
            let _ = end.blit_rgb(shape, assets.intropal, picture, SCREEN_W, SCREEN_H, x, y);
        }
    }

    /// Build the picture for `page` and draw its narration.
    pub fn render(&self, assets: &EndingAssets<'_>, page: usize, rgb: &mut [u8]) {
        let page = page.min(ENDING_PAGE_COUNT - 1);
        let ch = assets.char_idx.min(2);
        let mut waits = 0;
        let mut picture = vec![0; SCREEN_W * SCREEN_H * 3];
        let mut saved = vec![0; SCREEN_W * SCREEN_H * 3];
        for op in END_OPS {
            match *op {
                EndOp::Backdrop => {
                    picture.fill(0);
                    if let Some(bg) = assets.credits1 {
                        let _ = bg.blit_rgb(0, assets.intropal, &mut picture, SCREEN_W, SCREEN_H, 0, 0);
                    }
                }
                EndOp::Draw(shape, x, y) => self.draw(assets, shape, x, y, &mut picture),
                EndOp::Hero(base, x, y) => self.draw(assets, base + ch, x, y, &mut picture),
                EndOp::Hero2(base, x, y) => self.draw(assets, base + 2 * ch, x, y, &mut picture),
                EndOp::SavePanel => {
                    let (x0, y0, x1, y1) = PANEL_RECT;
                    Self::copy_rect(&picture, &mut saved, x0, y0, x0, y0, x1 - x0 + 1, y1 - y0 + 1);
                }
                EndOp::RestorePanel(top) => {
                    let (x0, y0, x1, y1) = PANEL_RECT;
                    Self::copy_rect(&saved, &mut picture, x0, y0, x0, top, x1 - x0 + 1, y1 - y0 + 1);
                }
                EndOp::Wait => {
                    if waits == page {
                        break;
                    }
                    waits += 1;
                }
                EndOp::ClearText | EndOp::TextY(_) | EndOp::TextX(_) | EndOp::Para(_) => {}
            }
        }
        rgb.copy_from_slice(&picture);

        let pages = ending_pages();
        let Some(scene) = pages.get(page) else { return };
        let Some(font) = assets.font else { return };
        let names: [&[u8]; 3] = [b"Dekker", b"Varigg", b"Jakka"];
        // Paragraphs that share a start y flow downward; a new start y begins a new block.
        let mut groups: Vec<(i32, i32, Vec<usize>)> = Vec::new();
        for t in &scene.texts {
            match groups.last_mut() {
                Some((x, y, list)) if *y == t.y && *x == t.x => list.push(t.para),
                _ => groups.push((t.x, t.y, vec![t.para])),
            }
        }
        for (x, y, list) in groups {
            let mut cy = y;
            for p in list {
                let text = assets.text.paragraph(p, names[ch]);
                cy = draw_paragraph_at(rgb, font, &text, assets.intropal.rgb[72], x, cy);
            }
        }
    }
}

/// Like `ui::draw_intro_paragraph`, but with a configurable left margin.
fn draw_paragraph_at(rgb: &mut [u8], font: &bb_assets::font::IntroFont, text: &[u8], color: [u8; 3], left: i32, top: i32) -> i32 {
    if left == 8 {
        return crate::ui::draw_intro_paragraph(rgb, font, text, color, top);
    }
    // Final page: BADB.EXE 0x04568 sets DS:0x36a5 = 2 (centered alignment) across the 320px screen.
    let total_w: i32 = text.iter().filter(|&&c| c != b'\n').map(|&c| font.width(c) as i32).sum();
    let mut x = if left == 0 { (SCREEN_W as i32 - total_w) / 2 } else { left };
    for &c in text {
        if c == b'\n' {
            continue;
        }
        crate::ui::blit_intro_glyph(rgb, font, c, x, top, color);
        x += font.width(c) as i32;
    }
    top + font.height as i32
}

#[cfg(test)]
mod ending_tests {
    use super::*;

    #[test]
    fn ending_has_forty_five_pages() {
        assert_eq!(ending_page_count(), ENDING_PAGE_COUNT);
        let pages = ending_pages();
        assert_eq!(pages[0].texts.iter().map(|t| t.para).collect::<Vec<_>>(), vec![0]);
        assert_eq!(pages[2].texts.iter().map(|t| t.para).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(pages[3].texts.iter().map(|t| t.para).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        assert_eq!(pages[4].texts.iter().map(|t| t.para).collect::<Vec<_>>(), vec![4]);
        assert_eq!(pages[44].texts[0].para, 44);
        assert_eq!(pages[44].texts[0].y, 0x5a);
        assert_eq!(pages[42].texts.len(), 1);
        assert_eq!(pages[43].texts.len(), 2);
        assert_eq!(pages[14].texts[0].y, 8);
    }
}
