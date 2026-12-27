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

Observed containers in the DOS release:
- Full-screen / cutscene: `TITLE0.SHP` (8 frames, 320×200), `TITLE1.SHP` (10 frames, 320×200), `CREDITS.SHP` (10 shapes), `CREDITS1.SHP` (1 frame, 320×200), `INTRO.SHP` (42 shapes, 239×88), `END.SHP` (32 shapes, 239×88).
- HUD / UI: `VBBB.C00` (Populux TV title frame, 320×200), `VBBB.C01` (bottom gameplay HUD bar, 320×200 with 320×128 transparent top viewport), `VBOT.C00` (2 shapes, 30×95), `VWIN.C00`.
- Sprites: `VPC.C00..C02` (73 shapes each, 3 playable characters), `VPEP.C00..C01` (NPCs), `VMON.C00..C26, C99` (monsters), `VOBJ.C00` (36 object shapes), `VEXP.C00` (explosions), `VMIS.C00` (projectiles), `VDAY.C00..C03`.

## 4. 4-Level World Maps (`C00`, `C01`, `C02`)

Three independent map layers (`C00` Overworld, `C01` Interiors/Settlements, `C02` Underground) share identical geometry:

1. **`VCELL.C0x`** (81,920 bytes decompressed): 1,280 cells of 8×8 VGA pixels (64 bytes/cell, row-major).
2. **`TIL.C0x`** (40,960 bytes decompressed): 1,280 tiles of 4×4 `u16` cell indices (32×32 pixels/tile, row-major).
3. **`TYPE.C0x`** (2,560 bytes decompressed): 1,280 `u16` terrain/attribute words (one per tile).
4. **`BLX.C0x`** (24,576 bytes decompressed): 768 blocks of 4×4 `u16` tile indices (128×128 pixels/block, row-major).
5. **`MAP.C0x`** (8,192 bytes decompressed): 64×64 `u16` block indices (256×256 tiles = 8,192×8,192 pixels). Values `>= 768` (e.g. `0x5555` in `MAP.C01`) represent unused/empty blocks.

## 5. Font, Text, State & Executables

- **`FON.C00`**: Decompresses to 1,024 bytes — 128 ASCII 8×8 1-bpp glyphs (MSB-left).
- **`MSG.C00`** (LZW, 10,114 bytes decompressed) and **`MSG.001`** (uncompressed, 27,465 bytes): UI prompts and NPC dialogue strings.
- **`GAM.000..002, 099`** (14,655 bytes each): Initial/save world state files.
- **`GEN.000`**, **`BLD.000`**, **`HUT.000`**, **`THG.DAT`**: World entity, building, hut, and object placement tables.
- **`INTRO.CON`**, **`ALL.CON`**: Plaintext asset manifest / cutscene sequencing scripts.
- **Executables**: `BADBLOOD.EXE` (Microsoft C launcher), `BADB.EXE` (Borland Turbo C title/intro/credits), `GAME.EXE` (Borland Turbo C main game).
