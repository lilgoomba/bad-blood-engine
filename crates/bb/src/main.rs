#![cfg_attr(all(windows, feature = "windows-gui"), windows_subsystem = "windows")]

mod audio;
mod intro;
mod joystick;
mod ui;

use bb_assets::audio::{
    AudioAssets, MusicDevice, MusicTrack, SFX_BEEP, SFX_BUMP, SFX_DEFLECT, SFX_DOOR_SWITCH, SFX_EXPLOSION, SFX_HAZARD_HIT, SFX_HIT, SFX_PICKUP, SFX_STAIRS, SFX_STEP_INDOOR, SFX_STEP_OUTDOOR,
    SFX_STEP_WATER, SFX_TELEPORT, SFX_WALL_HIT,
};
use bb_assets::combat::{
    apply_npc_death, compute_damage, compute_overkill_pierce, compute_splash_damage, default_weapon_for_char, splash_box, splash_overlaps, CombatTables, CorpseAnim, WeaponTemplate,
    VEXP_DEFLECT_FRAMES, VEXP_DEFLECT_SHAPE, VEXP_EXPLOSION_FRAMES, VEXP_EXPLOSION_SHAPE, VEXP_HIT_FRAMES, VEXP_HIT_SHAPE,
};
use bb_assets::font::Font8x8;
use bb_assets::gam::{DayPhase, GameState, ItemTemplateRaw, ItemTypeDef, NpcRecord, SaveStore, WorldItem, GAM_FILE_SIZE, MAX_SAVE_NAME_LEN, NUM_SAVE_SLOTS, NUM_WORLD_ITEMS, PHASE_TICKS_PER_CYCLE};
use bb_assets::gamedir::GameDir;
use bb_assets::gen::{monster_anim_spec, vpep_file_index, MonsterGenTable, PLAYER_ANIM_SPEC};
use bb_assets::machinery::Machinery;
use bb_assets::map::{terrain, WorldMap, CELL_SIZE, MAP_PIXELS};
use bb_assets::msg::{DialogueDb, MessageTable, VWinTiles};
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;
use bb_assets::water::WaterAnim;
use bb_assets::world::{collides_with_entity, step_delta, try_step, try_step_boat, use_bote, BoteUse, BuildingData, Direction, InitialState, PlayerPos, StepOutcome, StoryState};
use sdl2::event::Event;
use sdl2::keyboard::{Keycode, Mod, Scancode};
use sdl2::pixels::PixelFormatEnum;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use ui::{ViewLayout, CHAR_SELECT_ORDER, SCREEN_H, SCREEN_W};

