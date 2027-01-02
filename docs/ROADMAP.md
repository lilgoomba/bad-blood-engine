# Roadmap

This tracks the staged path from the initial asset/rendering foundation to a playable *Bad Blood* (1990, MS-DOS) remake engine. Defaults will preserve the original DOS game behavior; optional quality-of-life features come later.

## Design Decisions

- **Populux TV game viewport**: Keep the current slightly larger game viewport inside the Populux TV frame (`198×118` at `(16, 16)` in logical 320×200 coordinates) rather than shrinking it to match the smaller original DOS viewport.
- **Optional frameless "full-view + HUD" mode** (0.1.0-alpha.12): `H` (or `--full-view`) removes the Populux TV frame and expands the playable viewport from `198×118` to the whole `320×200` logical screen. A compact HUD overlays the original `VBOT.C00` health bottle (with its bottle artwork from `VBBB.C00`) in the bottom-right corner and a small `FON.C00` status plate (character, time of day, and readied weapon) in the top-left corner. In this mode the camera is kept inside the map so no black bands appear past the map edge. The classic TV frame remains the default.
- **Smaller corner bottle and optional transparent text boxes** (0.1.0-alpha.13): in the frameless full-view + HUD mode the health bottle is scaled to half size and tucked into the bottom-right corner with a 4-pixel margin. `B` (or `--transparent-ui`) optionally makes the `VWIN.C00` text boxes transparent: the riveted border stays, the fill becomes about 62% black over the game view, and the text switches to light colors. Transparent boxes are off by default, and the classic frame and its bottle are unchanged.

## Packaging Policy

- **Pre-beta (alpha)**: Build and distribute **Linux x86_64 AppImage only**. No original game files are bundled.
- **Windows portable builds**: Deferred until beta. The Windows portable ZIP workflow (`.github/workflows/windows-portable.yml`) is manual-only (`workflow_dispatch`) and does not run automatically. The CI Windows compile/test check remains active without publishing release artifacts.

## Phase 1 — Asset Pipeline & World Viewer (0.1.0-alpha.1)

- [x] Origin Systems LZW decompressor (9–12-bit LSB-first)
- [x] VGA palette loaders (`VPAL.C00`, `TITLEPAL.VGA`, `INTROPAL.VGA`)
- [x] Origin `.SHP` RLE container and sprite decoder
- [x] `FON.C00` 8×8 bitmap font loader
- [x] 4-level world map loader (`MAP` → `BLX` → `TIL` → `VCELL` + `TYPE`) for layers `C00`, `C01`, `C02`
- [x] SDL2 front-end (`bb`) and map viewer (`bbview`) with `--screenshot` capture
- [x] Case-insensitive bring-your-own-game-files discovery

## Phase 2 — Collision, Transitions & World State (0.1.0-alpha.4)

- [x] Decode `TYPE.C00..C02` per-cell terrain passability, water, hazard, door, stairs, and switch flags from `GAME.EXE`
- [x] Decode `BLD.000` and `HUT.000` building/hut interior overlays and multi-floor stairs
- [x] Decode `GAM.099` starting player position and inter-layer portal table (`C00` ↔ `C01` ↔ `C02`)
- [x] Implement player movement with cell-level collision (default), debug free-pan camera (`F`), building entry/exit, and all six layer transitions
- [x] Linux x86_64 AppImage packaging (no game data bundled)
- [x] Decode remaining `GAM.000..002, 099` fields (item definitions, 157 world items, 16 active entities, 146 scheduled NPCs, day/night phase, triggers; unverified story/patch fields preserved as unknown)
- [x] Decode `GEN.000` (40 geographic day/night monster spawn regions & weighted encounter tables) and confirm `THG.DAT` is an unreferenced release artifact
- [x] Render NPCs (`VPEP.C00..01` & `VMON`), wilderness monsters (`VMON.C00..26`), and ground items (`VOBJ.C00`) on the map with directional animation, Y-sorting, and entity collision
- [x] Day/night cycle (`VDAY.C00..03`, Dawn/Day/Dusk/Night/Underground sky backdrops + NPC schedules) and directional player sprite facing (`VPC.C00..02`)

