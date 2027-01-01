# bad-blood-engine

An open-source re-implementation engine for Origin Systems' *Bad Blood* (1990, MS-DOS). It is written independently in Rust with SDL2. Linux first, with portable Windows builds.

**0.1.0-alpha.18 — early engine foundation, not yet a full playable remake.** Play with your own original DOS game files. No original game files, extracted graphics, audio, or game text are included in this repository or its packaged builds. This is an independent, unofficial project, not affiliated with or endorsed by Origin Systems, Electronic Arts, or Chris Roberts.

- Format documentation: [docs/FORMATS.md](docs/FORMATS.md)
- Roadmap: [docs/ROADMAP.md](docs/ROADMAP.md)
- Publication boundaries: [docs/PUBLICATION-AUDIT.md](docs/PUBLICATION-AUDIT.md)

## What works today

- **`bb-assets`** (pure Rust library, zero SDL2 dependency):
  - Origin Systems variable-width LSB-first LZW decompressor (9–12 bits) for `.C??` and `.SHP` archives
  - Palette loaders for IFF `FORM`/`PBM ` `CMAP` files (`TITLEPAL.VGA`, `INTROPAL.VGA`) and LZW gameplay palettes (`VPAL.C00`)
  - Origin `.SHP` container and RLE span decoder for title/intro/credits/ending screens, the Populux TV-set HUD frames (`VBBB.C00`, `VBBB.C01`), bottle gauge (`VBOT.C00`), and sprite sheets (`VPC.C00..02`, `VPEP.C00..01`, `VMON.C00..26`, `VOBJ.C00`, `VEXP.C00`, `VMIS.C00`)
  - `FON.C00` 8×8 1-bpp bitmap font loader and blitter
  - Full 4-level hierarchical world decoder (`MAP.C00..C02` → `BLX.C00..C02` → `TIL.C00..C02` → `VCELL.C00..C02` + `TYPE.C00..C02`) for all three 256×256-tile (8,192×8,192 px) map layers
  - `GAM.000..002` & `GAM.099` world-state decoder (item types & player inventory, 157 world items, 16 active entities, 146 scheduled NPCs, day/night phase, triggers) and `GEN.000` monster spawn table decoder
  - `MSG.C00` (228 UI strings) & `MSG.001` (291 NPC dialogue strings) message decoder and runtime `GAME.EXE` conversation/topic table loader
  - `BLD.000`/`HUT.000` building interior overlays, cell-level collision (`TYPE.C00..C02`), and all six inter-layer portals
  - Pure-Rust Yamaha YM3812 (AdLib OPL2) synthesizer (`opl2`), Origin `MDRV.C00` music sequencer (`TITLE.M`, `INTRO.M`, `ENDGAME.M`, `MUS.C00..02`), and `SND.000` 4-channel PC speaker procedural SFX driver (`audio`)
  - Case-insensitive game directory discovery (see [Finding your game files](#finding-your-game-files))
- **`bb`** (main SDL2 engine front-end):
  - Opens a resizable integer-scaled SDL2 window (320×200 logical resolution)
  - Plays the `BADB.EXE` attract sequence: Origin logo (`CREDITS.SHP`), farm and sunset (`TITLE0.SHP`), Bad Blood logo (`CREDITS1.SHP`), desert credits (`TITLE1.SHP` overlays plus `CREDITS.SHP` text), then the Begin/Continue menu. Palettes are `TITLEPAL.VGA` and `INTROPAL.VGA`, converted from the VGA DAC the way `BADB.EXE` loads them. The invented "PRESS ENTER TO BEGIN" overlay is gone. Any key during the attract jumps to the menu; `1`, `Enter`, or `Space` on the menu starts the story intro, then character select. Any key advances one story page, including Esc. `--intro-ms N` freezes the sequence at N milliseconds for screenshots.
  - Plays the ending sequence after the win condition. Asking Equitus (dialogue NPC 75) for the latest news raises story event 8; once that conversation closes, `GAME.EXE` would relaunch `BADB.EXE` as `badb.exe STREBOR <character>`. The engine plays the same ending itself: 45 pages, one narration paragraph each, from `BADB.EXE`, with pictures from `END.SHP` (32 shapes) over the `CREDITS1.SHP` desert, `INTROPAL.VGA`, and the `BADBLOOD.SET` font. The hero shown in the scenes follows the chosen character, and `%s` in the narration is replaced by that character's name. Any key advances one page. After the last page, `THE END.`, a key quits, as the original returns to DOS. `--mode ending --story-page N` shows one ending page (0..44); `--char` selects the hero.
  - Populux TV gameplay view with the `VBOT.C00` bottle HP meter. This classic framed view is the default.
  - Optional frameless full-view + HUD mode (`H`, or start with `--full-view`): removes the Populux TV frame so the map fills the whole 320×200 screen, with a compact HUD overlay showing the original health bottle in the bottom-right corner and the character, time of day, and readied weapon in the top-left corner. `H` switches back to the classic frame, including while a window is open. In this mode the bottle is drawn at half size (about 25×72 logical pixels) and tucked into the bottom-right corner, 4 pixels from the right and bottom edges; the classic frame keeps its original full-size bottle. The Options menu is unchanged. Debug overlays are off by default and toggled only with `F3` or `--debug`, not from Options.
  - Optional transparent text boxes (`B`, or start with `--transparent-ui`): the `VWIN.C00` windows (Talk, Inventory, Examine, Use, Options, and message popups) keep their riveted border, but the stone fill becomes a dark semi-transparent layer (about 62% black) over the live game view, with light `FON.C00` text and a brighter red selection and `more...` prompt. Off by default, so the original opaque windows are unchanged.
  - Talk (`T`), Inventory (`I`), Examine (`E`), Use (`U`), and Options (`O`) panels drawn with `VWIN.C00`
  - NPC conversations loaded at runtime from `MSG.C00`, `MSG.001`, and `GAME.EXE`. After a topic is chosen, the player's quoted question is shown with a speech bubble, then the NPC reply. Long message boxes page with a red `more...` prompt instead of clipping.
  - Story-gated layer portals use the `GAM.099` zone active flags. Latest-news dialogue with NPCs 30 and 31 queues event 5 and opens the crater portal (zone 2). Topic dialogue with NPC 33 queues event 6 and activates zone 0 in Hut #27; stepping on that zone opens the Hut #27 underground portal. Topic dialogue with NPC 42 and latest-news dialogue with NPC 41 queue event 7 and open the return portal from the crater. Topic dialogue with NPC 50 queues event 10 and clears the special lock on entrance 68.
  - Locked doors use the BLD locked flags, the key item (noun `0x33`, item type 22), and the special locks on entrances 68 and 80. A locked door shows `MSG.C00` 194. Opening one with the key shows `MSG.C00` 195. Debug layer keys `1`/`2`/`3` and free camera `F` still bypass exploration limits.
  - Underground machinery switches (`TYPE == 0x0100`) are checked on the cell immediately north of the player after a step. The matching switch applies its patch records, which run the original patch bytecode and copy source tiles onto destination tiles. Switch messages are composed from the strings in `GAME.EXE`.
  - Exploration of all three world map layers (`C00` Overworld, `C01` Crater, `C02` Underground) with terrain, building, and entity collision, scheduled NPCs, wilderness monsters, ground items, directional player facing, and the day/night cycle (`VDAY.C00..03`)
  - Real-time combat (`Space` to attack) faithful to `GAME.EXE`: runtime-loaded weapon templates (`GAM+2198`), Warrior vs Wimp Mode monster stats (`DS:0x07f4` / `DS:0x0bb4`), melee & ranged projectiles (`VMIS.C00`), hit/deflect/explosion effects (`VEXP.C00`), ammo/clip/reserve & Oozee 3-round burst, hostile enemy & faction AI, NPC/monster death & loot drops (including roster 88's key drop and roster 112's entrance 80 unlock), and the original `GAME.EXE` player death prompt
  - Headless `--screenshot <file.png>` rendering for automated verification

### Not implemented yet

- Dropping items. There is no drop key.
- Save and load. The Options entries show "Save/Load not yet implemented."
- Joystick. The Options entry shows "Joystick not yet implemented."
- Zone 5 (Hut #46 to the underground) is activated by using the rope (noun `0x3a`) inside that hut, but the rope is not otherwise special-cased.

## Building and running

Requires Rust 1.75+ and SDL2 (`libsdl2-dev` on Debian/Ubuntu):

```bash
cargo build --workspace
cargo run -p bb -- --game-dir /path/to/your/badblood
```

Run tests (integration tests that touch original files skip automatically unless `BB_GAME_DIR` is set):

```bash
cargo test --workspace
BB_GAME_DIR=/path/to/your/badblood cargo test --workspace
```

### Finding your game files

The engine never ships original game files. Unless you pass `--game-dir <path>`, it searches these locations in order and uses the first one that contains the required files:

1. The directory in the `BB_GAME_DIR` environment variable
2. A folder named `badblood` next to the AppImage file itself, when running from an AppImage (the directory containing the `.AppImage`, taken from the `APPIMAGE` environment variable, not the temporary mount point and not the shell's working directory)
3. A folder named `gamedata` next to the AppImage file itself, when running from an AppImage (same directory as above)
4. `gamedata/` next to the executable
5. `badblood/` next to the executable
6. The executable's own directory
7. `~/.local/share/bad-blood-engine/gamedata`

For example, if `bad-blood-engine-0.1.0-alpha.18-x86_64.AppImage` is in `~/games`, put your DOS files in `~/games/badblood/` or `~/games/gamedata/`. File names inside the folder are matched case-insensitively. If nothing is found, the error lists every location that was searched.

### Controls (`bb`)

| Key | Action |
| --- | --- |
| `Space` | In the world with no panel open, attack with the readied weapon (defaults to Dekker's fist, Varigg's fist, or Jakka's eye beam). During the attract/menus/panels, advance or confirm. |
| `Enter` | During the attract, jump to the Begin/Continue menu. On that menu or character select, confirm. In a panel, confirm the selection or advance to the next page of a message. |
| `Arrows` / `WASD` | Move the player. In menus, Up/Down (or W/S) change the selection. On character select, Left/Right (or A/D) change the highlighted character. Hold `Shift` to move faster, or to pan faster in free-camera mode. |
| `T` | Talk to a nearby NPC |
| `I` | Inventory: list carried items. `Enter`/`Space` shows the next page if the list is longer than the window, otherwise closes it. `I` or `Esc` closes it. There is no drop command. |
| `E` | Examine a carried item. If nothing is carried, shows that message. |
| `U` | Use a carried item. Food restores 8 HP, up to the character maximum, and is consumed. A weapon is readied for `Space` attacks (auto-loading from reserve ammo if empty). Ammo items reload their matching weapon. Other items show their use message. |
| `O` | Options: Pause game, save game (`GAM.000`–`GAM.002` with editable save name), load game, Wimp Mode / Warrior Mode, use joystick (not yet implemented), Quit. Saves are written to `$XDG_DATA_HOME/bad-blood-engine/saves/` (`~/.local/share/bad-blood-engine/saves/`) or `--save-dir`, falling back to DOS `GAM.00x` files in the game folder. |
| `G` | Pick up a nearby ground item |
| `M` | Toggle AdLib OPL2 music on/off (start silent with `--no-sound`; `--dump-audio <dir>` writes WAV samples) |
| `Shift+S` | Toggle PC speaker sound effects on/off |
| `F3` | Toggle the debug overlay (layer name, coordinates, collision notices). Off by default. |
| `N` | Cycle day/night phase (Dawn / Day / Dusk / Night) |
| `F` | Toggle debug free-camera mode (no collision) |
| `1` / `2` / `3` | On the Begin/Continue menu, `1` begins a new game (character select) and `2` opens Continue (load a saved `GAM.000`–`GAM.002` slot). In the world, jump to Overworld / Crater / Underground. On character select or slot pickers, choose a slot. |
| `C` | Cycle the player character sprite |
| `H` | Toggle between the classic Populux TV frame (default) and the optional frameless full-view + HUD mode. Also works while a window is open. |
| `B` | Toggle the optional transparent text box background (off by default; `--transparent-ui` or `--transparent-box` starts with it on). Works in both view modes, including while a window is open. |
| `F1` | Return to character select |
| `Esc` | Close the active panel. From character select, return to the title. From the title or the world with no panel open, quit. |

## Packaging

- **Linux AppImage (alpha):** `VERSION=0.1.0-alpha.18 packaging/build-appimage.sh`
- **Portable Windows x64 ZIP (deferred until beta):** manual `workflow_dispatch` via `.github/workflows/windows-portable.yml`

## License

GNU General Public License v3.0 or later ([LICENSE](LICENSE)).

Story intro screenshots: `--mode story-intro --story-page N --intro-ms MS`.
