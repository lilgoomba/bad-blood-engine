# Bad Blood (1990, MS-DOS) File Format Notes

Clean-room technical notes describing the binary formats read at runtime from a user-supplied MS-DOS copy of *Bad Blood*. No original game assets or text are included.

## 1. Compression (Origin Systems LZW)

All `.C??` data files and `.SHP` files use Origin Systems' standard variable-width LSB-first LZW container:

| Offset | Size | Field |
| --- | --- | --- |
| `0x00` | 4 B | Uncompressed output length (`u32` little-endian) |
| `0x04` | var | LSB-first packed LZW bitstream |

Bit-stream rules:
- Initial code width is 9 bits.
- `0x000..=0x0FF`: literal byte.
- `0x100`: clear dictionary and reset code width to 9 bits.
- `0x101`: end-of-stream marker.
- `0x102..=0xFFF`: dictionary entries; code width increments to 10, 11, and 12 bits when `next_code` exceeds `(1 << code_size) - 1`.

## 2. Palettes

- **`VPAL.C00`**: LZW-compressed 768 bytes (256 × 8-bit RGB triplets) used by gameplay maps, HUD, and sprites.
- **`TITLEPAL.VGA`**, **`INTROPAL.VGA`**: Standard IFF `FORM`/`PBM ` (Deluxe Paint II) files containing `BMHD` and a 768-byte `CMAP` chunk (256 × 8-bit RGB triplets).
- **`EGA.PAL`** (512 bytes) and **`CONVERT.PAL`** (392 bytes): EGA/CGA/Tandy color translation tables.

## 3. Shape Containers (`.SHP` and `V*.C??`)

After LZW decompression, shape containers share the following layout:

| Offset | Size | Field |
| --- | --- | --- |
| `0x00` | 4 B | Total uncompressed container size (`u32` LE) |
| `0x04` | `4 × N` | Array of `N` shape byte offsets (`u32` LE). `N = (offset[0] - 4) / 4`. |

Each shape begins with an 8-byte bounding/hotspot header:
- `x2: i16`, `x1: i16`, `y1: i16`, `y2: i16` (all LE). Width = `x1 + x2 + 1`, height = `y1 + y2 + 1`, hotspot anchor at `(x1, y1)`.

Followed by RLE span records until `key == 0`:
- `key: u16` LE: `length = key >> 1`, `is_rle = (key & 1) != 0`.
- `xoff: i16` LE, `yoff: i16` LE: span start relative to hotspot `(x1, y1)`.
- If `!is_rle`: `length` literal palette bytes.
- If `is_rle`: sub-packets summing to `length` pixels, each beginning with `cnt: u8` (`n = cnt >> 1`):
  - `(cnt & 1) == 0`: `n` literal bytes.
  - `(cnt & 1) == 1`: 1 byte repeated `n` times.

## 4. 4-Level World Maps (`C00`, `C01`, `C02`)

Three independent map layers (`C00` Overworld, `C01` Crater/Settlement, `C02` Underground) share identical geometry:

1. **`VCELL.C0x`** (81,920 bytes decompressed): 1,280 cells of 8×8 VGA pixels (64 bytes/cell, row-major).
2. **`TIL.C0x`** (40,960 bytes decompressed): 1,280 tiles of 4×4 `u16` cell indices (32×32 pixels/tile, row-major).
3. **`TYPE.C0x`** (2,560 bytes decompressed): 1,280 `u16` **per-cell** terrain attribute bitmasks (indexed by the 8×8 cell ID from `TIL.C0x`, not by tile ID).
4. **`BLX.C0x`** (24,576 bytes decompressed): 768 blocks of 4×4 `u16` tile indices (128×128 pixels/block, row-major).
5. **`MAP.C0x`** (8,192 bytes decompressed): 64×64 `u16` block indices (256×256 tiles = 1,024×1,024 cells = 8,192×8,192 pixels). Values `>= 768` represent unused/empty blocks.