## Phase 3 — Core Gameplay Loop (In Progress — Part 1 reworked for DOSBox fidelity in 0.1.0-alpha.8)

- [x] Faithful character selection flow (Dekker, Jakka, Varigg) matching `BADB.EXE` (`CREDITS1.SHP` + `INTROPAL.VGA`, `INTRO.SHP` portrait lineup & pointing hand, prompt loaded from `BADB.EXE` and drawn with `BADBLOOD.SET`, no invented stats)
- [x] Authentic `VBOT.C00` bottle HP gauge using `GAME.EXE`'s per-character `DS:0x334a` lookup tables (Dekker 25, Varigg 30, Jakka 20) and exact 2-shape clipping
- [x] Authentic `VWIN.C00` (83× 8×8 riveted scrap-metal tile) floating UI windows for Talk, Inventory, Examine, Use, and Options with `FON.C00` black text and red (`VPAL[54]`) selection highlight
- [x] Dialogue & message decoder for `MSG.C00` (UI strings) and `MSG.001` (NPC conversations) loaded at runtime, using original NPC names (`DS:0x4aa5`), `MISSION_MSG_TBL` / `CHITCHAT_MSG_TBL`, and `GAM+5345` `known_topics` progression
- [x] `Use` behavior: food heals 8 HP capped at `max_hp`; weapons are readied for `Space` combat attacks and ammo reloads them; `a bote` boards/disembarks near water/land; other items print their `use_msg_id` message. Inventory has no drop key.
- [x] Debug text overlays (layer name, coordinates, `BLOCKED`) behind a toggle (`F3` / `--debug`) that is off by default. Options does not toggle debug.
- [x] Message boxes page long text with a red `more...` prompt. Talk shows the player's quoted question and a speech bubble before the NPC reply.
- [x] Character select uses the `CREDITS1.SHP` desert backdrop and draws the `BADB.EXE` prompt with the proportional `BADBLOOD.SET` font.
- [x] Story-gated portal activation, locked doors/keys, and underground machinery switches (`TYPE & 0x0100`). Implemented from `GAM.099` zone flags, dialogue events 5, 6, 7, and 10, key noun `0x33`, and the switch/patch tables. Zone 5 is activated by using the rope (noun `0x3a`) in Hut #46. `DS:0x2c79` is roster 112's status byte; killing that NPC changes it from `0xff` to `0xfe` and unlocks entrance 80. The key is carried by roster 88 and drops on death.
- [x] Real-time / action-RPG combat, melee/ranged projectiles (`VMIS.C00`), explosions (`VEXP.C00`), and enemy AI (0.1.0-alpha.14): Spacebar attack, runtime-loaded `GAME.EXE` Warrior/Wimp stats and `GAM.099` weapon templates, armor/deflection math, ammo/reloading & Oozee burst, hostile monster/NPC & faction AI, NPC death hooks (roster 88 key drop, roster 112 entrance 80 unlock), monster loot drops, and player death prompt
- [x] Save/load compatibility with original `GAM.00x` save slots (0.1.0-alpha.15): 3 MS-DOS slots (`GAM.000`–`GAM.002`), runtime-loaded prompts (`MSG.C00[196]`, `GAME.EXE` `DS:0x33f5` / `DS:0x07e2`), Options Save/Load with 12-char save-name editing, Title menu Continue (`2`), Death screen Restore, and writable XDG save directory (`--save-dir` override) with read-only fallback to original DOS saves

## Phase 4 — Audio, Cutscenes & Beta Release