const CHAR_NAMES: [&str; 3] = ["Dekker", "Varigg", "Jakka"];
const LAYER_NAMES: [&str; 3] = ["OVERWORLD (C00)", "CRATER (C01)", "UNDERGROUND (C02)"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Title,
    StoryIntro,
    Ending,
    CharSelect,
    TvTitle,
    World,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StartupPanel {
    Talk,
    TalkTopics,
    TalkQuestion,
    TalkReply,
    Inventory,
    Examine,
    ExamineDesc,
    Use,
    Options,
    SaveSlots,
    LoadSlots,
    SaveName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TalkStage {
    MainMenu,
    TopicMenu,
    /// Player's question line, shown before the NPC reply.
    Question,
    Message,
}

#[derive(Clone, Debug)]
struct TalkState {
    npc_id: usize,
    npc_name: String,
    stage: TalkStage,
    selected: usize,
    message: String,
    /// Quoted player question shown before the reply (None for chitchat).
    question: Option<String>,
    /// Current page of message.
    page: usize,
}

#[derive(Clone, Debug)]
enum ActivePanel {
    None,
    Message(String),
    Talk(TalkState),
    Inventory,
    Examine { selected: usize },
    Use { selected: usize },
    Options { selected: usize },
    JoystickCalibrate,
    JoystickIconMenu { selected: usize },
    SaveSlotSelect { selected: usize },
    SaveNameInput { slot: u8, name: String },
    LoadSlotSelect { selected: usize, from_title: bool },
    PlayerDead { selected: usize },
}

struct Cli {
    game_dir: Option<PathBuf>,
    save_dir: Option<PathBuf>,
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
    full_view: bool,
    transparent_ui: bool,
    debug_overlay: bool,
    free_cam: bool,
    walk_script: Option<String>,
    screenshot: Option<PathBuf>,
    dump_audio: Option<PathBuf>,
    no_sound: bool,
    music_device: Option<MusicDevice>,
    mt32_roms: Option<PathBuf>,
    soundfont: Option<PathBuf>,
    intro_ms: Option<u32>,
    story_page: usize,
    scale: usize,
    show_version: bool,
    show_help: bool,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            game_dir: None,
            save_dir: None,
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
            full_view: false,
            transparent_ui: false,
            debug_overlay: false,
            free_cam: false,
            walk_script: None,
            screenshot: None,
            dump_audio: None,
            no_sound: false,
            music_device: None,
            mt32_roms: None,
            soundfont: None,
            intro_ms: None,
            story_page: 0,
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
            "--save-dir" => {
                let p = args.next().ok_or("--save-dir requires a path")?;
                cli.save_dir = Some(PathBuf::from(p));
            }
            "--mode" => {
                let m = args.next().ok_or("--mode requires title|story-intro|charselect|tv|world")?;
                cli.mode = match m.as_str() {
                    "title" => Mode::Title,
                    "story-intro" | "story" => Mode::StoryIntro,
                    "ending" | "end" => Mode::Ending,
                    "charselect" | "char" => Mode::CharSelect,
                    "tv" => Mode::TvTitle,
                    "world" => Mode::World,
                    _ => return Err(format!("unknown --mode '{m}' (expected title, story-intro, ending, charselect, tv, or world)")),
                };
            }
            "--panel" => {
                let p = args.next().ok_or("--panel requires talk|inventory|examine|use|options")?;
                cli.startup_panel = Some(match p.to_ascii_lowercase().as_str() {
                    "talk" => StartupPanel::Talk,
                    "talk-topics" => StartupPanel::TalkTopics,
                    "talk-question" => StartupPanel::TalkQuestion,
                    "talk-reply" => StartupPanel::TalkReply,
                    "inventory" | "inv" => StartupPanel::Inventory,
                    "examine" | "exam" => StartupPanel::Examine,
                    "examine-desc" => StartupPanel::ExamineDesc,
                    "use" => StartupPanel::Use,
                    "options" | "opts" => StartupPanel::Options,
                    "save-slots" | "save" => StartupPanel::SaveSlots,
                    "load-slots" | "load" => StartupPanel::LoadSlots,
                    "save-name" => StartupPanel::SaveName,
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
            "--no-sound" => cli.no_sound = true,
            "--music-device" => {
                let val = args.next().ok_or("--music-device requires adlib|tandy|mt32|gm")?;
                cli.music_device = Some(MusicDevice::parse(&val).ok_or_else(|| format!("unknown --music-device '{val}' (expected adlib, tandy, mt32, or gm)"))?);
            }
            "--mt32-roms" => {
                let val = args.next().ok_or("--mt32-roms requires a directory path")?;
                cli.mt32_roms = Some(PathBuf::from(val));
            }
            "--soundfont" => {
                let val = args.next().ok_or("--soundfont requires a .sf2 file path")?;
                cli.soundfont = Some(PathBuf::from(val));
            }
            "--dump-audio" => {
                let val = args.next().ok_or("--dump-audio requires a directory path")?;
                cli.dump_audio = Some(PathBuf::from(val));
            }
            "--full-view" => cli.full_view = true,
            "--transparent-ui" | "--transparent-box" => cli.transparent_ui = true,
            "--debug" => cli.debug_overlay = true,
            "--free-cam" => cli.free_cam = true,
            "--walk" => {
                let s = args.next().ok_or("--walk requires steps like 'e6,s4'")?;
                cli.walk_script = Some(s);
            }
            "--intro-ms" => {
                let v = args.next().ok_or("--intro-ms requires milliseconds")?;
                cli.intro_ms = Some(v.parse().map_err(|_| "invalid --intro-ms")?);
            }
            "--story-page" => {
                let v = args.next().ok_or("--story-page requires a page index")?;
                cli.story_page = v.parse().map_err(|_| "invalid --story-page")?;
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
    println!("  --save-dir <PATH>            Directory for writable GAM.00x saves (default: XDG data dir)");
    println!("  --mode title|story-intro|ending|charselect|tv|world  Initial view mode (default: title)");
    println!("  --panel talk|inventory|examine|use|options  Open HUD panel immediately");
    println!("  --save 0|1|2|99              GAM slot to load (default: 99 new game)");
    println!("  --map 0|1|2                  Override starting map layer");
    println!("  --music-device <DEV>         Music device: adlib (default), tandy, mt32, or gm");
    println!("  --mt32-roms <DIR>            Directory containing Roland MT-32 / CM-32L ROM files");
    println!("  --soundfont <FILE>           General MIDI .sf2 SoundFont file for --music-device gm");
    println!("  --no-sound                   Disable music and PC speaker sound effects");
    println!("  --dump-audio <DIR>           Render sample music & SFX WAV files to <DIR> and exit");
    println!("  --char 0|1|2                 Override character (0=Vartak, 1=Jak, 2=Dekker)");
    println!("  --hp N                       Override starting HP (for bottle meter testing)");
    println!("  --time dawn|day|dusk|night   Override time-of-day phase");
    println!("  --cell CX,CY                 Override starting cell coordinate (0..1023)");
    println!("  --pos X,Y                    Override starting world pixel coordinate (0..8191)");
    println!("  --building ID|none           Override starting building/hut interior");
    println!("  --full-view                  Start in the optional frameless full-view + HUD mode");
    println!("  --transparent-ui             Start with optional dark transparent text boxes (toggle with B)");
    println!("  --no-hud                     Start in the debug full-screen map view without TV bezel or HUD");
    println!("  --debug                      Enable debug overlay (off by default)");
    println!("  --free-cam                   Start in debug free-camera mode (no collision)");
    println!("  --walk STEPS                 Run comma-separated steps (e.g. 's5,e3') before render");
    println!(
        "  --story-page N                 Story-intro page to show (0..28) with --mode story-intro
  --intro-ms N                   Freeze the attract sequence, or the story fire animation, at N ms
  --screenshot OUT.png         Render one frame headless to PNG and exit"
    );
    println!("  --scale 1..6                 Window/screenshot integer scale (default: 3)");
    println!("  -V, --version                Print version and exit");
    println!("  -h, --help                   Print this help and exit");
    println!();
    println!("CONTROLS (in world mode):");
    println!("  Arrows / WASD  Move player (with terrain, building & entity collision)");
    println!("  T              Talk to nearby NPC (opens conversation panel)");
    println!("  I              Inventory (list carried items; Enter/Space pages or closes)");
    println!("  E              Examine a carried item");
    println!("  Space          Attack with readied weapon (default: character innate attack)");
    println!("  U              Use a carried item (food heals; weapons ready; ammo reloads)");
    println!("  O              Options (pause, save/load, Wimp/Warrior mode, joystick, quit)");
    println!("  G              Pick up adjacent ground item");
    println!("  N              Cycle time of day (Dawn / Day / Dusk / Night)");
    println!("  M              Toggle music on/off");
    println!("  Shift+M        Cycle music device (AdLib / Tandy / MT-32 / General MIDI)");
    println!("  Shift+S        Toggle PC speaker sound effects on/off");
    println!("  F3             Toggle debug overlay (layer, coords, collision notices)");
    println!("  F              Toggle debug free-camera mode");
    println!("  1 / 2 / 3      Jump to Overworld / Crater / Underground");
    println!("  C              Cycle character sprite (Vartak / Jak / Dekker)");
    println!("  H              Toggle classic Populux TV frame vs frameless full-view + HUD");
    println!("  B              Toggle optional dark transparent text boxes (off by default)");
    println!("  F1             Return to Character Select / Title");
    println!("  ESC            Close panel / Quit");
}

/// Reads a NUL-terminated string from the user's `GAME.EXE` DGROUP (file offset `0x15770`).
fn exe_string(dir: &GameDir, ds: usize) -> String {
    let Ok(exe) = dir.read_file("GAME.EXE") else { return String::new() };
    let start = 0x15770 + ds;
    if start >= exe.len() {
        return String::new();
    }
    let end = exe[start..].iter().position(|&b| b == 0).map_or(exe.len(), |n| start + n);
    String::from_utf8_lossy(&exe[start..end]).into_owned()
}

/// Loads the character-select prompt from the user's `BADB.EXE`.
/// Embedded NUL separators are dropped; the text ends at the `%P` marker.
fn extract_char_select_prompt(badb: &[u8]) -> Vec<u8> {
    let needle = b"Hmmm,";
    let Some(hit) = badb.windows(needle.len()).position(|w| w == needle) else {
        return Vec::new();
    };
    let start = badb[..hit].iter().rposition(|&b| b == 0).map(|i| i + 1).unwrap_or(hit);
    let rest = &badb[start..];
    let end = rest.windows(2).position(|w| w == b"%P").unwrap_or(rest.len());
    rest[..end].iter().copied().filter(|&b| b != 0).collect()
}

struct Assets {
    /// `GAME.EXE` `DS:0x5cb` "No Water Near".
    bote_no_water: String,
    /// `GAME.EXE` `DS:0x5be` "No Land Near".
    bote_no_land: String,
    vpal: Palette,
    tpal: Palette,
    intropal: Palette,
    font: Font8x8,
    title0: Option<ShapeTable>,
    title1: Option<ShapeTable>,
    intro: Option<ShapeTable>,
    credits1: Option<ShapeTable>,
    credits: Option<ShapeTable>,
    intro_font: Option<bb_assets::font::IntroFont>,
    char_select_prompt: Vec<u8>,
    story_text: bb_assets::story::StoryText,
    end_shapes: Option<ShapeTable>,
    ending_text: bb_assets::story::EndingText,
    tv_title: ShapeTable,
    vbot: Option<ShapeTable>,
    vwin: Option<VWinTiles>,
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
    vmis: Option<ShapeTable>,
    vexp: Option<ShapeTable>,
    vmon: Vec<Option<ShapeTable>>,
    combat: CombatTables,
    audio: Option<AudioAssets>,
}

impl Assets {
    fn load(dir: &GameDir, save_store: &SaveStore, save_slot: u8) -> bb_assets::Result<Self> {
        let vpal = Palette::from_lzw(&dir.read_file("VPAL.C00")?)?;
        let tpal = dir.read_file("TITLEPAL.VGA").ok().and_then(|b| Palette::from_iff_pbm(&b).ok()).unwrap_or_else(|| vpal.clone());
        let intropal = dir.read_file("INTROPAL.VGA").ok().and_then(|b| Palette::from_iff_pbm(&b).ok()).unwrap_or_else(|| tpal.clone());
        let font = Font8x8::from_lzw(&dir.read_file("FON.C00")?)?;
        let title0 = dir.read_file("TITLE0.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let title1 = dir.read_file("TITLE1.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let intro = dir.read_file("INTRO.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let credits1 = dir.read_file("CREDITS1.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let credits = dir.read_file("CREDITS.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let intro_font = dir.read_file("BADBLOOD.SET").ok().and_then(|b| bb_assets::font::IntroFont::parse(b).ok());
        let badb = dir.read_file("BADB.EXE").ok();
        let char_select_prompt = badb.as_deref().map(extract_char_select_prompt).unwrap_or_default();
        let story_text = badb.as_deref().map(bb_assets::story::StoryText::from_badb).unwrap_or_default();
        let ending_text = badb.as_deref().map(bb_assets::story::EndingText::from_badb).unwrap_or_default();
        let end_shapes = dir.read_file("END.SHP").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let tv_title = ShapeTable::from_lzw(&dir.read_file("VBBB.C00")?)?;
        let vbot = dir.read_file("VBOT.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let vwin = VWinTiles::load(dir).ok();
        let vday = [
            dir.read_file("VDAY.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VDAY.C01").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VDAY.C02").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
            dir.read_file("VDAY.C03").ok().and_then(|b| ShapeTable::from_lzw(&b).ok()),
        ];
        let mut maps = [WorldMap::load(dir, 0)?, WorldMap::load(dir, 1)?, WorldMap::load(dir, 2)?];
        // Replace the placeholder digit art in the water cells with water frames.
        let water = WaterAnim::load(dir).unwrap_or_default();
        water.apply(&mut maps);
        let buildings = BuildingData::load(dir).unwrap_or_default();
        let initial = InitialState::load_or_default(dir);
        let gam = save_store.read_slot(dir, save_slot).ok().and_then(|(b, _)| GameState::parse(&b).ok()).or_else(|| GameState::load_initial(dir).ok());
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
        let vmis = dir.read_file("VMIS.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let vexp = dir.read_file("VEXP.C00").ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
        let combat = CombatTables::load(dir).unwrap_or_default();
        let audio = AudioAssets::load(dir).ok();
        let mut vmon = Vec::with_capacity(27);
        for m in 0..=26u8 {
            let tbl = dir.read_file(&format!("VMON.C{m:02}")).ok().and_then(|b| ShapeTable::from_lzw(&b).ok());
            vmon.push(tbl);
        }
        Ok(Self {
            vpal,
            tpal,
            intropal,
            font,
            title0,
            title1,
            intro,
            credits1,
            credits,
            intro_font,
            char_select_prompt,
            story_text,
            end_shapes,
            ending_text,
            tv_title,
            vbot,
            vwin,
            vday,
            maps,
            buildings,
            initial,
            gam,
            gen,
            messages,
            dialogue,
            pcs,
            vpep,
            vobj,
            bote_no_water: exe_string(dir, 0x5cb),
            bote_no_land: exe_string(dir, 0x5be),
            vmis,
            vexp,
            vmon,
            combat,
            audio,
        })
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
    hp: i32,
    monster_type: Option<u8>,
    hostile: bool,
    attack_cooldown: u8,
    alive: bool,
    corpse_anim: Option<CorpseAnim>,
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
    hp: i32,
    hostile: bool,
    attack_cooldown: u8,
    alive: bool,
    corpse_anim: Option<CorpseAnim>,
}

#[derive(Clone, Debug)]
struct Projectile {
    from_player: bool,
    tmpl_idx: usize,
    dir: Direction,
    px: i32,
    py: i32,
    layer: u8,
    building_id: Option<usize>,
    floor: usize,
    speed_px: i32,
    remaining_px: i32,
    raw_damage: i32,
    vmis_shape: Option<usize>,
    explosive: bool,
    splash_radius: i32,
    ignore_monster: Option<usize>,
    ignore_npc: Option<usize>,
}

#[derive(Clone, Debug)]
struct Explosion {
    px: i32,
    py: i32,
    layer: u8,
    building_id: Option<usize>,
    floor: usize,
    base_shape: usize,
    frame: u8,
    max_frames: u8,
    tick_div: u8,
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
    view: ViewLayout,
    /// Optional QoL: dark semi-transparent text boxes with light text (B).
    transparent_ui: bool,
    show_debug: bool,
    step_frame: usize,
    player_moving_ticks: u8,
    world_tick: u64,
    rng_state: u32,
    item_types: Vec<ItemTypeDef>,
    world_items: Vec<WorldItem>,
    raw_item_templates: Vec<ItemTemplateRaw>,
    weapon_templates: Vec<WeaponTemplate>,
    npc_records: Vec<NpcRecord>,
    known_topics: Vec<usize>,
    npcs: Vec<LiveNpc>,
    monsters: Vec<LiveMonster>,
    projectiles: Vec<Projectile>,
    explosions: Vec<Explosion>,
    player_attack_cooldown: u8,
    player_burst_left: u8,
    player_burst_tmpl: usize,
    player_attack_anim: u8,
    player_corpse: Option<CorpseAnim>,
    joystick_enabled: bool,
    joystick_connected: bool,
    settings_path: Option<PathBuf>,
    panel: ActivePanel,
    /// Page index for ActivePanel::Message and the inventory list.
    panel_page: usize,
    /// Weapon most recently readied with Use (None = character's innate weapon).
    equipped_weapon: Option<u8>,
    title_tick: usize,
    intro_started: Instant,
    intro_ms_override: Option<u32>,
    /// Current page of the story intro (0..28).
    story_page: usize,
    story_started: Instant,
    /// Time spent on each completed story page, used to replay accumulated fire.
    story_dwells: Vec<u32>,
    story_page_started: Instant,
    /// Set when story event 8 fires; the ending starts once the dialogue closes.
    ending_pending: bool,
    /// Debug-only status message (collision notices, etc.; hidden unless `show_debug` is true).
    debug_msg: String,
    debug_until: Instant,
    /// Brief user-visible notification (e.g. music device switch / fallback).
    toast_msg: String,
    toast_until: Instant,

    should_quit: bool,
    save_store: SaveStore,
    base_gam_raw: Vec<u8>,
    last_save_slot: Option<u8>,
    on_boat: bool,
    phase_clock_raw: u16,
    story: StoryState,
    machinery: Machinery,
    water: WaterAnim,
    maps: [WorldMap; 3],
    initial_story: StoryState,
    initial_topics: Vec<usize>,
    initial_items: Vec<ItemTypeDef>,
    initial_world_items: Vec<WorldItem>,
    initial_raw_templates: Vec<ItemTemplateRaw>,
    initial_gam_raw: Vec<u8>,
    initial_weapon_templates: Vec<WeaponTemplate>,
    initial_npc_records: Vec<NpcRecord>,
    initial_machinery: Machinery,
    initial_player: PlayerPos,
    initial_facing: Direction,
    pending_sfx: Vec<u8>,
}

impl State {
    fn reset_new_game(&mut self, assets: &Assets) {
        self.story = self.initial_story.clone();
        self.maps = assets.maps.clone();
        self.known_topics = self.initial_topics.clone();
        self.item_types = self.initial_items.clone();
        self.world_items = self.initial_world_items.clone();
        self.raw_item_templates = self.initial_raw_templates.clone();
        self.base_gam_raw = self.initial_gam_raw.clone();
        self.weapon_templates = self.initial_weapon_templates.clone();
        self.npc_records = self.initial_npc_records.clone();
        self.machinery = self.initial_machinery.clone();
        self.player = self.initial_player;
        self.facing = self.initial_facing;
        self.day_phase = DayPhase::Night;
        self.phase_ticks_left = PHASE_TICKS_PER_CYCLE;
        self.on_boat = false;
        self.max_hp = assets.dialogue.max_hp_for_char(self.char_idx);
        self.hp = self.max_hp;
        self.equipped_weapon = None;
        self.projectiles.clear();
        self.explosions.clear();
        self.player_attack_cooldown = 0;
        self.player_burst_left = 0;
        self.player_attack_anim = 0;
        self.player_corpse = None;
        self.panel = ActivePanel::None;
        self.rebuild_npcs(assets);
        self.rebuild_monsters(assets);
        self.sync_cam_to_player();
    }

    fn active_weapon_item_type(&self) -> u8 {
        self.equipped_weapon.unwrap_or_else(|| default_weapon_for_char(self.char_idx))
    }

    fn queue_sfx(&mut self, sfx_id: u8) {
        self.pending_sfx.push(sfx_id);
    }

    fn spawn_explosion(&mut self, px: i32, py: i32, layer: u8, building_id: Option<usize>, floor: usize, base_shape: usize, max_frames: u8) {
        self.explosions.push(Explosion { px, py, layer, building_id, floor, base_shape, frame: 0, max_frames, tick_div: 0 });
    }

    fn spawn_weapon_projectile(&mut self, from_player: bool, tmpl_idx: usize, dir: Direction, origin_px: i32, origin_py: i32, layer: u8, building_id: Option<usize>, floor: usize) {
        let Some(tmpl) = self.weapon_templates.get(tmpl_idx).cloned() else { return };
        if tmpl.sfx_id >= 0 && (tmpl.sfx_id as usize) < bb_assets::audio::NUM_SFX {
            self.queue_sfx(tmpl.sfx_id as u8);
        }
        let (ox, oy) = tmpl.muzzle_offsets[dir as usize];
        let mut range_cells = tmpl.range_cells.max(1) as i32;
        if range_cells > 1 && matches!(dir, Direction::North | Direction::West) {
            range_cells -= 1;
        }
        let rng = self.next_rand();
        let raw_damage = tmpl.roll_damage(rng);
        let speed_px = (tmpl.speed_px as i32).max(4);
        let remaining_px = if tmpl.is_melee() { range_cells * CELL_SIZE as i32 + 6 } else { range_cells * CELL_SIZE as i32 + 16 };
        self.projectiles.push(Projectile {
            from_player,
            tmpl_idx,
            dir,
            px: origin_px + ox as i32,
            py: origin_py + oy as i32,
            layer,
            building_id,
            floor,
            speed_px,
            remaining_px,
            raw_damage,
            vmis_shape: tmpl.vmis_shape(dir),
            explosive: WeaponTemplate::is_explosive(tmpl_idx),
            splash_radius: if tmpl.has_splash() { tmpl.splash_radius as i32 } else { 0 },
            ignore_monster: None,
            ignore_npc: None,
        });
    }

    fn player_attack(&mut self, assets: &Assets) {
        if self.hp <= 0 || self.player_attack_cooldown > 0 {
            return;
        }
        let item_type = self.active_weapon_item_type();
        let Some(def) = self.item_types.get(item_type as usize) else { return };
        let tmpl_idx = def.template_idx as usize;
        let Some(tmpl) = self.weapon_templates.get_mut(tmpl_idx) else { return };
        if !tmpl.consume_ammo() {
            let ooa_id = tmpl.out_of_ammo_msg_id;
            if ooa_id >= 0 {
                if let Some(msg) = assets.messages.format(ooa_id as usize, None) {
                    self.panel = ActivePanel::Message(msg);
                    self.panel_page = 0;
                }
            }
            return;
        }
        let px = self.player.cell_x * CELL_SIZE as i32 + 4;
        let py = self.player.cell_y * CELL_SIZE as i32 + 4;
        self.spawn_weapon_projectile(true, tmpl_idx, self.facing, px, py, self.player.layer, self.player.building_id, self.player.floor);
        self.player_attack_anim = 6;
        let cd = assets.combat.player_stats(self.char_idx, self.wimp_mode).attack_cooldown;
        self.player_attack_cooldown = if cd >= 100 { 2 } else { cd.max(3) };
        let burst = WeaponTemplate::burst_count(tmpl_idx);
        if burst > 1 {
            self.player_burst_left = burst - 1;
            self.player_burst_tmpl = tmpl_idx;
        }
    }

    fn alert_npc_faction(&mut self, assets: &Assets, monster_type: Option<u8>, layer: u8) {
        let Some(mt) = monster_type else { return };
        let fac = assets.combat.faction_of(mt as usize);
        for n in &mut self.npcs {
            if n.alive && n.layer == layer {
                if let Some(nmt) = n.monster_type {
                    if assets.combat.faction_of(nmt as usize) == fac {
                        n.hostile = true;
                    }
                }
            }
        }
    }

    fn trigger_player_death(&mut self, assets: &Assets, immediate_prompt: bool) {
        self.hp = 0;
        self.projectiles.clear();
        self.player_burst_left = 0;
        if immediate_prompt {
            self.player_corpse = None;
            self.panel = ActivePanel::PlayerDead { selected: 0 };
            self.panel_page = 0;
        } else {
            let cidx = assets.combat.player_stats(self.char_idx, self.wimp_mode).corpse_anim_idx;
            self.player_corpse = Some(assets.combat.start_corpse_anim(cidx));
        }
    }

    fn kill_monster(&mut self, mi: usize, assets: &Assets) {
        let mtype = self.monsters[mi].monster_type;
        let cidx = assets.combat.stats(mtype as usize, self.wimp_mode).corpse_anim_idx;
        self.monsters[mi].alive = false;
        self.monsters[mi].corpse_anim = Some(assets.combat.start_corpse_anim(cidx));
        let (mx, my, ml) = (self.monsters[mi].cell_x as i16, self.monsters[mi].cell_y as i16, self.monsters[mi].layer);
        let r1 = self.next_rand();
        let r2 = self.next_rand();
        let r3 = self.next_rand();
        if let Some(drop_itype) = assets.combat.roll_monster_drop(mtype as usize, &self.item_types, r1, r2, r3) {
            let dropped = WorldItem { owner: 0xff, flags_or_qty: 1, item_type: drop_itype, building_id: None, floor: 0, layer: ml, cell_x: mx, cell_y: my };
            if let Some(free) = self.world_items.iter_mut().take(NUM_WORLD_ITEMS).find(|w| w.owner == 0xfe) {
                *free = dropped;
            } else {
                self.world_items.push(dropped);
            }
        }
    }

    fn kill_npc(&mut self, ni: usize, assets: &Assets) {
        let mt = self.npcs[ni].monster_type;
        self.npcs[ni].alive = false;
        self.npcs[ni].corpse_anim = mt.map(|m| {
            let cidx = assets.combat.stats(m as usize, self.wimp_mode).corpse_anim_idx;
            assets.combat.start_corpse_anim(cidx)
        });
        let npc_idx = self.npcs[ni].npc_idx;
        let cx = self.npcs[ni].cell_x as i16;
        let cy = self.npcs[ni].cell_y as i16;
        let bld = self.npcs[ni].building_id;
        let fl = self.npcs[ni].floor as u8;
        let ly = self.npcs[ni].layer;
        apply_npc_death(npc_idx, cx, cy, bld, fl, ly, self.char_idx, &mut self.npc_records, &mut self.world_items, &mut self.story);
    }

    /// Applies `GAME.EXE` `0x0dbd8..0x0ddec` splash damage for bazooka (7) and grenade (8) explosions.
    #[allow(clippy::too_many_arguments)]
    fn apply_splash_damage(
        &mut self,
        assets: &Assets,
        cx: i32,
        cy: i32,
        layer: u8,
        building_id: Option<usize>,
        floor: usize,
        raw_damage: i32,
        radius_px: i32,
        from_player: bool,
        skip_monster: Option<usize>,
        skip_npc: Option<usize>,
        skip_player: bool,
    ) {
        if radius_px <= 0 {
            return;
        }
        let sbox = splash_box(cx, cy, radius_px);

        // 1. Wilderness monsters in splash box
        if building_id.is_none() {
            let hit_monsters: Vec<usize> = self
                .monsters
                .iter()
                .enumerate()
                .filter_map(|(mi, m)| {
                    if !m.alive || m.layer != layer || skip_monster == Some(mi) {
                        return None;
                    }
                    let mx = m.cell_x * CELL_SIZE as i32 + 4;
                    let my = m.cell_y * CELL_SIZE as i32 + 4;
                    splash_overlaps(sbox, mx, my, 11, 12).then_some(mi)
                })
                .collect();
            for mi in hit_monsters {
                let mtype = self.monsters[mi].monster_type;
                let def = assets.combat.stats(mtype as usize, self.wimp_mode).defense as i32;
                let mx = self.monsters[mi].cell_x * CELL_SIZE as i32 + 4;
                let my = self.monsters[mi].cell_y * CELL_SIZE as i32 + 4;
                self.monsters[mi].hostile = true;
                match compute_splash_damage(raw_damage, def, self.monsters[mi].hp, false, self.wimp_mode) {
                    None => {
                        self.spawn_explosion(mx, my, layer, None, 0, VEXP_DEFLECT_SHAPE, VEXP_DEFLECT_FRAMES);
                    }
                    Some(dmg) => {
                        self.monsters[mi].hp -= dmg;
                        self.spawn_explosion(mx, my, layer, None, 0, VEXP_HIT_SHAPE, VEXP_HIT_FRAMES);
                        if self.monsters[mi].hp <= 0 {
                            self.kill_monster(mi, assets);
                        }
                    }
                }
            }
        }

        // 2. NPCs in splash box
        let hit_npcs: Vec<usize> = self
            .npcs
            .iter()
            .enumerate()
            .filter_map(|(ni, n)| {
                if !n.alive || n.layer != layer || n.building_id != building_id || n.floor != floor || skip_npc == Some(ni) {
                    return None;
                }
                let nx = n.cell_x * CELL_SIZE as i32 + 4;
                let ny = n.cell_y * CELL_SIZE as i32 + 4;
                splash_overlaps(sbox, nx, ny, 11, 12).then_some(ni)
            })
            .collect();
        for ni in hit_npcs {
            let mt = self.npcs[ni].monster_type;
            let def = mt.map_or(0, |m| assets.combat.stats(m as usize, self.wimp_mode).defense as i32);
            let nx = self.npcs[ni].cell_x * CELL_SIZE as i32 + 4;
            let ny = self.npcs[ni].cell_y * CELL_SIZE as i32 + 4;
            self.npcs[ni].hostile = true;
            self.npcs[ni].pose_shape = 0;
            if from_player {
                let nlayer = self.npcs[ni].layer;
                self.alert_npc_faction(assets, mt, nlayer);
            }
            match compute_splash_damage(raw_damage, def, self.npcs[ni].hp, false, self.wimp_mode) {
                None => {
                    self.spawn_explosion(nx, ny, layer, building_id, floor, VEXP_DEFLECT_SHAPE, VEXP_DEFLECT_FRAMES);
                }
                Some(dmg) => {
                    self.npcs[ni].hp -= dmg;
                    self.spawn_explosion(nx, ny, layer, building_id, floor, VEXP_HIT_SHAPE, VEXP_HIT_FRAMES);
                    if self.npcs[ni].hp <= 0 {
                        self.kill_npc(ni, assets);
                    }
                }
            }
        }

        // 3. Player in splash box (skipped in Wimp Mode; capped to 5 net HP in Warrior Mode)
        if !skip_player && self.hp > 0 && self.player.layer == layer && self.player.building_id == building_id && self.player.floor == floor {
            let p_px = self.player.cell_x * CELL_SIZE as i32 + 4;
            let p_py = self.player.cell_y * CELL_SIZE as i32 + 4;
            if splash_overlaps(sbox, p_px, p_py, 10, 11) {
                let def = assets.combat.player_stats(self.char_idx, self.wimp_mode).defense as i32;
                if let Some(dmg) = compute_splash_damage(raw_damage, def, self.hp, true, self.wimp_mode) {
                    self.hp = (self.hp - dmg).max(0);
                    self.spawn_explosion(p_px, p_py, layer, building_id, floor, VEXP_HIT_SHAPE, VEXP_HIT_FRAMES);
                    if self.hp <= 0 {
                        self.trigger_player_death(assets, false);
                    }
                }
            }
        }
    }

    fn projectile_hits_wall(&self, assets: &Assets, layer: u8, bld: Option<usize>, floor: usize, px: i32, py: i32) -> bool {
        let cx = px.div_euclid(CELL_SIZE as i32);
        let cy = py.div_euclid(CELL_SIZE as i32);
        if !(0..1024).contains(&cx) || !(0..1024).contains(&cy) {
            return true;
        }
        let overlay = bld.and_then(|id| assets.buildings.huts.get(id)).and_then(|o| o.as_ref()).map(|b| b.overlay(floor));
        let flags = self.maps[layer as usize].cell_type_at(cx, cy, overlay.as_ref()).unwrap_or(terrain::SOLID);
        (flags & terrain::SOLID) != 0
    }

    fn tick_combat(&mut self, assets: &Assets) {
        if self.player_attack_cooldown > 0 {
            self.player_attack_cooldown -= 1;
        }
        if self.player_attack_anim > 0 {
            self.player_attack_anim -= 1;
        }
        // Oozee 3-round burst continuation (every 2 ticks)
        if self.player_burst_left > 0 && self.world_tick % 2 == 0 && self.hp > 0 {
            let tmpl_idx = self.player_burst_tmpl;
            if self.weapon_templates.get_mut(tmpl_idx).is_some_and(WeaponTemplate::consume_ammo) {
                let px = self.player.cell_x * CELL_SIZE as i32 + 4;
                let py = self.player.cell_y * CELL_SIZE as i32 + 4;
                self.spawn_weapon_projectile(true, tmpl_idx, self.facing, px, py, self.player.layer, self.player.building_id, self.player.floor);
                self.player_burst_left -= 1;
            } else {
                self.player_burst_left = 0;
            }
        }

        // Advance explosions
        for exp in &mut self.explosions {
            exp.tick_div += 1;
            if exp.tick_div >= 2 {
                exp.tick_div = 0;
                exp.frame += 1;
            }
        }
        self.explosions.retain(|e| e.frame < e.max_frames);

        // Step death / corpse animations (GAME.EXE active_state == 3, 0x07392..0x07557)
        for n in &mut self.npcs {
            if let Some(mut anim) = n.corpse_anim {
                n.corpse_anim = if anim.step(&assets.combat) { Some(anim) } else { None };
            }
        }
        for m in &mut self.monsters {
            if let Some(mut anim) = m.corpse_anim {
                m.corpse_anim = if anim.step(&assets.combat) { Some(anim) } else { None };
            }
        }
        if let Some(mut anim) = self.player_corpse {
            if anim.step(&assets.combat) {
                self.player_corpse = Some(anim);
            } else {
                self.player_corpse = None;
                self.panel = ActivePanel::PlayerDead { selected: 0 };
                self.panel_page = 0;
            }
        }

        // Advance projectiles
        let mut active = std::mem::take(&mut self.projectiles);
        let mut next_projs = Vec::with_capacity(active.len());
        let p_px = self.player.cell_x * CELL_SIZE as i32 + 4;
        let p_py = self.player.cell_y * CELL_SIZE as i32 + 4;

        for mut proj in active.drain(..) {
            let (dx, dy) = step_delta(proj.dir);
            let mut hit_done = false;
            let total_step = proj.speed_px.min(proj.remaining_px.max(0));
            let substeps = ((total_step + 3) / 4).max(1);
            let step_each = total_step as f32 / substeps as f32;
            let mut fx = proj.px as f32;
            let mut fy = proj.py as f32;

            for _ in 0..substeps {
                fx += dx as f32 * step_each;
                fy += dy as f32 * step_each;
                proj.px = fx.round() as i32;
                proj.py = fy.round() as i32;

                // 1. Wall collision
                if self.projectile_hits_wall(assets, proj.layer, proj.building_id, proj.floor, proj.px, proj.py) {
                    let (shape, frames) = if proj.explosive { (VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES) } else { (VEXP_DEFLECT_SHAPE, VEXP_DEFLECT_FRAMES) };
                    self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, shape, frames);
                    self.queue_sfx(if proj.explosive { SFX_EXPLOSION } else { SFX_WALL_HIT });
                    if proj.splash_radius > 0 {
                        self.apply_splash_damage(assets, proj.px, proj.py, proj.layer, proj.building_id, proj.floor, proj.raw_damage, proj.splash_radius, proj.from_player, None, None, false);
                    }
                    hit_done = true;
                    break;
                }

                // 2. Entity collision (GAME.EXE 0x0d8ce: grenades, template 8, fly over entities and detonate on wall/end-of-range)
                if proj.tmpl_idx == 8 {
                    continue;
                }
                if proj.from_player {
                    // Check wilderness monsters
                    if proj.building_id.is_none() {
                        let mut hit_m = None;
                        for (mi, m) in self.monsters.iter().enumerate() {
                            if !m.alive || m.layer != proj.layer || proj.ignore_monster == Some(mi) {
                                continue;
                            }
                            let mx = m.cell_x * CELL_SIZE as i32 + 4;
                            let my = m.cell_y * CELL_SIZE as i32 + 4;
                            if (proj.px - mx).abs() <= 11 && (proj.py - my).abs() <= 12 {
                                hit_m = Some(mi);
                                break;
                            }
                        }
                        if let Some(mi) = hit_m {
                            let mtype = self.monsters[mi].monster_type;
                            let def = assets.combat.stats(mtype as usize, self.wimp_mode).defense as i32;
                            let hp_before = self.monsters[mi].hp;
                            self.monsters[mi].hostile = true;
                            let mut pierced_leftover = None;
                            match compute_damage(proj.raw_damage, def) {
                                None => {
                                    let (shape, frames) = if proj.explosive { (VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES) } else { (VEXP_DEFLECT_SHAPE, VEXP_DEFLECT_FRAMES) };
                                    self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, shape, frames);
                                    self.queue_sfx(if proj.explosive { SFX_EXPLOSION } else { SFX_DEFLECT });
                                }
                                Some(dmg) => {
                                    self.monsters[mi].hp -= dmg;
                                    let (shape, frames) = if proj.explosive { (VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES) } else { (VEXP_HIT_SHAPE, VEXP_HIT_FRAMES) };
                                    self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, shape, frames);
                                    self.queue_sfx(if proj.explosive { SFX_EXPLOSION } else { SFX_HIT });
                                    if self.monsters[mi].hp <= 0 {
                                        self.kill_monster(mi, assets);
                                        if !proj.explosive {
                                            pierced_leftover = compute_overkill_pierce(proj.raw_damage, def, hp_before, proj.tmpl_idx, false);
                                        }
                                    }
                                }
                            }
                            if proj.splash_radius > 0 {
                                self.apply_splash_damage(
                                    assets,
                                    proj.px,
                                    proj.py,
                                    proj.layer,
                                    proj.building_id,
                                    proj.floor,
                                    proj.raw_damage,
                                    proj.splash_radius,
                                    proj.from_player,
                                    Some(mi),
                                    None,
                                    false,
                                );
                            }
                            if let Some(leftover) = pierced_leftover {
                                proj.raw_damage = leftover;
                                proj.ignore_monster = Some(mi);
                            } else {
                                hit_done = true;
                                break;
                            }
                        }
                    }

                    // Check NPCs
                    let mut hit_n = None;
                    for (ni, n) in self.npcs.iter().enumerate() {
                        if !n.alive || n.layer != proj.layer || n.building_id != proj.building_id || n.floor != proj.floor || proj.ignore_npc == Some(ni) {
                            continue;
                        }
                        let nx = n.cell_x * CELL_SIZE as i32 + 4;
                        let ny = n.cell_y * CELL_SIZE as i32 + 4;
                        if (proj.px - nx).abs() <= 11 && (proj.py - ny).abs() <= 12 {
                            hit_n = Some(ni);
                            break;
                        }
                    }
                    if let Some(ni) = hit_n {
                        let mt = self.npcs[ni].monster_type;
                        let def = mt.map_or(0, |m| assets.combat.stats(m as usize, self.wimp_mode).defense as i32);
                        let hp_before = self.npcs[ni].hp;
                        self.npcs[ni].hostile = true;
                        self.npcs[ni].pose_shape = 0;
                        let nlayer = self.npcs[ni].layer;
                        self.alert_npc_faction(assets, mt, nlayer);
                        let mut pierced_leftover = None;
                        match compute_damage(proj.raw_damage, def) {
                            None => {
                                let (shape, frames) = if proj.explosive { (VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES) } else { (VEXP_DEFLECT_SHAPE, VEXP_DEFLECT_FRAMES) };
                                self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, shape, frames);
                                self.queue_sfx(if proj.explosive { SFX_EXPLOSION } else { SFX_DEFLECT });
                            }
                            Some(dmg) => {
                                self.npcs[ni].hp -= dmg;
                                let (shape, frames) = if proj.explosive { (VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES) } else { (VEXP_HIT_SHAPE, VEXP_HIT_FRAMES) };
                                self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, shape, frames);
                                self.queue_sfx(if proj.explosive { SFX_EXPLOSION } else { SFX_HIT });
                                if self.npcs[ni].hp <= 0 {
                                    self.kill_npc(ni, assets);
                                    if !proj.explosive {
                                        pierced_leftover = compute_overkill_pierce(proj.raw_damage, def, hp_before, proj.tmpl_idx, false);
                                    }
                                }
                            }
                        }
                        if proj.splash_radius > 0 {
                            self.apply_splash_damage(assets, proj.px, proj.py, proj.layer, proj.building_id, proj.floor, proj.raw_damage, proj.splash_radius, proj.from_player, None, Some(ni), false);
                        }
                        if let Some(leftover) = pierced_leftover {
                            proj.raw_damage = leftover;
                            proj.ignore_npc = Some(ni);
                        } else {
                            hit_done = true;
                            break;
                        }
                    }
                } else if self.hp > 0 && proj.layer == self.player.layer && proj.building_id == self.player.building_id && proj.floor == self.player.floor {
                    // Enemy projectile vs player
                    if (proj.px - p_px).abs() <= 10 && (proj.py - p_py).abs() <= 11 {
                        let def = assets.combat.player_stats(self.char_idx, self.wimp_mode).defense as i32;
                        match compute_damage(proj.raw_damage, def) {
                            None => {
                                let (shape, frames) = if proj.explosive { (VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES) } else { (VEXP_DEFLECT_SHAPE, VEXP_DEFLECT_FRAMES) };
                                self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, shape, frames);
                                self.queue_sfx(if proj.explosive { SFX_EXPLOSION } else { SFX_DEFLECT });
                            }
                            Some(dmg) => {
                                self.hp = (self.hp - dmg).max(0);
                                let (shape, frames) = if proj.explosive { (VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES) } else { (VEXP_HIT_SHAPE, VEXP_HIT_FRAMES) };
                                self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, shape, frames);
                                self.queue_sfx(if proj.explosive { SFX_EXPLOSION } else { SFX_HIT });
                                if self.hp <= 0 {
                                    self.trigger_player_death(assets, false);
                                    return;
                                }
                            }
                        }
                        if proj.splash_radius > 0 {
                            self.apply_splash_damage(assets, proj.px, proj.py, proj.layer, proj.building_id, proj.floor, proj.raw_damage, proj.splash_radius, proj.from_player, None, None, true);
                        }
                        hit_done = true;
                        break;
                    }
                }
            }

            proj.remaining_px -= total_step;
            if !hit_done && proj.remaining_px > 0 {
                next_projs.push(proj);
            } else if !hit_done && proj.remaining_px <= 0 && proj.tmpl_idx == 8 {
                // Grenade (template 8) detonates at end of range (GAME.EXE 0x0e4a2..0x0e4b5)
                self.spawn_explosion(proj.px, proj.py, proj.layer, proj.building_id, proj.floor, VEXP_EXPLOSION_SHAPE, VEXP_EXPLOSION_FRAMES);
                self.queue_sfx(SFX_EXPLOSION);
                if proj.splash_radius > 0 {
                    self.apply_splash_damage(assets, proj.px, proj.py, proj.layer, proj.building_id, proj.floor, proj.raw_damage, proj.splash_radius, proj.from_player, None, None, false);
                }
            }
        }
        self.projectiles = next_projs;
    }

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

    fn set_toast(&mut self, msg: impl Into<String>, secs: u64) {
        self.toast_msg = msg.into();
        self.toast_until = Instant::now() + Duration::from_secs(secs);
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
                let name = self.item_display_name(t as u8, false, assets);
                (t as u8, def.carried_qty, name)
            })
            .collect()
    }

    fn nearest_npc(&self, max_dist: i32) -> Option<usize> {
        self.npcs
            .iter()
            .filter(|n| n.alive && n.layer == self.player.layer && n.building_id == self.player.building_id && n.floor == self.player.floor)
            .map(|n| {
                let d = (n.cell_x - self.player.cell_x).abs() + (n.cell_y - self.player.cell_y).abs();
                (d, n.npc_id)
            })
            .filter(|&(d, _)| d <= max_dist)
            .min_by_key(|&(d, _)| d)
            .map(|(_, id)| id)
    }

    fn talk_main_choices(&self, assets: &Assets) -> Vec<String> {
        let talk_about = assets.dialogue.talk_menu.get(1).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "Talk About...".into());
        let chitchat = assets.dialogue.talk_menu.get(6).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "Start chitchat".into());
        let say_bye = assets.dialogue.talk_menu.get(8).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "Say bye".into());
        vec![talk_about, chitchat, say_bye]
    }

    fn talk_topic_choices(&self, assets: &Assets) -> Vec<(String, Option<usize>)> {
        let latest = assets
            .dialogue
            .noun(3, false)
            .map(|s| {
                let mut ch = s.chars();
                match ch.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), ch.as_str()),
                    None => "Latest news".into(),
                }
            })
            .unwrap_or_else(|| "Latest news".into());
        let mut out = vec![(latest, None)];
        for &tid in &self.known_topics {
            if let Some(label) = assets.dialogue.noun(tid, false) {
                if !label.is_empty() {
                    out.push((label, Some(tid)));
                }
            }
        }
        out
    }

    fn open_talk(&mut self, assets: &Assets) {
        let Some(npc_id) = self.nearest_npc(6) else {
            let msg = assets.messages.format(2, None).unwrap_or_else(|| "No one is close enough to hear you.".into());
            self.panel = ActivePanel::Message(msg);
            return;
        };
        let npc_name = assets.dialogue.npc_name(npc_id as u8).unwrap_or_else(|| "them".into());
        self.panel = ActivePanel::Talk(TalkState { npc_id, npc_name, stage: TalkStage::MainMenu, selected: 0, message: String::new(), question: None, page: 0 });
    }

    fn activate_talk_choice(&mut self, assets: &Assets) {
        let ActivePanel::Talk(ts) = self.panel.clone() else { return };
        let player_name = CHAR_NAMES[self.char_idx];
        match ts.stage {
            TalkStage::MainMenu => match ts.selected {
                0 => {
                    self.panel = ActivePanel::Talk(TalkState { stage: TalkStage::TopicMenu, selected: 0, ..ts });
                }
                1 => {
                    let msg = assets.dialogue.npcs.get(ts.npc_id).and_then(|n| n.chitchat_msg).and_then(|id| assets.messages.format(id as usize, Some(player_name))).unwrap_or_default();
                    if msg.is_empty() {
                        self.panel = ActivePanel::None;
                    } else {
                        self.panel = ActivePanel::Talk(TalkState { stage: TalkStage::Message, message: msg, question: None, page: 0, ..ts });
                    }
                }
                _ => {
                    self.panel = ActivePanel::None;
                }
            },
            TalkStage::TopicMenu => {
                let topics = self.talk_topic_choices(assets);
                let Some((_, topic_opt)) = topics.get(ts.selected) else { return };
                let reply = match topic_opt {
                    None => {
                        let chosen = assets.dialogue.npcs.get(ts.npc_id).map(|n| n.mission_by_char[self.char_idx.min(2)]);
                        if let Some((_, unlock, event)) = chosen {
                            if let Some(ev) = event {
                                self.story.apply_event(ev);
                                if ev == intro::ENDING_EVENT {
                                    self.ending_pending = true;
                                }
                            }
                            if let Some(u) = unlock {
                                self.unlock_topic(u as usize);
                            }
                        }
                        chosen.and_then(|(msg, _, _)| msg).and_then(|id| assets.messages.format(id as usize, Some(player_name))).unwrap_or_default()
                    }
                    Some(tid) => {
                        let rule = assets.dialogue.npcs.get(ts.npc_id).and_then(|n| n.topics.iter().find(|r| r.topic_idx as usize == *tid)).cloned();
                        if let Some(r) = rule {
                            if let Some(ev) = r.event_id {
                                self.story.apply_event(ev);
                                if ev == intro::ENDING_EVENT {
                                    self.ending_pending = true;
                                }
                            }
                            if r.forget_topic {
                                self.known_topics.retain(|&t| t != *tid);
                            }
                            if let Some(u) = r.unlock_topic {
                                self.unlock_topic(u as usize);
                            }
                            assets.messages.format(r.msg_id as usize, Some(player_name)).unwrap_or_default()
                        } else {
                            assets.dialogue.npcs.get(ts.npc_id).and_then(|n| n.chitchat_msg).and_then(|id| assets.messages.format(id as usize, Some(player_name))).unwrap_or_default()
                        }
                    }
                };
                let question = match topic_opt {
                    None => assets.messages.format(41, None),
                    Some(tid) => {
                        let noun = assets.dialogue.noun(*tid, false).unwrap_or_default();
                        let qid = if self.next_rand() & 1 == 0 { 42 } else { 43 };
                        assets.messages.format_subs(qid, None, Some(&noun), None)
                    }
                }
                .map(|q| format!("\"{}\"", q.trim_matches('"')));
                let stage = if question.is_some() { TalkStage::Question } else { TalkStage::Message };
                self.panel = ActivePanel::Talk(TalkState { stage, message: reply, question, page: 0, ..ts });
            }
            TalkStage::Question => {
                self.panel = ActivePanel::Talk(TalkState { stage: TalkStage::Message, page: 0, ..ts });
            }
            TalkStage::Message => {
                let pages = ui::page_count(&ts.message);
                if ts.page + 1 < pages {
                    self.panel = ActivePanel::Talk(TalkState { page: ts.page + 1, ..ts });
                } else {
                    self.panel = ActivePanel::Talk(TalkState { stage: TalkStage::MainMenu, selected: 0, message: String::new(), question: None, page: 0, ..ts });
                }
            }
        }
    }

    fn inventory_lines(&self, assets: &Assets) -> Vec<String> {
        let mut weapons: Vec<(u8, String)> = Vec::new();
        let mut gear: Vec<String> = Vec::new();
        for (t, def) in self.item_types.iter().enumerate() {
            if def.carried_qty == 0 {
                continue;
            }
            let plural = def.carried_qty > 1;
            let name = self.item_display_name(t as u8, plural, assets);
            if def.category == 0 || def.category == 5 {
                if def.max_qty > 1 {
                    let pad = 21usize.saturating_sub(name.len() + 3);
                    weapons.push((def.category, format!("{name}...{:>pad$} Shells", def.carried_qty)));
                } else {
                    weapons.push((def.category, name));
                }
            } else if def.category == 3 {
                gear.push(format!("{} portions of {name}", def.carried_qty));
            } else if def.carried_qty > 1 {
                gear.push(format!("{} {name}", def.carried_qty));
            } else {
                gear.push(name);
            }
        }
        if weapons.is_empty() && gear.is_empty() {
            let empty = assets.messages.format(9, None).unwrap_or_else(|| "You're not carrying anything.".into());
            return vec![empty];
        }
        let mut lines = Vec::new();
        if !weapons.is_empty() {
            lines.push("Here is your arsenal...".into());
            // Original inventory lists category-5 weapons (eye beam) before category-0 weapons (nades).
            weapons.sort_by_key(|(cat, _)| std::cmp::Reverse(*cat));
            lines.extend(weapons.into_iter().map(|(_, line)| line));
        }
        if !gear.is_empty() {
            lines.push("You are also carrying...".into());
            lines.extend(gear);
        }
        lines
    }

    fn open_inventory(&mut self) {
        self.panel = ActivePanel::Inventory;
    }

    fn open_examine(&mut self, assets: &Assets) {
        if self.carried_items(assets).is_empty() {
            let msg = assets.messages.format(9, None).unwrap_or_else(|| "You're not carrying anything.".into());
            self.panel = ActivePanel::Message(msg);
        } else {
            self.panel = ActivePanel::Examine { selected: 0 };
        }
    }

    fn examine_carried_item(&mut self, list_idx: usize, assets: &Assets) {
        let carried = self.carried_items(assets);
        let Some(&(item_type, _, _)) = carried.get(list_idx) else { return };
        let desc = self.item_types.get(item_type as usize).and_then(|d| assets.messages.format(d.examine_msg_id as usize, None)).unwrap_or_default();
        self.panel = if desc.is_empty() { ActivePanel::None } else { ActivePanel::Message(desc) };
    }

    fn open_use(&mut self, assets: &Assets) {
        if self.carried_items(assets).is_empty() {
            let msg = assets.messages.format(9, None).unwrap_or_else(|| "You're not carrying anything.".into());
            self.panel = ActivePanel::Message(msg);
        } else {
            self.panel = ActivePanel::Use { selected: 0 };
        }
    }

    /// Uses the bote (`GAME.EXE` `0x02f18..0x02fd2`). Boarding needs water within 2 cells
    /// outdoors; leaving needs plain land within 2 cells. The player is not moved and the
    /// bote stays in the inventory.
    fn use_bote_item(&mut self, item_type: u8, assets: &Assets) {
        let text = match use_bote(&self.player, &self.maps, &assets.buildings, self.on_boat) {
            BoteUse::Boarded => {
                self.on_boat = true;
                let id = self.item_types.get(item_type as usize).map_or(0, |d| d.use_msg_id as usize);
                assets.messages.format(id, None).unwrap_or_default()
            }
            BoteUse::Left => {
                self.on_boat = false;
                let id = self.item_types.get(item_type as usize).map_or(0, |d| u16::from_le_bytes(d.unknown_tail) as usize);
                assets.messages.format(id, None).unwrap_or_default()
            }
            BoteUse::NoWaterNear => assets.bote_no_water.clone(),
            BoteUse::NoLandNear => assets.bote_no_land.clone(),
        };
        self.panel = ActivePanel::Message(text);
    }

    fn use_carried_item(&mut self, list_idx: usize, assets: &Assets) {
        let carried = self.carried_items(assets);
        let Some(&(item_type, _, _)) = carried.get(list_idx) else { return };
        let Some(def) = self.item_types.get(item_type as usize).cloned() else { return };
        let msg = assets.messages.format(def.use_msg_id as usize, None).unwrap_or_default();

        match def.category {
            3 => {
                // Food: GAME.EXE 0x2ca0 heals 8 HP capped at max_hp and decrements qty
                self.hp = (self.hp + 8).min(self.max_hp);
                if let Some(d) = self.item_types.get_mut(item_type as usize) {
                    d.carried_qty = d.carried_qty.saturating_sub(1);
                }
                self.panel = if msg.is_empty() { ActivePanel::None } else { ActivePanel::Message(msg) };
            }
            0 | 5 => {
                // Weapon: ready it for Spacebar attacks and auto-load from reserve if empty.
                self.equipped_weapon = Some(item_type);
                if let Some(tmpl) = self.weapon_templates.get_mut(def.template_idx as usize) {
                    if tmpl.uses_ammo && tmpl.loaded_ammo == 0 && tmpl.reserve_ammo > 0 {
                        let take = tmpl.clip_size.max(1).min(tmpl.reserve_ammo);
                        tmpl.loaded_ammo = take;
                        tmpl.reserve_ammo -= take;
                    }
                }
                self.panel = if msg.is_empty() { ActivePanel::None } else { ActivePanel::Message(msg) };
            }
            1 => {
                // Ammo: reload matching weapon template from reserve if possible.
                if let Some(tmpl) = self.weapon_templates.get_mut(def.template_idx as usize) {
                    if tmpl.reserve_ammo > 0 && tmpl.loaded_ammo < tmpl.clip_size {
                        let need = tmpl.clip_size - tmpl.loaded_ammo;
                        let take = need.min(tmpl.reserve_ammo);
                        tmpl.loaded_ammo += take;
                        tmpl.reserve_ammo -= take;
                    }
                }
                self.panel = if msg.is_empty() { ActivePanel::None } else { ActivePanel::Message(msg) };
            }
            _ => {
                // Bote (noun 0x31): board near water, leave near land (GAME.EXE 0x02f18).
                if def.noun_idx == bb_assets::world::BOTE_NOUN {
                    self.use_bote_item(item_type, assets);
                    return;
                }
                // Rope (noun 0x3a) used inside zone 5 activates that underground portal.
                if def.noun_idx == 0x3a {
                    let p = self.player;
                    if p.layer == 1 && p.building_id == Some(46) && p.floor == 0 && (59..66).contains(&p.cell_x) && (35..41).contains(&p.cell_y) {
                        self.story.zone_active[5] = -1;
                    }
                }
                let text = if msg.is_empty() { "Not yet implemented.".into() } else { msg };
                self.panel = ActivePanel::Message(text);
            }
        }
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
            self.queue_sfx(SFX_PICKUP);
            let rng = self.next_rand();
            if let Some(def) = self.item_types.get_mut(itype as usize) {
                def.carried_qty = def.carried_qty.saturating_add(1).min(def.max_qty.max(1));
                if def.noun_idx == 0x33 {
                    self.story.has_key = true;
                }
                let cat = def.category;
                let tmpl_idx = def.template_idx as usize;
                if let Some(tmpl) = self.weapon_templates.get_mut(tmpl_idx) {
                    tmpl.apply_pickup(cat, tmpl_idx, rng);
                }
            }
            let name = self.item_display_name(itype, false, assets);
            self.panel = ActivePanel::Message(format!("Picked up {name}."));
        }
    }

    fn options_labels(&self, assets: &Assets) -> Vec<String> {
        let msg_id = if self.wimp_mode { 24 } else { 23 };
        if let Some(raw) = assets.messages.get(msg_id) {
            let mut lines: Vec<String> = raw.split('\n').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if let Some(first) = lines.first_mut() {
                let mut ch = first.chars();
                if let Some(c) = ch.next() {
                    *first = format!("{}{}", c.to_ascii_uppercase(), ch.as_str());
                }
            }
            if self.joystick_enabled {
                if let Some(joy_line) = lines.get_mut(4) {
                    *joy_line = "joystick: on".into();
                }
            }
            if !lines.is_empty() {
                return lines;
            }
        }
        vec![
            "Pause game".into(),
            "save game".into(),
            "load game".into(),
            if self.wimp_mode { "Warrior Mode".into() } else { "Wimp Mode".into() },
            if self.joystick_enabled { "joystick: on".into() } else { "use joystick".into() },
            "Quit".into(),
        ]
    }

    fn open_options(&mut self) {
        self.panel = ActivePanel::Options { selected: 0 };
    }

    fn slot_picker_labels(&self, assets: &Assets, game_dir: &GameDir) -> Vec<String> {
        let empty = if assets.combat.empty_slot_label.is_empty() { "..." } else { assets.combat.empty_slot_label.as_str() };
        (0..NUM_SAVE_SLOTS)
            .map(|slot| {
                let label = match self.save_store.slot_summary(game_dir, slot) {
                    Some(info) => {
                        let name = info.save_name.trim();
                        if name.is_empty() {
                            format!("Slot {}", slot + 1)
                        } else {
                            name.to_string()
                        }
                    }
                    None => empty.to_string(),
                };
                format!("{}. {label}", slot + 1)
            })
            .collect()
    }

    fn open_save_slots(&mut self) {
        let selected = self.last_save_slot.unwrap_or(0).min(NUM_SAVE_SLOTS - 1) as usize;
        self.panel = ActivePanel::SaveSlotSelect { selected };
    }

    fn open_load_slots(&mut self, from_title: bool, game_dir: &GameDir) {
        if !self.save_store.any_save_exists(game_dir) {
            self.panel = ActivePanel::Message("No saved games found.".into());
            self.panel_page = 0;
            return;
        }
        let default_sel = self
            .last_save_slot
            .filter(|&s| self.save_store.slot_summary(game_dir, s).is_some())
            .or_else(|| (0..NUM_SAVE_SLOTS).find(|&s| self.save_store.slot_summary(game_dir, s).is_some()))
            .unwrap_or(0) as usize;
        self.panel = ActivePanel::LoadSlotSelect { selected: default_sel, from_title };
    }

    fn begin_save_name_input(&mut self, slot: u8, game_dir: &GameDir) {
        let initial = self.save_store.slot_summary(game_dir, slot).map(|s| s.save_name).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| CHAR_NAMES[self.char_idx % CHAR_NAMES.len()].to_string());
        let name: String = initial.chars().take(MAX_SAVE_NAME_LEN).collect();
        self.panel = ActivePanel::SaveNameInput { slot, name };
    }

    fn to_gam_bytes(&self, save_name: &str) -> Vec<u8> {
        let base = if self.base_gam_raw.len() == GAM_FILE_SIZE { self.base_gam_raw.clone() } else { vec![0u8; GAM_FILE_SIZE] };
        let mut gs = GameState::parse(&base).unwrap_or_else(|_| GameState::parse(&vec![0u8; GAM_FILE_SIZE]).unwrap());
        gs.save_name = save_name.chars().take(MAX_SAVE_NAME_LEN).collect();
        gs.char_idx = self.char_idx.min(2);
        gs.map_layer = self.player.layer.min(2);
        gs.on_boat = self.on_boat;
        gs.day_phase = self.day_phase;
        gs.phase_ticks_left = self.phase_ticks_left;
        gs.phase_clock_raw = self.phase_clock_raw;
        gs.wimp_mode = self.wimp_mode;
        gs.known_topics = self.known_topics.iter().map(|&t| t as u16).collect();
        gs.item_types = self.item_types.clone();
        gs.world_items = self.world_items.clone();
        let mut templates = if self.raw_item_templates.len() == gs.item_templates.len() { self.raw_item_templates.clone() } else { gs.item_templates.clone() };
        for (i, tmpl) in self.weapon_templates.iter().enumerate() {
            if let Some(raw_t) = templates.get_mut(i) {
                tmpl.write_into_raw(raw_t);
            }
        }
        gs.item_templates = templates;
        gs.npcs = self.npc_records.clone();

        // Slot 0: player
        {
            let p = &mut gs.active_entities[0];
            p.active_state = 1;
            p.cell_x = self.player.cell_x as i16;
            p.cell_y = self.player.cell_y as i16;
            p.building_id = self.player.building_id;
            p.floor = self.player.floor as u8;
            p.monster_type = (29 + self.char_idx.min(2)) as i8;
            p.sprite_mode = 3;
            p.facing = self.facing;
            p.hp = self.hp as i16;
            p.layer = self.player.layer.min(2);
            p.raw[0x59] = self.active_weapon_item_type();
        }
        // Slots 1..16: clear and record active live NPCs on current layer
        for slot in gs.active_entities.iter_mut().skip(1) {
            slot.active_state = 0;
            slot.raw.fill(0);
        }
        let mut next_slot = 1usize;
        for npc in &self.npcs {
            if next_slot >= gs.active_entities.len() {
                break;
            }
            if !npc.alive || npc.layer != self.player.layer {
                continue;
            }
            let s = &mut gs.active_entities[next_slot];
            s.active_state = 1;
            s.cell_x = npc.cell_x as i16;
            s.cell_y = npc.cell_y as i16;
            s.building_id = npc.building_id;
            s.floor = npc.floor as u8;
            s.monster_type = npc.monster_type.map_or(-1, |m| m as i8);
            s.sprite_mode = if npc.monster_type.is_some() { 4 } else { 1 };
            s.npc_id = npc.npc_idx as u8;
            s.attitude = if npc.hostile { 2 } else { 0 };
            s.facing = npc.facing;
            s.hp = npc.hp as i16;
            s.layer = npc.layer;
            next_slot += 1;
        }

        let mut bytes = gs.to_bytes();
        self.story.write_to_gam(&mut bytes);
        self.machinery.write_to_gam(&mut bytes);
        bytes
    }

    fn save_to_slot(&mut self, slot: u8, save_name: &str) {
        let name = if save_name.trim().is_empty() { CHAR_NAMES[self.char_idx % CHAR_NAMES.len()] } else { save_name.trim() };
        let bytes = self.to_gam_bytes(name);
        match self.save_store.write_slot(slot, &bytes) {
            Ok(_) => {
                self.base_gam_raw = bytes;
                self.last_save_slot = Some(slot);
                self.panel = ActivePanel::Message(format!("Saved slot {}: {name}.", slot + 1));
                self.panel_page = 0;
            }
            Err(e) => {
                self.panel = ActivePanel::Message(format!("Save failed: {e}"));
                self.panel_page = 0;
            }
        }
    }

    fn apply_gam_active_entities(&mut self, gam: &GameState) {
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
                if slot.hp > 0 {
                    npc.hp = slot.hp as i32;
                }
                if slot.attitude == 2 {
                    npc.hostile = true;
                }
            }
        }
    }

    fn load_from_gam_bytes(&mut self, bytes: &[u8], assets: &Assets) -> Result<(), String> {
        let gs = GameState::parse(bytes).map_err(|e| e.to_string())?;
        self.base_gam_raw = bytes.to_vec();
        self.char_idx = gs.char_idx.min(2);
        self.char_select_cursor = self.char_idx;
        self.max_hp = assets.dialogue.max_hp_for_char(self.char_idx);
        self.hp = (gs.player().hp as i32).clamp(0, self.max_hp);
        self.wimp_mode = gs.wimp_mode;
        self.day_phase = gs.day_phase;
        self.phase_ticks_left = gs.phase_ticks_left;
        self.phase_clock_raw = gs.phase_clock_raw;
        self.on_boat = gs.on_boat;
        let p = gs.player();
        self.player = PlayerPos { layer: gs.map_layer.min(2), cell_x: p.cell_x as i32, cell_y: p.cell_y as i32, building_id: p.building_id, floor: p.floor as usize };
        self.facing = p.facing;
        self.item_types = gs.item_types.clone();
        self.world_items = gs.world_items.clone();
        self.raw_item_templates = gs.item_templates.clone();
        self.weapon_templates = gs.item_templates.iter().map(WeaponTemplate::from_raw).collect();
        self.npc_records = gs.npcs.clone();
        self.known_topics = gs.known_topics.iter().map(|&t| t as usize).collect();

        let saved_wpn = p.raw[0x59];
        let innate = default_weapon_for_char(self.char_idx);
        self.equipped_weapon = if saved_wpn != innate && self.item_types.get(saved_wpn as usize).is_some_and(|d| d.carried_qty > 0) { Some(saved_wpn) } else { None };

        self.story = StoryState::from_gam(bytes);
        self.machinery.restore_originals(&mut self.maps);
        self.machinery.load_from_gam(bytes);
        for _ in 0..8 {
            self.machinery.tick(&mut self.maps);
            self.water.tick(&mut self.maps);
        }

        self.projectiles.clear();
        self.explosions.clear();
        self.player_attack_cooldown = 0;
        self.player_burst_left = 0;
        self.player_attack_anim = 0;
        self.panel = ActivePanel::None;
        self.panel_page = 0;
        self.rebuild_npcs(assets);
        self.apply_gam_active_entities(&gs);
        self.rebuild_monsters(assets);
        self.sync_cam_to_player();
        if self.hp <= 0 {
            self.trigger_player_death(assets, false);
        }
        Ok(())
    }

    fn load_from_slot(&mut self, slot: u8, from_title: bool, assets: &Assets, game_dir: &GameDir) {
        match self.save_store.read_slot(game_dir, slot) {
            Ok((bytes, _)) => match self.load_from_gam_bytes(&bytes, assets) {
                Ok(()) => {
                    self.last_save_slot = Some(slot);
                    if from_title {
                        self.mode = Mode::World;
                    }
                }
                Err(e) => {
                    self.panel = ActivePanel::Message(format!("Load failed: {e}"));
                    self.panel_page = 0;
                }
            },
            Err(_) => {
                self.panel = ActivePanel::Message("No saved game in that slot.".into());
                self.panel_page = 0;
            }
        }
    }

    fn activate_option(&mut self, sel: usize, assets: &Assets, game_dir: &GameDir) {
        match sel {
            0 => {
                let msg = assets.messages.format(16, None).unwrap_or_else(|| "Game paused.".into());
                self.panel = ActivePanel::Message(msg);
            }
            1 => self.open_save_slots(),
            2 => self.open_load_slots(false, game_dir),
            3 => {
                self.wimp_mode = !self.wimp_mode;
                self.panel = ActivePanel::None;
            }
            4 => {
                if self.joystick_enabled {
                    self.joystick_enabled = false;
                    if let Some(p) = &self.settings_path {
                        let _ = joystick::save_joystick_enabled(p, false);
                    }
                    self.panel = ActivePanel::None;
                    self.set_toast("JOYSTICK: OFF", 2);
                } else if !self.joystick_connected {
                    // GAME.EXE 0x011a2..0x011b8: MSG.C00 #34 when no joystick is detected
                    let msg = assets.messages.format(joystick::MSG_NO_JOYSTICK, None).unwrap_or_else(|| "No joystick detected.".into());
                    self.panel = ActivePanel::Message(msg);
                    self.panel_page = 0;
                } else {
                    // GAME.EXE 0x011e9..0x0124e: MSG.C00 #35 calibration prompt
                    self.panel = ActivePanel::JoystickCalibrate;
                    self.panel_page = 0;
                }
            }
            _ => {
                self.should_quit = true;
            }
        }
    }

    /// Rebuilds scheduled NPCs for the current `day_phase` from `self.npc_records`.
    fn rebuild_npcs(&mut self, assets: &Assets) {
        self.npcs.clear();
        for (idx, rec) in self.npc_records.iter().enumerate() {
            if !rec.is_present() {
                continue;
            }
            let sched = rec.schedule_for(self.day_phase);
            if sched.cell_x <= 0 && sched.cell_y <= 0 {
                continue;
            }
            let monster_type = (rec.monster_type >= 0 && (rec.monster_type as usize) < assets.vmon.len()).then_some(rec.monster_type as u8);
            let hp = monster_type.map_or(10, |mt| assets.combat.stats(mt as usize, self.wimp_mode).max_hp as i32);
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
                hp,
                monster_type,
                hostile: rec.faction == 2,
                attack_cooldown: 0,
                alive: true,
                corpse_anim: None,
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
                if slot.hp > 0 {
                    npc.hp = slot.hp as i32;
                }
                if slot.attitude == 2 {
                    npc.hostile = true;
                }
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
                    let hp = assets.combat.stats(mtype as usize, self.wimp_mode).max_hp as i32;
                    self.monsters.push(LiveMonster {
                        region_idx: reg_idx,
                        monster_type: mtype,
                        cell_x: cx,
                        cell_y: cy,
                        layer,
                        facing,
                        anim_tick: ((seed >> 20) as usize) % 4,
                        hp,
                        hostile: true,
                        attack_cooldown: 3,
                        alive: true,
                        corpse_anim: None,
                    });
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
            if npc.alive && npc.layer == self.player.layer && npc.building_id == self.player.building_id && npc.floor == self.player.floor {
                cells.push((npc.cell_x, npc.cell_y));
            }
        }
        if self.player.building_id.is_none() {
            for mon in &self.monsters {
                if mon.alive && mon.layer == self.player.layer {
                    cells.push((mon.cell_x, mon.cell_y));
                }
            }
        }
        cells
    }

    fn step_player(&mut self, dir: Direction, assets: &Assets) -> StepOutcome {
        self.facing = dir;
        self.player_moving_ticks = 3;

        let (dx, dy) = step_delta(dir);
        let tx = self.player.cell_x + dx;
        let ty = self.player.cell_y + dy;
        let occupied = self.active_entity_cells();
        if collides_with_entity(tx, ty, &occupied) {
            self.set_debug("BLOCKED (ENTITY)", 2);
            self.queue_sfx(SFX_BUMP);
            return StepOutcome::Blocked { flags: terrain::SOLID, hazard_damage: 0 };
        }

        let prev_layer = self.player.layer;
        let outcome = try_step_boat(&mut self.player, dir, &self.maps, &assets.buildings, Some(&self.story), self.on_boat);
        self.sync_cam_to_player();
        if self.player.layer != prev_layer {
            self.rebuild_monsters(assets);
        }
        match outcome {
            StepOutcome::Moved => {
                self.step_frame = self.step_frame.wrapping_add(1);
                if self.step_frame % 2 == 1 {
                    self.queue_sfx(if self.on_boat {
                        SFX_STEP_WATER
                    } else if self.player.building_id.is_some() {
                        SFX_STEP_INDOOR
                    } else {
                        SFX_STEP_OUTDOOR
                    });
                }
            }
            StepOutcome::EnteredBuilding(id) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                if self.player.layer != 0 {
                    self.queue_sfx(SFX_DOOR_SWITCH);
                }
                self.set_debug(format!("ENTERED BLD #{id}"), 3);
            }
            StepOutcome::ExitedBuilding => {
                self.step_frame = self.step_frame.wrapping_add(1);
                if self.player.layer != 0 {
                    self.queue_sfx(SFX_STAIRS);
                }
                self.set_debug("EXITED BUILDING", 3);
            }
            StepOutcome::ChangedFloor(f) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                if self.player.layer != 0 {
                    self.queue_sfx(SFX_STAIRS);
                }
                self.set_debug(format!("FLOOR {}", f + 1), 3);
            }
            StepOutcome::TransitionedLayer(portal) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.queue_sfx(SFX_TELEPORT);
                self.set_debug(portal.label.to_ascii_uppercase(), 4);
            }
            StepOutcome::Blocked { hazard_damage, .. } => {
                if hazard_damage > 0 {
                    let dmg = if self.wimp_mode { (hazard_damage as i32 / 2).max(1) } else { hazard_damage as i32 };
                    self.hp = (self.hp - dmg).max(0);
                    self.queue_sfx(SFX_HAZARD_HIT);
                    self.set_debug(format!("HAZARD (-{dmg} HP)"), 2);
                    if self.hp <= 0 {
                        self.trigger_player_death(assets, false);
                    }
                } else {
                    self.queue_sfx(SFX_BUMP);
                    self.set_debug("BLOCKED", 2);
                }
            }
            StepOutcome::LockedDoor(_) => {
                self.queue_sfx(SFX_BEEP);
                let msg = assets.messages.format(194, None).unwrap_or_default();
                if !msg.is_empty() {
                    self.panel = ActivePanel::Message(msg);
                }
            }
            StepOutcome::UnlockedWithKey(id) => {
                self.step_frame = self.step_frame.wrapping_add(1);
                self.queue_sfx(SFX_DOOR_SWITCH);
                let msg = assets.messages.format(195, None).unwrap_or_default();
                if !msg.is_empty() {
                    self.panel = ActivePanel::Message(msg);
                }
                let _ = id;
            }
            StepOutcome::OutOfBounds => {
                self.set_debug("MAP EDGE", 2);
            }
        }
        if matches!(outcome, StepOutcome::Moved | StepOutcome::EnteredBuilding(_) | StepOutcome::ExitedBuilding | StepOutcome::ChangedFloor(_) | StepOutcome::UnlockedWithKey(_)) {
            if self.facing == Direction::North {
                if let Some(msg) = self.machinery.try_activate(&self.maps, self.player.layer, self.player.cell_x, self.player.cell_y, self.player.building_id) {
                    self.panel = ActivePanel::Message(msg);
                }
            }
            self.check_zone0();
        }
        if let StepOutcome::TransitionedLayer(portal) = outcome {
            self.on_portal(portal.zone_id);
        }
        outcome
    }

    fn check_zone0(&mut self) {
        if !self.story.zone_is_active(0) {
            return;
        }
        let p = self.player;
        if p.layer == 0 && p.building_id == Some(27) && p.floor == 0 && (933..935).contains(&p.cell_x) && (871..873).contains(&p.cell_y) {
            // Zone 0 handler: enable hut #27 underground portal, disable zone 0, apply door patches.
            self.story.zone_active[4] = -1;
            self.story.zone_active[0] = 0;
            self.machinery.apply_ds(0x3df9, 0);
            self.machinery.apply_ds(0x3dd9, 1);
        }
    }

    fn on_portal(&mut self, zone_id: u8) {
        match zone_id {
            4 | 15 => {
                self.story.zone_active[4] = 0;
                self.story.zone_active[0] = -1;
                if zone_id == 15 {
                    self.machinery.apply_ds(0x3dd9, 0);
                    self.machinery.apply_ds(0x3df9, 1);
                }
            }
            5 => self.story.zone_active[5] = 0,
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

        self.tick_combat(assets);
        if !matches!(self.panel, ActivePanel::None) {
            return;
        }

        let px = self.player.cell_x;
        let py = self.player.cell_y;
        let player_layer = self.player.layer;
        let player_bld = self.player.building_id;
        let player_floor = self.player.floor;

        for n in &mut self.npcs {
            if n.alive && n.attack_cooldown > 0 {
                n.attack_cooldown -= 1;
            }
        }
        for m in &mut self.monsters {
            if m.alive && m.attack_cooldown > 0 {
                m.attack_cooldown -= 1;
            }
        }

        if self.world_tick % 2 == 0 && !self.free_cam {
            for i in 0..self.npcs.len() {
                let (alive, hostile, layer, bld, floor, cx, cy, mtype, cd) = {
                    let n = &self.npcs[i];
                    (n.alive, n.hostile, n.layer, n.building_id, n.floor, n.cell_x, n.cell_y, n.monster_type, n.attack_cooldown)
                };
                if !alive || !hostile || layer != player_layer || bld != player_bld || floor != player_floor {
                    continue;
                }
                let dx = px - cx;
                let dy = py - cy;
                let dist = dx.abs() + dy.abs();
                if dist > 18 {
                    continue;
                }
                self.npcs[i].anim_tick = self.npcs[i].anim_tick.wrapping_add(1);
                let stats = mtype.map_or_else(Default::default, |mt| assets.combat.stats(mt as usize, self.wimp_mode));
                let tmpl_idx = stats.weapon_template as usize;
                let range = self.weapon_templates.get(tmpl_idx).map_or(1, |t| t.range_cells.max(1) as i32);
                let dir = if dx.abs() >= dy.abs() {
                    if dx > 0 {
                        Direction::East
                    } else {
                        Direction::West
                    }
                } else if dy > 0 {
                    Direction::South
                } else {
                    Direction::North
                };
                self.npcs[i].facing = dir;
                let aligned = dx.abs() <= 1 || dy.abs() <= 1;
                if aligned && dist <= range + 1 && cd == 0 {
                    self.spawn_weapon_projectile(false, tmpl_idx, dir, cx * CELL_SIZE as i32 + 4, cy * CELL_SIZE as i32 + 4, layer, bld, floor);
                    self.npcs[i].attack_cooldown = stats.attack_cooldown.saturating_mul(2).max(6);
                } else if dist > 1 {
                    let dirs = if dx.abs() >= dy.abs() {
                        [if dx > 0 { Direction::East } else { Direction::West }, if dy > 0 { Direction::South } else { Direction::North }]
                    } else {
                        [if dy > 0 { Direction::South } else { Direction::North }, if dx > 0 { Direction::East } else { Direction::West }]
                    };
                    for step_dir in dirs {
                        let (sx, sy) = step_delta(step_dir);
                        let nx = cx + sx;
                        let ny = cy + sy;
                        if nx == px && ny == py {
                            continue;
                        }
                        let mut probe = PlayerPos { layer, cell_x: cx, cell_y: cy, building_id: bld, floor };
                        if try_step(&mut probe, step_dir, &self.maps, &assets.buildings) == StepOutcome::Moved && probe.building_id == bld && probe.layer == layer {
                            self.npcs[i].cell_x = probe.cell_x;
                            self.npcs[i].cell_y = probe.cell_y;
                            self.npcs[i].facing = step_dir;
                            break;
                        }
                    }
                }
            }

            if player_bld.is_none() {
                for i in 0..self.monsters.len() {
                    let (alive, hostile, layer, cx, cy, mtype, cd) = {
                        let m = &self.monsters[i];
                        (m.alive, m.hostile, m.layer, m.cell_x, m.cell_y, m.monster_type, m.attack_cooldown)
                    };
                    if !alive || !hostile || layer != player_layer {
                        continue;
                    }
                    let dx = px - cx;
                    let dy = py - cy;
                    let dist = dx.abs() + dy.abs();
                    if dist > 16 {
                        continue;
                    }
                    self.monsters[i].anim_tick = self.monsters[i].anim_tick.wrapping_add(1);
                    let stats = assets.combat.stats(mtype as usize, self.wimp_mode);
                    let tmpl_idx = stats.weapon_template as usize;
                    let range = self.weapon_templates.get(tmpl_idx).map_or(1, |t| t.range_cells.max(1) as i32);
                    let dir = if dx.abs() >= dy.abs() {
                        if dx > 0 {
                            Direction::East
                        } else {
                            Direction::West
                        }
                    } else if dy > 0 {
                        Direction::South
                    } else {
                        Direction::North
                    };
                    self.monsters[i].facing = dir;
                    let aligned = dx.abs() <= 1 || dy.abs() <= 1;
                    if aligned && dist <= range + 1 && cd == 0 {
                        self.spawn_weapon_projectile(false, tmpl_idx, dir, cx * CELL_SIZE as i32 + 4, cy * CELL_SIZE as i32 + 4, layer, None, 0);
                        self.monsters[i].attack_cooldown = stats.attack_cooldown.saturating_mul(2).max(6);
                    } else if dist > 1 {
                        let dirs = if dx.abs() >= dy.abs() {
                            [if dx > 0 { Direction::East } else { Direction::West }, if dy > 0 { Direction::South } else { Direction::North }]
                        } else {
                            [if dy > 0 { Direction::South } else { Direction::North }, if dx > 0 { Direction::East } else { Direction::West }]
                        };
                        for step_dir in dirs {
                            let (sx, sy) = step_delta(step_dir);
                            let nx = cx + sx;
                            let ny = cy + sy;
                            if nx == px && ny == py {
                                continue;
                            }
                            let flags = self.maps[layer as usize].cell_type_at(nx, ny, None).unwrap_or(terrain::SOLID);
                            if !terrain::blocks_foot(flags) && (flags & terrain::BLD_ENTER) == 0 {
                                self.monsters[i].cell_x = nx;
                                self.monsters[i].cell_y = ny;
                                self.monsters[i].facing = step_dir;
                                break;
                            }
                        }
                    }
                }
            }
        }

        if self.world_tick % 5 != 0 {
            return;
        }

        for i in 0..self.npcs.len() {
            let (alive, hostile, layer, bld, floor, cx, cy, home_x, home_y, radius, pose) = {
                let n = &self.npcs[i];
                (n.alive, n.hostile, n.layer, n.building_id, n.floor, n.cell_x, n.cell_y, n.home_x, n.home_y, n.wander_radius, n.pose_shape)
            };
            if !alive || hostile || layer != player_layer || bld != player_bld || floor != player_floor {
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
                    if try_step(&mut probe, dir, &self.maps, &assets.buildings) == StepOutcome::Moved && probe.building_id == bld && probe.layer == layer {
                        self.npcs[i].cell_x = probe.cell_x;
                        self.npcs[i].cell_y = probe.cell_y;
                    }
                }
            }
        }

        if player_bld.is_none() {
            for i in 0..self.monsters.len() {
                let (alive, layer, cx, cy, reg_idx) = {
                    let m = &self.monsters[i];
                    (m.alive, m.layer, m.cell_x, m.cell_y, m.region_idx)
                };
                if !alive || layer != player_layer || (cx - px).abs() > 36 || (cy - py).abs() > 28 {
                    continue;
                }
                if (cx - px).abs() + (cy - py).abs() <= 16 {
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
                        let flags = self.maps[layer as usize].cell_type_at(nx, ny, None).unwrap_or(terrain::SOLID);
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
        let rest: String = chars.collect();
        let count: usize = if rest.is_empty() { 1 } else { rest.parse().map_err(|_| format!("invalid count '{rest}' in --walk"))? };
        match dch.to_ascii_lowercase() {
            'x' => {
                for _ in 0..count {
                    state.player_attack_cooldown = 0;
                    state.player_attack(assets);
                    state.tick_world(assets);
                }
            }
            't' => {
                for _ in 0..count {
                    state.tick_world(assets);
                }
            }
            'q' => {
                if let Some(def) = state.item_types.get_mut(count) {
                    def.carried_qty = def.carried_qty.max(1);
                    let tmpl_idx = def.template_idx as usize;
                    if let Some(wt) = state.weapon_templates.get_mut(tmpl_idx) {
                        wt.loaded_ammo = wt.loaded_ammo.max(5);
                    }
                    state.equipped_weapon = Some(count as u8);
                }
            }
            c => {
                let dir = match c {
                    'n' | 'u' => Direction::North,
                    'e' | 'r' => Direction::East,
                    's' | 'd' => Direction::South,
                    'w' | 'l' => Direction::West,
                    _ => return Err(format!("unknown walk token '{dch}' in --walk (use n/e/s/w/x/t)")),
                };
                for _ in 0..count {
                    state.step_player(dir, assets);
                }
            }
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
            // VOBJ shape index is item type `+1` (GAME.EXE 0x0ccd9), e.g. the bote is shape 6.
            let shape_idx = state.item_types.get(item.item_type as usize).map_or(item.item_type as usize, |d| d.unknown_01 as usize).min(vobj.len().saturating_sub(1));
            let _ = vobj.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
        }
    }

    // Aboard the bote: VOBJ shape `facing + 6` under the player (GAME.EXE 0x0ccf2..0x0cd65).
    if state.on_boat && !state.free_cam {
        if let Some(vobj) = &assets.vobj {
            let shape_idx = (state.facing as usize + 6).min(vobj.len().saturating_sub(1));
            let sx = clip_x + (state.player.cell_x * CELL_SIZE as i32 + 4) - left;
            let sy = clip_y + (state.player.cell_y * CELL_SIZE as i32 + 4) - top;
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
        if (!npc.alive && npc.corpse_anim.is_none()) || npc.layer != state.player.layer || npc.building_id != state.player.building_id || npc.floor != state.player.floor {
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
            if (!mon.alive && mon.corpse_anim.is_none()) || mon.layer != state.player.layer {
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
                    let shape_idx = if let Some(ca) = state.player_corpse {
                        ca.current_frame.min(pc_tbl.len().saturating_sub(1))
                    } else {
                        const WALK_SEQ: [usize; 4] = [0, 1, 2, 1];
                        let frame = if state.player_attack_anim > 0 {
                            0
                        } else if state.player_moving_ticks > 0 {
                            WALK_SEQ[state.step_frame % 4]
                        } else {
                            1
                        };
                        PLAYER_ANIM_SPEC.shape_index(state.facing, frame).min(pc_tbl.len().saturating_sub(1))
                    };
                    let _ = pc_tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                }
            }
            SpriteDraw::Npc { npc, sx, sy } => {
                let Some(gam) = &assets.gam else { continue };
                let rec = &gam.npcs[npc.npc_idx];
                if !npc.alive {
                    if let (Some(ca), Some(m)) = (npc.corpse_anim, npc.monster_type) {
                        if let Some(Some(tbl)) = assets.vmon.get(m as usize) {
                            let shape_idx = ca.current_frame.min(tbl.len().saturating_sub(1));
                            let _ = tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                        }
                    }
                } else if npc.pose_shape != 0 {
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
                    let shape_idx = if !mon.alive {
                        if let Some(ca) = mon.corpse_anim {
                            ca.current_frame.min(tbl.len().saturating_sub(1))
                        } else {
                            continue;
                        }
                    } else {
                        let spec = monster_anim_spec(mon.monster_type);
                        spec.shape_index(mon.facing, mon.anim_tick).min(tbl.len().saturating_sub(1))
                    };
                    let _ = tbl.blit_rgb_clipped(shape_idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
                }
            }
        }
    }

    if let Some(vmis) = &assets.vmis {
        for proj in &state.projectiles {
            if proj.layer != state.player.layer || proj.building_id != state.player.building_id || proj.floor != state.player.floor {
                continue;
            }
            let Some(shape_idx) = proj.vmis_shape else { continue };
            let sx = clip_x + proj.px - left;
            let sy = clip_y + proj.py - top;
            if sx < clip_x - 24 || sx > clip_x + clip_w + 24 || sy < clip_y - 24 || sy > clip_y + clip_h + 24 {
                continue;
            }
            let idx = shape_idx.min(vmis.len().saturating_sub(1));
            let _ = vmis.blit_rgb_clipped(idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
        }
    }

    if let Some(vexp) = &assets.vexp {
        for exp in &state.explosions {
            if exp.layer != state.player.layer || exp.building_id != state.player.building_id || exp.floor != state.player.floor {
                continue;
            }
            let sx = clip_x + exp.px - left;
            let sy = clip_y + exp.py - top;
            if sx < clip_x - 24 || sx > clip_x + clip_w + 24 || sy < clip_y - 24 || sy > clip_y + clip_h + 24 {
                continue;
            }
            let idx = (exp.base_shape + exp.frame as usize).min(vexp.len().saturating_sub(1));
            let _ = vexp.blit_rgb_clipped(idx, &assets.vpal, rgb, SCREEN_W, SCREEN_H, sx, sy, clip_x, clip_y, clip_w, clip_h);
        }
    }
}

/// Status lines for the frameless full-view HUD: character and time of day,
/// plus the readied weapon when one has been readied with Use.
fn full_view_hud_lines(state: &State, assets: &Assets) -> Vec<String> {
    let mut lines = vec![format!("{}  {}", CHAR_NAMES[state.char_idx % CHAR_NAMES.len()], state.day_phase.label())];
    if let Some(weapon) = state.equipped_weapon {
        lines.push(state.item_display_name(weapon, false, assets));
    }
    lines
}

/// Compact HUD overlay for the frameless full-view mode: the original
/// VBOT.C00 bottle in the bottom-right corner and a small status plate.
fn render_full_view_hud(assets: &Assets, state: &State, rgb: &mut [u8]) {
    ui::draw_full_hud_status(rgb, &assets.font, &full_view_hud_lines(state, assets));
    let vday_idx = state.day_phase.vday_file_index(state.player.layer);
    ui::draw_full_hud_bottle(rgb, &assets.tv_title, assets.vday[vday_idx].as_ref(), assets.vbot.as_ref(), &assets.vpal, &assets.dialogue, state.char_idx, state.hp);
}

fn render_active_panel(assets: &Assets, state: &State, game_dir: &GameDir, rgb: &mut [u8]) {
    let Some(vwin) = &assets.vwin else { return };
    let t = state.transparent_ui;
    match &state.panel {
        ActivePanel::None => {}
        ActivePanel::Message(msg) => {
            ui::draw_vwin_message_box(rgb, vwin, &assets.vpal, &assets.font, msg, state.panel_page, t);
        }
        ActivePanel::Inventory => {
            let lines = state.inventory_lines(assets);
            ui::draw_vwin_inventory(rgb, vwin, &assets.vpal, &assets.font, &lines, state.panel_page, t);
        }
        ActivePanel::Talk(ts) => match ts.stage {
            TalkStage::MainMenu => {
                let prompt = assets.messages.format_subs(3, Some(&ts.npc_name), None, None).unwrap_or_else(|| format!("What do you say to {}?", ts.npc_name));
                let choices = state.talk_main_choices(assets);
                ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, &prompt, &choices, ts.selected, t);
            }
            TalkStage::TopicMenu => {
                let prompt = assets.messages.format(4, None).unwrap_or_else(|| "What do you want to talk about?".into());
                let choices: Vec<String> = state.talk_topic_choices(assets).into_iter().map(|(l, _)| l).collect();
                ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, &prompt, &choices, ts.selected, t);
            }
            TalkStage::Question => {
                let q = ts.question.as_deref().unwrap_or("");
                ui::draw_vwin_message_box(rgb, vwin, &assets.vpal, &assets.font, q, 0, t);
            }
            TalkStage::Message => {
                ui::draw_vwin_message_box(rgb, vwin, &assets.vpal, &assets.font, &ts.message, ts.page, t);
            }
        },
        ActivePanel::Examine { selected } => {
            let prompt = assets.messages.format(5, None).unwrap_or_else(|| "What do you want to examine?".into());
            let labels: Vec<String> = state.carried_items(assets).into_iter().map(|(_, _, n)| n).collect();
            ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, &prompt, &labels, *selected, t);
        }
        ActivePanel::Use { selected } => {
            let prompt = assets.messages.format(14, None).unwrap_or_else(|| "What would you like to use?".into());
            let labels: Vec<String> = state.carried_items(assets).into_iter().map(|(_, _, n)| n).collect();
            ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, &prompt, &labels, *selected, t);
        }
        ActivePanel::Options { selected } => {
            let prompt = assets.messages.format(15, None).unwrap_or_else(|| "Which game option?".into());
            let labels = state.options_labels(assets);
            ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, &prompt, &labels, *selected, t);
        }
        ActivePanel::JoystickCalibrate => {
            let msg = assets.messages.format(joystick::MSG_CALIBRATE_JOYSTICK, None).unwrap_or_else(|| "Center joystick and press button. ESC to cancel.".into());
            ui::draw_vwin_message_box(rgb, vwin, &assets.vpal, &assets.font, &msg, 0, t);
        }
        ActivePanel::JoystickIconMenu { selected } => {
            let items: Vec<String> = joystick::ICON_BAR_LABELS.iter().map(|s| (*s).to_string()).collect();
            if state.view == ViewLayout::Classic {
                let ix = (joystick::ICON_BAR_X - 2).max(0) as usize;
                let iy = (joystick::ICON_BAR_Y[(*selected).min(4)] - 8).max(0) as usize;
                let iw = 20usize;
                let ih = 16usize;
                for x in ix..(ix + iw).min(SCREEN_W) {
                    for &y in &[iy, (iy + ih).min(SCREEN_H - 1)] {
                        let o = (y * SCREEN_W + x) * 3;
                        rgb[o] = 255;
                        rgb[o + 1] = 220;
                        rgb[o + 2] = 64;
                    }
                }
                for y in iy..(iy + ih).min(SCREEN_H) {
                    for &x in &[ix, (ix + iw).min(SCREEN_W - 1)] {
                        let o = (y * SCREEN_W + x) * 3;
                        rgb[o] = 255;
                        rgb[o + 1] = 220;
                        rgb[o + 2] = 64;
                    }
                }
            } else {
                ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, "Action:", &items, *selected, t);
            }
        }
        ActivePanel::SaveSlotSelect { selected } | ActivePanel::LoadSlotSelect { selected, .. } => {
            let prompt = assets.messages.format(196, None).unwrap_or_else(|| "Which game number?".into());
            let labels = state.slot_picker_labels(assets, game_dir);
            ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, &prompt, &labels, *selected, t);
        }
        ActivePanel::SaveNameInput { name, .. } => {
            let prompt = if assets.combat.save_name_prompt.is_empty() { "Save Name: " } else { assets.combat.save_name_prompt.as_str() };
            ui::draw_vwin_input_box(rgb, vwin, &assets.vpal, &assets.font, prompt, name, t);
        }
        ActivePanel::PlayerDead { selected } => {
            let prompt = if assets.combat.death_prompt.is_empty() { "You are Dead." } else { assets.combat.death_prompt.as_str() };
            let labels = vec!["Restore".to_string(), "New Character".to_string(), "Quit".to_string()];
            ui::draw_vwin_prompt_and_menu(rgb, vwin, &assets.vpal, &assets.font, prompt, &labels, *selected, t);
        }
    }
}

