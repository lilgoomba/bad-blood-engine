#![cfg_attr(all(windows, feature = "windows-gui"), windows_subsystem = "windows")]

mod ui;

use bb_assets::font::Font8x8;
use bb_assets::gam::{DayPhase, GameState, ItemTypeDef, WorldItem, PHASE_TICKS_PER_CYCLE};
use bb_assets::gamedir::GameDir;
use bb_assets::gen::{monster_anim_spec, vpep_file_index, MonsterGenTable, PLAYER_ANIM_SPEC};
use bb_assets::map::{terrain, WorldMap, CELL_SIZE, MAP_PIXELS};
use bb_assets::msg::{DialogueDb, MessageTable};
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
use ui::{ActiveButton, SCREEN_H, SCREEN_W, TV_H, TV_W, TV_X, TV_Y};

const CHAR_NAMES: [&str; 3] = ["VARTAK", "JAK", "DEKKER"];
const LAYER_NAMES: [&str; 3] = ["OVERWORLD (C00)", "CRATER (C01)", "UNDERGROUND (C02)"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Title,
    CharSelect,
    TvTitle,
    World,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StartupPanel {
    Talk,
    Inventory,
    Examine,
    Use,
    Options,
}

#[derive(Clone, Debug)]
enum TalkChoice {
    LatestNews,
    Chitchat,
    Topic(usize),
    SayBye,
}

#[derive(Clone, Debug)]
struct TalkState {
    npc_id: usize,
    speaker_name: String,
    speech: String,
    speech_scroll: usize,
    choices: Vec<(String, TalkChoice)>,
    selected: usize,
}

#[derive(Clone, Debug)]
enum ExamineTarget {
    Npc { npc_id: usize, label: String, dist: i32 },
    Monster { monster_type: u8, label: String, dist: i32 },
    GroundItem { world_idx: usize, item_type: u8, label: String },
}

#[derive(Clone, Debug)]
enum ActivePanel {
    None,
    Talk(TalkState),
    Inventory { selected: usize },
    Examine { targets: Vec<ExamineTarget>, selected: usize },
    Use { selected: usize },
    Options { selected: usize },
}

impl ActivePanel {
    fn active_button(&self) -> Option<ActiveButton> {
        match self {
            ActivePanel::None => None,
            ActivePanel::Talk(_) => Some(ActiveButton::Talk),
            ActivePanel::Inventory { .. } => Some(ActiveButton::Inventory),
            ActivePanel::Examine { .. } => Some(ActiveButton::Examine),
            ActivePanel::Use { .. } => Some(ActiveButton::Use),
            ActivePanel::Options { .. } => Some(ActiveButton::Options),
        }
    }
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
    hp_override: Option<i32>,
    startup_panel: Option<StartupPanel>,
    no_hud: bool,
    debug_overlay: bool,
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
            hp_override: None,
            startup_panel: None,
            no_hud: false,
            debug_overlay: false,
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
                let m = args.next().ok_or("--mode requires title|charselect|tv|world")?;
                cli.mode = match m.as_str() {
                    "title" => Mode::Title,
                    "charselect" | "char" => Mode::CharSelect,
                    "tv" => Mode::TvTitle,
                    "world" => Mode::World,
                    _ => return Err(format!("unknown --mode '{m}' (expected title, charselect, tv, or world)")),
                };
            }
            "--panel" => {
                let p = args.next().ok_or("--panel requires talk|inventory|examine|use|options")?;
                cli.startup_panel = Some(match p.to_ascii_lowercase().as_str() {
                    "talk" => StartupPanel::Talk,
                    "inventory" | "inv" => StartupPanel::Inventory,
                    "examine" | "exam" => StartupPanel::Examine,
                    "use" => StartupPanel::Use,
                    "options" | "opts" => StartupPanel::Options,
                    _ => return Err(format!("unknown --panel '{p}'")),
                });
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
            "--hp" => {
                let v: i32 = args.next().ok_or("--hp requires an integer")?.parse().map_err(|_| "invalid --hp")?;
                cli.hp_override = Some(v);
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
            "--debug" => cli.debug_overlay = true,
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
    println!("  --game-dir <PATH>            Path to Bad Blood DOS folder (or set BB_GAME_DIR)");
    println!("  --mode title|charselect|tv|world  Initial view mode (default: title)");
    println!("  --panel talk|inventory|examine|use|options  Open HUD panel immediately");
    println!("  --save 0|1|2|99              GAM slot to load (default: 99 new game)");
    println!("  --map 0|1|2                  Override starting map layer");
    println!("  --char 0|1|2                 Override character (0=Vartak, 1=Jak, 2=Dekker)");
    println!("  --hp N                       Override starting HP (for bottle meter testing)");
    println!("  --time dawn|day|dusk|night   Override time-of-day phase");
    println!("  --cell CX,CY                 Override starting cell coordinate (0..1023)");
    println!("  --pos X,Y                    Override starting world pixel coordinate (0..8191)");
    println!("  --building ID|none           Override starting building/hut interior");
    println!("  --no-hud                     Start in full-screen map view without TV bezel");
    println!("  --debug                      Enable debug overlay (off by default)");
    println!("  --free-cam                   Start in debug free-camera mode (no collision)");
    println!("  --walk STEPS                 Run comma-separated steps (e.g. 's5,e3') before render");
    println!("  --screenshot OUT.png         Render one frame headless to PNG and exit");
    println!("  --scale 1..6                 Window/screenshot integer scale (default: 3)");
    println!("  -V, --version                Print version and exit");
    println!("  -h, --help                   Print this help and exit");
    println!();
    println!("CONTROLS (in world mode):");
    println!("  Arrows / WASD  Move player (with terrain, building & entity collision)");
    println!("  T              Talk to nearby NPC (opens conversation panel)");
    println!("  I              Inventory (view, use, or drop carried items)");
    println!("  E              Examine nearby NPCs, creatures, and items");
    println!("  U              Use carried item");
    println!("  O              Options menu (rest, difficulty, debug toggle, character select, quit)");
    println!("  G              Pick up adjacent ground item");
    println!("  N              Cycle time of day (Dawn / Day / Dusk / Night)");
    println!("  F3             Toggle debug overlay (layer, coords, collision notices)");
    println!("  F              Toggle debug free-camera mode");
    println!("  1 / 2 / 3      Jump to Overworld / Crater / Underground");
    println!("  C              Cycle character sprite (Vartak / Jak / Dekker)");
    println!("  H              Toggle Populux TV bezel HUD vs full-screen map");
    println!("  F1             Return to Character Select / Title");
    println!("  ESC            Close panel / Quit");
}

struct Assets {
    vpal: Palette,
    tpal: Palette,
    font: Font8x8,
    title0: Option<ShapeTable>,
    title1: Option<ShapeTable>,
    tv_title: ShapeTable,
    vbot: Option<ShapeTable>,
    vday: [Option<ShapeTable>; 4],
    maps: [WorldMap; 3],
    buildings: BuildingData,
    initial: InitialState,
    gam: Option<GameState>,
    gen: Option<MonsterGenTable>,
    messages: MessageTable,
    dialogue: DialogueDb,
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
        let vbot = dir.read_file("VBOT.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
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
        let messages = MessageTable::load(dir).unwrap_or_default();
        let dialogue = DialogueDb::load(dir).unwrap_or_default();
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
        Ok(Self { vpal, tpal, font, title0, title1, tv_title, vbot, vday, maps, buildings, initial, gam, gen, messages, dialogue, pcs, vpep, vobj, vmon })
    }
}

#[derive(Clone, Debug)]
struct LiveNpc {
    npc_idx: usize,
    npc_id: usize,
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
    hp: i32,
    max_hp: i32,
    wimp_mode: bool,
    free_cam: bool,
    cam_x: i32,
    cam_y: i32,
    char_idx: usize,
    char_select_cursor: usize,
    day_phase: DayPhase,
    phase_ticks_left: u32,
    show_hud: bool,
    show_debug: bool,
    step_frame: usize,
    player_moving_ticks: u8,
    world_tick: u64,
    rng_state: u32,
    item_types: Vec<ItemTypeDef>,
    world_items: Vec<WorldItem>,
    known_topics: Vec<usize>,
    npcs: Vec<LiveNpc>,
    monsters: Vec<LiveMonster>,
    panel: ActivePanel,
    title_tick: usize,
    /// Debug-only status message (collision notices, etc.; hidden unless `show_debug` is true).
    debug_msg: String,
    debug_until: Instant,
    /// Player-visible game notice inside the CRT (e.g. Talk/Examine/Use feedback from MSG.C00).
    game_notice: String,
    notice_until: Instant,
    should_quit: bool,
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

    fn set_debug(&mut self, msg: impl Into<String>, secs: u64) {
        self.debug_msg = msg.into();
        self.debug_until = Instant::now() + Duration::from_secs(secs);
    }

    fn set_notice(&mut self, msg: impl Into<String>, secs: u64) {
        self.game_notice = msg.into();
        self.notice_until = Instant::now() + Duration::from_secs(secs);
    }

    fn unlock_topic(&mut self, topic_id: usize) {
        if topic_id > 0 && !self.known_topics.contains(&topic_id) {
            self.known_topics.push(topic_id);
        }
    }

    fn item_display_name(&self, item_type: u8, plural: bool, assets: &Assets) -> String {
        if let Some(def) = self.item_types.get(item_type as usize) {
            if let Some(name) = assets.dialogue.noun(def.noun_idx as usize, plural) {
                if !name.is_empty() {
                    return name;
                }
            }
        }
        assets.dialogue.item_name(item_type)
    }

    /// Returns carried items from `GAM.xxx` `item_types[..].carried_qty > 0` as `(item_type, qty, display_name)`.
    fn carried_items(&self, assets: &Assets) -> Vec<(u8, u16, String)> {
        self.item_types
            .iter()
            .enumerate()
            .filter(|(_, def)| def.carried_qty > 0)
            .map(|(t, def)| {
                let name = self.item_display_name(t as u8, def.carried_qty > 1, assets);
                let label = if def.carried_qty > 1 { format!("{name} x{}", def.carried_qty) } else { name };
                (t as u8, def.carried_qty, label)
            })
            .collect()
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
                npc_id: rec.npc_id as usize,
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
            self.set_debug(format!("TIME: {}", phase.label()), 3);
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

        let (dx, dy) = step_delta(dir);
        let tx = self.player.cell_x + dx;
        let ty = self.player.cell_y + dy;
        let occupied = self.active_entity_cells();
        if collides_with_entity(tx, ty, &occupied) {
            self.set_debug("BLOCKED (ENTITY)", 2);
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
                self.set_debug(format!("ENTERED BLD #{id}"), 3);
            }
            StepOutcome::ExitedBuilding => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.set_debug("EXITED BUILDING", 3);
            }
            StepOutcome::ChangedFloor(f) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.set_debug(format!("FLOOR {}", f + 1), 3);
            }
            StepOutcome::TransitionedLayer(portal) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.set_debug(portal.label.to_ascii_uppercase(), 4);
            }
            StepOutcome::Blocked { hazard_damage, .. } => {
                if hazard_damage > 0 {
                    let dmg = if self.wimp_mode { (hazard_damage as i32 / 2).max(1) } else { hazard_damage as i32 };
                    self.hp = (self.hp - dmg).max(1);
                    self.set_debug(format!("HAZARD (-{dmg} HP)"), 2);
                } else {
                    self.set_debug("BLOCKED", 2);
                }
            }
            StepOutcome::LockedDoor(id) => {
                self.set_debug(format!("LOCKED DOOR (#{id})"), 3);
            }
            StepOutcome::OutOfBounds => {
                self.set_debug("MAP EDGE", 2);
            }
        }
        outcome
    }

    fn npc_display_name(&self, npc_id: usize, assets: &Assets) -> String {
        if let Some(gam) = &assets.gam {
            if let Some(rec) = gam.npcs.iter().find(|n| n.npc_id as usize == npc_id) {
                if rec.monster_type >= 0 {
                    return assets.dialogue.monster_name(rec.monster_type as u8);
                }
            }
        }
        format!("VILLAGER #{npc_id}")
    }

    fn build_talk_choices(&self, npc_id: usize, assets: &Assets) -> Vec<(String, TalkChoice)> {
        let mut choices = Vec::new();
        if assets.dialogue.mission_for(npc_id, self.char_idx).is_some() {
            let lbl = assets.dialogue.noun(3, false).unwrap_or_else(|| "LATEST NEWS".into());
            choices.push((lbl, TalkChoice::LatestNews));
        }
        if assets.dialogue.chitchat_for(npc_id, self.char_idx).is_some() {
            let lbl = assets.dialogue.talk_menu.get(6).cloned().unwrap_or_else(|| "CHITCHAT".into());
            choices.push((lbl, TalkChoice::Chitchat));
        }
        let mut added_topics = Vec::new();
        for tr in assets.dialogue.npc_topics(npc_id) {
            if let Some(name) = assets.dialogue.noun(tr.topic_id, false) {
                if !added_topics.contains(&tr.topic_id) {
                    added_topics.push(tr.topic_id);
                    choices.push((format!("ASK: {name}"), TalkChoice::Topic(tr.topic_id)));
                }
            }
        }
        for &tid in &self.known_topics {
            if !added_topics.contains(&tid) {
                if let Some(name) = assets.dialogue.noun(tid, false) {
                    added_topics.push(tid);
                    choices.push((format!("ASK: {name}"), TalkChoice::Topic(tid)));
                }
            }
        }
        let bye = assets.dialogue.talk_menu.get(8).cloned().unwrap_or_else(|| "SAY BYE".into());
        choices.push((bye, TalkChoice::SayBye));
        choices
    }

    fn open_talk(&mut self, assets: &Assets) {
        let nearest = self
            .npcs
            .iter()
            .filter(|n| n.layer == self.player.layer && n.building_id == self.player.building_id && n.floor == self.player.floor)
            .map(|n| {
                let d = (n.cell_x - self.player.cell_x).abs() + (n.cell_y - self.player.cell_y).abs();
                (d, n.npc_id)
            })
            .filter(|&(d, _)| d <= 12)
            .min_by_key(|&(d, _)| d);

        let Some((_, npc_id)) = nearest else {
            let msg = assets.messages.format(2, None).unwrap_or_else(|| "NO ONE IS CLOSE ENOUGH TO HEAR YOU.".into());
            self.set_notice(msg, 3);
            return;
        };

        let speaker_name = self.npc_display_name(npc_id, assets);
        let speech = if let Some((msg_id, unlock)) = assets.dialogue.chitchat_for(npc_id, self.char_idx) {
            if let Some(t) = unlock {
                self.unlock_topic(t);
            }
            assets.messages.format(msg_id, Some(&speaker_name)).unwrap_or_default()
        } else if let Some((msg_id, unlock)) = assets.dialogue.mission_for(npc_id, self.char_idx) {
            if let Some(t) = unlock {
                self.unlock_topic(t);
            }
            assets.messages.format(msg_id, Some(&speaker_name)).unwrap_or_default()
        } else if let Some(first) = assets.dialogue.npc_topics(npc_id).first() {
            if let Some(t) = first.unlock_topic {
                self.unlock_topic(t);
            }
            assets.messages.format(first.msg_id, Some(&speaker_name)).unwrap_or_default()
        } else {
            assets.messages.format(3, Some(&speaker_name)).unwrap_or_else(|| "WHAT DO YOU SAY?".into())
        };

        let choices = self.build_talk_choices(npc_id, assets);
        self.panel = ActivePanel::Talk(TalkState { npc_id, speaker_name, speech, speech_scroll: 0, choices, selected: 0 });
    }

    fn activate_talk_choice(&mut self, assets: &Assets) {
        let ActivePanel::Talk(ts) = &self.panel else { return };
        let npc_id = ts.npc_id;
        let speaker = ts.speaker_name.clone();
        let Some((_, choice)) = ts.choices.get(ts.selected).cloned() else { return };

        let new_speech = match choice {
            TalkChoice::SayBye => {
                self.panel = ActivePanel::None;
                return;
            }
            TalkChoice::LatestNews => {
                if let Some((msg_id, unlock)) = assets.dialogue.mission_for(npc_id, self.char_idx) {
                    if let Some(t) = unlock {
                        self.unlock_topic(t);
                    }
                    assets.messages.format(msg_id, Some(&speaker)).unwrap_or_default()
                } else {
                    "NO NEWS RIGHT NOW.".into()
                }
            }
            TalkChoice::Chitchat => {
                if let Some((msg_id, unlock)) = assets.dialogue.chitchat_for(npc_id, self.char_idx) {
                    if let Some(t) = unlock {
                        self.unlock_topic(t);
                    }
                    assets.messages.format(msg_id, Some(&speaker)).unwrap_or_default()
                } else {
                    "NOT MUCH TO SAY.".into()
                }
            }
            TalkChoice::Topic(tid) => {
                if let Some(tr) = assets.dialogue.topic_response(npc_id, tid) {
                    if let Some(u) = tr.unlock_topic {
                        self.unlock_topic(u);
                    }
                    assets.messages.format(tr.msg_id, Some(&speaker)).unwrap_or_default()
                } else {
                    let tname = assets.dialogue.noun(tid, false).unwrap_or_else(|| "that".into());
                    format!("I DON'T KNOW MUCH ABOUT {tname}.")
                }
            }
        };

        let choices = self.build_talk_choices(npc_id, assets);
        if let ActivePanel::Talk(ts) = &mut self.panel {
            ts.speech = new_speech;
            ts.speech_scroll = 0;
            ts.choices = choices;
            ts.selected = ts.selected.min(ts.choices.len().saturating_sub(1));
        }
    }

    fn open_inventory(&mut self) {
        self.panel = ActivePanel::Inventory { selected: 0 };
    }

    fn open_use(&mut self, assets: &Assets) {
        if self.carried_items(assets).is_empty() {
            let msg = assets.messages.format(9, None).unwrap_or_else(|| "YOU'RE NOT CARRYING ANYTHING.".into());
            self.set_notice(msg, 3);
        } else {
            self.panel = ActivePanel::Use { selected: 0 };
        }
    }

    fn use_carried_item(&mut self, list_idx: usize, assets: &Assets) {
        let carried = self.carried_items(assets);
        let Some(&(item_type, _qty, ref name)) = carried.get(list_idx) else { return };
        let name = name.clone();
        let cat = self.item_types.get(item_type as usize).map_or(0, |d| d.category);
        let lower = name.to_ascii_lowercase();
        if cat == 2 || cat == 3 || lower.contains("med") || lower.contains("food") || lower.contains("water") || lower.contains("herb") || lower.contains("canteen") || lower.contains("jug") {
            let before = self.hp;
            self.hp = (self.hp + 8).min(self.max_hp);
            let healed = self.hp - before;
            if let Some(def) = self.item_types.get_mut(item_type as usize) {
                def.carried_qty = def.carried_qty.saturating_sub(1);
            }
            self.set_notice(format!("USED {name} (+{healed} HP)"), 3);
        } else {
            self.set_notice(format!("READIED {name}."), 3);
        }
        self.panel = ActivePanel::None;
    }

    fn drop_carried_item(&mut self, list_idx: usize, assets: &Assets) {
        let carried = self.carried_items(assets);
        let Some(&(item_type, _, ref name)) = carried.get(list_idx) else { return };
        let name = name.clone();
        if let Some(def) = self.item_types.get_mut(item_type as usize) {
            if def.carried_qty == 0 {
                return;
            }
            def.carried_qty -= 1;
        }
        self.world_items.push(WorldItem {
            owner: 0xff,
            flags_or_qty: 1,
            item_type,
            building_id: self.player.building_id,
            floor: self.player.floor as u8,
            layer: self.player.layer,
            cell_x: self.player.cell_x as i16,
            cell_y: self.player.cell_y as i16,
        });
        self.set_notice(format!("DROPPED {name}."), 3);
    }

    fn pickup_nearby_item(&mut self, assets: &Assets) {
        let found = self
            .world_items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.is_on_ground() && it.layer == self.player.layer && it.building_id == self.player.building_id && it.floor as usize == self.player.floor)
            .map(|(idx, it)| {
                let d = (it.cell_x as i32 - self.player.cell_x).abs() + (it.cell_y as i32 - self.player.cell_y).abs();
                (d, idx, it.item_type)
            })
            .filter(|&(d, _, _)| d <= 4)
            .min_by_key(|&(d, _, _)| d);

        if let Some((_, idx, itype)) = found {
            self.world_items[idx].owner = 0xfe;
            if let Some(def) = self.item_types.get_mut(itype as usize) {
                def.carried_qty = def.carried_qty.saturating_add(1).min(def.max_qty.max(1));
            }
            let name = self.item_display_name(itype, false, assets);
            self.set_notice(format!("PICKED UP {name}."), 3);
        } else {
            self.set_notice("NOTHING NEARBY TO PICK UP.", 2);
        }
    }

    fn open_examine(&mut self, assets: &Assets) {
        let mut targets = Vec::new();
        for (idx, it) in self.world_items.iter().enumerate() {
            if !it.is_on_ground() || it.layer != self.player.layer || it.building_id != self.player.building_id || it.floor as usize != self.player.floor {
                continue;
            }
            let d = (it.cell_x as i32 - self.player.cell_x).abs() + (it.cell_y as i32 - self.player.cell_y).abs();
            if d <= 8 {
                let name = self.item_display_name(it.item_type, false, assets);
                targets.push(ExamineTarget::GroundItem { world_idx: idx, item_type: it.item_type, label: format!("ITEM: {name}") });
            }
        }
        for npc in &self.npcs {
            if npc.layer != self.player.layer || npc.building_id != self.player.building_id || npc.floor != self.player.floor {
                continue;
            }
            let d = (npc.cell_x - self.player.cell_x).abs() + (npc.cell_y - self.player.cell_y).abs();
            if d <= 10 {
                let name = self.npc_display_name(npc.npc_id, assets);
                targets.push(ExamineTarget::Npc { npc_id: npc.npc_id, label: format!("NPC: {name}"), dist: d });
            }
        }
        if self.player.building_id.is_none() {
            for mon in &self.monsters {
                if mon.layer != self.player.layer {
                    continue;
                }
                let d = (mon.cell_x - self.player.cell_x).abs() + (mon.cell_y - self.player.cell_y).abs();
                if d <= 12 {
                    let name = assets.dialogue.monster_name(mon.monster_type);
                    targets.push(ExamineTarget::Monster { monster_type: mon.monster_type, label: format!("FOE: {name}"), dist: d });
                }
            }
        }

        if targets.is_empty() {
            let msg = assets.messages.format(6, None).unwrap_or_else(|| "THERE'S NOTHING TO EXAMINE.".into());
            self.set_notice(msg, 3);
        } else {
            self.panel = ActivePanel::Examine { targets, selected: 0 };
        }
    }

    fn open_options(&mut self) {
        self.panel = ActivePanel::Options { selected: 0 };
    }

    fn options_labels(&self) -> Vec<String> {
        vec![
            "REST / ADVANCE TIME".into(),
            if self.wimp_mode { "DIFFICULTY: WIMP MODE".into() } else { "DIFFICULTY: WARRIOR MODE".into() },
            if self.show_debug { "DEBUG OVERLAY: ON".into() } else { "DEBUG OVERLAY: OFF".into() },
            "CHARACTER SELECT".into(),
            "SAVE / LOAD (NEXT PASS)".into(),
            "QUIT GAME".into(),
        ]
    }

    fn activate_option(&mut self, idx: usize, assets: &Assets) {
        match idx {
            0 => {
                self.hp = self.max_hp;
                let next = self.day_phase.next();
                self.set_day_phase(next, assets, false);
                let msg = assets.messages.format(17, None).unwrap_or_else(|| "YOU REST AND AWAKE REFRESHED.".into());
                self.panel = ActivePanel::None;
                self.set_notice(msg, 4);
            }
            1 => {
                self.wimp_mode = !self.wimp_mode;
            }
            2 => {
                self.show_debug = !self.show_debug;
            }
            3 => {
                self.panel = ActivePanel::None;
                self.char_select_cursor = self.char_idx;
                self.mode = Mode::CharSelect;
            }
            4 => {
                self.panel = ActivePanel::None;
                self.set_notice("SAVE/LOAD COMING IN NEXT PASS.", 3);
            }
            5 => {
                self.should_quit = true;
            }
            _ => {}
        }
    }

    fn tick_world(&mut self, assets: &Assets) {
        self.world_tick = self.world_tick.wrapping_add(1);
        if self.player_moving_ticks > 0 {
            self.player_moving_ticks -= 1;
        }
        // Pause world clock & wandering while a HUD panel is open
        if !matches!(self.panel, ActivePanel::None) {
            return;
        }

        if self.phase_ticks_left > 0 {
            self.phase_ticks_left -= 1;
        } else {
            let next = self.day_phase.next();
            self.set_day_phase(next, assets, true);
        }

        if self.world_tick % 18 != 0 {
            return;
        }
        let px = self.player.cell_x;
        let py = self.player.cell_y;
        let player_layer = self.player.layer;
        let player_bld = self.player.building_id;
        let player_floor = self.player.floor;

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

#[allow(clippy::too_many_arguments)]
fn render_world_entities(assets: &Assets, state: &State, rgb: &mut [u8], left: i32, top: i32, vx: usize, vy: usize, vw: usize, vh: usize) {
    let clip_x = vx as i32;
    let clip_y = vy as i32;
    let clip_w = vw as i32;
    let clip_h = vh as i32;

    if let Some(vobj) = &assets.vobj {
        for item in &state.world_items {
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

fn render_active_panel(assets: &Assets, state: &State, rgb: &mut [u8], vx: usize, vy: usize, vw: usize, vh: usize) {
    match &state.panel {
        ActivePanel::None => {
            if !state.game_notice.is_empty() && Instant::now() <= state.notice_until {
                ui::draw_crt_notice(&assets.font, rgb, &state.game_notice, vx, vy, vw, vh);
            }
        }
        ActivePanel::Talk(ts) => {
            let opt_labels: Vec<String> = ts.choices.iter().map(|(l, _)| l.clone()).collect();
            ui::draw_talk_panel(&assets.font, rgb, &ts.speaker_name, &ts.speech, ts.speech_scroll, &opt_labels, ts.selected, vx, vy, vw, vh);
        }
        ActivePanel::Inventory { selected } => {
            let items: Vec<(u8, String)> = state.carried_items(assets).into_iter().map(|(t, _, n)| (t, n)).collect();
            ui::draw_inventory_panel(&assets.font, &assets.vpal, assets.vobj.as_ref(), rgb, CHAR_NAMES[state.char_idx], state.hp, state.max_hp, state.day_phase, &items, *selected, vx, vy, vw, vh);
        }
        ActivePanel::Examine { targets, selected } => {
            let prompt = assets.messages.format(5, None).unwrap_or_else(|| "EXAMINE".into());
            let labels: Vec<String> = targets
                .iter()
                .map(|t| match t {
                    ExamineTarget::Npc { label, .. } => label.clone(),
                    ExamineTarget::Monster { label, .. } => label.clone(),
                    ExamineTarget::GroundItem { label, .. } => label.clone(),
                })
                .collect();
            ui::draw_menu_panel(&assets.font, rgb, "EXAMINE", &prompt, &labels, *selected, "ENT:TAKE/INFO ESC:OUT", vx, vy, vw, vh);
        }
        ActivePanel::Use { selected } => {
            let prompt = assets.messages.format(14, None).unwrap_or_else(|| "USE ITEM".into());
            let labels: Vec<String> = state.carried_items(assets).into_iter().map(|(_, _, n)| n).collect();
            ui::draw_menu_panel(&assets.font, rgb, "USE ITEM", &prompt, &labels, *selected, "ENTER:USE  ESC:OUT", vx, vy, vw, vh);
        }
        ActivePanel::Options { selected } => {
            let prompt = assets.messages.format(15, None).unwrap_or_else(|| "GAME OPTIONS".into());
            let labels = state.options_labels();
            ui::draw_menu_panel(&assets.font, rgb, "OPTIONS", &prompt, &labels, *selected, "ENTER:PICK ESC:OUT", vx, vy, vw, vh);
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
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 48, 186, "PRESS ENTER TO BEGIN", [255, 224, 96], Some([0, 0, 0]));
        }
        Mode::CharSelect => {
            ui::render_char_select(&assets.font, &assets.vpal, assets.vday[0].as_ref(), &assets.pcs, state.char_select_cursor, state.title_tick, rgb);
        }
        Mode::TvTitle => {
            let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            let vday_idx = state.day_phase.vday_file_index(state.player.layer);
            if let Some(vday) = &assets.vday[vday_idx] {
                let _ = vday.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
            }
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 44, 62, "BAD BLOOD ENGINE", [255, 232, 128], Some([0, 0, 0]));
            assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 28, 78, "ENTER: SELECT HERO", [208, 224, 240], Some([0, 0, 0]));
        }
        Mode::World => {
            let map = &assets.maps[state.player.layer as usize];
            let overlay = state.player.building_id.and_then(|id| assets.buildings.hut(id)).map(|h| h.overlay(state.player.floor));
            let active_debug = if state.show_debug && !state.debug_msg.is_empty() && Instant::now() <= state.debug_until { Some(state.debug_msg.as_str()) } else { None };
            let loc = match state.player.building_id {
                Some(id) => format!("{} BLD#{} ({},{}) {} HP:{}/{}", CHAR_NAMES[state.char_idx], id, state.player.cell_x, state.player.cell_y, state.day_phase.label(), state.hp, state.max_hp),
                None => format!("{} ({},{}) {} HP:{}/{}", CHAR_NAMES[state.char_idx], state.player.cell_x, state.player.cell_y, state.day_phase.label(), state.hp, state.max_hp),
            };
            let header = if state.free_cam { format!("{} [FREE]", LAYER_NAMES[state.player.layer as usize]) } else { LAYER_NAMES[state.player.layer as usize].to_string() };

            if state.show_hud {
                // 1. Populux TV bezel + VDAY sky/horizon + VBOT health bottle meter
                let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                let vday_idx = state.day_phase.vday_file_index(state.player.layer);
                if let Some(vday) = &assets.vday[vday_idx] {
                    let _ = vday.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                }
                if let Some(vbot) = &assets.vbot {
                    ui::draw_vbot_meter(vbot, &assets.vpal, rgb, state.hp, state.max_hp);
                }
                if let Some(btn) = state.panel.active_button() {
                    ui::draw_button_highlight(rgb, btn);
                }

                // 2. Game viewport inside TV CRT (kept at slightly larger 198x118 size)
                let left = state.cam_x - (TV_W as i32 / 2);
                let top = state.cam_y - (TV_H as i32 / 2);
                map.render_viewport_with_overlay_rgb(&assets.vpal, left, top, overlay.as_ref(), rgb, SCREEN_W, SCREEN_H, TV_X, TV_Y, TV_W, TV_H);
                render_world_entities(assets, state, rgb, left, top, TV_X, TV_Y, TV_W, TV_H);
                render_active_panel(assets, state, rgb, TV_X, TV_Y, TV_W, TV_H);

                // 3. Debug overlay (OFF by default; toggle with F3 or Options)
                if state.show_debug {
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 18, 18, &header, [255, 232, 128], Some([0, 0, 0]));
                    if let Some(msg) = active_debug {
                        assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 18, 122, msg, [255, 160, 96], Some([0, 0, 0]));
                    }
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 8, 188, &loc, [255, 232, 128], Some([0, 0, 0]));
                }
            } else {
                let left = state.cam_x - (SCREEN_W as i32 / 2);
                let top = state.cam_y - (SCREEN_H as i32 / 2);
                map.render_viewport_with_overlay_rgb(&assets.vpal, left, top, overlay.as_ref(), rgb, SCREEN_W, SCREEN_H, 0, 0, SCREEN_W, SCREEN_H);
                render_world_entities(assets, state, rgb, left, top, 0, 0, SCREEN_W, SCREEN_H);
                render_active_panel(assets, state, rgb, 16, 12, SCREEN_W - 32, SCREEN_H - 24);
                if state.show_debug {
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 6, 6, &header, [255, 232, 128], Some([0, 0, 0]));
                    if let Some(msg) = active_debug {
                        assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 6, 178, msg, [255, 160, 96], Some([0, 0, 0]));
                    }
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, 6, 189, &loc, [255, 232, 128], Some([0, 0, 0]));
                }
            }
        }
    }
}