- [x] `BADB.EXE` attract sequence through the Begin/Continue menu (Origin logo, farm, sunset and explosion, title logo, desert credits, menu), compared with DOSBox. Story intro (`INTRO.SHP`, narration from `BADB.EXE`) plays after Begin game and before character select (0.1.0-alpha.16). Ending sequence (`END.SHP`) plays after story event 8, raised by asking Equitus for the latest news (0.1.0-alpha.17): 45 pages from `BADB.EXE` narration and `END.SHP`, ending on `THE END.` and then quitting.
- [x] Music & SFX playback (`*.MID`, `*.M`, `MUS.C00..02`, `SND.000`, `MDRV.C00..05`) (0.1.0-alpha.18): pure-Rust YM3812 AdLib/OPL2 synthesizer and exact `MDRV.C00` sequencer at 59.174 Hz for `TITLE.M`, `INTRO.M`, `ENDGAME.M`, and `MUS.C00..02`; exact `SND.000` 4-channel PC speaker procedural SFX synth at 236.7 Hz for footsteps, bumps, weapons (`WeaponTemplate::sfx_id`), hits, deflections, explosions, pickups, doors/switches, and teleports; `--no-sound`, `--dump-audio`, `M` (music toggle), and `Shift+S` (SFX toggle), with silent headless fallback
- [x] Selectable music devices (0.1.0-alpha.19): AdLib (`MDRV.C00` + OPL2), Tandy (`MDRV.C02` + pure-Rust SN76489), Roland MT-32 / CM-32L (`MDRV.C03` + `*.MID` + `mt32-rs`, bring your own ROMs with automatic fallback), and General MIDI (`MDRV.C03` + MT-32→GM patch translation + `rustysynth` with bundled Public Domain `sf_GMbank.sf2` in the AppImage); `--music-device`, `--mt32-roms`, `--soundfont`, `Shift+M` hotkey, `CONFIG.BB` reading, and persistent `settings.ini`
- [x] Joystick support & combat polish (0.1.0-alpha.20): SDL2 GameController + raw Joystick support with hot-plugging, original Options calibration flow (`MSG.C00` #34/#35), dominant-axis 4-way stick mapping, original Button 1/Button 2/Both-buttons mapping + icon-bar menu + gamepad shortcuts, `settings.ini` persistence; bazooka & grenade splash damage (`0x0dbd8..0x0ddec`), overkill piercing continuation (`0x0dfbb`), and runtime-loaded corpse/death animations (`DS:0x113e` / `DS:0x114c`)
- [x] Watercraft (0.1.0-alpha.21): the bote (item type 29, noun `0x31`, carried by NPC roster 8 in `GAM.099`) is used from the Use list. Outdoors with a water cell (`TYPE == 0x40`) within 2 cells it sets `on_boat` (`DS:0x77ce`, `GAM+5863`) and shows the item `+13` message; aboard, with plain land (`TYPE == 0`) within 2 cells it clears the flag and shows the item `+15` message. Otherwise `GAME.EXE` `DS:0x5cb` "No Water Near" / `DS:0x5be` "No Land Near". The player is not moved and the bote is not consumed. Aboard, water is passable and plain land blocks (`0x039b5`), the player is drawn over `VOBJ.C00` shape `facing + 6`, and steps use `SND.000` effect 2. Saved and restored with the slot; cleared on New Game.
- [x] Animated water (0.1.0-alpha.22): the placeholder digit art in overworld water cells 524..=527 and 540..=543 is replaced by the original water animation frames, driven by the eight records at `GAME.EXE` `DS:0x3fee`.
- [ ] Linux AppImage and portable Windows x64 beta release packaging and testing
- [x] Optional quality-of-life: frameless "full-view + HUD" mode removing the Populux TV frame (`H` / `--full-view`), added in 0.1.0-alpha.12
- [x] Optional quality-of-life: half-size corner health bottle in full-view mode, and optional transparent text boxes (`B` / `--transparent-ui`), added in 0.1.0-alpha.13
- [x] DOSBox verification pass (0.1.0-alpha.23): matched `GAME.EXE` 18.2 Hz (`INT 1Ch`) main-loop tick rate for water animation, machinery patches, projectiles, combat cooldowns, and day/night clock; matched `GAME.EXE` `0x0da40` overkill-piercing cap and `0x0d8ce` grenade flight rules; centered `THE END.` (`BADB.EXE` `DS:0x36a5 = 2`); verified Tandy 3-voice music against DOSBox and Roland MT-32 ROM playback.
- [ ] Optional quality-of-life improvements: key remapping, optional automap
- [x] MT-32 sound-alike (0.1.0-alpha.24): selecting `mt32` without ROMs plays a built-in MT-32 sound-alike from an embedded CC0 MT-32-layout SoundFont (subset of *MT Retro Dreams*), with MT-32 program numbers and rhythm notes used directly, tuned gain/reverb and no chorus; ROMs remain optional for exact emulation; plain `gm` unchanged