fn render_frame(assets: &Assets, state: &State, game_dir: &GameDir, rgb: &mut [u8]) {
    rgb.fill(0);
    match state.mode {
        Mode::Title => {
            let elapsed = state.intro_ms_override.unwrap_or_else(|| state.intro_started.elapsed().as_millis() as u32);
            intro::render(
                &intro::IntroAssets {
                    title0: assets.title0.as_ref(),
                    title1: assets.title1.as_ref(),
                    credits: assets.credits.as_ref(),
                    credits1: assets.credits1.as_ref(),
                    titlepal: &assets.tpal,
                    intropal: &assets.intropal,
                },
                elapsed,
                rgb,
            );
            if !matches!(state.panel, ActivePanel::None) {
                render_active_panel(assets, state, game_dir, rgb);
            }
        }
        Mode::StoryIntro => {
            let story_assets =
                intro::StoryAssets { intro: assets.intro.as_ref(), credits1: assets.credits1.as_ref(), intropal: &assets.intropal, font: assets.intro_font.as_ref(), text: &assets.story_text };
            let mut playback = intro::StoryPlayback::new();
            if let Some(ms) = state.intro_ms_override {
                playback.sync(&story_assets, state.story_page, ms, true);
            } else {
                let elapsed = state.story_page_started.elapsed().as_millis() as u32;
                playback.sync_recorded(&story_assets, state.story_page, &state.story_dwells, elapsed);
            }
            playback.compose(&story_assets, state.story_page, rgb);
        }
        Mode::Ending => {
            let ending_assets = intro::EndingAssets {
                end: assets.end_shapes.as_ref(),
                credits1: assets.credits1.as_ref(),
                intropal: &assets.intropal,
                font: assets.intro_font.as_ref(),
                text: &assets.ending_text,
                char_idx: state.char_idx,
            };
            intro::EndingPlayback::new().render(&ending_assets, state.story_page, rgb);
        }
        Mode::CharSelect => {
            ui::render_char_select(rgb, assets.credits1.as_ref(), assets.intro.as_ref(), &assets.intropal, assets.intro_font.as_ref(), &assets.char_select_prompt, state.char_select_cursor);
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
            let layout = state.view;
            let (vx, vy, vw, vh) = layout.viewport();
            let clamp = layout.clamps_camera();
            let left = ui::view_origin(state.cam_x, vw, MAP_PIXELS as i32, clamp);
            let top = ui::view_origin(state.cam_y, vh, MAP_PIXELS as i32, clamp);

            if layout == ViewLayout::Classic {
                let _ = assets.tv_title.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                let vday_idx = state.day_phase.vday_file_index(state.player.layer);
                if let Some(vday) = &assets.vday[vday_idx] {
                    let _ = vday.blit_rgb(0, &assets.vpal, rgb, SCREEN_W, SCREEN_H, 0, 0);
                }
                if let Some(vbot) = &assets.vbot {
                    ui::draw_vbot_meter(rgb, vbot, &assets.vpal, &assets.dialogue, state.char_idx, state.hp);
                }
            }

            let map = &state.maps[state.player.layer as usize];
            let overlay = state.player.building_id.and_then(|id| assets.buildings.huts.get(id)).and_then(|o| o.as_ref()).map(|b| b.overlay(state.player.floor));
            map.render_viewport_with_overlay_rgb(&assets.vpal, left, top, overlay.as_ref(), rgb, SCREEN_W, SCREEN_H, vx, vy, vw, vh);
            render_world_entities(assets, state, rgb, left, top, vx, vy, vw, vh);

            if layout == ViewLayout::FullViewHud {
                render_full_view_hud(assets, state, rgb);
            }

            render_active_panel(assets, state, game_dir, rgb);
            if let ActivePanel::Talk(ts) = &state.panel {
                if matches!(ts.stage, TalkStage::Question | TalkStage::Message) {
                    let player_speaking = ts.stage == TalkStage::Question;
                    let (sx, sy) = if player_speaking {
                        (vx as i32 + (state.player.cell_x * CELL_SIZE as i32 + 4) - left, vy as i32 + (state.player.cell_y * CELL_SIZE as i32 + 4) - top)
                    } else if let Some(npc) = state.npcs.iter().find(|n| n.npc_id == ts.npc_id) {
                        (vx as i32 + (npc.cell_x * CELL_SIZE as i32 + 4) - left, vy as i32 + (npc.cell_y * CELL_SIZE as i32 + 4) - top)
                    } else {
                        (vx as i32 + (state.player.cell_x * CELL_SIZE as i32 + 4) - left, vy as i32 + (state.player.cell_y * CELL_SIZE as i32 + 4) - top)
                    };
                    ui::draw_speech_bubble(rgb, &assets.vpal, sx, sy, player_speaking);
                }
            }

            if state.show_debug {
                let mode_tag = if state.free_cam { "FREE" } else { "WALK" };
                let bld_tag = match state.player.building_id {
                    Some(id) => format!(" B{id}F{}", state.player.floor),
                    None => String::new(),
                };
                let label = format!("{} {} {}", LAYER_NAMES[state.player.layer as usize], state.day_phase.label(), mode_tag);
                let coords = format!("CELL {},{}{bld_tag} HP:{}/{}", state.player.cell_x, state.player.cell_y, state.hp, state.max_hp);
                let debug_y = vy as i32 + 2 + if layout == ViewLayout::FullViewHud { 8 * full_view_hud_lines(state, assets).len() as i32 + 3 } else { 0 };
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, vx as i32 + 2, debug_y, &label, [255, 255, 192], Some([0, 0, 0]));
                assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, vx as i32 + 2, debug_y + 10, &coords, [192, 232, 255], Some([0, 0, 0]));
                if !state.debug_msg.is_empty() && Instant::now() <= state.debug_until {
                    assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, vx as i32 + 2, (vy + vh) as i32 - 10, &state.debug_msg, [255, 200, 128], Some([0, 0, 0]));
                }
            }
        }
    }
    if !state.toast_msg.is_empty() && Instant::now() <= state.toast_until {
        let tw = (state.toast_msg.len() * 8) as i32;
        let tx = ((SCREEN_W as i32 - tw) / 2).max(2);
        let ty = SCREEN_H as i32 - 12;
        assets.font.draw_text_rgb(rgb, SCREEN_W, SCREEN_H, tx, ty, &state.toast_msg, [255, 240, 160], Some([0, 0, 0]));
    }
}

