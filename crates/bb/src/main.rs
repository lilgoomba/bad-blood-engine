#![cfg_attr(all(windows, feature = "windows-gui"), windows_subsystem = "windows")]

use bb_assets::font::Font8x8;
use bb_assets::gamedir::GameDir;
use bb_assets::map::{WorldMap, CELL_SIZE, MAP_PIXELS};
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;
use bb_assets::world::{try_step, BuildingData, Direction, InitialState, PlayerPos, StepOutcome};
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
const LAYER_NAMES: [&str; 3] = ["OVERWORLD (C00)", "CRATER (C01)", "UNDERGROUND (C02)"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Title,
    World,
    TvTitle,
}

struct Cli {
    game_dir: Option<PathBuf>,
    mode: Mode,
    map_layer: Option<u8>,
    cell_pos: Option<(i32, i32)>,
    building_override: Option<Option<usize>>,
    char_idx: Option<usize>,
    free_cam: bool,
    walk_script: Option<String>,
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
            map_layer: None,
            cell_pos: None,
            building_override: None,
            char_idx: None,
            free_cam: false,
            walk_script: None,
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
                cli.map_layer = Some(v);
            }
            "--char" => {
                let v: usize = args.next().ok_or("--char requires 0, 1, or 2")?.parse().map_err(|_| "invalid --char")?;
                if v > 2 {
                    return Err("--char must be 0, 1, or 2".into());
                }
                cli.char_idx = Some(v);
            }
            "--pos" => {
                let s = args.next().ok_or("--pos requires X,Y (world pixels)")?;
                let (xs, ys) = s.split_once(',').ok_or("--pos must be X,Y")?;
                let px: i32 = xs.parse().map_err(|_| "invalid X in --pos")?;
                let py: i32 = ys.parse().map_err(|_| "invalid Y in --pos")?;
                cli.cell_pos = Some((px / CELL_SIZE as i32, py / CELL_SIZE as i32));
            }
            "--cell" => {
                let s = args.next().ok_or("--cell requires CX,CY (8x8 cells)")?;
                let (xs, ys) = s.split_once(',').ok_or("--cell must be CX,CY")?;
                let cx: i32 = xs.parse().map_err(|_| "invalid CX in --cell")?;
                let cy: i32 = ys.parse().map_err(|_| "invalid CY in --cell")?;
                cli.cell_pos = Some((cx, cy));
            }
            "--building" => {
                let s = args.next().ok_or("--building requires <id> or none")?;
                if s.eq_ignore_ascii_case("none") || s == "-1" {
                    cli.building_override = Some(None);
                } else {
                    let id: usize = s.parse().map_err(|_| "invalid --building")?;
                    cli.building_override = Some(Some(id));
                }
            }
            "--free-cam" => cli.free_cam = true,
            "--walk" => {
                let s = args.next().ok_or("--walk requires steps like 'e6,s4'")?;
                cli.walk_script = Some(s);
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
            other => return Err(format!("unknown argument '{other}' (try --help)")),
        }
    }
    Ok(cli)
}

fn print_help() {
    println!("bad-blood-engine {} (unofficial Bad Blood DOS engine)", env!("CARGO_PKG_VERSION"));
    println!("Players must supply their own original Bad Blood DOS files.");
    println!();
    println!("USAGE: bb [OPTIONS]");
    println!("  --game-dir <PATH>      Path to Bad Blood DOS folder (or set BB_GAME_DIR)");
    println!("  --mode title|tv|world  Initial view mode (default: title)");
    println!("  --map 0|1|2            Override starting map layer (0=Overworld, 1=Crater, 2=Underground)");
    println!("  --cell CX,CY           Override starting 8x8 cell position");
    println!("  --pos X,Y              Override starting world pixel position");
    println!("  --building ID|none     Override starting building interior ID (or 'none' for outdoors)");
    println!("  --char 0|1|2           Playable character (0=Vartak, 1=Jak, 2=Dekker)");
    println!("  --free-cam             Start in debug free-pan camera mode");
    println!("  --walk <STEPS>         Run scripted steps before rendering (e.g. 's6' or 'n3,e2')");
    println!("  --screenshot <PNG>     Render one frame off-screen to PNG and exit");
    println!("  --scale 1..=6          Window / screenshot integer scale (default: 3)");
    println!("  -V, --version          Print version");
    println!("  -h, --help             Print this help");
    println!();
    println!("CONTROLS:");
    println!("  Enter / Space  Start from title screen");
    println!("  Arrow / WASD   Move player with tile collision (or pan camera in free-cam)");
    println!("  F              Toggle debug free-pan camera mode");
    println!("  1 / 2 / 3      Switch map layer directly (in free-cam mode)");
    println!("  C              Cycle character (Vartak / Jak / Dekker)");
    println!("  Tab            Toggle Populux TV bezel / full-screen view");
    println!("  T              Cycle Title / TV Title / World");
    println!("  Esc            Quit");
}

