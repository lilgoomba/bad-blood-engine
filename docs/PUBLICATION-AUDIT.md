# Publication Audit

This repository contains only original open-source engine code, build scripts, and clean-room format documentation.

- **No original game files:** No DOS executables (`.EXE`, `.COM`, `.BIN`), compressed archives (`.C??`), shape files (`.SHP`), palettes (`.VGA`, `.PAL`), music/MIDI files, save/map files (`.0??`, `.DAT`), or scene/NFO files are tracked in Git.
- **No extracted assets or text:** All graphics, palettes, fonts, maps, and strings are loaded at runtime from a user-supplied Bad Blood DOS installation directory (`--game-dir` or `BB_GAME_DIR`).
- **CI enforcement:** `.github/workflows/ci.yml` runs a tracked-file check on every push and pull request to fail if any DOS game file patterns are ever staged.
- **Copy protection:** No copy-protection bypass or crack is implemented.
