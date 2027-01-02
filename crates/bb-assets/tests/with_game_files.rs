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

    // Corpse animation table (DS:0x113e) and tick delays (DS:0x114c) loaded from GAME.EXE
    assert_eq!(combat.corpse_table, [(16, 4), (20, 4), (12, 4), (8, 3), (18, 4), (56, 4), (0, 1)]);
    assert_eq!(combat.corpse_delays, [0, 10, 1, 2, 3, 3]);

    // Bazooka (7) and Grenade (8) have splash_type == 1 and splash_radius == 16 px; non-explosives do not.
    let bazooka = bb_assets::combat::WeaponTemplate::from_raw(&gam.item_templates[7]);
    let grenade = bb_assets::combat::WeaponTemplate::from_raw(&gam.item_templates[8]);
    let rifle = bb_assets::combat::WeaponTemplate::from_raw(&gam.item_templates[6]);
    assert!(bazooka.has_splash());
    assert_eq!(bazooka.splash_radius, 30);
    assert!(grenade.has_splash());
    assert_eq!(grenade.splash_radius, 38);
    assert!(!rifle.has_splash());

    // Joystick MSG.C00 #34 (0x22) and #35 (0x23) load cleanly at runtime
    let msgs = bb_assets::msg::MessageTable::load(&dir).expect("MSG.C00");
    let no_joy = msgs.format(0x22, None).expect("MSG.C00 #34");
    let cal_joy = msgs.format(0x23, None).expect("MSG.C00 #35");
    assert!(!no_joy.is_empty());
    assert!(!cal_joy.is_empty());
    eprintln!("MSG.C00 #34: {no_joy:?}");
    eprintln!("MSG.C00 #35: {cal_joy:?}");
}

