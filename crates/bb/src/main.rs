#![cfg_attr(all(windows, feature = "windows-gui"), windows_subsystem = "windows")]

use bb_assets::font::Font8x8;
use bb_assets::gam::{DayPhase, GameState, PHASE_TICKS_PER_CYCLE};
use bb_assets::gamedir::GameDir;
use bb_assets::gen::{monster_anim_spec, vpep_file_index, MonsterGenTable, PLAYER_ANIM_SPEC};
use bb_assets::map::{terrain, WorldMap, CELL_SIZE, MAP_PIXELS};
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;
use bb_assets::world::{collides_with_entity, step_delta, try_step, BuildingData, Direction, InitialState, PlayerPos, StepOutcome};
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
    save_slot: u8,
    map_layer: Option<u8>,
    cell_pos: Option<(i32, i32)>,
    building_override: Option<Option<usize>>,
    char_idx: Option<usize>,
    time_override: Option<DayPhase>,
    no_hud: bool,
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
            save_slot: 99,
            map_layer: None,
            cell_pos: None,
            building_override: None,
            char_idx: None,
            time_override: None,
            no_hud: false,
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
            "--save" => {
                let v: u8 = args.next().ok_or("--save requires 0, 1, 2, or 99")?.parse().map_err(|_| "invalid --save")?;
                if !matches!(v, 0 | 1 | 2 | 99) {
                    return Err("--save must be 0, 1, 2, or 99".into());
                }
                cli.save_slot = v;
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
            "--time" => {
                let t = args.next().ok_or("--time requires dawn|day|dusk|night")?;
                cli.time_override = Some(match t.to_ascii_lowercase().as_str() {
                    "dawn" | "0" => DayPhase::Dawn,
                    "day" | "1" => DayPhase::Day,
                    "dusk" | "2" => DayPhase::Dusk,
                    "night" | "3" => DayPhase::Night,
                    _ => return Err(format!("unknown --time '{t}' (expected dawn, day, dusk, or night)")),
                });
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
            "--no-hud" => cli.no_hud = true,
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
    println!("  --save 0|1|2|99        GAM slot to load (default: 99 new game)");
    println!("  --map 0|1|2            Override starting map layer (0=Overworld, 1=Crater, 2=Underground)");
    println!("  --char 0|1|2           Override character (0=Vartak, 1=Jak, 2=Dekker)");
    println!("  --time dawn|day|dusk|night  Override time-of-day phase");
    println!("  --cell CX,CY           Override starting cell coordinate (0..1023)");
    println!("  --pos X,Y              Override starting world pixel coordinate (0..8191)");
    println!("  --building ID|none     Override starting building/hut interior");
    println!("  --no-hud               Start in full-screen map view without TV bezel");
    println!("  --free-cam             Start in debug free-camera mode (no collision)");
    println!("  --walk STEPS           Run comma-separated steps (e.g. 's5,e3') before render/exit");
    println!("  --screenshot OUT.png   Render one frame headless to PNG and exit");
    println!("  --scale 1..6           Window/screenshot integer scale (default: 3)");
    println!("  -V, --version          Print version and exit");
    println!("  -h, --help             Print this help and exit");
    println!();
    println!("CONTROLS (in world mode):");
    println!("  Arrows / WASD  Move player (with terrain, building & entity collision)");
    println!("  N              Cycle time of day (Dawn / Day / Dusk / Night)");
    println!("  F              Toggle debug free-camera mode");
    println!("  1 / 2 / 3      Jump to Overworld / Crater / Underground");
    println!("  C              Cycle character sprite (Vartak / Jak / Dekker)");
    println!("  H              Toggle Populux TV bezel HUD vs full-screen map");
    println!("  T              Return to title screen");
    println!("  ESC            Quit");
}

struct Assets {
    vpal: Palette,
    tpal: Palette,
    font: Font8x8,
    title0: Option<ShapeTable>,
    title1: Option<ShapeTable>,
    tv_title: ShapeTable,
    vday: [Option<ShapeTable>; 4],
    maps: [WorldMap; 3],
    buildings: BuildingData,
    initial: InitialState,
    gam: Option<GameState>,
    gen: Option<MonsterGenTable>,
    pcs: [Option<ShapeTable>; 3],
    vpep: [Option<ShapeTable>; 2],
    vobj: Option<ShapeTable>,
    vmon: Vec<Option<ShapeTable>>,
}

impl Assets {
    fn load(dir: &GameDir, save_slot: u8) -> bb_assets::Result<Self> {
        let vpal = Palette::from_lzw(&dir.read_file("VPAL.C00")?)?;
        let tpal = dir.read_file("TITLEPAL.VGA").ok().and_then(|b| Palette::from_iff_pbm(&b).ok()).unwrap_or_else(|| vpal.clone());
        let font = Font8x8::from_lzw(&dir.read_file("FON.C00")?)?;
        let title0 = dir.read_file("TITLE0.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let title1 = dir.read_file("TITLE1.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let tv_title = ShapeTable::from_lzw(&dir.read_file("VBBB.C00")?)?;
        let vday = [
            dir.read_file("VDAY.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VDAY.C01").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VDAY.C02").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VDAY.C03").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
        ];
        let maps = [WorldMap::load(dir, 0)?, WorldMap::load(dir, 1)?, WorldMap::load(dir, 2)?];
        let buildings = BuildingData::load(dir).unwrap_or_default();
        let initial = InitialState::load_or_default(dir);
        let gam = GameState::load(dir, save_slot).ok().or_else(|| GameState::load_initial(dir).ok());
        let gen = MonsterGenTable::load(dir).ok();
        let pcs = [
            dir.read_file("VPC.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VPC.C01").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VPC.C02").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
        ];
        let vpep = [dir.read_file("VPEP.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()), dir.read_file("VPEP.C01").ok().and_then(|b| ShapeTable::from_lzw(&b).ok())];
        let vobj = dir.read_file("VOBJ.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let mut vmon = Vec::with_capacity(27);
        for m in 0..=26u8 {
            let tbl = dir.read_file(&format!("VMON.C{m:02}")).ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
            vmon.push(tbl);
        }
        Ok(Self { vpal, tpal, font, title0, title1, tv_title, vday, maps, buildings, initial, gam, gen, pcs, vpep, vobj, vmon })
    }
}

#[derive(Clone, Debug)]
struct LiveNpc {
    npc_idx: usize,
    home_x: i32,
    home_y: i32,
    cell_x: i32,
    cell_y: i32,
    layer: u8,
    building_id: Option<usize>,
    floor: usize,
    wander_radius: i32,
    pose_shape: u8,
    facing: Direction,
    anim_tick: usize,
}

#[derive(Clone, Debug)]
struct LiveMonster {
    region_idx: usize,
    monster_type: u8,
    cell_x: i32,
    cell_y: i32,
    layer: u8,
    facing: Direction,
    anim_tick: usize,
}

struct State {
    mode: Mode,
    player: PlayerPos,
    facing: Direction,
    free_cam: bool,
    cam_x: i32,
    cam_y: i32,
    char_idx: usize,
    day_phase: DayPhase,
    phase_ticks_left: u32,
    show_hud: bool,
    step_frame: usize,
    player_moving_ticks: u8,
    world_tick: u64,
    rng_state: u32,
    npcs: Vec<LiveNpc>,
    monsters: Vec<LiveMonster>,
    title_tick: usize,
    status_msg: String,
    status_until: Instant,
}

impl State {
    fn next_rand(&mut self) -> u32 {
        self.rng_state = self.rng_state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.rng_state >> 16
    }

    fn sync_cam_to_player(&mut self) {
        self.cam_x = (self.player.cell_x * CELL_SIZE as i32 + 4).clamp(0, MAP_PIXELS as i32 - 1);
        self.cam_y = (self.player.cell_y * CELL_SIZE as i32 + 4).clamp(0, MAP_PIXELS as i32 - 1);
    }

    fn set_status(&mut self, msg: impl Into<String>, secs: u64) {
        self.status_msg = msg.into();
        self.status_until = Instant::now() + Duration::from_secs(secs);
    }

    /// Rebuilds scheduled NPCs for the current `day_phase` from `GAM.xxx`.
    fn rebuild_npcs(&mut self, assets: &Assets) {
        self.npcs.clear();
        let Some(gam) = &assets.gam else { return };
        for (idx, rec) in gam.npcs.iter().enumerate() {
            if !rec.is_present() {
                continue;
            }
            let sched = rec.schedule_for(self.day_phase);
            if sched.cell_x <= 0 && sched.cell_y <= 0 {
                continue;
            }
            self.npcs.push(LiveNpc {
                npc_idx: idx,
                home_x: sched.cell_x as i32,
                home_y: sched.cell_y as i32,
                cell_x: sched.cell_x as i32,
                cell_y: sched.cell_y as i32,
                layer: sched.layer.min(2),
                building_id: sched.building_id,
                floor: sched.floor as usize,
                wander_radius: sched.wander_radius as i32,
                pose_shape: sched.pose_shape,
                facing: rec.default_facing,
                anim_tick: idx % 3,
            });
        }
    }

    /// Applies saved active entity slots (`GAM.xxx` `active_entities[1..16]`) on top of
    /// scheduled NPC positions so mid-game saves like `GAM.000` match `GAME.EXE`'s live scene.
    fn apply_saved_active_entities(&mut self, assets: &Assets) {
        let Some(gam) = &assets.gam else { return };
        for slot in gam.active_entities.iter().skip(1) {
            if slot.active_state != 1 {
                continue;
            }
            let npc_idx = slot.npc_id as usize;
            if let Some(npc) = self.npcs.iter_mut().find(|n| n.npc_idx == npc_idx) {
                npc.cell_x = slot.cell_x as i32;
                npc.cell_y = slot.cell_y as i32;
                npc.home_x = slot.cell_x as i32;
                npc.home_y = slot.cell_y as i32;
                npc.layer = slot.layer.min(2);
                npc.building_id = slot.building_id;
                npc.floor = slot.floor as usize;
                npc.facing = slot.facing;
                npc.pose_shape = 0;
            }
        }
    }

    /// Deterministically populates wilderness monsters from `GEN.000` for the current
    /// `(layer, day_phase)`, placing them on passable outdoor cells inside each region.
    fn rebuild_monsters(&mut self, assets: &Assets) {
        self.monsters.clear();
        let Some(gen) = &assets.gen else { return };
        let layer = self.player.layer;
        let map = &assets.maps[layer as usize];
        let is_night = self.day_phase.is_night_spawns();

        for (reg_idx, reg) in gen.regions.iter().enumerate() {
            if reg.layer != layer {
                continue;
            }
            let max_m = if is_night { reg.night_max_monsters } else { reg.day_max_monsters };
            let count = (max_m.clamp(0, 6)) as usize;
            if count == 0 {
                continue;
            }
            let w = (reg.x_max as i32 - reg.x_min as i32).max(1);
            let h = (reg.y_max as i32 - reg.y_min as i32).max(1);
            let mut seed: u32 = ((reg_idx as u32 + 1) * 7919) ^ (if is_night { 0x5a5a_1234 } else { 0x1357_9bdf });

            for _ in 0..count {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let roll = ((seed >> 16) % 100) as u8;
                let Some(mtype) = gen.pick_monster_type(reg_idx, is_night, roll) else {
                    continue;
                };

                // Try up to 12 candidate passable outdoor cells inside this region
                let mut placed = None;
                for _ in 0..12 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let cx = reg.x_min as i32 + ((seed >> 16) as i32 % w);
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let cy = reg.y_min as i32 + ((seed >> 16) as i32 % h);
                    if !(2..=1017).contains(&cx) || !(2..=1017).contains(&cy) {
                        continue;
                    }
                    let flags = map.cell_type_at(cx, cy, None).unwrap_or(terrain::SOLID);
                    if terrain::blocks_foot(flags) || (flags & terrain::BLD_ENTER) != 0 {
                        continue;
                    }
                    // Keep clear of the player's starting/current tile
                    if (cx - self.player.cell_x).abs() <= 2 && (cy - self.player.cell_y).abs() <= 2 {
                        continue;
                    }
                    placed = Some((cx, cy));
                    break;
                }

                if let Some((cx, cy)) = placed {
                    let facing = match (seed >> 24) & 3 {
                        0 => Direction::North,
                        1 => Direction::East,
                        2 => Direction::South,
                        _ => Direction::West,
                    };
                    self.monsters.push(LiveMonster { region_idx: reg_idx, monster_type: mtype, cell_x: cx, cell_y: cy, layer, facing, anim_tick: ((seed >> 20) as usize) % 4 });
                }
            }
        }
    }

    fn set_day_phase(&mut self, phase: DayPhase, assets: &Assets, announce: bool) {
        self.day_phase = phase;
        self.phase_ticks_left = PHASE_TICKS_PER_CYCLE;
        self.rebuild_npcs(assets);
        self.rebuild_monsters(assets);
        if announce {
            self.set_status(format!("TIME: {}", phase.label()), 3);
        }
    }

    fn active_entity_cells(&self) -> Vec<(i32, i32)> {
        let mut cells = Vec::new();
        for npc in &self.npcs {
            if npc.layer == self.player.layer && npc.building_id == self.player.building_id && npc.floor == self.player.floor {
                cells.push((npc.cell_x, npc.cell_y));
            }
        }
        if self.player.building_id.is_none() {
            for mon in &self.monsters {
                if mon.layer == self.player.layer {
                    cells.push((mon.cell_x, mon.cell_y));
                }
            }
        }
        cells
    }

    fn step_player(&mut self, dir: Direction, assets: &Assets) -> StepOutcome {
        self.facing = dir;
        self.player_moving_ticks = 10;

        // Check entity collision before moving (NPCs & monsters on the same layer/building/floor)
        let (dx, dy) = step_delta(dir);
        let tx = self.player.cell_x + dx;
        let ty = self.player.cell_y + dy;
        let occupied = self.active_entity_cells();
        if collides_with_entity(tx, ty, &occupied) {
            self.set_status("BLOCKED (ENTITY)", 2);
            return StepOutcome::Blocked { flags: terrain::SOLID, hazard_damage: 0 };
        }

        let prev_layer = self.player.layer;
        let outcome = try_step(&mut self.player, dir, &assets.maps, &assets.buildings);
        self.sync_cam_to_player();
        if self.player.layer != prev_layer {
            self.rebuild_monsters(assets);
        }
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

    fn tick_world(&mut self, assets: &Assets) {
        self.world_tick = self.world_tick.wrapping_add(1);
        if self.player_moving_ticks > 0 {
            self.player_moving_ticks -= 1;
        }

        // Day/night countdown (advances every ~51 seconds at 60 FPS, matching 0x0c00 ticks)
        if self.phase_ticks_left > 0 {
            self.phase_ticks_left -= 1;
        } else {
            let next = self.day_phase.next();
            self.set_day_phase(next, assets, true);
        }

        // Animate & gently wander nearby NPCs and monsters every 18 frames (~3.3 Hz)
        if self.world_tick % 18 != 0 {
            return;
        }
        let px = self.player.cell_x;
        let py = self.player.cell_y;
        let player_layer = self.player.layer;
        let player_bld = self.player.building_id;
        let player_floor = self.player.floor;

        // Animate/wander visible NPCs
        for i in 0..self.npcs.len() {
            let (layer, bld, floor, cx, cy, home_x, home_y, radius, pose) = {
                let n = &self.npcs[i];
                (n.layer, n.building_id, n.floor, n.cell_x, n.cell_y, n.home_x, n.home_y, n.wander_radius, n.pose_shape)
            };
            if layer != player_layer || bld != player_bld || floor != player_floor {
                continue;
            }
            if (cx - px).abs() > 36 || (cy - py).abs() > 28 {
                continue;
            }
            self.npcs[i].anim_tick = self.npcs[i].anim_tick.wrapping_add(1);
            if radius > 0 && pose == 0 && (self.next_rand() % 4) == 0 {
                let dir = match self.next_rand() & 3 {
                    0 => Direction::North,
                    1 => Direction::East,
                    2 => Direction::South,
                    _ => Direction::West,
                };
                self.npcs[i].facing = dir;
                let (dx, dy) = step_delta(dir);
                let nx = cx + dx;
                let ny = cy + dy;
                if (nx - home_x).abs() <= radius && (ny - home_y).abs() <= radius && ((nx - px).abs() > 1 || (ny - py).abs() > 1) {
                    let mut probe = PlayerPos { layer, cell_x: cx, cell_y: cy, building_id: bld, floor };
                    if try_step(&mut probe, dir, &assets.maps, &assets.buildings) == StepOutcome::Moved && probe.building_id == bld && probe.layer == layer {
                        self.npcs[i].cell_x = probe.cell_x;
                        self.npcs[i].cell_y = probe.cell_y;
                    }
                }
            }
        }

        // Animate/wander nearby wilderness monsters
        if player_bld.is_none() {
            for i in 0..self.monsters.len() {
                let (layer, cx, cy, reg_idx) = {
                    let m = &self.monsters[i];
                    (m.layer, m.cell_x, m.cell_y, m.region_idx)
                };
                if layer != player_layer || (cx - px).abs() > 36 || (cy - py).abs() > 28 {
                    continue;
                }
                self.monsters[i].anim_tick = self.monsters[i].anim_tick.wrapping_add(1);
                if (self.next_rand() % 3) == 0 {
                    let dir = match self.next_rand() & 3 {
                        0 => Direction::North,
                        1 => Direction::East,
                        2 => Direction::South,
                        _ => Direction::West,
                    };
                    self.monsters[i].facing = dir;
                    let (dx, dy) = step_delta(dir);
                    let nx = cx + dx;
                    let ny = cy + dy;
                    let in_region = assets.gen.as_ref().and_then(|g| g.regions.get(reg_idx)).is_some_and(|r| r.contains(layer, nx, ny));
                    if in_region && ((nx - px).abs() > 1 || (ny - py).abs() > 1) {
                        let flags = assets.maps[layer as usize].cell_type_at(nx, ny, None).unwrap_or(terrain::SOLID);
                        if !terrain::blocks_foot(flags) && (flags & terrain::BLD_ENTER) == 0 {
                            self.monsters[i].cell_x = nx;
                            self.monsters[i].cell_y = ny;
                        }
                    }
                }
            }
        }
    }
}

fn run_walk_script(script: &str, state: &mut State, assets: &Assets) -> Result<(), String> {
    for token in script.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let mut chars = token.chars();
        let dch = chars.next().ok_or("empty walk token")?;
        let dir = match dch.to_ascii_lowercase() {
            'n' | 'u' => Direction::North,
            'e' | 'r' => Direction::East,
            's' | 'd' => Direction::South,
            'w' | 'l' => Direction::West,
            _ => return Err(format!("unknown walk direction '{dch}' in --walk (use n/e/s/w)")),
        };
        let rest: String = chars.collect();
        let count: usize = if rest.is_empty() { 1 } else { rest.parse().map_err(|_| format!("invalid count '{rest}' in --walk"))? };
        for _ in 0..count {
            state.step_player(dir, assets);
        }
    }
    Ok(())
}

enum SpriteDraw<'a> {
    Player { sx: i32, sy: i32 },
    Npc { npc: &'a LiveNpc, sx: i32, sy: i32 },
    Monster { mon: &'a LiveMonster, sx: i32, sy: i32 },
}

fn render_world_entities(assets: &Assets, state: &State, rgb: &mut [u8], left: i32, top: i32, vx: usize, vy: usize, vw: usize, vh: usize) {
    let clip_x = vx as i32;
    let clip_y = vy as i32;
    let clip_w = vw as i32;
    let clip_h = vh as i32;

    // 1. Ground items (VOBJ.C00) drawn beneath characters
    if let (Some(gam), Some(vobj)) = (&assets.gam, &assets.vobj) {
        for item in &gam.world_items {
            if !item.is_on_ground() {
                continue;
            }
            if item.layer != state.player.layer || item.building_id != state.player.building_id || item.floor as usize != state.player.floor {
                continue;
            }
            let sx = clip_x + (item.cell_x as i32 * CELL_SIZE as i32 + 4) - left;
            let sy = clip_y + (item.cell_y as i32 * CELL_SIZE as i32 + 4) - top;
            if sx < clip_x - 24 || sx > clip_x + clip_w + 24 || sy < clip_y - 24 || sy > clip_y + clip_h + 24 {
                continue;
            }
            let shape_idx = (item.item_type as usize).min(vobj.len().saturating_sub(1));
            let _ = vobj.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
        }
    }

    // 2. Collect Player + visible NPCs + visible Monsters for Y-sorted drawing
    let mut draw_list: Vec<(i32, SpriteDraw<'_>)> = Vec::with_capacity(32);

    if !state.free_cam {
        let sx = clip_x + (state.player.cell_x * CELL_SIZE as i32 + 4) - left;
        let sy = clip_y + (state.player.cell_y * CELL_SIZE as i32 + 4) - top;
        draw_list.push((state.player.cell_y, SpriteDraw::Player { sx, sy }));
    }

    for npc in &state.npcs {
        if npc.layer != state.player.layer || npc.building_id != state.player.building_id || npc.floor != state.player.floor {
            continue;
        }
        let sx = clip_x + (npc.cell_x * CELL_SIZE as i32 + 4) - left;
        let sy = clip_y + (npc.cell_y * CELL_SIZE as i32 + 4) - top;
        if sx < clip_x - 32 || sx > clip_x + clip_w + 32 || sy < clip_y - 32 || sy > clip_y + clip_h + 32 {
            continue;
        }
        draw_list.push((npc.cell_y, SpriteDraw::Npc { npc, sx, sy }));
    }

    if state.player.building_id.is_none() {
        for mon in &state.monsters {
            if mon.layer != state.player.layer {
                continue;
            }
            let sx = clip_x + (mon.cell_x * CELL_SIZE as i32 + 4) - left;
            let sy = clip_y + (mon.cell_y * CELL_SIZE as i32 + 4) - top;
            if sx < clip_x - 32 || sx > clip_x + clip_w + 32 || sy < clip_y - 32 || sy > clip_y + clip_h + 32 {
                continue;
            }
            draw_list.push((mon.cell_y, SpriteDraw::Monster { mon, sx, sy }));
        }
    }

    draw_list.sort_by_key(|(y, _)| *y);

    // 3. Draw sorted sprites
    let vpep_tbl = assets.vpep[vpep_file_index(state.player.layer)].as_ref();
    for (_, item) in draw_list {
        match item {
            SpriteDraw::Player { sx, sy } => {
                if let Some(pc_tbl) = &assets.pcs[state.char_idx] {
                    const WALK_SEQ: [usize; 4] = [0, 1, 2, 1];
                    let frame = if state.player_moving_ticks > 0 { WALK_SEQ[state.step_frame % 4] } else { 1 };
                    let shape_idx = PLAYER_ANIM_SPEC.shape_index(state.facing, frame).min(pc_tbl.len().saturating_sub(1));
                    let _ = pc_tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                }
            }
            SpriteDraw::Npc { npc, sx, sy } => {
                let Some(gam) = &assets.gam else { continue };
                let rec = &gam.npcs[npc.npc_idx];
                if npc.pose_shape != 0 {
                    if let Some(tbl) = vpep_tbl {
                        let shape_idx = (npc.pose_shape as usize).min(tbl.len().saturating_sub(1));
                        let _ = tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                    }
                } else if rec.monster_type >= 0 {
                    let m = rec.monster_type as usize;
                    if let Some(Some(tbl)) = assets.vmon.get(m) {
                        let spec = monster_anim_spec(m as u8);
                        let shape_idx = spec.shape_index(npc.facing, npc.anim_tick).min(tbl.len().saturating_sub(1));
                        let _ = tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                    }
                } else if let Some(tbl) = vpep_tbl {
                    let start = rec.vpep_start_shape as usize;
                    let count = (rec.vpep_frame_count as usize).max(1);
                    let shape_idx = (start + (npc.anim_tick % count)).min(tbl.len().saturating_sub(1));
                    let _ = tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                }
            }
            SpriteDraw::Monster { mon, sx, sy } => {
                if let Some(Some(tbl)) = assets.vmon.get(mon.monster_type as usize) {
                    let spec = monster_anim_spec(mon.monster_type);
                    let shape_idx = spec.shape_index(mon.facing, mon.anim_tick).min(tbl.len().saturating_sub(1));
                    let _ = tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                }
            }
        }
    }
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
            let vday_idx = state.day_phase.vday_file_index(state.player.layer);
            if let Some(vday) = &assets.vday[vday_idx] {
                let _ = vday.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            }
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 44, 62, "BAD BLOOD ENGINE", [255, 232, 128], Some([0, 0, 0]));
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 28, 78, "ENTER: WORLD  T: TITLE", [208, 224, 240], Some([0, 0, 0]));
        }
        Mode::World => {
            let map = &assets.maps[state.player.layer as usize];
            let overlay = state.player.building_id.and_then(|id| assets.buildings.hut(id)).map(|h| h.overlay(state.player.floor));
            let active_status = if !state.status_msg.is_empty() && Instant::now() <= state.status_until { Some(state.status_msg.as_str()) } else { None };
            let loc = match state.player.building_id {
                Some(id) => format!("{} BLD#{} ({},{}) {}", CHAR_NAMES[state.char_idx], id, state.player.cell_x, state.player.cell_y, state.day_phase.label()),
                None => format!("{} ({},{}) {}", CHAR_NAMES[state.char_idx], state.player.cell_x, state.player.cell_y, state.day_phase.label()),
            };
            let header = if state.free_cam { format!("{} [FREE]", LAYER_NAMES[state.player.layer as usize]) } else { LAYER_NAMES[state.player.layer as usize].to_string() };

            if state.show_hud {
                // Draw Populux TV bezel, then VDAY.C0x sky/horizon backdrop around the bezel & bottle
                let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                let vday_idx = state.day_phase.vday_file_index(state.player.layer);
                if let Some(vday) = &assets.vday[vday_idx] {
                    let _ = vday.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                }
                let left = state.cam_x - (TV_W as i32 / 2);
                let top = state.cam_y - (TV_H as i32 / 2);
                map.render_viewport_with_overlay_rgb(&assets.vpal, left, top, overlay.as_ref(), rgb, SCREEN_W, SCREEN_H, TV_X, TV_Y, TV_W, TV_H);
                render_world_entities(assets, state, rgb, left, top, TV_X, TV_Y, TV_W, TV_H);
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 18, 18, &header, [255, 232, 128], Some([0, 0, 0]));
                if let Some(msg) = active_status {
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 18, 122, msg, [255, 160, 96], Some([0, 0, 0]));
                }
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 12, 186, &loc, [255, 232, 128], Some([0, 0, 0]));
            } else {
                let left = state.cam_x - (SCREEN_W as i32 / 2);
                let top = state.cam_y - (SCREEN_H as i32 / 2);
                map.render_viewport_with_overlay_rgb(&assets.vpal, left, top, overlay.as_ref(), rgb, SCREEN_W, SCREEN_H, 0, 0, SCREEN_W, SCREEN_H);
                render_world_entities(assets, state, rgb, left, top, 0, 0, SCREEN_W, SCREEN_H);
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
    let assets = Assets::load(&game_dir, cli.save_slot).map_err(|e| format!("failed loading assets from {}: {e}", game_dir.root().display()))?;

    let mut player = if let Some(gam) = &assets.gam {
        let p = gam.player();
        PlayerPos { layer: gam.map_layer, cell_x: p.cell_x as i32, cell_y: p.cell_y as i32, building_id: p.building_id, floor: p.floor as usize }
    } else {
        PlayerPos::from(assets.initial)
    };
    let initial_pos = (player.cell_x, player.cell_y);

    if let Some(layer) = cli.map_layer {
        player.layer = layer;
        player.building_id = None;
        player.floor = 0;
    }
    if let Some((cx, cy)) = cli.cell_pos {
        player.cell_x = cx.clamp(0, 1023);
        player.cell_y = cy.clamp(0, 1023);
        if cli.building_override.is_none() && (cx, cy) != initial_pos {
            player.building_id = None;
            player.floor = 0;
        }
    }
    if let Some(bld) = cli.building_override {
        player.building_id = bld;
        player.floor = 0;
    }

    let start_char = cli.char_idx.unwrap_or_else(|| assets.gam.as_ref().map_or(assets.initial.char_idx, |g| g.char_idx));
    let start_phase = cli.time_override.unwrap_or_else(|| assets.gam.as_ref().map_or(DayPhase::Night, |g| g.day_phase));
    let start_facing = assets.gam.as_ref().map_or(Direction::South, |g| g.player().facing);

    let mut state = State {
        mode: cli.mode,
        player,
        facing: start_facing,
        free_cam: cli.free_cam,
        cam_x: 0,
        cam_y: 0,
        char_idx: start_char,
        day_phase: start_phase,
        phase_ticks_left: PHASE_TICKS_PER_CYCLE,
        show_hud: !cli.no_hud,
        step_frame: 0,
        player_moving_ticks: 0,
        world_tick: 0,
        rng_state: 0x1990_0bad,
        npcs: Vec::new(),
        monsters: Vec::new(),
        title_tick: 0,
        status_msg: String::new(),
        status_until: Instant::now(),
    };
    state.sync_cam_to_player();
    state.rebuild_npcs(&assets);
    if cli.time_override.is_none() {
        state.apply_saved_active_entities(&assets);
    }
    state.rebuild_monsters(&assets);

    if let Some(script) = &cli.walk_script {
        run_walk_script(script, &mut state, &assets)?;
    }

    let mut rgb = vec![0u8; SCREEN_W * SCREEN_H * 3];

    if let Some(shot_path) = &cli.screenshot {
        render_frame(&assets, &state, &mut rgb);
        save_png_scaled(shot_path, &rgb, SCREEN_W, SCREEN_H, cli.scale)?;
        println!(
            "Wrote screenshot to {} ({}x{}) at layer={} cell=({},{}) bld={:?} time={} npcs={} monsters={}",
            shot_path.display(),
            SCREEN_W * cli.scale,
            SCREEN_H * cli.scale,
            state.player.layer,
            state.player.cell_x,
            state.player.cell_y,
            state.player.building_id,
            state.day_phase.label(),
            state.npcs.len(),
            state.monsters.len()
        );
        return Ok(());
    }

    let sdl = sdl2::init().map_err(|e| format!("SDL2 init failed: {e}"))?;
    let video = sdl.video().map_err(|e| format!("SDL2 video failed: {e}"))?;
    let window =
        video.window("Bad Blood Engine", (SCREEN_W * cli.scale) as u32, (SCREEN_H * cli.scale) as u32).position_centered().resizable().build().map_err(|e| format!("SDL2 window failed: {e}"))?;
    let mut canvas = window.into_canvas().accelerated().present_vsync().build().map_err(|e| format!("SDL2 canvas failed: {e}"))?;
    let _ = canvas.set_logical_size(SCREEN_W as u32, SCREEN_H as u32);
    let creator = canvas.texture_creator();
    let mut texture = creator.create_texture_streaming(PixelFormatEnum::RGB24, SCREEN_W as u32, SCREEN_H as u32).map_err(|e| format!("SDL2 texture failed: {e}"))?;

    let mut events = sdl.event_pump().map_err(|e| format!("SDL2 event pump failed: {e}"))?;
    let mut last_title = Instant::now();
    let mut last_step = Instant::now();
    let mut running = true;

    while running {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } => running = false,
                Event::KeyDown { keycode: Some(kc), repeat: false, .. } => match kc {
                    Keycode::Escape => running = false,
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
                    Keycode::Num1 => {
                        state.player.layer = 0;
                        state.player.building_id = None;
                        state.player.floor = 0;
                        state.rebuild_monsters(&assets);
                        state.set_status("OVERWORLD (C00)", 2);
                    }
                    Keycode::Num2 => {
                        state.player.layer = 1;
                        state.player.building_id = None;
                        state.player.floor = 0;
                        state.rebuild_monsters(&assets);
                        state.set_status("CRATER (C01)", 2);
                    }
                    Keycode::Num3 => {
                        state.player.layer = 2;
                        state.player.building_id = None;
                        state.player.floor = 0;
                        state.rebuild_monsters(&assets);
                        state.set_status("UNDERGROUND (C02)", 2);
                    }
                    Keycode::N => {
                        let next = state.day_phase.next();
                        state.set_day_phase(next, &assets, true);
                    }
                    Keycode::C => {
                        state.char_idx = (state.char_idx + 1) % 3;
                        state.set_status(CHAR_NAMES[state.char_idx], 2);
                    }
                    Keycode::H => state.show_hud = !state.show_hud,
                    Keycode::F => {
                        state.free_cam = !state.free_cam;
                        if !state.free_cam {
                            state.sync_cam_to_player();
                            state.set_status("COLLISION ON", 2);
                        } else {
                            state.set_status("FREE-CAM (DEBUG)", 2);
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if state.mode == Mode::World {
            state.tick_world(&assets);
            let kb = events.keyboard_state();
            if state.free_cam {
                let speed = if kb.is_scancode_pressed(Scancode::LShift) || kb.is_scancode_pressed(Scancode::RShift) { 12 } else { 4 };
                if kb.is_scancode_pressed(Scancode::Left) || kb.is_scancode_pressed(Scancode::A) {
                    state.cam_x = (state.cam_x - speed).max(0);
                }
                if kb.is_scancode_pressed(Scancode::Right) || kb.is_scancode_pressed(Scancode::D) {
                    state.cam_x = (state.cam_x + speed).min(MAP_PIXELS as i32 - 1);
                }
                if kb.is_scancode_pressed(Scancode::Up) || kb.is_scancode_pressed(Scancode::W) {
                    state.cam_y = (state.cam_y - speed).max(0);
                }
                if kb.is_scancode_pressed(Scancode::Down) || kb.is_scancode_pressed(Scancode::S) {
                    state.cam_y = (state.cam_y + speed).min(MAP_PIXELS as i32 - 1);
                }
                state.player.cell_x = (state.cam_x / CELL_SIZE as i32).clamp(0, 1023);
                state.player.cell_y = (state.cam_y / CELL_SIZE as i32).clamp(0, 1023);
            } else {
                let step_ms = if kb.is_scancode_pressed(Scancode::LShift) || kb.is_scancode_pressed(Scancode::RShift) { 55 } else { 95 };
                if last_step.elapsed() >= Duration::from_millis(step_ms) {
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
            }
        } else if last_title.elapsed() >= Duration::from_millis(220) {
            state.title_tick = state.title_tick.wrapping_add(1);
            last_title = Instant::now();
        }

        render_frame(&assets, &state, &mut rgb);
        texture.update(None, &rgb, SCREEN_W * 3).map_err(|e| format!("texture update failed: {e}"))?;
        canvas.clear();
        canvas.copy(&texture, None, None).map_err(|e| format!("canvas copy failed: {e}"))?;
        canvas.present();
        std::thread::sleep(Duration::from_millis(16));
    }

    Ok(())
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
