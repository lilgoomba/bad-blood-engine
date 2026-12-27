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
  - *Note*: In the original DOS game, zones 2, 3, 4, and 5 start inactive (`active = 0`) until unlocked by story/NPC events, while zones 14 and 15 are always active. Until dialogue/quests are implemented in Phase 3, all six portals are active by default.

## 7. Font, Text & Executables

- **`FON.C00`**: Decompresses to 1,024 bytes — 128 ASCII 8×8 1-bpp glyphs (MSB-left).
- **`MSG.C00`** (LZW, 10,114 bytes decompressed) and **`MSG.001`** (uncompressed, 27,465 bytes): UI prompts and NPC dialogue strings.
- **`GEN.000`**, **`THG.DAT`**: World entity and object placement tables.
- **`INTRO.CON`**, **`ALL.CON`**: Plaintext asset manifest / cutscene sequencing scripts.
- **Executables**: `BADBLOOD.EXE` (Microsoft C launcher), `BADB.EXE` (Borland Turbo C title/intro/credits), `GAME.EXE` (Borland Turbo C main game).