### `TYPE.C00..C02` Per-Cell Bitmasks (Decoded from `GAME.EXE`)

| Bit | Mask | Behavior in `GAME.EXE` |
| --- | --- | --- |
| — | `0x0000` | Passable land |
| 0 | `0x0001` | Solid wall/obstacle (blocks movement and projectiles) |
| 1 | `0x0002` | Stairs up inside a multi-floor building overlay |
| 2 | `0x0004` | Stairs down inside a multi-floor building overlay |
| 3 | `0x0008` | Building/hut entrance trigger (when moving North/West outdoors; resolved via `BLD.000`) |
| 4 | `0x0010` | Building/hut exit threshold (returns outdoors when stepping South/East off the cell) |
| 5 | `0x0020` | Impassable terrain/furniture (blocks movement, not projectiles) |
| 6 | `0x0040` | Water (impassable on foot unless in watercraft) |
| 7 | `0x0080` | Present on 14 cells in `TYPE.C00`; not tested by `GAME.EXE` collision |
| 8 | `0x0100` | Interactive machinery switch (`TYPE.C02`, 3 cells) |
| 9 | `0x0200` | Minor hazard (paired with `0x0020`: blocks movement and deals 2 HP damage) |
| 10 | `0x0400` | Major hazard (paired with `0x0020`: blocks movement and deals 5 HP damage) |

## 5. Building Interiors (`BLD.000` & `HUT.000`)

- **`BLD.000`** (3,362 bytes, uncompressed):
  - `0x000..0x118`: 140 × `u16` entrance block X (`0..63`)
  - `0x118..0x230`: 140 × `u16` entrance block Y (`0..63`)
  - `0x230..0x348`: 140 × `u16` entrance map layer (`0..2`)
  - `0x348..0x460`: 140 × `u16` locked flag (`0` = unlocked)
  - `0x460..0x578`: 140 × `u16` hut metadata index
  - `0x578..0x57a`: `u16` entrance count
  - `0x57a..0x8fa`: 64 × 14-byte hut metadata structs (`origin_cell_x, origin_cell_y, unk, width_tiles, height_tiles, floor_stride_tiles, hut_data_id`)
- **`HUT.000`** (7,784 bytes, uncompressed):
  - `u32` LE offset table (58 entries, first offset = `232`), followed by per-hut `u16` LE tile index grids (capped at `0x600` bytes). Tile `0x00ff` falls through transparently to the underlying world map. Multi-floor huts store floors sequentially at stride `floor_stride_tiles`.

## 6. Layer Transitions & Initial State (`GAM.099` & `GAME.EXE`)

- **`GAM.099`** (14,655 bytes, uncompressed): Initial new-game state. Relevant offsets:
  - `+3333`: `u16` character index (`0`)
  - `+3341`: `i16` player cell X (`777`)
  - `+3343`: `i16` player cell Y (`390`)
  - `+3345`: `i16` active building ID (`4` = starting village hut; `-1` = outdoors)
  - `+3347`: `u16` floor (`0`)
  - `+5857`: `u16` map layer (`0` = `C00` Overworld)
  - `+13227`: 16 × 16-byte trigger zone table (`x1, x2, y1, y2, layer, building_id, floor, active`, half-open `[x1..x2) × [y1..y2)`)
- **Six inter-layer portals** (zones 2, 3, 4, 5, 14, 15 in `GAME.EXE`):
  - `C00` outdoors `[76..82, 619..622)` ↔ `C01` outdoors `(125, 233)` / `[119..131, 235..240)` → `(77, 623)`
  - `C00` Hut #27 `[925..928, 872..876)` ↔ `C02` outdoors `(983, 942)` / `[979..982, 940..944)` → `(929, 877)`
  - `C01` Hut #46 `[59..66, 35..41)` ↔ `C02` outdoors `(692, 675)` / `[689..692, 673..676)` → `(59, 37)`
  - *Note*: In the original DOS game, zones 2, 3, 4, and 5 start inactive (`active = 0`) until unlocked by story/NPC events, while zones 14 and 15 are always active. The engine now loads these active flags from `GAM.099`. Zones 2 and 3 are activated by story events 5 and 7. Zone 0 is activated by event 6; entering zone 0 then activates zone 4. Zone 5 is activated by using the rope (noun `0x3a`) while standing in Hut #46 on layer `C01` (`GAME.EXE` `0x2dad`, which sets `DS:0x3460` to `0xffff`). Debug keys `1`/`2`/`3` still jump between layers.