fn keycode_to_save_char(kc: Keycode, shifted: bool) -> Option<char> {
    let c = match kc {
        Keycode::A => 'a',
        Keycode::B => 'b',
        Keycode::C => 'c',
        Keycode::D => 'd',
        Keycode::E => 'e',
        Keycode::F => 'f',
        Keycode::G => 'g',
        Keycode::H => 'h',
        Keycode::I => 'i',
        Keycode::J => 'j',
        Keycode::K => 'k',
        Keycode::L => 'l',
        Keycode::M => 'm',
        Keycode::N => 'n',
        Keycode::O => 'o',
        Keycode::P => 'p',
        Keycode::Q => 'q',
        Keycode::R => 'r',
        Keycode::S => 's',
        Keycode::T => 't',
        Keycode::U => 'u',
        Keycode::V => 'v',
        Keycode::W => 'w',
        Keycode::X => 'x',
        Keycode::Y => 'y',
        Keycode::Z => 'z',
        Keycode::Num0 | Keycode::Kp0 => return Some('0'),
        Keycode::Num1 | Keycode::Kp1 => return Some('1'),
        Keycode::Num2 | Keycode::Kp2 => return Some('2'),
        Keycode::Num3 | Keycode::Kp3 => return Some('3'),
        Keycode::Num4 | Keycode::Kp4 => return Some('4'),
        Keycode::Num5 | Keycode::Kp5 => return Some('5'),
        Keycode::Num6 | Keycode::Kp6 => return Some('6'),
        Keycode::Num7 | Keycode::Kp7 => return Some('7'),
        Keycode::Num8 | Keycode::Kp8 => return Some('8'),
        Keycode::Num9 | Keycode::Kp9 => return Some('9'),
        Keycode::Space => return Some(' '),
        Keycode::Minus | Keycode::KpMinus => return Some(if shifted { '_' } else { '-' }),
        Keycode::Period | Keycode::KpPeriod => return Some('.'),
        _ => return None,
    };
    Some(if shifted { c.to_ascii_uppercase() } else { c })
}

