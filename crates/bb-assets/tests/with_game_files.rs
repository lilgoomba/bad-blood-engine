//! Integration tests against a user-supplied Bad Blood DOS installation.
//!
//! Skips automatically when BB_GAME_DIR is not set so CI runs cleanly without
//! any original game files.

use bb_assets::font::Font8x8;
use bb_assets::gamedir::GameDir;
use bb_assets::map::{terrain, WorldMap};
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;
use bb_assets::world::{try_step, BuildingData, Direction, InitialState, PlayerPos, StepOutcome};
use std::path::Path;

fn game_dir() -> Option<GameDir> {
    let dir = std::env::var("BB_GAME_DIR").ok()?;
    if dir.is_empty() {
        return None;
    }
    Some(GameDir::open(Path::new(&dir)).expect("BB_GAME_DIR should be a valid Bad Blood DOS folder"))
}

#[test]
fn decodes_palettes_font_and_shapes() {
    let Some(dir) = game_dir() else { return };

    let vpal = Palette::from_lzw(&dir.read_file("VPAL.C00").unwrap()).unwrap();
    assert_eq!(vpal.color(0), [0, 0, 0]);

    let tpal = Palette::from_iff_pbm(&dir.read_file("TITLEPAL.VGA").unwrap()).unwrap();
    assert_eq!(tpal.rgb.len(), 256);

    let _font = Font8x8::from_lzw(&dir.read_file("FON.C00").unwrap()).unwrap();

    let title0 = ShapeTable::from_lzw(&dir.read_file("TITLE0.SHP").unwrap()).unwrap();
    assert_eq!(title0.len(), 8);
    let s0 = title0.decode(0).unwrap();
    assert_eq!((s0.width, s0.height), (320, 200));

    let hud = ShapeTable::from_lzw(&dir.read_file("VBBB.C00").unwrap()).unwrap();
    assert_eq!(hud.len(), 1);
    let h0 = hud.decode(0).unwrap();
    assert_eq!((h0.width, h0.height), (320, 200));

    for pc in ["VPC.C00", "VPC.C01", "VPC.C02"] {
        let tbl = ShapeTable::from_lzw(&dir.read_file(pc).unwrap()).unwrap();
        assert_eq!(tbl.len(), 73);
        let _ = tbl.decode(0).unwrap();
    }
}

#[test]
fn decodes_all_three_world_maps() {
    let Some(dir) = game_dir() else { return };
    for layer in 0..=2u8 {
        let map = WorldMap::load(&dir, layer).unwrap();
        assert_eq!(map.map_blocks.len(), 4096);
        assert_eq!(map.blocks.len(), 768 * 16);
        assert_eq!(map.tiles.len(), 1280 * 16);
        assert_eq!(map.cells.len(), 1280 * 64);
    }
}

