#![cfg_attr(all(windows, feature = "windows-gui"), windows_subsystem = "windows")]

use bb_assets::font::Font8x8;
use bb_assets::gamedir::GameDir;
use bb_assets::map::{WorldMap, MAP_PIXELS};
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;
use sdl2::event::Event;
use sdl2::keyboard::{Keycode, Scancode};
use sdl2::pixels::PixelFormatEnum;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const SCREEN_W: usize = 320;
const SCREEN_H: usize = 200;
// Inner CRT screen rectangle of the Populux TV frame (VBBB.C00)
const TV_X: usize = 16;
const TV_Y: usize = 16;
const TV_W: usize = 198;
const TV_H: usize = 118;

const CHAR_NAMES: [&str; 3] = ["VARTAK", "JAK", "DEKKER"];
const LAYER_NAMES: [&str; 3] = ["OVERWORLD (C00)", "INTERIORS (C01)", "UNDERGROUND (C02)"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Title,
    World,
    TvTitle,
}

struct Cli {
    game_dir: Option<PathBuf>,
    mode: Mode,
    map_layer: u8,
    cam_x: i32,
    cam_y: i32,
    char_idx: usize,
    screenshot: Option<PathBuf>,
    scale: usize,
    show_version: bool,
    show_help: bool,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            game_dir: None,
            mode: Mode::Title,
            map_layer: 0,
            // Interesting overworld town/road area near center of MAP.C00
            cam_x: 32 * 128,
            cam_y: 31 * 128,
            char_idx: 0,
            screenshot: None,
            scale: 3,
            show_version: false,
            show_help: false,
        }
    }
}

fn parse_cli() -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" | "-V" => cli.show_version = true,
            "--help" | "-h" => cli.show_help = true,
            "--game-dir" => {
                let p = args.next().ok_or("--game-dir requires a path")?;
                cli.game_dir = Some(PathBuf::from(p));
            }
            "--mode" => {
                let m = args.next().ok_or("--mode requires title|tv|world")?;
                cli.mode = match m.as_str() {
                    "title" => Mode::Title,
                    "tv" => Mode::TvTitle,
                    "world" => Mode::World,
                    _ => return Err(format!("unknown --mode '{m}' (expected title, tv, or world)")),
                };
            }
            "--map" => {
                let v: u8 = args.next().ok_or("--map requires 0, 1, or 2")?.parse().map_err(|_| "invalid --map")?;
                if v > 2 {
                    return Err("--map must be 0, 1, or 2".into());
                }
                cli.map_layer = v;
            }
            "--char" => {
                let v: usize = args.next().ok_or("--char requires 0, 1, or 2")?.parse().map_err(|_| "invalid --char")?;
                if v > 2 {
                    return Err("--char must be 0, 1, or 2".into());
                }
                cli.char_idx = v;
            }
            "--pos" => {
                let s = args.next().ok_or("--pos requires X,Y")?;
                let (xs, ys) = s.split_once(',').ok_or("--pos must be X,Y")?;
                cli.cam_x = xs.parse().map_err(|_| "invalid X in --pos")?;
                cli.cam_y = ys.parse().map_err(|_| "invalid Y in --pos")?;
            }
            "--screenshot" => {
                let p = args.next().ok_or("--screenshot requires a PNG path")?;
                cli.screenshot = Some(PathBuf::from(p));
            }
            "--scale" => {
                let v: usize = args.next().ok_or("--scale requires 1..=6")?.parse().map_err(|_| "invalid --scale")?;
                if !(1..=6).contains(&v) {
                    return Err("--scale must be between 1 and 6".into());
                }
                cli.scale = v;
            }
            other => return Err(format!("unrecognized argument: {other}")),
        }
    }
    Ok(cli)
}

