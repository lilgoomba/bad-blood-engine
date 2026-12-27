# Roadmap

This tracks the staged path from the initial asset/rendering foundation to a playable *Bad Blood* (1990, MS-DOS) remake engine. Defaults will preserve the original DOS game behavior; optional quality-of-life features come later.

## Phase 1 — Asset Pipeline & World Viewer (Current: 0.1.0-alpha.1)

- [x] Origin Systems LZW decompressor (9–12-bit LSB-first)
- [x] VGA palette loaders (`VPAL.C00`, `TITLEPAL.VGA`, `INTROPAL.VGA`)
- [x] Origin `.SHP` RLE container and sprite decoder
- [x] `FON.C00` 8×8 bitmap font loader
- [x] 4-level world map loader (`MAP` → `BLX` → `TIL` → `VCELL` + `TYPE`) for layers `C00`, `C01`, `C02`
- [x] SDL2 front-end (`bb`) and map viewer (`bbview`) with `--screenshot` capture
- [x] Case-insensitive bring-your-own-game-files discovery

## Phase 2 — Entities, Collision & World State

- [ ] Decode `TYPE.C00..C02` terrain passability, water/hazard, door, and transition flags
- [ ] Decode `GAM.000..002, 099` (14,655-byte initial/save state records: player position, stats, inventory, entity states)
- [ ] Decode `GEN.000`, `BLD.000`, `HUT.000`, and `THG.DAT` (world object, building, hut, and portal tables)
- [ ] Render NPCs (`VPEP.C00..01`), monsters (`VMON.C00..26, 99`), and items (`VOBJ.C00`) on the map with directional animation
- [ ] Implement tile collision, building/hut entry transitions between layers `C00` / `C01` / `C02`, and day/night cycle (`VDAY.C00..03`)

## Phase 3 — Core Gameplay Loop

- [ ] Character selection flow (Vartak, Jak, Dekker) and HUD status gauges (`VBOT.C00` bottle meter, inventory, examine, use)
- [ ] Dialogue & message decoder for `MSG.C00` (UI strings) and `MSG.001` (NPC conversations)
- [ ] Real-time / action-RPG combat, melee/ranged projectiles (`VMIS.C00`), explosions (`VEXP.C00`), and enemy AI
- [ ] Save/load compatibility with original `GAM.00x` save slots

## Phase 4 — Audio, Cutscenes & Polish

- [ ] Full intro, credits, and ending sequences (`INTRO.CON`, `INTRO.SHP`, `CREDITS.SHP`, `END.SHP`)
- [ ] Music & SFX playback (`*.MID`, `*.M`, `MUS.C00..02`, `SND.000`, `MDRV.C00..05`)
- [ ] Linux AppImage and portable Windows x64 release testing
- [ ] Optional quality-of-life improvements (key remapping, controller support, optional automap)