#[test]
fn collision_building_exit_and_layer_transitions() {
    let Some(dir) = game_dir() else { return };
    let maps = [WorldMap::load(&dir, 0).unwrap(), WorldMap::load(&dir, 1).unwrap(), WorldMap::load(&dir, 2).unwrap()];
    let buildings = BuildingData::load(&dir).unwrap();
    assert!(buildings.entrances.len() >= 100);
    assert!(buildings.hut(4).is_some());
    assert!(buildings.hut(27).is_some());
    assert!(buildings.hut(46).is_some());

    // Original starting state from GAM.099: C00, cell (777, 390), inside Hut #4
    let start = InitialState::load_or_default(&dir);
    assert_eq!((start.map_layer, start.cell_x, start.cell_y, start.building_id), (0, 777, 390, Some(4)));

    // Walking East inside Hut #4 must hit the solid east wall (TYPE & 0x0001)
    let mut pos = PlayerPos::from(start);
    let mut hit_wall = false;
    for _ in 0..10 {
        if let StepOutcome::Blocked { flags, .. } = try_step(&mut pos, Direction::East, &maps, &buildings) {
            assert_ne!(flags & terrain::SOLID, 0);
            hit_wall = true;
            break;
        }
    }
    assert!(hit_wall, "expected to collide with Hut #4 east wall");

    // Walking South from starting position (777, 390) exits Hut #4 through its TYPE & 0x0010 doorway
    let mut pos = PlayerPos::from(start);
    let mut exited = false;
    for _ in 0..10 {
        if try_step(&mut pos, Direction::South, &maps, &buildings) == StepOutcome::ExitedBuilding {
            exited = true;
            break;
        }
    }
    assert!(exited, "expected to exit Hut #4 through south doorway");
    assert_eq!(pos.building_id, None);

    // Layer transition C00 -> C01 (walking North into portal zone [76..82, 619..622))
    let mut pos = PlayerPos { layer: 0, cell_x: 78, cell_y: 623, building_id: None, floor: 0 };
    let mut entered_c01 = false;
    for _ in 0..4 {
        if let StepOutcome::TransitionedLayer(p) = try_step(&mut pos, Direction::North, &maps, &buildings) {
            assert_eq!(p.dst_layer, 1);
            assert_eq!((pos.layer, pos.cell_x, pos.cell_y), (1, 125, 233));
            entered_c01 = true;
            break;
        }
    }
    assert!(entered_c01, "expected C00 -> C01 transition");

    // Layer transition C01 -> C00 (walking South from (125, 233) into portal zone [119..131, 235..240))
    let mut returned_c00 = false;
    for _ in 0..4 {
        if let StepOutcome::TransitionedLayer(p) = try_step(&mut pos, Direction::South, &maps, &buildings) {
            assert_eq!(p.dst_layer, 0);
            assert_eq!((pos.layer, pos.cell_x, pos.cell_y), (0, 77, 623));
            returned_c00 = true;
            break;
        }
    }
    assert!(returned_c00, "expected C01 -> C00 transition");

    // Layer transition C00 Hut #27 -> C02 -> C00 Hut #27
    let mut pos = PlayerPos { layer: 0, cell_x: 929, cell_y: 874, building_id: Some(27), floor: 0 };
    let mut entered_c02 = false;
    for _ in 0..5 {
        if let StepOutcome::TransitionedLayer(p) = try_step(&mut pos, Direction::West, &maps, &buildings) {
            assert_eq!(p.dst_layer, 2);
            assert_eq!((pos.layer, pos.cell_x, pos.cell_y, pos.building_id), (2, 983, 942, None));
            entered_c02 = true;
            break;
        }
    }
    assert!(entered_c02, "expected C00 Hut #27 -> C02 transition");

    let mut returned_hut27 = false;
    for _ in 0..5 {
        if let StepOutcome::TransitionedLayer(p) = try_step(&mut pos, Direction::West, &maps, &buildings) {
            assert_eq!(p.dst_layer, 0);
            assert_eq!((pos.layer, pos.cell_x, pos.cell_y, pos.building_id), (0, 929, 877, Some(27)));
            returned_hut27 = true;
            break;
        }
    }
    assert!(returned_hut27, "expected C02 -> C00 Hut #27 transition");
}

#[test]
fn decodes_gam_gen_vday_vpep_vobj_vmon() {
    let Some(dir) = game_dir() else { return };

    // GAM.099 + GAM.000..002
    let gs = bb_assets::gam::GameState::load_initial(&dir).unwrap();
    assert_eq!(gs.world_items.len(), 157);
    assert_eq!(gs.npcs.len(), 146);
    assert_eq!(gs.active_entities.len(), 16);
    assert_eq!(gs.item_types.len(), 36);
    assert_eq!(gs.item_templates.len(), 29);
    assert_eq!(gs.triggers.len(), 16);
    assert_eq!(gs.day_phase, bb_assets::gam::DayPhase::Night);
    assert_eq!((gs.player().cell_x, gs.player().cell_y, gs.player().building_id), (777, 390, Some(4)));
    let ground_items = gs.world_items.iter().filter(|it| it.is_on_ground()).count();
    assert!(ground_items > 20, "expected ground items in GAM.099, got {ground_items}");
    let present_npcs = gs.npcs.iter().filter(|n| n.is_present()).count();
    assert!(present_npcs > 100, "expected >100 present NPCs, got {present_npcs}");

    for slot in 0..=2u8 {
        if let Ok(s) = bb_assets::gam::GameState::load(&dir, slot) {
            assert_eq!(s.npcs.len(), 146);
            assert_eq!(s.world_items.len(), 157);
        }
    }

    // GEN.000
    let gen = bb_assets::gen::MonsterGenTable::load(&dir).unwrap();
    assert_eq!(gen.regions.len(), 40);
    let (reg_idx, reg) = gen.region_at(0, 100, 100).expect("region 0 covers (100,100)");
    assert_eq!(reg_idx, 0);
    assert!(reg.day_max_monsters > 0);
    assert!(gen.pick_monster_type(0, false, 0).is_some());
    assert!(gen.pick_monster_type(0, true, 50).is_some());

    // VDAY.C00..03
    for i in 0..=3 {
        let tbl = ShapeTable::from_lzw(&dir.read_file(&format!("VDAY.C0{i}")).unwrap()).unwrap();
        assert_eq!(tbl.len(), 1);
        let s = tbl.decode(0).unwrap();
        assert_eq!(s.width, 320);
        assert!((128..=130).contains(&s.height));
    }

    // VPEP.C00..01, VOBJ.C00, VMON.C00..26
    let vpep0 = ShapeTable::from_lzw(&dir.read_file("VPEP.C00").unwrap()).unwrap();
    let vpep1 = ShapeTable::from_lzw(&dir.read_file("VPEP.C01").unwrap()).unwrap();
    assert_eq!(vpep0.len(), 55);
    assert_eq!(vpep1.len(), 54);
    let vobj = ShapeTable::from_lzw(&dir.read_file("VOBJ.C00").unwrap()).unwrap();
    assert_eq!(vobj.len(), 36);
    for m in 0..=26u8 {
        let vmon = ShapeTable::from_lzw(&dir.read_file(&format!("VMON.C{m:02}")).unwrap()).unwrap();
        assert!(vmon.len() >= 10, "VMON.C{m:02} had only {} shapes", vmon.len());
    }
}