fn print_help() {
    println!(
        "bad-blood-engine {} — Unofficial Bad Blood (1990) DOS engine in Rust/SDL2

USAGE:
  bb [OPTIONS]

OPTIONS:
  --game-dir <PATH>      Path to your original Bad Blood DOS directory (or set BB_GAME_DIR)
  --mode <title|tv|world> Starting screen (default: title)
  --map <0|1|2>          Map layer: 0=Overworld, 1=Interiors, 2=Underground (default: 0)
  --pos <X,Y>            Starting world pixel coordinates (0..8191)
  --char <0|1|2>         Character sprite: 0=Vartak, 1=Jak, 2=Dekker
  --screenshot <FILE>    Render one frame to a PNG file and exit (no display required)
  --scale <1..6>         Integer scale factor for window / screenshot (default: 3)
  --version              Print version and exit
  --help                 Print this help and exit

CONTROLS:
  Enter / Space          Start exploring world from title screen
  Arrows / WASD          Walk / pan camera (hold Shift for fast pan)
  1 / 2 / 3              Switch map layer (Overworld / Interiors / Underground)
  C                      Cycle player character sprite (Vartak / Jak / Dekker)
  Tab                    Toggle bottom gameplay HUD (VBBB.C01)
  T                      Return to Title sequence
  Esc                    Quit",
        env!("CARGO_PKG_VERSION")
    );
}

struct Assets {
    vpal: Palette,
    tpal: Option<Palette>,
    font: Font8x8,
    maps: [WorldMap; 3],
    title0: Option<ShapeTable>,
    title1: Option<ShapeTable>,
    tv_title: ShapeTable,
    pcs: [Option<ShapeTable>; 3],
}

impl Assets {
    fn load(dir: &GameDir) -> bb_assets::Result<Self> {
        let vpal = Palette::from_lzw(&dir.read_file("VPAL.C00")?)?;
        let tpal = dir.read_file("TITLEPAL.VGA").ok().and_then(|d| Palette::from_iff_pbm(&d).ok());
        let font = Font8x8::from_lzw(&dir.read_file("FON.C00")?)?;
        let maps = [WorldMap::load(dir, 0)?, WorldMap::load(dir, 1)?, WorldMap::load(dir, 2)?];
        let title0 = dir.read_file("TITLE0.SHP").ok().and_then(|d| ShapeTable::from_lzw(&d).ok());
        let title1 = dir.read_file("TITLE1.SHP").ok().and_then(|d| ShapeTable::from_lzw(&d).ok());
        let tv_title = ShapeTable::from_lzw(&dir.read_file("VBBB.C00")?)?;
        let pcs = [
            dir.read_file("VPC.C00").ok().and_then(|d| ShapeTable::from_lzw(&d).ok()),
            dir.read_file("VPC.C01").ok().and_then(|d| ShapeTable::from_lzw(&d).ok()),
            dir.read_file("VPC.C02").ok().and_then(|d| ShapeTable::from_lzw(&d).ok()),
        ];
        Ok(Self {
            vpal,
            tpal,
            font,
            maps,
            title0,
            title1,
            tv_title,
            pcs,
        })
    }
}

struct State {
    mode: Mode,
    map_layer: usize,
    cam_x: i32,
    cam_y: i32,
    char_idx: usize,
    show_hud: bool,
    step_frame: usize,
    title_tick: usize,
}