struct Assets {
    vpal: Palette,
    tpal: Palette,
    font: Font8x8,
    title0: Option<ShapeTable>,
    title1: Option<ShapeTable>,
    tv_title: ShapeTable,
    maps: [WorldMap; 3],
    buildings: BuildingData,
    initial: InitialState,
    pcs: [Option<ShapeTable>; 3],
}

impl Assets {
    fn load(dir: &GameDir) -> bb_assets::Result<Self> {
        let vpal = Palette::from_lzw(&dir.read_file("VPAL.C00")?)?;
        let tpal = dir.read_file("TITLEPAL.VGA").ok().and_then(|b| Palette::from_iff_pbm(&b).ok()).unwrap_or_else(|| vpal.clone());
        let font = Font8x8::from_lzw(&dir.read_file("FON.C00")?)?;
        let title0 = dir.read_file("TITLE0.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let title1 = dir.read_file("TITLE1.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let tv_title = ShapeTable::from_lzw(&dir.read_file("VBBB.C00")?)?;
        let maps = [WorldMap::load(dir, 0)?, WorldMap::load(dir, 1)?, WorldMap::load(dir, 2)?];
        let buildings = BuildingData::load(dir).unwrap_or_default();
        let initial = InitialState::load_or_default(dir);
        let pcs = [
            dir.read_file("VPC.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VPC.C01").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VPC.C02").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
        ];
        Ok(Self { vpal, tpal, font, title0, title1, tv_title, maps, buildings, initial, pcs })
    }
}

struct State {
    mode: Mode,
    player: PlayerPos,
    facing: Direction,
    free_cam: bool,
    cam_x: i32,
    cam_y: i32,
    char_idx: usize,
    show_hud: bool,
    step_frame: usize,
    title_tick: usize,
    status_msg: String,
    status_until: Instant,
}

impl State {
    fn sync_cam_to_player(&mut self) {
        self.cam_x = (self.player.cell_x * CELL_SIZE as i32 + 4).clamp(0, MAP_PIXELS as i32 - 1);
        self.cam_y = (self.player.cell_y * CELL_SIZE as i32 + 4).clamp(0, MAP_PIXELS as i32 - 1);
    }

    fn set_status(&mut self, msg: impl Into<String>, secs: u64) {
        self.status_msg = msg.into();
        self.status_until = Instant::now() + Duration::from_secs(secs);
    }

    fn step_player(&mut self, dir: Direction, assets: &Assets) -> StepOutcome {
        self.facing = dir;
        let outcome = try_step(&mut self.player, dir, &assets.maps, &assets.buildings);
        self.sync_cam_to_player();
        match outcome {
            StepOutcome::Moved => {
                self.step_frame = self.step_frame.wrapping_add(1);
            }
            StepOutcome::EnteredBuilding(id) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.set_status(format!("ENTERED BLD #{id}"), 3);
            }
            StepOutcome::ExitedBuilding => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.set_status("EXITED BUILDING", 3);
            }
            StepOutcome::ChangedFloor(f) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.set_status(format!("FLOOR {}", f + 1), 3);
            }
            StepOutcome::TransitionedLayer(portal) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.set_status(portal.label.to_ascii_uppercase(), 4);
            }
            StepOutcome::Blocked { hazard_damage, .. } => {
                if hazard_damage > 0 {
                    self.set_status(format!("HAZARD (-{hazard_damage} HP)"), 2);
                } else {
                    self.set_status("BLOCKED", 2);
                }
            }
            StepOutcome::LockedDoor(id) => {
                self.set_status(format!("LOCKED DOOR (#{id})"), 3);
            }
            StepOutcome::OutOfBounds => {
                self.set_status("MAP EDGE", 2);
            }
        }
        outcome
    }
}