#[test]
fn decodes_messages_dialogue_db_and_vbot() {
    let Some(dir) = game_dir() else { return };
    let msgs = bb_assets::msg::MessageTable::load(&dir).expect("MSG.C00 + MSG.001");
    assert_eq!(msgs.ui_strings.len(), bb_assets::msg::MSG_SPLIT_ID);
    assert!(msgs.dialogue_strings.len() >= 250);
    assert!(msgs.get(0).is_some());
    assert!(msgs.get(bb_assets::msg::MSG_SPLIT_ID).is_some());

    let dlg = bb_assets::msg::DialogueDb::load(&dir).expect("GAME.EXE dialogue tables");
    assert_eq!(dlg.npcs.len(), bb_assets::msg::NUM_DIALOGUE_NPCS);
    assert_eq!(dlg.npc_name(0).as_deref(), Some("the Himukk"));
    assert!(dlg.npcs[0].mission_msg.is_some());
    assert!(dlg.npcs[0].chitchat_msg.is_some());
    assert!(!dlg.npcs[0].topics.is_empty());
    assert_eq!(dlg.max_hp_for_char(0), 25);
    assert_eq!(dlg.max_hp_for_char(1), 30);
    assert_eq!(dlg.max_hp_for_char(2), 20);
    assert_eq!(dlg.vbot_empty_rows(2, 20), 0);
    assert_eq!(dlg.vbot_empty_rows(2, 10), 47);

    let vwin = bb_assets::msg::VWinTiles::load(&dir).expect("VWIN.C00");
    assert_eq!(vwin.count, 83);

    let vbot = ShapeTable::from_lzw(&dir.read_file("VBOT.C00").unwrap()).unwrap();
    assert_eq!(vbot.len(), 2);
}

#[test]
fn story_gates_portals_and_locked_doors() {
    let Some(dir) = game_dir() else { return };
    let maps = [WorldMap::load(&dir, 0).unwrap(), WorldMap::load(&dir, 1).unwrap(), WorldMap::load(&dir, 2).unwrap()];
    let buildings = BuildingData::load(&dir).unwrap();
    let gam = dir.read_file("GAM.099").unwrap();
    let mut story = bb_assets::world::StoryState::from_gam(&gam);
    assert!(!story.zone_is_active(2));
    assert!(story.zone_is_active(15));

    let mut pos = PlayerPos { layer: 0, cell_x: 78, cell_y: 623, building_id: None, floor: 0 };
    for _ in 0..4 {
        let _ = bb_assets::world::try_step_story(&mut pos, Direction::North, &maps, &buildings, Some(&story));
    }
    assert_eq!(pos.layer, 0, "crater portal starts inactive");

    story.apply_event(5);
    let mut pos = PlayerPos { layer: 0, cell_x: 78, cell_y: 623, building_id: None, floor: 0 };
    let mut entered = false;
    for _ in 0..4 {
        if let StepOutcome::TransitionedLayer(_) = bb_assets::world::try_step_story(&mut pos, Direction::North, &maps, &buildings, Some(&story)) {
            entered = true;
        }
    }
    assert!(entered, "event 5 activates crater portal");

    let mut pos = PlayerPos { layer: 2, cell_x: 722, cell_y: 851, building_id: None, floor: 0 };
    let outcome = bb_assets::world::try_step_story(&mut pos, Direction::North, &maps, &buildings, Some(&story));
    assert!(matches!(outcome, StepOutcome::LockedDoor(_)), "underground door starts locked, got {outcome:?}");

    story.has_key = true;
    let mut pos = PlayerPos { layer: 2, cell_x: 722, cell_y: 851, building_id: None, floor: 0 };
    let outcome = bb_assets::world::try_step_story(&mut pos, Direction::North, &maps, &buildings, Some(&story));
    assert!(matches!(outcome, StepOutcome::UnlockedWithKey(_)), "key opens locked door, got {outcome:?}");
}