fn render_frame(assets: &Assets, state: &State, rgb: &mut [u8]) {
    rgb.fill(0);
    match state.mode {
        Mode::Title => {
            if let (Some(tpal), Some(t0)) = (&assets.tpal, &assets.title0) {
                let mut idx_buf = vec![0u8; SCREEN_W * SCREEN_H];
                let frames0 = t0.len();
                let frames1 = assets.title1.as_ref().map_or(0, ShapeTable::len);
                let total = frames0 + frames1;
                let phase = if total > 0 { state.title_tick % total } else { 0 };
                if phase < frames0 {
                    for f in 0..=phase {
                        let _ = t0.blit_onto(f, &mut idx_buf, SCREEN_W, SCREEN_H, 0, 0);
                    }
                } else if let Some(t1) = &assets.title1 {
                    let p1 = phase - frames0;
                    for f in 0..=p1 {
                        let _ = t1.blit_onto(f, &mut idx_buf, SCREEN_W, SCREEN_H, 0, 0);
                    }
                }
                for (i, &c) in idx_buf.iter().enumerate() {
                    let col = tpal.color(c);
                    rgb[i * 3] = col[0];
                    rgb[i * 3 + 1] = col[1];
                    rgb[i * 3 + 2] = col[2];
                }
                assets
                    .font
                    .draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 52, 186, "PRESS ENTER TO EXPLORE", [255, 232, 96], Some([0, 0, 0]));
            } else {
                let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            }
        }
        Mode::TvTitle => {
            let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            assets
                .font
                .draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 26, 126, "PRESS ENTER TO EXPLORE", [255, 232, 96], Some([0, 0, 0]));
        }
        Mode::World => {
            let map = &assets.maps[state.map_layer];
            if state.show_hud {
                // Draw full Populux TV bezel, buttons, and bottle HUD first
                let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                // Render the live scrolling world inside the TV screen opening
                let left = state.cam_x - (TV_W as i32 / 2);
                let top = state.cam_y - (TV_H as i32 / 2);
                map.render_viewport_rgb(&assets.vpal, left, top, rgb, SCREEN_W, SCREEN_H, TV_X, TV_Y, TV_W, TV_H);
                if let Some(pc_tbl) = &assets.pcs[state.char_idx] {
                    let shape_idx = state.step_frame % pc_tbl.len().min(4).max(1);
                    let _ = pc_tbl.blit_rgb(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, (TV_X + TV_W / 2) as i32, (TV_Y + TV_H / 2) as i32);
                }
                let info = format!("{} ({},{})", CHAR_NAMES[state.char_idx], state.cam_x / 32, state.cam_y / 32);
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 12, 186, &info, [255, 232, 128], Some([0, 0, 0]));
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 18, 18, LAYER_NAMES[state.map_layer], [255, 232, 128], Some([0, 0, 0]));
            } else {
                let left = state.cam_x - (SCREEN_W as i32 / 2);
                let top = state.cam_y - (SCREEN_H as i32 / 2);
                map.render_viewport_rgb(&assets.vpal, left, top, rgb, SCREEN_W, SCREEN_H, 0, 0, SCREEN_W, SCREEN_H);
                if let Some(pc_tbl) = &assets.pcs[state.char_idx] {
                    let shape_idx = state.step_frame % pc_tbl.len().min(4).max(1);
                    let _ = pc_tbl.blit_rgb(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, (SCREEN_W / 2) as i32, (SCREEN_H / 2) as i32);
                }
            }
        }
    }
}

fn save_png_scaled(path: &Path, rgb: &[u8], w: usize, h: usize, scale: usize) -> Result<(), String> {
    let out_w = w * scale;
    let out_h = h * scale;
    let mut scaled = vec![0u8; out_w * out_h * 3];
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 3;
            let r = rgb[src];
            let g = rgb[src + 1];
            let b = rgb[src + 2];
            for sy in 0..scale {
                let dy = y * scale + sy;
                for sx in 0..scale {
                    let dx = x * scale + sx;
                    let dst = (dy * out_w + dx) * 3;
                    scaled[dst] = r;
                    scaled[dst + 1] = g;
                    scaled[dst + 2] = b;
                }
            }
        }
    }

    let file = File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), out_w as u32, out_h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| format!("PNG header error: {e}"))?;
    writer.write_image_data(&scaled).map_err(|e| format!("PNG write error: {e}"))?;
    Ok(())
}

