# Notes for developers and AI assistants

Read this before changing anything. It says what the parts are, which rules the code follows, and what is known to be untested.

## In one paragraph

The input is the player's own copy of the game: an Xbox Series program, build 1.0.2.1. `apps/game pc-program` writes a Windows program from it. `apps/shadermaker make` reads the console's graphics programs (AMD GFX10 machine code) and writes `render.pack`, a file of DXIL programs. A library, `crates/hustler-pc`, is loaded into that program and replaces the engine's functions that wrote packets for the console's graphics chip with ordinary Direct3D 12 calls. Nothing is emulated and nothing is translated while the game runs, except the few programs named in `render/fidelity/list.rs`.

## Where things are

| Path | What |
|---|---|
| `apps/game` | `flamingo-tool.exe` (makes the program) and `flamingo_engine.dll` |
| `apps/shadermaker` | `flamingo-shaders.exe`: makes `render.pack` on the player's PC |
| `apps/starter` | `flamingo-game.exe`: what the launcher starts. Copies the runtimes into `bin`, makes what is missing, starts the game |
| `crates/hustler-pc` | The renderer and system for the PC. Start with `docs/PC_RENDER.md` and `docs/PC_SYSTEM.md` |
| `crates/hustler-pc/src/render/rr` | Ray Reconstruction (NVIDIA) and Ray Regeneration (AMD) |
| `crates/hustler-pc/src/engine` | Changes to the engine itself: options, and guards against crashes of the game's own |
| `crates/larp-shader` | The translator that makes the pack. `emit/by_hash` has rules for single programs, by the hash of the game's own |
| `crates/fidelity-shader` | A second translator, used at run time for the programs in `render/fidelity/list.rs` |
| `crates/larp-overlay` | Draws `F10` and `F9` |
| `desktop/launcher` | The launcher: Tauri 2, TypeScript without a framework, Rust in `src-tauri` |

Names that begin with `larp`, `hustler` or `VODKA_` are from the projects this grew from. They are kept so that work can be compared with theirs.

## Rules

1. **Nothing of the game goes into this repository**: no files, no decompiled programs, no DXIL made from them. A correction is a *rule in the translator* that finds its place in the player's own program. Hashes and small word patterns to recognise a place are fine.
2. **Follow the game.** If the game decides something (level of detail, streaming at speed, which lights cast shadows), do not work around it. Options change what the game itself can be told.
3. **No guesses.** Change something when you know the cause. "It might help" is not a reason.
4. **Downloads only from the makers** (Microsoft, AMD, NVIDIA, Intel, SDL), each with a fixed SHA-256. A test checks the addresses (`runtimes/tests_contract.rs`).
5. A pipeline is keyed by the translator's sources. A new source file of `larp-shader` must be listed in `larp_shader::sources()`; a test says so.
6. What is in someone's saved settings is theirs. A new default must not overwrite it.

## What is special about AMD cards

Most of the work here was on these. They explain nearly every "squares", "stripes" or "shadow that follows the camera".

- **Negated branches.** The driver may turn a branch around wrongly for some shapes of control flow. The translator writes the branch the other way for every program (`finish_control_flow`).
- **Wave size.** RDNA 4 offers 32 to 64 lanes. Programs that count lanes must have 64 fixed, or lanes 32 to 63 get the numbers of the first half. That drew half the lines of all glass wrongly.
- **Committed ray hits.** On RDNA 4 a value of a hit read outside its branch can be nonsense. The reads are guarded.
- **Division by zero.** The game relies on `x / 0`. One program (blood and dirt on surfaces) needs infinity there, not 0.
- **Discarded blocks.** With Direct3D's 8x8 blocks and several objects in one, the reading of the first lane is not the reading of all.

## What nobody has checked

Be honest about this if you build on it.

- **NVIDIA and Intel cards**: nothing has been run on one.
- **The sun's shadows under NVIDIA Ray Reconstruction** (`crates/larp-shader/src/emit/sun_rr.rs`). For eight programs the translator adds noise for each pixel, leaves out the mixing with the frames before, and removes the blur, so that the denoiser gets raw shadows. This compiles and is in the finished programs, but was never seen on a screen. Left out on purpose: three more rays for each pixel, origins inside the pixel, and finer treatment of leaves. Two half-rate programs (`a41f0b553a07e79d`, `ffd9788ba9fec033`) stay the game's own.
- **The 8, 12 and 20 GB profiles** on such cards.
- **Linux**: the launcher has code for it from its ancestor; this port has never run there.
- **Elevators and polished metal** still show a little noise. The cause is not known. Correcting the seven programs of the opaque reflections did not change it.

## Tests

```
cargo test --locked --offline -p larp-shader
cargo test --locked --offline -p hustler-pc -- --test-threads=1
cd desktop/launcher && pnpm test
cd desktop/launcher/src-tauri && cargo test --locked
```

Tests marked `ignored` need a graphics card or a copy of the game. Some of the launcher's tests still expect options of its ancestor that this version does not have; [BUILDING.md](BUILDING.md) has the count. Compare before and after a change.

## Tried without a gain

See the end of [docs/PERFORMANCE.md](docs/PERFORMANCE.md). At 1440p the card is the limit, so work on the processor's side hardly shows.