## 6a. Full `GAM.000..002` & `GAM.099` Layout (14,655 bytes)

Decoded from `GAME.EXE`'s 71-entry save table at `DS:0x6006`:

| Offset | Size | `GAME.EXE` `DS` | Meaning |
| --- | --- | --- | --- |
| `+0` | 16 B | `DS:0x7deb` | Null-terminated save slot name (`"Start"` in `GAM.000..002`, zeroed in `GAM.099`) |
| `+16` | 612 B | `DS:0x97ac` | 36 × 17-byte item-type definitions (indexed by `WorldItem.item_type`: `+0` category, `+2` template index, `+5` `u16` `DS:0x59ed` noun index, `+7` `u16` max carry qty, `+9` `u16` player carried qty, `+11` `u16` `MSG.C00` examine message ID) |
| `+628` | 1,570 B | `DS:0x7dfb` | 157 × 10-byte world/inventory item instances (`owner` `0xff`=ground/`0xfe`=removed, `flags`, `item_type` `0..35`; the `VOBJ.C00` shape is the item type `+1` byte, `i8 building_id`, `u8 floor`, `u8 layer`, `i16 cell_x`, `i16 cell_y`) |
| `+2198` | 1,131 B | `DS:0x404e` | 29 × 39-byte item/weapon/gear templates (individual combat fields deferred to Phase 3) |
| `+3333` | 2 B | `DS:0x777c` | Playable character index (`0`=Vartak, `1`=Jak, `2`=Dekker) |
| `+3335` | 1,488 B | `DS:0x842d` | 16 × 93-byte active entity slots (slot 0 = player: `+0` active, `+6` X, `+8` Y, `+10` building, `+12` floor, `+0x0e` monster_type, `+0x0f` sprite_mode, `+0x18` npc_id, `+0x19` attitude, `+0x34` facing, `+0x3e` HP, `+0x57` layer) |
| `+4823` | 1,336 B | various | Includes `+5857` `map_layer` (`DS:0x79a3`), `+5863` `on_boat` (`DS:0x77ce`), and unverified story/runtime flags preserved verbatim |
| `+6159` | 6,862 B | `DS:0x17c4` | 146 × 47-byte NPC roster: 4 × 9-byte time-of-day schedules (`i16 x, i16 y, u8 layer, u8 floor, i8 building_id, u8 wander_radius, u8 pose_shape`) + 11 bytes metadata (`+0x24` faction, `+0x25` respawn_timer, `+0x26` npc_id, `+0x27` `VPEP` start shape, `+0x28` `VPEP` frame count, `+0x2a` facing, `+0x2b` `i8 monster_type`: `>=0` uses `VMON.Cxx`, `<0` uses `VPEP.C0x`) |
| `+13047` | 2 B | `DS:0x9a17` | Day/night phase (`0`=Dawn, `1`=Day, `2`=Dusk, `3`=Night; resets countdown `DS:0x9c67` to `0x0c00`) |
| `+13049` | 4 B | `DS:0x9c67` | Phase countdown ticks remaining (`0x0c00` per cycle) |
| `+13053` | 156 B | `DS:0x4b7b` | Game clock/timer block |
| `+13211` | 2 B | `DS:0x7798` | Key possession flag (noun `0x33`) |
| `+13213` | 2 B | `DS:0xaace` | Active character index copy |
| `+13219` | 2 B | `DS:0x5f8e` | Sealed entrance index (`68`, cleared to `0xffff` by event 10) |
| `+13223` | 2 B | `DS:0x5d3b` | Wimp Mode flag (`0` = Warrior, `1` = Wimp) |
| `+13227` | 256 B | `DS:0x3402` | 16 × 16-byte trigger/portal zones |
| `+13483` | 1,172 B | `DS:0x370a..3e44` | 35 dynamic map/door/switch patch records (executed by `1090:0c2` VM at 18.2 Hz and saved/restored in `GAM.00x`) |