fn run() -> Result<(), String> {
    let cli = parse_cli()?;
    if cli.show_version {
        println!("bad-blood-engine {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if cli.show_help {
        print_help();
        return Ok(());
    }

    let game_dir = GameDir::discover(cli.game_dir.as_deref()).map_err(|e| e.to_string())?;
    let assets = Assets::load(&game_dir).map_err(|e| format!("failed loading assets from {}: {e}", game_dir.root().display()))?;

    let mut state = State {
        mode: cli.mode,
        map_layer: cli.map_layer as usize,
        cam_x: cli.cam_x.clamp(0, MAP_PIXELS as i32 - 1),
        cam_y: cli.cam_y.clamp(0, MAP_PIXELS as i32 - 1),
        char_idx: cli.char_idx,
        show_hud: true,
        step_frame: 0,
        title_tick: 0,
    };

    let mut rgb = vec![0u8; SCREEN_W * SCREEN_H * 3];

    if let Some(shot_path) = &cli.screenshot {
        render_frame(&assets, &state, &mut rgb);
        save_png_scaled(shot_path, &rgb, SCREEN_W, SCREEN_H, cli.scale)?;
        println!("Wrote screenshot to {} ({}x{})", shot_path.display(), SCREEN_W * cli.scale, SCREEN_H * cli.scale);
        return Ok(());
    }

    let sdl = sdl2::init().map_err(|e| format!("SDL2 init failed: {e}"))?;
    let video = sdl.video().map_err(|e| format!("SDL2 video failed: {e}"))?;
    let win_w = (SCREEN_W * cli.scale) as u32;
    let win_h = (SCREEN_H * cli.scale) as u32;
    let window = video
        .window("Bad Blood Engine", win_w, win_h)
        .position_centered()
        .resizable()
        .build()
        .map_err(|e| format!("window creation failed: {e}"))?;
    let mut canvas = window.into_canvas().accelerated().present_vsync().build().map_err(|e| format!("canvas creation failed: {e}"))?;
    canvas.set_logical_size(SCREEN_W as u32, SCREEN_H as u32).map_err(|e| format!("logical size failed: {e}"))?;
    let creator = canvas.texture_creator();
    let mut tex = creator
        .create_texture_streaming(PixelFormatEnum::RGB24, SCREEN_W as u32, SCREEN_H as u32)
        .map_err(|e| format!("texture creation failed: {e}"))?;

    let mut events = sdl.event_pump().map_err(|e| format!("event pump failed: {e}"))?;
    let mut last_anim = Instant::now();
    let mut last_step = Instant::now();

    'main: loop {
        for ev in events.poll_iter() {
            match ev {
                Event::Quit { .. } => break 'main,
                Event::KeyDown { keycode: Some(k), .. } => match k {
                    Keycode::Escape => break 'main,
                    Keycode::Return | Keycode::Space => {
                        if state.mode != Mode::World {
                            state.mode = Mode::World;
                        }
                    }
                    Keycode::T => {
                        state.mode = match state.mode {
                            Mode::Title => Mode::TvTitle,
                            Mode::TvTitle => Mode::World,
                            Mode::World => Mode::Title,
                        };
                    }
                    Keycode::Num1 => state.map_layer = 0,
                    Keycode::Num2 => state.map_layer = 1,
                    Keycode::Num3 => state.map_layer = 2,
                    Keycode::C => state.char_idx = (state.char_idx + 1) % 3,
                    Keycode::Tab => state.show_hud = !state.show_hud,
                    _ => {}
                },
                _ => {}
            }
        }

        if state.mode == Mode::World {
            let kb = events.keyboard_state();
            let fast = kb.is_scancode_pressed(Scancode::LShift) || kb.is_scancode_pressed(Scancode::RShift);
            let speed = if fast { 12 } else { 3 };
            let mut dx = 0;
            let mut dy = 0;
            if kb.is_scancode_pressed(Scancode::Left) || kb.is_scancode_pressed(Scancode::A) {
                dx -= speed;
            }
            if kb.is_scancode_pressed(Scancode::Right) || kb.is_scancode_pressed(Scancode::D) {
                dx += speed;
            }
            if kb.is_scancode_pressed(Scancode::Up) || kb.is_scancode_pressed(Scancode::W) {
                dy -= speed;
            }
            if kb.is_scancode_pressed(Scancode::Down) || kb.is_scancode_pressed(Scancode::S) {
                dy += speed;
            }
            if dx != 0 || dy != 0 {
                state.cam_x = (state.cam_x + dx).clamp(0, MAP_PIXELS as i32 - 1);
                state.cam_y = (state.cam_y + dy).clamp(0, MAP_PIXELS as i32 - 1);
                if last_step.elapsed() >= Duration::from_millis(120) {
                    state.step_frame = state.step_frame.wrapping_add(1);
                    last_step = Instant::now();
                }
            }
        } else if last_anim.elapsed() >= Duration::from_millis(650) {
            state.title_tick = state.title_tick.wrapping_add(1);
            last_anim = Instant::now();
        }

        render_frame(&assets, &state, &mut rgb);
        tex.update(None, &rgb, SCREEN_W * 3).map_err(|e| format!("texture update failed: {e}"))?;
        canvas.clear();
        canvas.copy(&tex, None, None).map_err(|e| format!("canvas copy failed: {e}"))?;
        canvas.present();
        std::thread::sleep(Duration::from_millis(16));
    }

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