fn handle_panel_key(kc: Keycode, state: &mut State, assets: &Assets) {
    let carried_len = state.carried_items(assets).len();
    let opts_len = state.options_labels().len();
    match &mut state.panel {
        ActivePanel::None => {}
        ActivePanel::Talk(ts) => match kc {
            Keycode::Escape => state.panel = ActivePanel::None,
            Keycode::Up | Keycode::W => {
                if ts.selected > 0 {
                    ts.selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if ts.selected + 1 < ts.choices.len() {
                    ts.selected += 1;
                }
            }
            Keycode::Space | Keycode::PageDown => {
                ts.speech_scroll = ts.speech_scroll.saturating_add(4);
            }
            Keycode::PageUp => {
                ts.speech_scroll = 0;
            }
            Keycode::Return => {
                state.activate_talk_choice(assets);
            }
            _ => {}
        },
        ActivePanel::Inventory { selected } => {
            let len = carried_len;
            match kc {
                Keycode::Escape | Keycode::I => state.panel = ActivePanel::None,
                Keycode::Up | Keycode::W => {
                    if *selected > 0 {
                        *selected -= 1;
                    }
                }
                Keycode::Down | Keycode::S => {
                    if *selected + 1 < len {
                        *selected += 1;
                    }
                }
                Keycode::Return | Keycode::U => {
                    let sel = *selected;
                    state.use_carried_item(sel, assets);
                }
                Keycode::D => {
                    let sel = *selected;
                    state.drop_carried_item(sel, assets);
                    let new_len = state.carried_items(assets).len();
                    if let ActivePanel::Inventory { selected } = &mut state.panel {
                        *selected = (*selected).min(new_len.saturating_sub(1));
                    }
                }
                _ => {}
            }
        }
        ActivePanel::Examine { targets, selected } => {
            let len = targets.len();
            match kc {
                Keycode::Escape | Keycode::E => state.panel = ActivePanel::None,
                Keycode::Up | Keycode::W => {
                    if *selected > 0 {
                        *selected -= 1;
                    }
                }
                Keycode::Down | Keycode::S => {
                    if *selected + 1 < len {
                        *selected += 1;
                    }
                }
                Keycode::Return | Keycode::G => {
                    let chosen = targets.get(*selected).cloned();
                    state.panel = ActivePanel::None;
                    if let Some(t) = chosen {
                        match t {
                            ExamineTarget::GroundItem { world_idx, item_type, .. } => {
                                state.world_items[world_idx].owner = 0xfe;
                                if let Some(def) = state.item_types.get_mut(item_type as usize) {
                                    def.carried_qty = def.carried_qty.saturating_add(1).min(def.max_qty.max(1));
                                }
                                let desc = state
                                    .item_types
                                    .get(item_type as usize)
                                    .and_then(|d| assets.messages.format(d.examine_msg_id as usize, None))
                                    .unwrap_or_else(|| format!("PICKED UP {}.", state.item_display_name(item_type, false, assets)));
                                state.set_notice(desc, 4);
                            }
                            ExamineTarget::Npc { npc_id, label, dist } => {
                                let n_topics = assets.dialogue.npc_topics(npc_id).len();
                                state.set_notice(format!("{label} ({dist} CELLS, {n_topics} TOPICS). PRESS T TO TALK."), 4);
                            }
                            ExamineTarget::Monster { monster_type, label, dist } => {
                                let spec = monster_anim_spec(monster_type);
                                state.set_notice(format!("{label} ({dist} CELLS, HP ~{}).", spec.base_hp), 4);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        ActivePanel::Use { selected } => {
            let len = carried_len;
            match kc {
                Keycode::Escape | Keycode::U => state.panel = ActivePanel::None,
                Keycode::Up | Keycode::W => {
                    if *selected > 0 {
                        *selected -= 1;
                    }
                }
                Keycode::Down | Keycode::S => {
                    if *selected + 1 < len {
                        *selected += 1;
                    }
                }
                Keycode::Return => {
                    let sel = *selected;
                    state.use_carried_item(sel, assets);
                }
                _ => {}
            }
        }
        ActivePanel::Options { selected } => {
            let len = opts_len;
            match kc {
                Keycode::Escape | Keycode::O => state.panel = ActivePanel::None,
                Keycode::Up | Keycode::W => {
                    if *selected > 0 {
                        *selected -= 1;
                    }
                }
                Keycode::Down | Keycode::S => {
                    if *selected + 1 < len {
                        *selected += 1;
                    }
                }
                Keycode::Return => {
                    let sel = *selected;
                    state.activate_option(sel, assets);
                }
                _ => {}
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
    let max_hp = PLAYER_ANIM_SPEC.base_hp as i32;
    let start_hp = cli.hp_override.unwrap_or_else(|| assets.gam.as_ref().map_or(max_hp, |g| (g.player().hp as i32).clamp(1, max_hp))).clamp(0, max_hp);
    let item_types = assets.gam.as_ref().map(|g| g.item_types.clone()).unwrap_or_default();
    let world_items = assets.gam.as_ref().map(|g| g.world_items.clone()).unwrap_or_default();

    let mut state = State {
        mode: cli.mode,
        player,
        facing: start_facing,
        hp: start_hp,
        max_hp,
        wimp_mode: false,
        free_cam: cli.free_cam,
        cam_x: 0,
        cam_y: 0,
        char_idx: start_char,
        char_select_cursor: start_char,
        day_phase: start_phase,
        phase_ticks_left: PHASE_TICKS_PER_CYCLE,
        show_hud: !cli.no_hud,
        show_debug: cli.debug_overlay,
        step_frame: 0,
        player_moving_ticks: 0,
        world_tick: 0,
        rng_state: 0x1990_0bad,
        item_types,
        world_items,
        known_topics: Vec::new(),
        npcs: Vec::new(),
        monsters: Vec::new(),
        panel: ActivePanel::None,
        title_tick: 0,
        debug_msg: String::new(),
        debug_until: Instant::now(),
        game_notice: String::new(),
        notice_until: Instant::now(),
        should_quit: false,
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

    if let Some(sp) = cli.startup_panel {
        match sp {
            StartupPanel::Talk => state.open_talk(&assets),
            StartupPanel::Inventory => state.open_inventory(),
            StartupPanel::Examine => state.open_examine(&assets),
            StartupPanel::Use => state.open_use(&assets),
            StartupPanel::Options => state.open_options(),
        }
    }

    let mut rgb = vec![0u8; SCREEN_W * SCREEN_H * 3];

    if let Some(shot_path) = &cli.screenshot {
        render_frame(&assets, &state, &mut rgb);
        save_png_scaled(shot_path, &rgb, SCREEN_W, SCREEN_H, cli.scale)?;
        println!(
            "Wrote screenshot to {} ({}x{}) mode={} layer={} cell=({},{}) bld={:?} time={} hp={}/{} debug={}",
            shot_path.display(),
            SCREEN_W * cli.scale,
            SCREEN_H * cli.scale,
            match state.mode {
                Mode::Title => "title",
                Mode::CharSelect => "charselect",
                Mode::TvTitle => "tv",
                Mode::World => "world",
            },
            state.player.layer,
            state.player.cell_x,
            state.player.cell_y,
            state.player.building_id,
            state.day_phase.label(),
            state.hp,
            state.max_hp,
            state.show_debug,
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

    while !state.should_quit {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } => state.should_quit = true,
                Event::KeyDown { keycode: Some(kc), repeat: false, .. } => match state.mode {
                    Mode::Title | Mode::TvTitle => match kc {
                        Keycode::Escape => state.should_quit = true,
                        Keycode::Return | Keycode::Space => {
                            state.char_select_cursor = state.char_idx;
                            state.mode = Mode::CharSelect;
                        }
                        _ => {}
                    },
                    Mode::CharSelect => match kc {
                        Keycode::Escape => state.mode = Mode::Title,
                        Keycode::Left | Keycode::A => {
                            state.char_select_cursor = (state.char_select_cursor + 2) % 3;
                        }
                        Keycode::Right | Keycode::D => {
                            state.char_select_cursor = (state.char_select_cursor + 1) % 3;
                        }
                        Keycode::Num1 => state.char_select_cursor = 0,
                        Keycode::Num2 => state.char_select_cursor = 1,
                        Keycode::Num3 => state.char_select_cursor = 2,
                        Keycode::Return | Keycode::Space => {
                            state.char_idx = state.char_select_cursor;
                            state.mode = Mode::World;
                        }
                        _ => {}
                    },
                    Mode::World => {
                        if !matches!(state.panel, ActivePanel::None) {
                            handle_panel_key(kc, &mut state, &assets);
                        } else {
                            match kc {
                                Keycode::Escape => state.should_quit = true,
                                Keycode::T => state.open_talk(&assets),
                                Keycode::I => state.open_inventory(),
                                Keycode::E => state.open_examine(&assets),
                                Keycode::U => state.open_use(&assets),
                                Keycode::O => state.open_options(),
                                Keycode::G => state.pickup_nearby_item(&assets),
                                Keycode::F3 => {
                                    state.show_debug = !state.show_debug;
                                    if state.show_debug {
                                        state.set_debug("DEBUG ON", 2);
                                    }
                                }
                                Keycode::F1 => {
                                    state.char_select_cursor = state.char_idx;
                                    state.mode = Mode::CharSelect;
                                }
                                Keycode::Num1 => {
                                    state.player.layer = 0;
                                    state.player.building_id = None;
                                    state.player.floor = 0;
                                    state.rebuild_monsters(&assets);
                                    state.set_debug("OVERWORLD (C00)", 2);
                                }
                                Keycode::Num2 => {
                                    state.player.layer = 1;
                                    state.player.building_id = None;
                                    state.player.floor = 0;
                                    state.rebuild_monsters(&assets);
                                    state.set_debug("CRATER (C01)", 2);
                                }
                                Keycode::Num3 => {
                                    state.player.layer = 2;
                                    state.player.building_id = None;
                                    state.player.floor = 0;
                                    state.rebuild_monsters(&assets);
                                    state.set_debug("UNDERGROUND (C02)", 2);
                                }
                                Keycode::N => {
                                    let next = state.day_phase.next();
                                    state.set_day_phase(next, &assets, true);
                                }
                                Keycode::C => {
                                    state.char_idx = (state.char_idx + 1) % 3;
                                    state.set_debug(CHAR_NAMES[state.char_idx], 2);
                                }
                                Keycode::H => state.show_hud = !state.show_hud,
                                Keycode::F => {
                                    state.free_cam = !state.free_cam;
                                    if !state.free_cam {
                                        state.sync_cam_to_player();
                                        state.set_debug("COLLISION ON", 2);
                                    } else {
                                        state.set_debug("FREE-CAM (DEBUG)", 2);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                },
                _ => {}
            }
        }

        if state.mode == Mode::World {
            state.tick_world(&assets);
            if matches!(state.panel, ActivePanel::None) {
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
            }
        } else if last_title.elapsed() >= Duration::from_millis(120) {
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