## 6b. Monster Spawn Table (`GEN.000`), `THG.DAT`, Day/Night (`VDAY.C00..03`) & Sprite Strides

- **`GEN.000`** (2,960 bytes, uncompressed):
  - `0x000..0x820` (2,080 bytes): `80 × 26` `u8` encounter probability weights (first 40 rows = Dawn/Day, next 40 rows = Dusk/Night; 26 columns = `VMON.C00..C25`, summing to 100).
  - `0x820..0xb90` (880 bytes): `40 × 22`-byte geographic spawn regions (`i16 x_min, y_min, x_max, y_max, day_chance, night_chance, day_max, night_max, layer, unk, unk`, half-open `[x_min..x_max) × [y_min..y_max)`).
- **`THG.DAT`** (287 bytes): Not referenced by `GAME.EXE`, `BADB.EXE`, or `BADBLOOD.EXE`. It is an external release artifact ("The Humble Guys") rather than a game data file.
- **`VDAY.C00..03`**: LZW-compressed `.SHP` files (1 shape each, `320×129`) blitted at `(0, 0)` around the Populux TV bezel & bottle via `DS:0x01aa = [1, 0, 1, 2, 3]`: Dawn/Dusk -> `VDAY.C01`, Day -> `VDAY.C00`, Night -> `VDAY.C02`, Underground (`C02`) -> `VDAY.C03`.
- **Directional sprite indexing (`DS:0x0bb4`, 30 bytes per entity type)**:
  - Directions: `0`=North, `1`=East, `2`=South, `3`=West.
  - Player (`VPC.C00..02`, entry 29): `stride = 14`, `walk_frames = 3` (`facing * 14 + frame`, frame `1` = standing neutral).
  - Monsters (`VMON.C00..26`, entries 0..26): per-monster `stride` (`0, 3, 4, or 5`) and `walk_frames` (`2..4`).
  - NPCs: `VPEP.C00` on layer `C00` and `VPEP.C01` on layers `C01..C02` (`DS:0x03c6 = [0, 1, 1]`), or `VMON.C{monster_type:02d}` when `monster_type >= 0`, or `VPEP.C0x[pose_shape]` when sleeping/special pose is nonzero.

## 7. Font, Text & Executables

- **`FON.C00`**: Decompresses to 1,024 bytes — 128 ASCII 8×8 1-bpp glyphs (MSB-left).
- **`MSG.C00`** (LZW, 10,114 bytes decompressed) and **`MSG.001`** (uncompressed, 27,465 bytes): Null-terminated ASCII string tables split at unified ID `0xe4 = 228` in `GAME.EXE`.
  - IDs `0..227` live in `MSG.C00` (228 UI prompts, combat/item examine descriptions, and status lines).
  - IDs `228..518` live in `MSG.001` (291 NPC dialogue responses, greetings, and quest lines).
  - Inline control codes: `\\` = newline, `~` = page pause, `#` = dynamic noun substitution (e.g. player character name).
