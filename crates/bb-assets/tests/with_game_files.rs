//! Integration tests against a user-supplied Bad Blood DOS installation.
//!
//! Skips automatically when BB_GAME_DIR is not set so CI runs cleanly without
//! any original game files.

use bb_assets::font::Font8x8;
use bb_assets::gamedir::GameDir;
use bb_assets::map::WorldMap;
use bb_assets::palette::Palette;
use bb_assets::shape::ShapeTable;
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
