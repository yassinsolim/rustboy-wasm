# RUSTBOY WASM

A Game Boy (DMG-01) emulator written in Rust and compiled to WebAssembly, with a live hardware debugger and three original homebrew games.

**Play it: https://yassinsolim.github.io/rustboy-wasm/**

![Star Breaker running beside the hardware debugger](docs/screenshot.png)

## Games

All three are written in SM83 assembly in this repository and assembled by its own assembler. The finished cartridges are in [`roms/`](roms).

| Game | What it is | Controls |
| --- | --- | --- |
| Star Breaker | Space shooter with waves that get faster | Left/Right move, A fires |
| Brick Blitz | Brick breaker with combo chimes and three balls | Left/Right move, A launches |
| Sprite Lab | Play the four sound channels while a band dances | Up/Down channel, Left/Right note, A plays, B tone, Start beat, Select tempo |

You can also load your own `.gb` file with the button or by dropping it on the page. It is read in the browser and never uploaded.

## Controls

| Key | Action |
| --- | --- |
| Arrows | D-pad |
| X, Z | A, B |
| Enter, Shift | Start, Select |
| Tab (held) | 4× speed |
| F5, F8 | Save state, load state |
| P, N, M | Pause, step one opcode, mute |

Gamepads with the standard layout work, and so do the handheld's buttons by touch.

## What is emulated

- **CPU:** every SM83 opcode including the CB page, HALT and its bug, delayed EI, all five interrupts. Memory is accessed on the same machine cycle as on hardware.
- **Video:** scanline renderer with background, window and 8×8 or 8×16 sprites, mode timing and STAT interrupts.
- **Sound:** both pulse channels, wave and noise, mixed to 44.1 kHz stereo.
- **Cartridges:** ROM only, MBC1, MBC3 with clock, MBC5. Battery saves are kept in the browser.
- **Debugger:** disassembly from PC, registers and flags, the 384 tiles in video RAM, sprites on screen, sound levels.

There is no boot ROM. The machine starts in the state the boot ROM leaves behind, at `PC=0100`. The homebrew cartridges leave the header's logo area empty, so they run here but a real Game Boy would refuse them.

### Accuracy

Measured with [c-sp's test ROM collection](https://github.com/c-sp/game-boy-test-roms) v7.0, which is not included here:

| Suite | Result |
| --- | --- |
| blargg `cpu_instrs` | 11 of 11 |
| blargg `instr_timing`, `mem_timing`, `mem_timing-2`, `halt_bug` | pass |
| blargg `dmg_sound` | 9 of 12; the misses access wave RAM while it plays |
| mooneye `acceptance`, `mbc1`, `mbc5` | 83 of 96 |

Nine of the 13 mooneye misses are for other models (the first DMG revision, Game Boy Pocket, Super Game Boy). The other four are `lcdon_timing`, `stat_lyc_onoff`, `boot_sclk_align` and MBC1 multicarts.

Known limits: the picture is drawn a line at a time, so effects that change registers in the middle of a line are not reproduced. Game Boy Color games, link cable play and the OAM corruption bug are not supported.

## Build

You need Rust (stable) and Node.js 24.

```sh
cd web
npm ci
npm run dev
```

`npm run build` writes the static site to `web/dist`.

## Test

```sh
cargo test --workspace
cd web
npm test
npm run build && npm run e2e
```

After changing a game, run `cargo run -p rustboy-roms --example export` to update `roms/`. To run test ROMs: `cargo run --release -p rustboy-core --example conformance -- FILES...`

## Layout

| Path | Contents |
| --- | --- |
| `crates/rustboy-core` | The emulator, without dependencies |
| `crates/rustboy-roms` | The assembler and the three games in `asm/` |
| `crates/rustboy-wasm` | The WebAssembly interface |
| `web` | The page: TypeScript, WebGL 2 and an audio worklet |

## License

[MIT](LICENSE). Game Boy is a trademark of Nintendo, which has no connection to this project.