fn handle_panel_key(kc: Keycode, keymod: Mod, state: &mut State, assets: &Assets, game_dir: &GameDir) {
    let carried_len = state.carried_items(assets).len();
    let opts_len = state.options_labels(assets).len();
    let talk_main_len = state.talk_main_choices(assets).len();
    let talk_topic_len = state.talk_topic_choices(assets).len();

    match &mut state.panel {
        ActivePanel::None => {}
        ActivePanel::Message(msg) => match kc {
            Keycode::Escape => {
                state.panel = ActivePanel::None;
                state.panel_page = 0;
            }
            Keycode::Return | Keycode::Space => {
                if state.panel_page + 1 < ui::page_count(msg) {
                    state.panel_page += 1;
                } else {
                    state.panel = ActivePanel::None;
                    state.panel_page = 0;
                }
            }
            _ => {}
        },
        ActivePanel::Inventory => match kc {
            Keycode::Escape | Keycode::I => {
                state.panel = ActivePanel::None;
                state.panel_page = 0;
            }
            Keycode::Return | Keycode::Space => {
                let pages = state.inventory_lines(assets).len().div_ceil(6).max(1);
                if state.panel_page + 1 < pages {
                    state.panel_page += 1;
                } else {
                    state.panel = ActivePanel::None;
                    state.panel_page = 0;
                }
            }
            _ => {}
        },
        ActivePanel::Talk(ts) => match ts.stage {
            TalkStage::Question | TalkStage::Message => match kc {
                Keycode::Escape => state.panel = ActivePanel::None,
                Keycode::Return | Keycode::Space => state.activate_talk_choice(assets),
                _ => {}
            },
            TalkStage::MainMenu => match kc {
                Keycode::Escape => state.panel = ActivePanel::None,
                Keycode::Up | Keycode::W => {
                    if ts.selected > 0 {
                        ts.selected -= 1;
                    }
                }
                Keycode::Down | Keycode::S => {
                    if ts.selected + 1 < talk_main_len {
                        ts.selected += 1;
                    }
                }
                Keycode::Return | Keycode::Space => state.activate_talk_choice(assets),
                _ => {}
            },
            TalkStage::TopicMenu => match kc {
                Keycode::Escape => {
                    ts.stage = TalkStage::MainMenu;
                    ts.selected = 0;
                }
                Keycode::Up | Keycode::W => {
                    if ts.selected > 0 {
                        ts.selected -= 1;
                    }
                }
                Keycode::Down | Keycode::S => {
                    if ts.selected + 1 < talk_topic_len {
                        ts.selected += 1;
                    }
                }
                Keycode::Return | Keycode::Space => state.activate_talk_choice(assets),
                _ => {}
            },
        },
        ActivePanel::Examine { selected } => match kc {
            Keycode::Escape | Keycode::E => state.panel = ActivePanel::None,
            Keycode::Up | Keycode::W => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if *selected + 1 < carried_len {
                    *selected += 1;
                }
            }
            Keycode::Return | Keycode::Space => {
                let sel = *selected;
                state.examine_carried_item(sel, assets);
            }
            _ => {}
        },
        ActivePanel::Use { selected } => match kc {
            Keycode::Escape | Keycode::U => state.panel = ActivePanel::None,
            Keycode::Up | Keycode::W => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if *selected + 1 < carried_len {
                    *selected += 1;
                }
            }
            Keycode::Return | Keycode::Space => {
                let sel = *selected;
                state.use_carried_item(sel, assets);
            }
            _ => {}
        },
        ActivePanel::JoystickCalibrate => {
            if kc == Keycode::Escape {
                state.joystick_enabled = false;
                if let Some(p) = &state.settings_path {
                    let _ = joystick::save_joystick_enabled(p, false);
                }
                state.panel = ActivePanel::None;
                state.set_toast("JOYSTICK: OFF", 2);
            }
        }
        ActivePanel::JoystickIconMenu { selected } => match kc {
            Keycode::Escape => state.panel = ActivePanel::None,
            Keycode::Up | Keycode::W => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if *selected + 1 < joystick::ICON_BAR_LABELS.len() {
                    *selected += 1;
                }
            }
            Keycode::Return | Keycode::Space => {
                let sel = *selected;
                state.panel = ActivePanel::None;
                match sel {
                    0 => state.open_talk(assets),
                    1 => state.open_inventory(),
                    2 => state.open_examine(assets),
                    3 => state.open_use(assets),
                    _ => state.open_options(),
                }
            }
            _ => {}
        },
        ActivePanel::Options { selected } => match kc {
            Keycode::Escape | Keycode::O => state.panel = ActivePanel::None,
            Keycode::Up | Keycode::W => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if *selected + 1 < opts_len {
                    *selected += 1;
                }
            }
            Keycode::Return | Keycode::Space => {
                let sel = *selected;
                state.activate_option(sel, assets, game_dir);
            }
            _ => {}
        },
        ActivePanel::SaveSlotSelect { selected } => match kc {
            Keycode::Escape => state.panel = ActivePanel::None,
            Keycode::Up | Keycode::W => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if *selected + 1 < NUM_SAVE_SLOTS as usize {
                    *selected += 1;
                }
            }
            Keycode::Num1 | Keycode::Kp1 => state.begin_save_name_input(0, game_dir),
            Keycode::Num2 | Keycode::Kp2 => state.begin_save_name_input(1, game_dir),
            Keycode::Num3 | Keycode::Kp3 => state.begin_save_name_input(2, game_dir),
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                let slot = (*selected as u8).min(NUM_SAVE_SLOTS - 1);
                state.begin_save_name_input(slot, game_dir);
            }
            _ => {}
        },
        ActivePanel::SaveNameInput { slot, name } => match kc {
            Keycode::Escape => state.panel = ActivePanel::SaveSlotSelect { selected: *slot as usize },
            Keycode::Backspace => {
                name.pop();
            }
            Keycode::Return | Keycode::KpEnter => {
                let s = *slot;
                let n = name.clone();
                state.save_to_slot(s, &n);
            }
            _ => {
                let shifted = keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
                if name.len() < MAX_SAVE_NAME_LEN {
                    if let Some(ch) = keycode_to_save_char(kc, shifted) {
                        if ch != ' ' || !name.is_empty() {
                            name.push(ch);
                        }
                    }
                }
            }
        },
        ActivePanel::LoadSlotSelect { selected, from_title } => match kc {
            Keycode::Escape => state.panel = ActivePanel::None,
            Keycode::Up | Keycode::W => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if *selected + 1 < NUM_SAVE_SLOTS as usize {
                    *selected += 1;
                }
            }
            Keycode::Num1 | Keycode::Kp1 => {
                let ft = *from_title;
                state.load_from_slot(0, ft, assets, game_dir);
            }
            Keycode::Num2 | Keycode::Kp2 => {
                let ft = *from_title;
                state.load_from_slot(1, ft, assets, game_dir);
            }
            Keycode::Num3 | Keycode::Kp3 => {
                let ft = *from_title;
                state.load_from_slot(2, ft, assets, game_dir);
            }
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                let slot = (*selected as u8).min(NUM_SAVE_SLOTS - 1);
                let ft = *from_title;
                state.load_from_slot(slot, ft, assets, game_dir);
            }
            _ => {}
        },
        ActivePanel::PlayerDead { selected } => match kc {
            Keycode::Q | Keycode::Escape => state.should_quit = true,
            Keycode::Up | Keycode::W => {
                if *selected > 0 {
                    *selected -= 1;
                }
            }
            Keycode::Down | Keycode::S => {
                if *selected < 2 {
                    *selected += 1;
                }
            }
            Keycode::Return | Keycode::KpEnter | Keycode::Space => match *selected {
                0 => {
                    if state.save_store.any_save_exists(game_dir) {
                        state.open_load_slots(false, game_dir);
                    } else {
                        state.reset_new_game(assets);
                    }
                }
                1 => {
                    state.char_select_cursor = state.char_idx;
                    state.panel = ActivePanel::None;
                    state.mode = Mode::CharSelect;
                }
                _ => state.should_quit = true,
            },
            _ => {}
        },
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
    let save_store = SaveStore::new(cli.save_dir.clone().unwrap_or_else(SaveStore::default_dir));
    let assets = Assets::load(&game_dir, &save_store, cli.save_slot).map_err(|e| format!("failed loading assets from {}: {e}", game_dir.root().display()))?;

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
    let max_hp = assets.dialogue.max_hp_for_char(start_char);
    let start_hp = cli.hp_override.unwrap_or_else(|| assets.gam.as_ref().map_or(max_hp, |g| (g.player().hp as i32).clamp(1, max_hp))).clamp(0, max_hp);
    let item_types = assets.gam.as_ref().map(|g| g.item_types.clone()).unwrap_or_default();
    let world_items = assets.gam.as_ref().map(|g| g.world_items.clone()).unwrap_or_default();
    let raw_item_templates: Vec<ItemTemplateRaw> = assets.gam.as_ref().map(|g| g.item_templates.clone()).unwrap_or_default();
    let weapon_templates: Vec<WeaponTemplate> = raw_item_templates.iter().map(WeaponTemplate::from_raw).collect();
    let start_wimp = assets.gam.as_ref().is_some_and(|g| g.wimp_mode);
    let start_phase_ticks = assets.gam.as_ref().map_or(PHASE_TICKS_PER_CYCLE, |g| g.phase_ticks_left);
    let start_on_boat = assets.gam.as_ref().is_some_and(|g| g.on_boat);
    let start_clock_raw = assets.gam.as_ref().map_or(0, |g| g.phase_clock_raw);
    let start_gam_raw = assets.gam.as_ref().map(|g| g.raw.clone()).unwrap_or_else(|| vec![0u8; GAM_FILE_SIZE]);
    let start_equipped = assets.gam.as_ref().and_then(|g| {
        let wpn = g.player().raw[0x59];
        let innate = default_weapon_for_char(start_char);
        (wpn != innate && item_types.get(wpn as usize).is_some_and(|d| d.carried_qty > 0)).then_some(wpn)
    });
    let npc_records: Vec<NpcRecord> = assets.gam.as_ref().map(|g| g.npcs.clone()).unwrap_or_default();

    let mut state = State {
        mode: cli.mode,
        player,
        facing: start_facing,
        hp: start_hp,
        max_hp,
        wimp_mode: start_wimp,
        free_cam: cli.free_cam,
        cam_x: 0,
        cam_y: 0,
        char_idx: start_char,
        char_select_cursor: start_char,
        day_phase: start_phase,
        phase_ticks_left: start_phase_ticks,
        view: if cli.no_hud {
            ViewLayout::Bare
        } else if cli.full_view {
            ViewLayout::FullViewHud
        } else {
            ViewLayout::Classic
        },
        transparent_ui: cli.transparent_ui,
        show_debug: cli.debug_overlay,
        step_frame: 0,
        player_moving_ticks: 0,
        world_tick: 0,
        rng_state: 0x1990_0bad,
        item_types,
        world_items,
        raw_item_templates,
        weapon_templates,
        npc_records,
        known_topics: assets.gam.as_ref().map(|g| g.known_topics.iter().map(|&v| v as usize).collect()).unwrap_or_default(),
        npcs: Vec::new(),
        monsters: Vec::new(),
        projectiles: Vec::new(),
        explosions: Vec::new(),
        player_attack_cooldown: 0,
        player_burst_left: 0,
        player_burst_tmpl: 0,
        player_attack_anim: 0,
        player_corpse: None,
        joystick_enabled: audio::default_settings_path().as_deref().and_then(joystick::load_saved_joystick_enabled).unwrap_or(false),
        joystick_connected: false,
        settings_path: audio::default_settings_path(),
        panel: ActivePanel::None,
        panel_page: 0,
        equipped_weapon: start_equipped,
        title_tick: 0,
        intro_started: Instant::now(),
        intro_ms_override: cli.intro_ms,
        story_page: cli.story_page.min(if cli.mode == Mode::Ending { intro::ending_page_count() } else { intro::STORY_PAGE_COUNT } - 1),
        story_started: Instant::now(),
        story_dwells: Vec::new(),
        story_page_started: Instant::now(),
        ending_pending: false,
        debug_msg: String::new(),
        debug_until: Instant::now(),
        toast_msg: String::new(),
        toast_until: Instant::now(),
        should_quit: false,
        save_store,
        base_gam_raw: start_gam_raw.clone(),
        last_save_slot: (cli.save_slot < NUM_SAVE_SLOTS).then_some(cli.save_slot),
        on_boat: start_on_boat,
        phase_clock_raw: start_clock_raw,
        story: StoryState::default(),
        machinery: Machinery::default(),
        water: WaterAnim::load(&game_dir).unwrap_or_default(),
        maps: assets.maps.clone(),
        initial_story: StoryState::default(),
        initial_topics: Vec::new(),
        initial_items: Vec::new(),
        initial_world_items: Vec::new(),
        initial_raw_templates: Vec::new(),
        initial_gam_raw: vec![0u8; GAM_FILE_SIZE],
        initial_weapon_templates: Vec::new(),
        initial_npc_records: Vec::new(),
        initial_machinery: Machinery::default(),
        initial_player: player,
        initial_facing: start_facing,
        pending_sfx: Vec::new(),
    };
    let initial_gam_bytes = game_dir.read_file("GAM.099").ok();
    state.initial_story = initial_gam_bytes.as_deref().map(StoryState::from_gam).unwrap_or_default();
    state.story = if start_gam_raw.len() == GAM_FILE_SIZE { StoryState::from_gam(&start_gam_raw) } else { state.initial_story.clone() };
    state.machinery = Machinery::load(&game_dir, &state.maps).unwrap_or_default();
    if start_gam_raw.len() == GAM_FILE_SIZE && cli.save_slot != 99 {
        state.machinery.load_from_gam(&start_gam_raw);
        state.machinery.tick(&mut state.maps);
        state.water.tick(&mut state.maps);
    }
    state.initial_topics = state.known_topics.clone();
    state.initial_items = state.item_types.clone();
    state.initial_world_items = state.world_items.clone();
    state.initial_raw_templates = state.raw_item_templates.clone();
    state.initial_gam_raw = state.base_gam_raw.clone();
    state.initial_weapon_templates = state.weapon_templates.clone();
    state.initial_npc_records = state.npc_records.clone();
    state.initial_machinery = state.machinery.clone();
    // Character select always starts a new game from GAM.099, even if --save loaded a slot.
    if let Ok(gam) = bb_assets::gam::GameState::load_initial(&game_dir) {
        state.initial_topics = gam.known_topics.iter().map(|&v| v as usize).collect();
        state.initial_items = gam.item_types.clone();
        state.initial_world_items = gam.world_items.clone();
        state.initial_raw_templates = gam.item_templates.clone();
        state.initial_gam_raw = gam.raw.clone();
        state.initial_weapon_templates = gam.item_templates.iter().map(WeaponTemplate::from_raw).collect();
        state.initial_npc_records = gam.npcs.clone();
        let p = gam.player();
        state.initial_player = PlayerPos { layer: gam.map_layer, cell_x: p.cell_x as i32, cell_y: p.cell_y as i32, building_id: p.building_id, floor: p.floor as usize };
        state.initial_facing = p.facing;
    }
    state.sync_cam_to_player();

    state.rebuild_npcs(&assets);
    if cli.time_override.is_none() {
        state.apply_saved_active_entities(&assets);
    }
    if game_dir.read_file("GAM.099").is_err() {
        state.initial_player = state.player;
        state.initial_facing = state.facing;
    }
    state.rebuild_monsters(&assets);
    if state.hp <= 0 && state.mode == Mode::World {
        state.trigger_player_death(&assets, true);
    }

    if let Some(script) = &cli.walk_script {
        run_walk_script(script, &mut state, &assets)?;
    }

    if let Some(sp) = cli.startup_panel {
        match sp {
            StartupPanel::Talk => state.open_talk(&assets),
            StartupPanel::TalkTopics => {
                state.open_talk(&assets);
                if matches!(state.panel, ActivePanel::Talk(_)) {
                    state.activate_talk_choice(&assets);
                }
            }
            StartupPanel::TalkQuestion => {
                state.open_talk(&assets);
                if matches!(state.panel, ActivePanel::Talk(_)) {
                    state.activate_talk_choice(&assets);
                    state.activate_talk_choice(&assets);
                }
            }
            StartupPanel::TalkReply => {
                state.open_talk(&assets);
                if matches!(state.panel, ActivePanel::Talk(_)) {
                    state.activate_talk_choice(&assets);
                    state.activate_talk_choice(&assets);
                    state.activate_talk_choice(&assets);
                }
            }
            StartupPanel::Inventory => state.open_inventory(),
            StartupPanel::Examine => state.open_examine(&assets),
            StartupPanel::ExamineDesc => {
                state.open_examine(&assets);
                state.examine_carried_item(0, &assets);
            }
            StartupPanel::Use => state.open_use(&assets),
            StartupPanel::Options => state.open_options(),
            StartupPanel::SaveSlots => state.open_save_slots(),
            StartupPanel::LoadSlots => state.open_load_slots(state.mode == Mode::Title, &game_dir),
            StartupPanel::SaveName => state.begin_save_name_input(0, &game_dir),
        }
    }

    let mut rgb = vec![0u8; SCREEN_W * SCREEN_H * 3];

    if let Some(audio_dir) = &cli.dump_audio {
        let audio_assets = assets.audio.as_ref().ok_or("Audio files (TITLE.M, MUS.C0x, SND.000) not found in game directory")?;
        audio::dump_wav_samples(audio_assets, audio_dir, cli.music_device, cli.mt32_roms.as_deref(), cli.soundfont.as_deref(), game_dir.root())
            .map_err(|e| format!("Failed to write WAV samples: {e}"))?;
        println!("Wrote WAV samples to {}", audio_dir.display());
        return Ok(());
    }

    if let Some(shot_path) = &cli.screenshot {
        for _ in 0..8 {
            state.machinery.tick(&mut state.maps);
            state.water.tick(&mut state.maps);
        }
        render_frame(&assets, &state, &game_dir, &mut rgb);
        save_png_scaled(shot_path, &rgb, SCREEN_W, SCREEN_H, cli.scale)?;
        println!(
            "Wrote screenshot to {} ({}x{}) mode={} layer={} cell=({},{}) bld={:?} time={} hp={}/{} debug={}",
            shot_path.display(),
            SCREEN_W * cli.scale,
            SCREEN_H * cli.scale,
            match state.mode {
                Mode::Title => "title",
                Mode::StoryIntro => "story-intro",
                Mode::Ending => "ending",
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

    let mut audio_engine = assets.audio.as_ref().map(|a| {
        let acfg = audio::AudioConfig::resolve(cli.music_device, cli.mt32_roms.clone(), cli.soundfont.clone(), game_dir.root().to_path_buf(), a.config_device);
        audio::AudioEngine::new(&sdl, a, &acfg, !cli.no_sound)
    });
    if let Some(notice) = audio_engine.as_mut().and_then(|ae| ae.take_startup_notice()) {
        state.set_toast(notice, 4);
    }
    let mut events = sdl.event_pump().map_err(|e| format!("SDL2 event pump failed: {e}"))?;
    let mut joy_mgr = joystick::JoystickManager::init(&sdl);
    state.joystick_connected = joy_mgr.is_connected();
    let mut last_joy_menu_dir: Option<Direction> = None;
    let mut last_joy_menu_step = Instant::now();
    let mut last_title = Instant::now();
    let mut last_step = Instant::now();
    // GAME.EXE 0x00b27 / 0x0153a paces the main loop to 1 DOS INT 1Ch tick (~18.2065 Hz = 54.925 ms).
    const WORLD_TICK_INTERVAL: Duration = Duration::from_micros(54_925);
    let mut last_world_tick = Instant::now();

    while !state.should_quit {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } => state.should_quit = true,
                Event::ControllerDeviceAdded { which, .. } => {
                    joy_mgr.on_controller_added(which);
                    state.joystick_connected = joy_mgr.is_connected();
                }
                Event::ControllerDeviceRemoved { which, .. } => {
                    joy_mgr.on_controller_removed(which);
                    state.joystick_connected = joy_mgr.is_connected();
                }
                Event::JoyDeviceAdded { which, .. } => {
                    joy_mgr.on_joy_added(which);
                    state.joystick_connected = joy_mgr.is_connected();
                }
                Event::JoyDeviceRemoved { which, .. } => {
                    joy_mgr.on_joy_removed(which);
                    state.joystick_connected = joy_mgr.is_connected();
                }
                Event::ControllerAxisMotion { which, axis, value, .. } => {
                    joy_mgr.on_controller_axis(which, axis, value);
                }
                Event::JoyAxisMotion { which, axis_idx, value, .. } => {
                    joy_mgr.on_joy_axis(which, axis_idx, value);
                }
                Event::JoyHatMotion { which, hat_idx, state: hstate, .. } => {
                    joy_mgr.on_joy_hat(which, hat_idx, hstate);
                }
                Event::ControllerButtonDown { which, button, .. } => {
                    let act = joy_mgr.on_controller_button(which, button, true);
                    if matches!(state.panel, ActivePanel::JoystickCalibrate) {
                        if matches!(act, Some(joystick::JoyAction::Primary | joystick::JoyAction::Secondary | joystick::JoyAction::Get)) {
                            joy_mgr.calibrate_center();
                            state.joystick_enabled = true;
                            if let Some(p) = &state.settings_path {
                                let _ = joystick::save_joystick_enabled(p, true);
                            }
                            state.panel = ActivePanel::None;
                            state.set_toast("JOYSTICK: ON", 2);
                        }
                    } else if state.joystick_enabled {
                        if let Some(a) = act {
                            handle_joy_action(a, &mut state, &assets, &game_dir);
                        }
                    }
                }
                Event::ControllerButtonUp { which, button, .. } => {
                    let _ = joy_mgr.on_controller_button(which, button, false);
                }
                Event::JoyButtonDown { which, button_idx, .. } => {
                    let act = joy_mgr.on_joy_button(which, button_idx, true);
                    if matches!(state.panel, ActivePanel::JoystickCalibrate) {
                        if matches!(act, Some(joystick::JoyAction::Primary | joystick::JoyAction::Secondary | joystick::JoyAction::Get)) {
                            joy_mgr.calibrate_center();
                            state.joystick_enabled = true;
                            if let Some(p) = &state.settings_path {
                                let _ = joystick::save_joystick_enabled(p, true);
                            }
                            state.panel = ActivePanel::None;
                            state.set_toast("JOYSTICK: ON", 2);
                        }
                    } else if state.joystick_enabled {
                        if let Some(a) = act {
                            handle_joy_action(a, &mut state, &assets, &game_dir);
                        }
                    }
                }
                Event::JoyButtonUp { which, button_idx, .. } => {
                    let _ = joy_mgr.on_joy_button(which, button_idx, false);
                }
                Event::KeyDown { keycode: Some(kc), keymod, repeat: false, .. } => {
                    let typing_name = matches!(state.panel, ActivePanel::SaveNameInput { .. });
                    if !typing_name && kc == Keycode::M && keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD) {
                        if let (Some(ae), Some(a)) = (audio_engine.as_mut(), assets.audio.as_ref()) {
                            let outcome = ae.cycle_device(a);
                            state.set_toast(outcome.notice, 3);
                        }
                        continue;
                    }
                    if !typing_name && kc == Keycode::M {
                        if let Some(ref mut ae) = audio_engine {
                            let on = ae.toggle_music();
                            state.set_toast(if on { "MUSIC ON" } else { "MUSIC OFF" }, 2);
                        }
                        continue;
                    }
                    if !typing_name && kc == Keycode::S && keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD | Mod::LALTMOD | Mod::RALTMOD) {
                        if let Some(ref mut ae) = audio_engine {
                            let on = ae.toggle_sfx();
                            state.set_debug(if on { "SFX ON" } else { "SFX OFF" }, 2);
                        }
                        continue;
                    }
                    match state.mode {
                        Mode::Title => {
                            if !matches!(state.panel, ActivePanel::None) {
                                if kc == Keycode::B && !matches!(state.panel, ActivePanel::SaveNameInput { .. }) {
                                    state.transparent_ui = !state.transparent_ui;
                                } else {
                                    handle_panel_key(kc, keymod, &mut state, &assets, &game_dir);
                                }
                            } else {
                                match kc {
                                    Keycode::Escape => state.should_quit = true,
                                    Keycode::Num1 | Keycode::Kp1 | Keycode::Return | Keycode::Space => {
                                        let elapsed = state.intro_started.elapsed().as_millis() as u32;
                                        if intro::on_menu(elapsed) {
                                            state.story_page = 0;
                                            state.story_started = Instant::now();
                                            state.story_page_started = Instant::now();
                                            state.story_dwells.clear();
                                            state.mode = Mode::StoryIntro;
                                        } else {
                                            state.intro_started = Instant::now() - Duration::from_millis(intro::MENU_START_MS as u64);
                                        }
                                    }
                                    Keycode::Num2 | Keycode::Kp2 => {
                                        let elapsed = state.intro_started.elapsed().as_millis() as u32;
                                        if intro::on_menu(elapsed) {
                                            state.open_load_slots(true, &game_dir);
                                        } else {
                                            state.intro_started = Instant::now() - Duration::from_millis(intro::MENU_START_MS as u64);
                                        }
                                    }
                                    _ => {
                                        let elapsed = state.intro_started.elapsed().as_millis() as u32;
                                        if !intro::on_menu(elapsed) {
                                            state.intro_started = Instant::now() - Duration::from_millis(intro::MENU_START_MS as u64);
                                        }
                                    }
                                }
                            }
                        }
                        Mode::StoryIntro => {
                            // DOS advances one page on any key, including Esc, Enter and Space.
                            let _ = kc;
                            let dwell = state.story_page_started.elapsed().as_millis() as u32;
                            state.story_dwells.push(dwell);
                            if state.story_page + 1 >= intro::story_page_count() {
                                state.char_select_cursor = state.char_idx;
                                state.mode = Mode::CharSelect;
                            } else {
                                state.story_page += 1;
                                state.story_page_started = Instant::now();
                            }
                        }
                        Mode::Ending => {
                            // Any key advances one page; after "THE END." the original returns to DOS.
                            let _ = kc;
                            if state.story_page + 1 >= intro::ending_page_count() {
                                // BADB.EXE calls exit(0) after the last page.
                                state.should_quit = true;
                            } else {
                                state.story_page += 1;
                            }
                        }
                        Mode::TvTitle => match kc {
                            Keycode::Escape => state.should_quit = true,
                            Keycode::Return | Keycode::Space => {
                                state.char_select_cursor = state.char_idx;
                                state.mode = Mode::CharSelect;
                            }
                            _ => {}
                        },
                        Mode::CharSelect => match kc {
                            Keycode::Escape => {
                                state.mode = Mode::Title;
                                state.intro_started = Instant::now() - Duration::from_millis(intro::MENU_START_MS as u64);
                            }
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
                                let (vpc_idx, _) = CHAR_SELECT_ORDER[state.char_select_cursor % 3];
                                state.char_idx = vpc_idx;
                                state.max_hp = assets.dialogue.max_hp_for_char(vpc_idx);
                                state.hp = state.max_hp;
                                state.reset_new_game(&assets);
                                state.mode = Mode::World;
                            }
                            _ => {}
                        },
                        Mode::World => {
                            let typing_name = matches!(state.panel, ActivePanel::SaveNameInput { .. });
                            if !typing_name && kc == Keycode::H {
                                // Works while a window is open too; the panel stays as it is.
                                state.view = state.view.toggled();
                            } else if !typing_name && kc == Keycode::B {
                                // Optional transparent text boxes; works while a window is open.
                                state.transparent_ui = !state.transparent_ui;
                            } else if !matches!(state.panel, ActivePanel::None) {
                                handle_panel_key(kc, keymod, &mut state, &assets, &game_dir);
                            } else {
                                match kc {
                                    Keycode::Escape => state.should_quit = true,
                                    Keycode::Space => state.player_attack(&assets),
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
                                    Keycode::H => state.view = state.view.toggled(),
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
                    }
                }
                _ => {}
            }
        }

        if state.ending_pending && state.mode == Mode::World && matches!(state.panel, ActivePanel::None) {
            // Event 8: GAME.EXE spawns `badb.exe STREBOR <char>`, which plays the ending.
            state.ending_pending = false;
            state.story_page = 0;
            state.mode = Mode::Ending;
        }

        if state.mode == Mode::World {
            let mut ticks_run = 0;
            while last_world_tick.elapsed() >= WORLD_TICK_INTERVAL && ticks_run < 4 {
                last_world_tick += WORLD_TICK_INTERVAL;
                state.tick_world(&assets);
                state.machinery.tick(&mut state.maps);
                state.water.tick(&mut state.maps);
                ticks_run += 1;
            }
            if last_world_tick.elapsed() >= WORLD_TICK_INTERVAL * 4 {
                last_world_tick = Instant::now();
            }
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
                        } else if state.joystick_enabled {
                            joy_mgr.current_direction()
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

        // Joystick stick/D-pad navigation in menus & character select
        if state.joystick_enabled {
            let jdir = joy_mgr.current_direction();
            let menu_active = state.mode == Mode::CharSelect || (state.mode == Mode::World && !matches!(state.panel, ActivePanel::None | ActivePanel::JoystickCalibrate));
            if menu_active {
                let trigger = jdir.is_some() && (jdir != last_joy_menu_dir || last_joy_menu_step.elapsed() >= Duration::from_millis(180));
                if trigger {
                    if let Some(d) = jdir {
                        if state.mode == Mode::CharSelect {
                            match d {
                                Direction::West | Direction::North => state.char_select_cursor = (state.char_select_cursor + 2) % 3,
                                Direction::East | Direction::South => state.char_select_cursor = (state.char_select_cursor + 1) % 3,
                            }
                        } else {
                            let kc = match d {
                                Direction::North => Keycode::Up,
                                Direction::South => Keycode::Down,
                                Direction::West => Keycode::Left,
                                Direction::East => Keycode::Right,
                            };
                            handle_panel_key(kc, Mod::NOMOD, &mut state, &assets, &game_dir);
                        }
                        last_joy_menu_step = Instant::now();
                    }
                }
            }
            last_joy_menu_dir = jdir;
        }

        if let (Some(ae), Some(aa)) = (audio_engine.as_mut(), assets.audio.as_ref()) {
            let desired = match state.mode {
                Mode::Title => audio::attract_music_track(state.intro_started.elapsed().as_millis() as u32),
                Mode::StoryIntro => audio::story_intro_music_track(state.story_page),
                Mode::Ending => audio::ending_music_track(state.story_page),
                Mode::World if state.hp > 0 && !matches!(state.panel, ActivePanel::PlayerDead { .. }) => Some(MusicTrack::for_layer(state.player.layer)),
                _ => None,
            };
            ae.sync_music(aa, desired);
            for sfx_id in state.pending_sfx.drain(..) {
                ae.play_sfx(sfx_id);
            }
        } else {
            state.pending_sfx.clear();
        }

        render_frame(&assets, &state, &game_dir, &mut rgb);
        texture.update(None, &rgb, SCREEN_W * 3).map_err(|e| format!("texture update failed: {e}"))?;
        canvas.clear();
        canvas.copy(&texture, None, None).map_err(|e| format!("canvas copy failed: {e}"))?;
        canvas.present();
        std::thread::sleep(Duration::from_millis(16));
    }

    Ok(())
}