fn run_walk_script(script: &str, state: &mut State, assets: &Assets) -> Result<(), String> {
    for token in script.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let mut chars = token.chars();
        let dch = chars.next().ok_or("empty walk token")?;
        let dir = match dch.to_ascii_lowercase() {
            'n' | 'u' => Direction::North,
            's' | 'd' => Direction::South,
            'e' | 'r' => Direction::East,
            'w' | 'l' => Direction::West,
            _ => return Err(format!("invalid direction '{dch}' in --walk (use n/s/e/w)")),
        };
        let rest: String = chars.collect();
        let count: usize = if rest.is_empty() { 1 } else { rest.parse().map_err(|_| format!("invalid count '{rest}' in --walk"))? };
        for _ in 0..count {
            state.step_player(dir, assets);
        }
    }
    Ok(())
}

fn render_frame(assets: &Assets, state: &State, rgb: &mut [u8]) {
    rgb.fill(0);
    match state.mode {
        Mode::Title => {
            if let Some(t1) = &assets.title1 {
                let idx = state.title_tick % t1.len().max(1);
                let _ = t1.blit_rgb(idx, &assets.tpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            } else if let Some(t0) = &assets.title0 {
                let idx = state.title_tick % t0.len().max(1);
                let _ = t0.blit_rgb(idx, &assets.tpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            }
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 48, 186, "PRESS ENTER TO EXPLORE WORLD", [255, 224, 96], Some([0, 0, 0]));
        }
        Mode::TvTitle => {
            let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 44, 62, "BAD BLOOD ENGINE", [255, 232, 128], Some([0, 0, 0]));
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 28, 78, "ENTER: WORLD  T: TITLE", [208, 224, 240], Some([0, 0, 0]));
        }
        Mode::World => {
            let map = &assets.maps[state.player.layer as usize];
            let overlay = state.player.building_id.and_then(|id| assets.buildings.hut(id)).map(|h| h.overlay(state.player.floor));
            let active_status = if !state.status_msg.is_empty() && Instant::now() <= state.status_until { Some(state.status_msg.as_str()) } else { None };
            let loc = match state.player.building_id {
                Some(id) => format!("{} BLD#{} ({},{})", CHAR_NAMES[state.char_idx], id, state.player.cell_x, state.player.cell_y),
                None => format!("{} ({},{})", CHAR_NAMES[state.char_idx], state.player.cell_x, state.player.cell_y),
            };
            let header = if state.free_cam { format!("{} [FREE]", LAYER_NAMES[state.player.layer as usize]) } else { LAYER_NAMES[state.player.layer as usize].to_string() };

            if state.show_hud {
                // Draw full Populux TV bezel, buttons, and bottle HUD first
                let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                let left = state.cam_x - (TV_W as i32 / 2);
                let top = state.cam_y - (TV_H as i32 / 2);
                map.render_viewport_with_overlay_rgb(&assets.vpal, left, top, overlay.as_ref(), rgb, SCREEN_W, SCREEN_H, TV_X, TV_Y, TV_W, TV_H);
                if !state.free_cam {
                    if let Some(pc_tbl) = &assets.pcs[state.char_idx] {
                        let shape_idx = state.step_frame % pc_tbl.len().clamp(1, 4);
                        let _ = pc_tbl.blit_rgb(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, (TV_X + TV_W / 2) as i32, (TV_Y + TV_H / 2) as i32);
                    }
                }
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 18, 18, &header, [255, 232, 128], Some([0, 0, 0]));
                if let Some(msg) = active_status {
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 18, 122, msg, [255, 160, 96], Some([0, 0, 0]));
                }
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 12, 186, &loc, [255, 232, 128], Some([0, 0, 0]));
            } else {
                let left = state.cam_x - (SCREEN_W as i32 / 2);
                let top = state.cam_y - (SCREEN_H as i32 / 2);
                map.render_viewport_with_overlay_rgb(&assets.vpal, left, top, overlay.as_ref(), rgb, SCREEN_W, SCREEN_H, 0, 0, SCREEN_W, SCREEN_H);
                if !state.free_cam {
                    if let Some(pc_tbl) = &assets.pcs[state.char_idx] {
                        let shape_idx = state.step_frame % pc_tbl.len().clamp(1, 4);
                        let _ = pc_tbl.blit_rgb(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, (SCREEN_W / 2) as i32, (SCREEN_H / 2) as i32);
                    }
                }
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 6, 6, &header, [255, 232, 128], Some([0, 0, 0]));
                if let Some(msg) = active_status {
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 6, 178, msg, [255, 160, 96], Some([0, 0, 0]));
                }
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 6, 189, &loc, [255, 232, 128], Some([0, 0, 0]));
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

    let mut player = PlayerPos::from(assets.initial);
    if let Some(layer) = cli.map_layer {
        player.layer = layer;
        player.building_id = None;
        player.floor = 0;
    }
    if let Some((cx, cy)) = cli.cell_pos {
        player.cell_x = cx.clamp(0, 1023);
        player.cell_y = cy.clamp(0, 1023);
        if cli.building_override.is_none() && (cx != assets.initial.cell_x || cy != assets.initial.cell_y) {
            player.building_id = None;
            player.floor = 0;
        }
    }
    if let Some(bld) = cli.building_override {
        player.building_id = bld;
        player.floor = 0;
    }

    let mut state = State {
        mode: cli.mode,
        player,
        facing: Direction::South,
        free_cam: cli.free_cam,
        cam_x: 0,
        cam_y: 0,
        char_idx: cli.char_idx.unwrap_or(assets.initial.char_idx),
        show_hud: true,
        step_frame: 0,
        title_tick: 0,
        status_msg: String::new(),
        status_until: Instant::now(),
    };
    state.sync_cam_to_player();

    if let Some(script) = &cli.walk_script {
        run_walk_script(script, &mut state, &assets)?;
    }

    let mut rgb = vec![0u8; SCREEN_W * SCREEN_H * 3];

    if let Some(shot_path) = &cli.screenshot {
        render_frame(&assets, &state, &mut rgb);
        save_png_scaled(shot_path, &rgb, SCREEN_W, SCREEN_H, cli.scale)?;
        println!(
            "Wrote screenshot to {} ({}x{}) at layer={} cell=({},{}) bld={:?}",
            shot_path.display(),
            SCREEN_W * cli.scale,
            SCREEN_H * cli.scale,
            state.player.layer,
            state.player.cell_x,
            state.player.cell_y,
            state.player.building_id
        );
        return Ok(());
    }

    let sdl = sdl2::init().map_err(|e| format!("SDL2 init failed: {e}"))?;
    let video = sdl.video().map_err(|e| format!("SDL2 video failed: {e}"))?;
    let win_w = (SCREEN_W * cli.scale) as u32;
    let win_h = (SCREEN_H * cli.scale) as u32;
    let window = video.window("Bad Blood Engine", win_w, win_h).position_centered().resizable().build().map_err(|e| format!("window creation failed: {e}"))?;
    let mut canvas = window.into_canvas().accelerated().present_vsync().build().map_err(|e| format!("canvas creation failed: {e}"))?;
    canvas.set_logical_size(SCREEN_W as u32, SCREEN_H as u32).map_err(|e| format!("logical size failed: {e}"))?;
    let creator = canvas.texture_creator();
    let mut tex = creator.create_texture_streaming(PixelFormatEnum::RGB24, SCREEN_W as u32, SCREEN_H as u32).map_err(|e| format!("texture creation failed: {e}"))?;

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
                    Keycode::F => {
                        state.free_cam = !state.free_cam;
                        if !state.free_cam {
                            state.sync_cam_to_player();
                            state.set_status("PLAYER MODE", 2);
                        } else {
                            state.set_status("FREE-CAM MODE", 2);
                        }
                    }
                    Keycode::Num1 if state.free_cam => {
                        state.player.layer = 0;
                        state.player.building_id = None;
                    }
                    Keycode::Num2 if state.free_cam => {
                        state.player.layer = 1;
                        state.player.building_id = None;
                    }
                    Keycode::Num3 if state.free_cam => {
                        state.player.layer = 2;
                        state.player.building_id = None;
                    }
                    Keycode::C => state.char_idx = (state.char_idx + 1) % 3,
                    Keycode::Tab => state.show_hud = !state.show_hud,
                    _ => {}
                },
                _ => {}
            }
        }

        if state.mode == Mode::World {
            let kb = events.keyboard_state();
            if state.free_cam {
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
                }
            } else if last_step.elapsed() >= Duration::from_millis(110) {
                let dir = if kb.is_scancode_pressed(Scancode::Up) || kb.is_scancode_pressed(Scancode::W) {
                    Some(Direction::North)
                } else if kb.is_scancode_pressed(Scancode::Down) || kb.is_scancode_pressed(Scancode::S) {
                    Some(Direction::South)
                } else if kb.is_scancode_pressed(Scancode::Left) || kb.is_scancode_pressed(Scancode::A) {
                    Some(Direction::West)
                } else if kb.is_scancode_pressed(Scancode::Right) || kb.is_scancode_pressed(Scancode::D) {
                    Some(Direction::East)
                } else {
                    None
                };
                if let Some(d) = dir {
                    state.step_player(d, &assets);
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