#[test]
fn dialogue_tables_unlock_topics_and_queue_events() {
    let Some(dir) = game_dir() else { return };
    let db = bb_assets::msg::DialogueDb::load(&dir).unwrap();
    // NPC 33 entry 103: topic "the Next Fire" (0x9a), unlocks "the Sub Way" (0x9b), event 6.
    let guard = &db.npcs[33];
    let rule = guard.topics.iter().find(|r| r.topic_idx == 0x9a).expect("NPC 33 topic");
    assert_eq!(rule.unlock_topic, Some(0x9b));
    assert_eq!(rule.event_id, Some(6));
    assert!(rule.forget_topic);

    // Latest news for NPC 0 teaches "the Oracle" (118) and queues event 0.
    assert_eq!(db.npcs[0].mission_unlock, Some(118));
    assert_eq!(db.npcs[0].mission_event, Some(0));
    // NPC 30 and 31 latest news queue event 5; NPC 41 queues event 7.
    assert_eq!(db.npcs[30].mission_event, Some(5));
    assert_eq!(db.npcs[31].mission_event, Some(5));
    assert_eq!(db.npcs[41].mission_event, Some(7));

    let gam = dir.read_file("GAM.099").unwrap();
    let story = bb_assets::world::StoryState::from_gam(&gam);
    assert_eq!(story.entrance80_flag, 0xff);
    assert_eq!(story.sealed_entrance, 68);
    assert!(!story.has_key);
}

#[test]
fn combat_tables_and_death_hooks_match_game_exe() {
    let Some(dir) = game_dir() else { return };
    let combat = bb_assets::combat::CombatTables::load(&dir).expect("load combat tables from GAME.EXE");
    assert!(combat.death_prompt.contains("Dead"), "death prompt: {:?}", combat.death_prompt);
    // Player stats: Dekker 25/2 (wimp def 3), Varigg 30/4 (wimp def 5), Jakka 20/1 (wimp def 2)
    assert_eq!(combat.player_stats(0, false).max_hp, 25);
    assert_eq!(combat.player_stats(1, false).max_hp, 30);
    assert_eq!(combat.player_stats(2, false).max_hp, 20);
    assert_eq!(combat.player_stats(0, false).defense, 2);
    assert_eq!(combat.player_stats(0, true).defense, 3);
    // Monster 0 Warrior HP 10 -> Wimp HP 8
    assert_eq!(combat.stats(0, false).max_hp, 10);
    assert_eq!(combat.stats(0, true).max_hp, 8);

    // Weapon templates from GAM.099: template 2 is Jakka's Eye Beam (ranged, unlimited ammo, VMIS 40)
    let mut gam = bb_assets::gam::GameState::load_initial(&dir).expect("load GAM.099");
    let eye_beam = bb_assets::combat::WeaponTemplate::from_raw(&gam.item_templates[2]);
    assert!(!eye_beam.is_melee());
    assert!(!eye_beam.uses_ammo);
    assert_eq!(eye_beam.vmis_base, 40);
    assert_eq!(eye_beam.range_cells, 8);

    // Roster 88 owns key item (noun 0x33, item type 22); killing roster 88 drops it on the ground.
    let gam_raw = dir.read_file("GAM.099").unwrap();
    let mut story = bb_assets::world::StoryState::from_gam(&gam_raw);
    let key_idx = gam.world_items.iter().position(|w| w.owner == 88 && w.item_type == 22).expect("roster 88 carries key item 22");
    let dropped = bb_assets::combat::apply_npc_death(88, 100, 200, None, 0, 1, 0, &mut gam.npcs, &mut gam.world_items, &mut story);
    assert!(dropped >= 1);
    assert!(gam.world_items[key_idx].is_on_ground());
    assert_eq!((gam.world_items[key_idx].cell_x, gam.world_items[key_idx].cell_y), (100, 200));
    assert_eq!(gam.npcs[88].respawn_timer, -2);

    // Killing roster 112 sets entrance80_flag to 0xfe and unlocks entrance 80.
    assert_eq!(story.entrance80_flag, 0xff);
    bb_assets::combat::apply_npc_death(112, 10, 20, None, 0, 0, 0, &mut gam.npcs, &mut gam.world_items, &mut story);
    assert_eq!(story.entrance80_flag, 0xfe);
    assert_eq!(gam.npcs[112].respawn_timer, -2);
}