- **`VBOT.C00`** (LZW `.SHP`, 2 shapes, `30×95`): Health bottle gauge anchored at `(300, 137)` (`y = 89..184`). Shape `0` is the empty dark bottle and shape `1` is the bright green filled bottle; `GAME.EXE` renders shape `0` over the top portion and shape `1` over the bottom portion proportional to `hp / max_hp`.
- **`GAME.EXE` `DGROUP` dialogue & noun tables** (file offset `0x13f70`, read at runtime from the user's `GAME.EXE`):
  - `DS:0x59ed` (197 far pointers): action verbs, monster names, item nouns (`32..67`, singular/plural separated by `/`), and conversation topic labels (`70..196`).
  - `DS:0x612a` (9 far pointers): Talk menu option labels.
  - Per-NPC tables indexed by `npc_id` (`0..77`): `DS:0x4c17` (mission/news message IDs), `DS:0x4d4f` (chitchat/greeting message IDs), `DS:0x4deb` (start index into parallel topic `DS:0x52eb`, response message ID `DS:0x5435`, learned topic `DS:0x557f`, next-link `DS:0x56c9`, and story event `DS:0x5813`).
- **`GEN.000`**: Monster encounter/spawn table (see Section 6b). **`THG.DAT`**: Unreferenced release artifact.
- **INTRO.CON**: Plaintext shape-file manifest, not the story script. Each entry is four lines: filename, a flag, a shape count, and =name. A * separates groups. It lists title0.shp (8), title1.shp (10), credits.shp (10), credits1.shp (1), intro.shp (42), and end.shp (32).
- **Story intro**: The cutscene after 1. Begin game is sequenced by BADB.EXE, not by INTRO.CON. Narration is stored in BADB.EXE immediately after the intro.shp filename as NUL-terminated fragments. A paragraph ends at %P. The engine loads 30 paragraphs at runtime: the narration through the character-selection prompt. Pictures come from INTRO.SHP (42 shapes) over the CREDITS1.SHP desert backdrop, using INTROPAL.VGA. The panel is anchored at (41, 10) or (41, 100). Text uses BADBLOOD.SET, palette index 72, left edge 8, right edge 311, starting at y=100 or y=8. Fire animation frames are overlays (INTRO.SHP 1-8, later 17-24) drawn about every 500 ms while waiting for a key, and earlier frames stay until an opaque panel redraw covers them. Any key, including Esc, Enter, and Space, advances one page. After the last narration page the existing character-select screen is shown.
- **Ending**: `GAME.EXE` handles story event 8 (Equitus's latest-news event, dispatcher case at `0x4a66`) by spawning `badb.exe` with arguments `badb.exe STREBOR <character digit>`. `BADB.EXE` checks `argv[1]` for `STREBOR` and calls its ending routine (`0x363c`) with `atoi(argv[2])`. The ending narration follows the `end.shp` filename in `BADB.EXE` as NUL-terminated fragments separated by `%P`: 45 paragraphs, the last being `THE END.`. `%s` is replaced by the hero name from the `BADB.EXE` name table. Pictures are `END.SHP` (32 shapes): panels 0-13 are 239x88, and shapes 14-31 are hero overlays chosen by character. The desert backdrop is `CREDITS1.SHP`, with `INTROPAL.VGA`. Some scenes move the saved top panel to the bottom (y=110) and put the text at the top (y=8). There is no fire animation. Any key advances one page. After the last page the routine calls `exit(0)`.
- **ALL.CON**: Plaintext asset manifest.
- **Executables**: `BADBLOOD.EXE` (Microsoft C launcher), `BADB.EXE` (Borland Turbo C title/intro/credits), `GAME.EXE` (Borland Turbo C main game).


## UI Window Tiles (`VWIN.C00`) & `GAME.EXE` Runtime Tables

- `VWIN.C00` is an LZW-compressed archive of **83 raw 8×8 8-bpp VGA tiles** (5,312 bytes decompressed, 64 bytes/tile, indexed into `VPAL.C00`, color 0 = black). `GAME.EXE` composes the riveted scrap-metal UI boxes from specific border and fill tile indices (corners `0/1/2/3`, top/bottom/left/right borders, and interior metal tiles).
- `VBOT.C00` contains 2 shapes: shape `0` (empty/dark green bottle at `(261, 25)`) and shape `1` (full/bright green bottle at `(261, 24)`). `GAME.EXE` uses per-character HP→empty-rows lookup tables at `DGROUP:0x334a` (Dekker `0..=25`, Varigg `0..=30`, Jakka `0..=20`) to clip shape `0` to the top `empty_rows` rows and shape `1` to the remaining lower rows.
- `GAME.EXE` `DGROUP` (file offset `0x15770`) stores runtime dialogue and noun tables:
  - `0x59ed`: 197 noun/topic string pointers (supporting `&singular&plural` markup)
  - `0x612a`: 9 Talk/UI menu labels
  - `0x4aa5`: 78 NPC display-name noun indices
  - `0x4c17` / `0x4d4f`: 78 NPC mission/chitchat table indices, resolved via `0x4f23` (`MISSION_MSG_TBL`) and `0x512b` (`CHITCHAT_MSG_TBL`) to unified `MSG.C00`+`MSG.001` message IDs
  - `0x4deb` / `0x52eb` / `0x5435` / `0x557f` / `0x56c9` / `0x5813`: per-NPC topic rule lists (topic noun index, bit 15 = forget this topic; reply message ID; topic learned from the reply; next rule index, `-1` ends the list; story event id queued as `0x8000 | id`). Latest news uses `0x4f23` message, `0x4f85` learned topic, and `0x5049` event, with a per-character shift from `0x4fe7`.
- `GAM.00x` stores the player's currently known conversation topics at byte offset `5345` (up to 50 `u16` entries, masked with `0x7fff`, terminated by `0x0000` or `0xffff`), and each 17-byte `item_types` record stores `use_msg_id` at `+13..15`.


## Story flags

- `DS:0x2c79` is byte `+0x25` of NPC roster entry 112 (roster base `DS:0x17c4`, 47 bytes each). It is not a world-item owner byte: world items start at `DS:0x7dfb`. The death handler at `0x747e` writes `0xfe` to `[roster * 47 + 0x17e9]` when that status is `0xff`. Entrance 80 checks this byte for `0xfe` (`0xa6a2`).
- `DS:0x7798` is set when an item whose noun is `0x33` is picked up (`0x3cfa`). In `GAM.099`, item type 22 is owned by roster entry 88.
- Event `11` (`0x4b0d`) sets `DS:0x2ca8`, roster 113's status byte, not `DS:0x2c79`.

### Save/Load UI Strings (`GAME.EXE` & `MSG.C00`)

- Three save slots: `GAM.000`, `GAM.001`, `GAM.002` (14,655 bytes each), plus `GAM.099` as the initial new-game template.
- `MSG.C00[196]` (`0xc4`): slot-picker prompt (`"Which game number?"`).
- `GAME.EXE` `DS:0x33f5`: save-name input prompt (`"Save Name: "`, up to 12 characters stored at `GAM+0..16`).
- `GAME.EXE` `DS:0x07e2`: empty-slot placeholder (`"..."`).
- Equipped weapon item type is stored in player entity slot 0 at `GAM+3335 + 0x59` (`DS:0x8486`).

## 8. Audio (Music Drivers, `.M` / `MUS.C0x` Tracks, `*.MID`, `SND.000`, `CONFIG.BB`)

- **`CONFIG.BB`** (20 bytes): NUL-terminated ASCII hardware configuration string written by `INSTALL.EXE` (e.g. `Va388` for VGA + AdLib on port `0x388`, `Vr` for VGA + Roland MT-32).
  - Byte 0: graphics mode (`V` = VGA/MCGA, etc.).
  - Byte 1: music device — `a` AdLib (`MDRV.C00`), `c` CMS (`MDRV.C01`), `t` Tandy (`MDRV.C02`), `r` Roland MT-32/MIDI (`MDRV.C03`), `s` Covox Sound Master (`MDRV.C04`), `i` Innovation SSI-2001 (`MDRV.C05`).
  - Remaining ASCII hex digits (optional): base I/O port address (default `388` for AdLib, `220` for CMS/Covox, `280` for Innovation).
- **`MDRV.C00..C05`** (Origin LZW-compressed 16-bit x86 resident drivers): Four far jump entry points at offsets `+0` (`init(port)`), `+3` (`silence()`), `+6` (`start_song(far ptr)`), `+9` (`stop_song()`).
  - **`MDRV.C00`** (1,593 bytes decompressed) drives the AdLib YM3812 (OPL2) at port `0x388` in 9-channel melodic mode (`0x01=0x20`, `0xBD=0x00`, `0x08=0x00`). It hooks `INT 08h` and divides by 4; since both `BADB.EXE` and `SND.000` program PIT channel 0 to divisor `0x13b1` (5041, `236.695 Hz`), the sequencer ticks at **`59.1739 Hz`**.
  - **Bytecode opcodes** (high nibble = opcode, low nibble = channel `0..8` or sub-opcode):
    - `0x0c nn` note off / pitch without key-on; `0x1c nn` note on (retrigger); `0x2c nn` note tie (legato); `0x3c vv` carrier attenuation (`0x40+op2`); `0x4c vv` modulator level (`0x40+op1`); `0x5c ss` signed pitch slide; `0x6c pv` vibrato (`period=p`, `depth=v`); `0x7c ii` load instrument `ii`.
    - `0x81 cnt off16` call/repeat sub-block (16-level stack); `0x82 ticks` delay `ticks` sequencer ticks; `0x83 id <11 bytes>` define OPL2 instrument (5 modulator regs `20/40/60/80/E0`, 5 carrier regs, 1 channel `C0` byte); `0x85 cr` fade out; `0x86 cr` fade in; `0xEx` set loop point; `0xFx` return from sub-block or jump to loop point.
    - Note byte `nn`: bits `7..5` = OPL2 block (octave), bits `4..0` = index into 24-entry F-Number table (natural, sharp, flat).
  - **`MDRV.C02`** (1,763 bytes decompressed) drives the Tandy 1000 TI SN76489 3-voice PSG at port `0xC0`/`0xC1` at the same `59.1739 Hz` tick rate. Uses a 24-entry 10-bit base period table at `0x01c7` (shifted right by `oct - 2`, clamped `<= 0x3ff`) for channels `0..2`, plus a software ADSR envelope (`0..0x1e0`) derived from OPL2 carrier instrument bytes `+7` (AR/DR) and `+8` (SL/RR), combined with carrier attenuation `0..63` into 4-bit SN76489 attenuation.
  - **`MDRV.C03`** (1,453 bytes decompressed) drives a Roland MT-32 / MPU-401 at ports `0x330`/`0x331` at `59.1739 Hz`. Entry point `+0` sends MPU-401 reset (`0xFF`, no SysEx); `+3` sends `0xB9` (all notes off); `+0x0c` (`0x23e`) registers 16 instrument slots `(slot, ch_1based, prog_1based)` parsed from `*.MID`. Decodes notes via a 24-entry table at `0x0189` (`table[idx] + oct * 12`), converts attenuation `0..63` to MIDI velocity `((63 - v) * 3 / 2) & 0x7f`, and defers Note On by 1 tick after Note Off for clean separation. For General MIDI playback, the engine translates MT-32 patch numbers (e.g. #60 Guitar 1 → GM 24, #4 Elec Piano 1 → GM 4, #104 Xylophone → GM 13, #110 Whistle 2 → GM 78, #27 Syn Brass 3 → GM 62, #114 Melodic Tom → GM 117) and channel 10 rhythm notes to General MIDI. The MT-32 sound-alike skips this translation because its embedded bank uses the MT-32 program order directly.
- **Music files** (all Origin LZW-compressed):
  - **`TITLE.M`** (2 tracks: attract Origin/farm, title logo/credits/menu), **`INTRO.M`** (11 tracks: story intro), **`ENDGAME.M`** (6 tracks: ending): 40-byte header of 20 `u16` LE offsets (0 = unused) followed by packed `MDRV` bytecode streams.
  - **`MUS.C00`** (Layer 0 Overworld), **`MUS.C01`** (Layer 1 Crater), **`MUS.C02`** (Layer 2 Underground): single `MDRV` bytecode streams without the 40-byte offset table.
  - **`TITLE.MID`**, **`INTRO.MID`**, **`ENDGAME.MID`**, **`GAME.MID`**: ASCII channel/program patch maps used by `MDRV.C03` (Roland MT-32 / MPU-401).
- **`SND.000`** (5,441 bytes uncompressed): 16-byte header (`len`, `entry=0x10`) followed by a 16-bit PC speaker procedural SFX driver (`CS:0000 = file 0x10`).
  - Programs PIT channel 0 to `0x13b1` (`236.695 Hz`), chaining to BIOS `INT 08h` every 13th tick (`18.2 Hz`).
  - Contains 39 SFX table entries at `CS:0x00bb` (`0..38`, 8 bytes each) targeting 4 priority channels (`ch 0` highest to `ch 3` lowest). Each stage is a 44-byte (`0x2c`) descriptor driving PIT channel 2 frequency sweeps, wavetable pitch modulation, random jitter from `CS:0x047c`, silence gaps, loops, and chained next-stage pointers.

## Watercraft (the bote)

- The only watercraft is the inventory item "a bote": item type 29, noun `0x31`, `VOBJ.C00` shape 6 (item type `+1`). In `GAM.099` it is world item 15, carried by NPC roster entry 8, and it drops where that NPC dies.
- Use handler `GAME.EXE` `0x02f18` (use switch noun `0x31`):
  - Not aboard: outdoors (`building == -1`) and some cell in the 5x5 window around the player has terrain exactly `0x40` -> `DS:0x77ce = 1`, message item type `+13` (`MSG.C00` 31). Otherwise `DS:0x5cb`.
  - Aboard: some cell in that window has terrain exactly `0` -> `DS:0x77ce = 0`, message item type `+15` (`MSG.C00` 32). Otherwise `DS:0x5be`.
  - The player position is not changed and the item quantity is not reduced.
- Movement `0x039b5..0x039e1`: on foot, water blocks. Aboard, water is passable, and a probe cell with terrain `0` blocks. Solid, impassable, and hazard cells still block.
- Drawing `0x0ccf2`: while aboard, `VOBJ.C00` shape `facing + 6` (facing `0..3`) is drawn at the player position before the player sprite.
- Step sound `0x026a4`: aboard, `SND.000` effect 2.
- Save: `DS:0x77ce` is the `u16` at `GAM+5863`.

### Animated water (0.1.0-alpha.22)

- `VCELL.C00` cells 524..=527 (digits 1-4 on dark blue) and 540..=543 (digits 5-8 on olive) are placeholders. They are the bulk of the overworld water (`TYPE == 0x40`); the animation frames 553..=559 and 569..=575 are stored in `VCELL.C00` but never placed on the map.
- `GAME.EXE` keeps eight animation records, listed by pointer at `DS:0x3fee` (records at `DS:0x3ece`..`0x3fca`, 36 bytes each, all on layer 0, sharing the script at `DS:0x3e5a`). Each main-loop pass (`0x0b2dd`, called from `0x02ce2` and `0x02da5`) runs the patch bytecode VM (`0x121c2`) for each active record whose layer is the current layer. Once the script has set the copy flag at record `+0x10`, the record's source cell pixels (record `+0x0a`) are copied over its destination cell pixels (record `+0x08`), and screen cells showing that destination are marked dirty.
- Destinations 524..=527 cycle through frames 569..=575, and 540..=543 through 553..=559. The script moves the source back and forth across the range, holds each frame for a few passes, and uses a random delay (opcode 12). The four records of each set start with phase offsets 0, 20, 14 and 3 (record `+0x20`), so neighbouring cells ripple out of step. There is no palette cycling.
- The engine runs the same records and script from the user's `GAME.EXE` and rewrites the placeholder cells in the loaded overworld, so `bb` and `bbview` both draw water. It runs the records ahead at load until every placeholder has received a frame.
