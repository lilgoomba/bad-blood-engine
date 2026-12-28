# bad-blood-engine

An open-source re-implementation engine for Origin Systems' *Bad Blood* (1990, MS-DOS). It is written independently in Rust with SDL2. Linux first, with portable Windows builds.

**0.1.0-alpha.5 — early engine foundation, not yet a full playable remake.** Play with your own original DOS game files. No original game files, extracted graphics, audio, or game text are included in this repository or its packaged builds. This is an independent, unofficial project, not affiliated with or endorsed by Origin Systems, Electronic Arts, or Chris Roberts.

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
  - Case-insensitive game directory discovery (see [Finding your game files](#finding-your-game-files))
- **`bb`** (main SDL2 engine front-end):
  - Opens a resizable integer-scaled SDL2 window (320×200 logical resolution)
  - Plays the animated title sequence (`TITLE0.SHP` / `TITLE1.SHP`), Populux TV title screen (`VBBB.C00`), and character selection flow (Vartak, Jak, Dekker)
  - Clean Populux TV gameplay view (debug overlays off by default; toggle with `F3`, Options, or `--debug`) with the live `VBOT.C00` bottle HP meter and interactive Talk (`T`), Inventory (`I`), Examine (`E`), Use (`U`), and Options (`O`) panels
  - Working NPC conversations loaded at runtime from `MSG.C00`, `MSG.001`, and `GAME.EXE` (latest news, chitchat, per-NPC topics, and newly unlocked topics)
  - Exploration of all three world map layers (`C00` Overworld, `C01` Crater, `C02` Underground) with terrain, building, and entity collision, scheduled NPCs, wilderness monsters, ground items (pick up / drop / examine / use), directional player facing, and the day/night cycle (`VDAY.C00..03`)
  - Headless `--screenshot <file.png>` rendering for automated verification
- **`bbview`** (scrollable 640×400 world map viewer)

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

For example, if `bad-blood-engine-0.1.0-alpha.5-x86_64.AppImage` is in `~/games`, put your DOS files in `~/games/badblood/` or `~/games/gamedata/`. File names inside the folder are matched case-insensitively. If nothing is found, the error lists every location that was searched.

### Controls (`bb`)

| Key | Action |
| --- | --- |
| `Enter` / `Space` | Advance Title → Populux TV → Character Select → World; confirm menu/topic selection |
| `Arrows` / `WASD` | Move player / navigate character select & menus (hold `Shift` for fast free-pan) |
| `T` | **Talk** to nearby NPC (Latest News, Chitchat, per-NPC topics, unlocked topics) |
| `I` | **Inventory** (view carried items & quantities, `Enter` to use, `D` to drop) |
| `E` | **Examine** nearby NPCs, monsters, and ground items (press `Enter` to inspect/pick up) |
| `U` | **Use** a carried item (food/meds restore HP on the `VBOT.C00` bottle meter) |
| `O` | **Options** (toggle debug overlay, cycle day/night, switch character, return to character select) |
| `G` | Pick up a nearby ground item |
| `F3` | Toggle debug overlay (layer name, coordinates, `BLOCKED`) — **off by default** |
| `N` | Cycle day/night phase (Dawn / Day / Dusk / Night) |
| `F` | Toggle debug free-pan camera vs. collision movement |
| `1` / `2` / `3` | Switch map layer (Overworld / Crater / Underground) or pick character on Character Select |
| `C` | Cycle player character sprite (Vartak / Jak / Dekker) |
| `Tab` | Toggle Populux TV frame overlay |
| `Esc` | Close active panel, or quit from the world view |

## Packaging

- **Linux AppImage (alpha):** `VERSION=0.1.0-alpha.5 packaging/build-appimage.sh`
- **Portable Windows x64 ZIP (deferred until beta):** manual `workflow_dispatch` via `.github/workflows/windows-portable.yml`

## License

GNU General Public License v3.0 or later ([LICENSE](LICENSE)).
