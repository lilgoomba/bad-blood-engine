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
