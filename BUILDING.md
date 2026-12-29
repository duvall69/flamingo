# Building Flamingo

You need:

- Windows 11, Visual Studio's C++ build tools with a Windows SDK
- [Rust](https://rustup.rs); `rustup` takes version 1.98.1 from `rust-toolchain.toml` by itself
- [Node.js](https://nodejs.org) 22 or newer with `pnpm`, for the launcher

## The game's part

Its libraries are in `vendor`, so nothing is fetched.

```
set RUSTFLAGS=-C target-cpu=x86-64-v3
cargo build --release --locked --offline -p hustler-game -p hustler-shadermaker -p hustler-starter -p flamingo-updater
```

## The launcher

```
cd desktop\launcher
pnpm install --frozen-lockfile
pnpm build
cd src-tauri
cargo build --release --locked
```

## Tests

`cargo test --locked` for the game. The programs that need a graphics card or a copy of the game are marked `ignored`.

The tests in `crates/hustler-pc` that draw want one thread (`-- --test-threads=1`): side by side they run out of low addresses. Two may fail on another PC than the one they were written on: `the_quad_masks_program_is_its_sources_signed_and_takes_the_position_alone` wants the very same version of `dxc`, and `an_interface_for_an_ordinary_screen_is_brought_to_a_bright_one` differs by a thousandth on a Radeon RX 9060 XT.

The launcher came with tests that expect settings, files and names of the project it grew from. 12 of its page tests (`node --test tests/*.test.mjs`) and 18 of its Rust tests fail for that reason. They failed before anything was changed for this release. More than that is something new.

## Putting it together

```
Flamingo\
  Flamingo.exe               desktop\launcher\src-tauri\target\release
  flamingo-game.exe          target\release
  flamingo-portable.txt      an empty file: keep settings and saves in this folder
  bin\
    flamingo_engine.dll      target\release
    flamingo-tool.exe        target\release
    flamingo-shaders.exe     target\release
  licenses\                  LICENSE, CREDITS.md, THIRD-PARTY-LICENSES.txt
```

The updater (its icon, `apps/updater/icon.res`, is the launcher's through `rc`) is `target\release\Flamingo-Update.exe` with that folder behind it, but without `flamingo-portable.txt`:

```
Flamingo-Update.exe --pack FOLDER Flamingo-1.0.2-Update.exe
```

Everything else is made or fetched on the player's PC. Never pass on a folder that has been used: it then holds programs made from a copy of the game.

If you publish what you built, add `--remap-path-prefix` for your own folders to `RUSTFLAGS`. Otherwise your Windows user name is inside the programs.