fn handle_joy_action(action: joystick::JoyAction, state: &mut State, assets: &Assets, game_dir: &GameDir) {
    match state.mode {
        Mode::Title => match action {
            joystick::JoyAction::Primary => {
                let elapsed = state.intro_started.elapsed().as_millis() as u32;
                if intro::on_menu(elapsed) {
                    state.story_page = 0;
                    state.story_dwells.clear();
                    state.story_started = Instant::now();
                    state.story_page_started = Instant::now();
                    state.mode = Mode::StoryIntro;
                } else {
                    state.intro_started = Instant::now() - Duration::from_millis(intro::MENU_START_MS as u64);
                }
            }
            joystick::JoyAction::Secondary => {
                let elapsed = state.intro_started.elapsed().as_millis() as u32;
                if !intro::on_menu(elapsed) {
                    state.intro_started = Instant::now() - Duration::from_millis(intro::MENU_START_MS as u64);
                } else if !matches!(state.panel, ActivePanel::None) {
                    handle_panel_key(Keycode::Escape, Mod::NOMOD, state, assets, game_dir);
                }
            }
            _ => {}
        },
        Mode::StoryIntro => {
            let dwell = state.story_page_started.elapsed().as_millis() as u32;
            state.story_dwells.push(dwell);
            if state.story_page + 1 >= intro::story_page_count() {
                state.char_select_cursor = state.char_idx;
                state.mode = Mode::CharSelect;
            } else {
                state.story_page += 1;
                state.story_page_started = Instant::now();
            }
        }
        Mode::Ending => {
            if state.story_page + 1 >= intro::ending_page_count() {
                state.should_quit = true;
            } else {
                state.story_page += 1;
            }
        }
        Mode::CharSelect => match action {
            joystick::JoyAction::Primary => {
                let (vpc_idx, _) = CHAR_SELECT_ORDER[state.char_select_cursor % 3];
                state.char_idx = vpc_idx;
                state.max_hp = assets.dialogue.max_hp_for_char(vpc_idx);
                state.hp = state.max_hp;
                state.reset_new_game(assets);
                state.mode = Mode::World;
            }
            joystick::JoyAction::Secondary => {
                state.intro_started = Instant::now() - Duration::from_millis(intro::MENU_START_MS as u64);
                state.mode = Mode::Title;
            }
            _ => {}
        },
        Mode::TvTitle => {
            if action == joystick::JoyAction::Primary {
                state.mode = Mode::World;
            }
        }
        Mode::World => {
            if !matches!(state.panel, ActivePanel::None) {
                match action {
                    joystick::JoyAction::Primary => handle_panel_key(Keycode::Return, Mod::NOMOD, state, assets, game_dir),
                    joystick::JoyAction::Secondary => handle_panel_key(Keycode::Escape, Mod::NOMOD, state, assets, game_dir),
                    _ => {}
                }
            } else {
                match action {
                    joystick::JoyAction::Primary => state.player_attack(assets),
                    joystick::JoyAction::Secondary => state.panel = ActivePanel::JoystickIconMenu { selected: 0 },
                    joystick::JoyAction::Get => state.pickup_nearby_item(assets),
                    joystick::JoyAction::Talk => state.open_talk(assets),
                    joystick::JoyAction::Inventory => state.open_inventory(),
                    joystick::JoyAction::Examine => state.open_examine(assets),
                    joystick::JoyAction::Use => state.open_use(assets),
                    joystick::JoyAction::Options => state.open_options(),
                }
            }
        }
    }
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
