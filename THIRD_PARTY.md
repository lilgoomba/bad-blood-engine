# Third-party components

Bad Blood engine is licensed GPL-3.0-or-later. It bundles or links the
components below. No original Bad Blood game files, Roland ROM images, or
recordings of the game's music are included.

## MT-32 sound-alike SoundFont (embedded in the executable)

- File: `crates/bb-assets/soundfonts/mt32_soundalike.sf2` (SHA-256 `9135fbf1fadeab94f8e0f3be15cbcecf63c32547067987c747629ed8306d99fa`)
- Derived from: **MT Retro Dreams** by Yingchun Soul (迎春心情),
  https://musical-artifacts.com/artifacts/1955 (source file SHA-256
  `9f93ac9c3d75251210b0a4403d85489c82168b1bce317845e6f89067a0109e03`)
- License: **CC0 1.0 / public domain**. The SoundFont's own `ICOP` field reads
  "Creative Commons 0 1.0", and Musical Artifacts lists it as public domain, with
  the note that CC0 applies to most of the sampled sources (Discord GM, VCSL,
  VSCO-2 CE and others), that the University of Iowa samples are free for any
  use, and that OSDK (Real Music Media) is public domain.
- Changes made: kept only the MT-32 programs Bad Blood uses (Elec Piano 1,
  SynBrass 3, Guitar 1, Xylophone, Whistle 2, Melodic Tom) and the MT-32 rhythm
  set; moved those presets from bank 127 to bank 0 and the rhythm set from
  128:127 to 128:0; dropped the General MIDI sound-effects instrument from the
  rhythm set; corrected the Melodic Tom pitch tracking (scale tuning and root
  key); and rebalanced instrument levels to match real MT-32 renders.
- Compatible with GPL-3.0.

## General MIDI SoundFont (Linux AppImage only)

- File: `sf_GMbank.sf2`
- Source: Csound, https://github.com/csound/csound/blob/develop/samples/sf_GMbank.sf2
  (Debian/Ubuntu package `csound-soundfont`)
- License: Public Domain
- Used by the plain `gm` music device.

## Libraries

- `mt32-rs` — LGPL-2.1-or-later (pure-Rust port of Munt's mt32emu). Roland
  MT-32 / CM-32L ROM images are not included; they are optional and only used
  for exact emulation.
- `rustysynth` — MIT
- `sdl2` (Rust bindings) — MIT; SDL2 itself — zlib license