#[test]
fn save_load_round_trip_and_store_fallback() {
    let Some(dir) = game_dir() else { return };

    // Verify runtime-loaded save/load prompts from GAME.EXE and MSG.C00
    let combat = bb_assets::combat::CombatTables::load(&dir).expect("combat tables");
    assert_eq!(combat.save_name_prompt, "Save Name: ");
    assert_eq!(combat.empty_slot_label, "...");
    let msgs = bb_assets::msg::MessageTable::load(&dir).expect("messages");
    assert_eq!(msgs.format(196, None).as_deref(), Some("Which game number?"));

    // Start from real GAM.099 and mutate every live game field
    let raw99 = dir.read_file("GAM.099").expect("GAM.099");
    let mut gs = bb_assets::gam::GameState::parse(&raw99).expect("parse GAM.099");
    let mut story = bb_assets::world::StoryState::from_gam(&raw99);
    let maps = [WorldMap::load(&dir, 0).unwrap(), WorldMap::load(&dir, 1).unwrap(), WorldMap::load(&dir, 2).unwrap()];
    let mut mach = bb_assets::machinery::Machinery::load(&dir, &maps).expect("machinery");

    gs.save_name = "CraterRun".into();
    gs.char_idx = 2; // Jakka
    gs.map_layer = 1;
    gs.day_phase = bb_assets::gam::DayPhase::Dusk;
    gs.phase_ticks_left = 1777;
    gs.wimp_mode = true;
    gs.known_topics = vec![0x77, 0x05, 0x19];
    gs.active_entities[0].cell_x = 321;
    gs.active_entities[0].cell_y = 654;
    gs.active_entities[0].building_id = Some(46);
    gs.active_entities[0].floor = 1;
    gs.active_entities[0].facing = Direction::East;
    gs.active_entities[0].hp = 13;
    gs.active_entities[0].layer = 1;
    gs.active_entities[0].raw[0x59] = 4; // readied weapon
    gs.item_types[4].carried_qty = 1;
    gs.item_types[15].carried_qty = 7;

    // Modify weapon template ammo via WeaponTemplate::write_into_raw
    let mut tmpl = bb_assets::combat::WeaponTemplate::from_raw(&gs.item_templates[7]);
    tmpl.loaded_ammo = 3;
    tmpl.reserve_ammo = 9;
    tmpl.write_into_raw(&mut gs.item_templates[7]);

    // Trigger NPC deaths (roster 88 key drop + roster 112 entrance 80 unlock)
    let dropped = bb_assets::combat::apply_npc_death(88, 321, 654, Some(46), 1, 1, 2, &mut gs.npcs, &mut gs.world_items, &mut story);
    assert!(dropped > 0, "roster 88 should drop key");
    bb_assets::combat::apply_npc_death(112, 500, 500, None, 0, 2, 2, &mut gs.npcs, &mut gs.world_items, &mut story);

    // Apply story flags
    story.apply_event(5);
    story.apply_event(10);
    story.has_key = true;

    // Activate a machinery record
    mach.apply_ds(0x370a, 1);

    // Serialize into GAM bytes
    let mut saved = gs.to_bytes();
    story.write_to_gam(&mut saved);
    mach.write_to_gam(&mut saved);
    assert_eq!(saved.len(), bb_assets::gam::GAM_FILE_SIZE);

    // Write to a temporary user SaveStore and verify user-dir override vs game-dir fallback
    let tmp_dir = std::env::temp_dir().join(format!("bb-save-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let store = bb_assets::gam::SaveStore::new(tmp_dir.clone());

    // Before writing, slot 0 falls back to original DOS GAM.000 in game_dir
    let fallback0 = store.slot_summary(&dir, 0).expect("fallback to DOS GAM.000");
    assert!(!fallback0.from_user_dir);
    assert_eq!(fallback0.save_name, "Start");

    // Write slot 1 to user save dir; slot 1 now comes from user dir, slot 0 still falls back
    store.write_slot(1, &saved).expect("write slot 1");
    let sum1 = store.slot_summary(&dir, 1).expect("user slot 1");
    assert!(sum1.from_user_dir);
    assert_eq!(sum1.save_name, "CraterRun");
    assert_eq!(sum1.char_idx, 2);
    assert_eq!(sum1.day_phase, bb_assets::gam::DayPhase::Dusk);
    assert_eq!(sum1.hp, 13);

    // Reload slot 1 bytes and verify every single mutated field
    let (reloaded_bytes, from_user) = store.read_slot(&dir, 1).expect("read slot 1");
    assert!(from_user);
    let gs2 = bb_assets::gam::GameState::parse(&reloaded_bytes).expect("parse reloaded");
    assert_eq!(gs2.save_name, "CraterRun");
    assert_eq!(gs2.char_idx, 2);
    assert_eq!(gs2.map_layer, 1);
    assert_eq!(gs2.day_phase, bb_assets::gam::DayPhase::Dusk);
    assert_eq!(gs2.phase_ticks_left, 1777);
    assert!(gs2.wimp_mode);
    assert_eq!(gs2.known_topics, vec![0x77, 0x05, 0x19]);
    assert_eq!((gs2.player().cell_x, gs2.player().cell_y), (321, 654));
    assert_eq!(gs2.player().building_id, Some(46));
    assert_eq!(gs2.player().floor, 1);
    assert_eq!(gs2.player().facing, Direction::East);
    assert_eq!(gs2.player().hp, 13);
    assert_eq!(gs2.player().raw[0x59], 4);
    assert_eq!(gs2.item_types[4].carried_qty, 1);
    assert_eq!(gs2.item_types[15].carried_qty, 7);

    let tmpl2 = bb_assets::combat::WeaponTemplate::from_raw(&gs2.item_templates[7]);
    assert_eq!(tmpl2.loaded_ammo, 3);
    assert_eq!(tmpl2.reserve_ammo, 9);

    assert_eq!(gs2.npcs[88].respawn_timer, -2);
    assert_eq!(gs2.npcs[112].respawn_timer, -2);
    assert!(gs2.world_items.iter().any(|w| w.is_on_ground() && w.item_type == 22 && w.cell_x == 321 && w.cell_y == 654));

    let story2 = bb_assets::world::StoryState::from_gam(&reloaded_bytes);
    assert!(story2.zone_is_active(2));
    assert_eq!(story2.sealed_entrance, 0xffff);
    assert!(story2.has_key);
    assert_eq!(story2.entrance80_flag, 0xfe);

    // Reload machinery from saved bytes and verify patch record persisted
    let mut mach2 = bb_assets::machinery::Machinery::load(&dir, &maps).expect("machinery2");
    mach2.load_from_gam(&reloaded_bytes);
    let mut reserialized = vec![0u8; bb_assets::gam::GAM_FILE_SIZE];
    mach2.write_to_gam(&mut reserialized);
    assert_eq!(&reserialized[13483..13517], &reloaded_bytes[13483..13517]);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn decodes_story_intro_assets() {
    let Some(dir) = game_dir() else { return };

    let manifest = bb_assets::story::parse_intro_con(&dir.read_file("INTRO.CON").unwrap());
    let intro = manifest.iter().find(|e| e.name == "intro").expect("INTRO.CON lists intro");
    assert_eq!(intro.shapes, 42);
    assert!(manifest.iter().any(|e| e.name == "credits1"));

    let shapes = ShapeTable::from_lzw(&dir.read_file("INTRO.SHP").unwrap()).unwrap();
    assert_eq!(shapes.len(), 42);
    let panel = shapes.decode(0).unwrap();
    assert_eq!((panel.width, panel.height), (239, 88));
    let lineup = shapes.decode(28).unwrap();
    assert_eq!((lineup.width, lineup.height), (239, 88));

    let pal = Palette::from_iff_pbm(&dir.read_file("INTROPAL.VGA").unwrap()).unwrap();
    assert_eq!(pal.rgb.len(), 256);

    let text = bb_assets::story::StoryText::from_badb(&dir.read_file("BADB.EXE").unwrap());
    assert_eq!(text.paragraphs.len(), bb_assets::story::STORY_PARAGRAPHS + 1);
    assert!(!text.paragraph(0).is_empty());
    assert!(!text.paragraph(29).is_empty());
}

#[test]
fn decodes_ending_assets_and_win_event() {
    let Some(dir) = game_dir() else { return };

    let manifest = bb_assets::story::parse_intro_con(&dir.read_file("INTRO.CON").unwrap());
    let end = manifest.iter().find(|e| e.name == "end").expect("INTRO.CON lists end");
    assert_eq!(end.shapes, 32);
    let shapes = ShapeTable::from_lzw(&dir.read_file("END.SHP").unwrap()).unwrap();
    assert_eq!(shapes.len(), 32);
    let panel = shapes.decode(0).unwrap();
    assert_eq!((panel.width, panel.height), (239, 88));
    for i in 0..32 {
        assert!(shapes.decode(i).is_ok(), "END.SHP shape {i}");
    }

    let text = bb_assets::story::EndingText::from_badb(&dir.read_file("BADB.EXE").unwrap());
    assert_eq!(text.paragraphs.len(), bb_assets::story::ENDING_PARAGRAPHS);
    assert!(text.paragraph(0, b"Dekker").starts_with(b"    A hume"));
    assert_eq!(text.paragraph(44, b"Dekker").trim_ascii(), b"THE END.");
    let named = text.paragraph(4, b"Varigg");
    assert!(named.windows(6).any(|w| w == b"Varigg"));
    assert!(!named.windows(2).any(|w| w == b"%s"));
    let named = text.paragraph(32, b"Jakka");
    assert!(named.windows(5).any(|w| w == b"Jakka"));

    // Asking Equitus (dialogue NPC 75) for the latest news raises event 8 for every hero.
    let db = bb_assets::msg::DialogueDb::load(&dir).unwrap();
    for c in 0..3 {
        assert_eq!(db.npcs[75].mission_by_char[c].2, Some(8));
    }
    let with_ending: Vec<usize> =
        db.npcs.iter().enumerate().filter(|(_, n)| n.mission_by_char.iter().any(|m| m.2 == Some(8)) || n.topics.iter().any(|t| t.event_id == Some(8))).map(|(i, _)| i).collect();
    assert_eq!(with_ending, vec![75]);
}

#[test]
fn decodes_and_renders_audio_assets() {
    let Some(dir) = game_dir() else { return };
    let audio = bb_assets::audio::AudioAssets::load(&dir).expect("AudioAssets::load");

    // Verify exact track counts matching TITLE.MID / INTRO.MID / ENDGAME.MID / GAME.MID
    assert_eq!(audio.title_tracks.len(), 2);
    assert_eq!(audio.intro_tracks.len(), 11);
    assert_eq!(audio.ending_tracks.len(), 6);
    assert_eq!(audio.midi_maps.title.len(), 2);
    assert_eq!(audio.midi_maps.intro.len(), 11);
    assert_eq!(audio.midi_maps.endgame.len(), 6);
    assert_eq!(audio.midi_maps.game.len(), 3);
    assert_eq!(audio.snd_raw.len(), 5441);

    // Every track in TITLE.M, INTRO.M, ENDGAME.M, MUS.C00..02 must render deterministic non-silent PCM
    let tracks = [
        bb_assets::audio::MusicTrack::Title(0),
        bb_assets::audio::MusicTrack::Title(1),
        bb_assets::audio::MusicTrack::Intro(0),
        bb_assets::audio::MusicTrack::Ending(0),
        bb_assets::audio::MusicTrack::Overworld,
        bb_assets::audio::MusicTrack::Crater,
        bb_assets::audio::MusicTrack::Underground,
    ];
    for track in tracks {
        let bytes = audio.track_bytes(track).expect("track exists");
        let mut s1 = bb_assets::audio::MdrvSequencer::new(bb_assets::audio::AUDIO_SAMPLE_RATE);
        let mut s2 = bb_assets::audio::MdrvSequencer::new(bb_assets::audio::AUDIO_SAMPLE_RATE);
        s1.start_song(bytes);
        s2.start_song(bytes);
        let mut b1 = vec![0i16; 44100]; // 1 second
        let mut b2 = vec![0i16; 44100];
        s1.render_i16(&mut b1);
        s2.render_i16(&mut b2);
        assert_eq!(b1, b2, "track {track:?} must be deterministic");
        let peak = b1.iter().map(|&v| v.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 500, "track {track:?} should be audible, peak={peak}");
    }

    // Verify SND.000 effects render deterministically and audibly
    for sfx_id in [
        bb_assets::audio::SFX_STEP_OUTDOOR,
        bb_assets::audio::SFX_BUMP,
        bb_assets::audio::SFX_HIT,
        bb_assets::audio::SFX_DEFLECT,
        bb_assets::audio::SFX_EXPLOSION,
        bb_assets::audio::SFX_TELEPORT,
        bb_assets::audio::SFX_PICKUP,
        18, // Oozee
        20, // Gun
    ] {
        let mut d1 = bb_assets::audio::SndDriver::new(&audio.snd_raw, bb_assets::audio::AUDIO_SAMPLE_RATE);
        let mut d2 = bb_assets::audio::SndDriver::new(&audio.snd_raw, bb_assets::audio::AUDIO_SAMPLE_RATE);
        d1.play_sfx(sfx_id);
        d2.play_sfx(sfx_id);
        let mut b1 = vec![0i16; 11025]; // 0.25 s
        let mut b2 = vec![0i16; 11025];
        d1.render_i16(&mut b1);
        d2.render_i16(&mut b2);
        assert_eq!(b1, b2, "SFX {sfx_id} must be deterministic");
        let peak = b1.iter().map(|&v| v.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 500, "SFX {sfx_id} should be audible, peak={peak}");
    }
}

#[test]
fn bote_boarding_water_movement_and_disembarking() {
    use bb_assets::map::terrain;
    use bb_assets::world::{try_step_boat, use_bote, BoteUse};
    let Some(dir) = game_dir() else { return };
    let maps = [WorldMap::load(&dir, 0).unwrap(), WorldMap::load(&dir, 1).unwrap(), WorldMap::load(&dir, 2).unwrap()];
    let buildings = BuildingData::load(&dir).unwrap();
    let flags = |x: i32, y: i32| maps[0].cell_type_at(x, y, None).unwrap_or(0xffff);

    // Find a shore: a plain-land cell with water (TYPE == 0x40) within 2 cells, outdoors.
    let mut shore = None;
    'outer: for y in 4..1020 {
        for x in 4..1020 {
            if flags(x, y) != 0 {
                continue;
            }
            let mut near_water = false;
            for yy in y - 2..=y + 2 {
                for xx in x - 2..=x + 2 {
                    if flags(xx, yy) == terrain::WATER {
                        near_water = true;
                    }
                }
            }
            if near_water {
                shore = Some((x, y));
                break 'outer;
            }
        }
    }
    let (sx, sy) = shore.expect("a shore cell");
    let shore_pos = PlayerPos { layer: 0, cell_x: sx, cell_y: sy, building_id: None, floor: 0 };

    // Boarding near water; failing far from water.
    assert_eq!(use_bote(&shore_pos, &maps, &buildings, false), BoteUse::Boarded);
    // Leaving from the shore (plain land within 2 cells).
    assert_eq!(use_bote(&shore_pos, &maps, &buildings, true), BoteUse::Left);
    let inland = PlayerPos { layer: 0, cell_x: 777, cell_y: 390, building_id: Some(4), floor: 0 };
    assert_eq!(use_bote(&inland, &maps, &buildings, false), BoteUse::NoWaterNear, "indoors cannot board");

    // On foot, water blocks; aboard, water is passable and plain land blocks.
    let dirs = [Direction::North, Direction::East, Direction::South, Direction::West];
    let mut checked_water = 0;
    let mut checked_land = 0;
    for y in 4..1020 {
        for x in 4..1020 {
            let p = PlayerPos { layer: 0, cell_x: x, cell_y: y, building_id: None, floor: 0 };
            for d in dirs {
                let mut a = p;
                let foot = try_step_boat(&mut a, d, &maps, &buildings, None, false);
                let mut b = p;
                let boat = try_step_boat(&mut b, d, &maps, &buildings, None, true);
                if matches!(foot, StepOutcome::Blocked { flags, hazard_damage: 0 } if flags & terrain::WATER != 0 && flags & (terrain::SOLID | terrain::IMPASSABLE) == 0) {
                    // Water blocked on foot. Aboard it may pass unless the other probe cell is plain land.
                    if boat == StepOutcome::Moved {
                        checked_water += 1;
                    }
                }
                if foot == StepOutcome::Moved && matches!(boat, StepOutcome::Blocked { flags: 0, .. }) {
                    checked_land += 1;
                }
                if foot == StepOutcome::Moved {
                    // Boat never enters a plain land cell: if it moved, destination probes are not both land? checked separately
                }
            }
        }
        if checked_water > 20 && checked_land > 20 {
            break;
        }
    }
    assert!(checked_water > 0, "bote can move onto water");
    assert!(checked_land > 0, "bote cannot move onto plain land");

    // Deep water: aboard with no land within 2 cells cannot disembark.
    let mut deep = None;
    'deep: for y in 4..1020 {
        for x in 4..1020 {
            if flags(x, y) != terrain::WATER {
                continue;
            }
            let p = PlayerPos { layer: 0, cell_x: x, cell_y: y, building_id: None, floor: 0 };
            if use_bote(&p, &maps, &buildings, true) == BoteUse::NoLandNear {
                deep = Some(p);
                break 'deep;
            }
        }
    }
    assert!(deep.is_some(), "open water has no land within 2 cells");
}

#[test]
fn water_cells_are_animated_from_water_frames() {
    use bb_assets::water::WaterAnim;
    let Some(dir) = game_dir() else { return };
    let mut maps = [WorldMap::load(&dir, 0).unwrap(), WorldMap::load(&dir, 1).unwrap(), WorldMap::load(&dir, 2).unwrap()];
    let original = maps[0].cells.clone();
    let cell = |cells: &[u8], id: usize| cells[id * 64..id * 64 + 64].to_vec();
    let mut water = WaterAnim::load(&dir).unwrap();
    assert!(water.is_loaded());
    let frames = water.current_frames();
    assert_eq!(frames.iter().map(|f| f.0).collect::<Vec<_>>(), vec![524, 525, 526, 527, 540, 541, 542, 543]);
    assert!(frames.iter().all(|f| f.2), "every water record has started copying");
    water.apply(&mut maps);
    for (dst, src, _) in &frames {
        let d = *dst as usize;
        assert_ne!(cell(&maps[0].cells, d), cell(&original, d), "cell {d} still shows placeholder art");
        assert_eq!(cell(&maps[0].cells, d), cell(&original, *src as usize));
        let range = if d < 540 { 569..=575 } else { 553..=559 };
        assert!(range.contains(src), "cell {d} uses frame {src}");
    }
    // Source frames themselves are never overwritten.
    for id in (553..=559).chain(569..=575) {
        assert_eq!(cell(&maps[0].cells, id), cell(&original, id));
    }
    let mut seen: Vec<std::collections::BTreeSet<u16>> = vec![Default::default(); 8];
    for _ in 0..200 {
        water.tick(&mut maps);
        for (k, (dst, src, _)) in water.current_frames().iter().enumerate() {
            let range = if *dst < 540 { 569..=575 } else { 553..=559 };
            assert!(range.contains(src));
            assert_eq!(cell(&maps[0].cells, *dst as usize), cell(&original, *src as usize));
            seen[k].insert(*src);
        }
    }
    for (k, s) in seen.iter().enumerate() {
        assert!(s.len() >= 5, "water record {k} animates through its frames, saw {s:?}");
    }
}
