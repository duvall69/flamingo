# Credits

Flamingo stands on the work of others. In short: **larp** came first, **VODKA** (skuza and contributors) grew from it, **Hustler** (CoinTosser) drew the game with native Direct3D 12, and Flamingo is built on that.

* **VODKA** 0.9.2: the corrections for AMD cards (branches, committed ray hits, glass, water, blood, lamps, windows), the menu's drawing, and the launcher this one was made from.
* **Darner**: guards against crashes, the idea of trigger vibration, button pictures that change together. **Tequila** 0.7.1: two more guards, sun shadows in the distance.
* **c0ldpiston** (VODKA pull request 1604), by way of **VODKA Continued** 1.1.3: the player's car in frame generation with FSR 3.1 (`crates/hustler-pc/src/render/fgcar`, `shaders/fgcar`).
* **AMD**, FidelityFX SDK 2.4.0 (MIT): the two passes that this corrects (`crates/hustler-pc/shaders/fgcar/ffx`).

* **Xiaohu** (after **Darner**): how the shadow under a car is told apart in FSR 4's frame generation (`shaders/fgcar/under.hlsl`), and the exit of loops on AMD, with **Aintor** and **cool_fox** (vodka-rdna).
* **Mandy**: the card's own conversion to 16 bits. **Kelvaroq** 0.3.1: views that need not be coherent. **soothad**, **conewaffler** and **vanya890**: parts of the shader optimiser.

## Of Hustler

* **Hustler**, the PC renderer and system: CoinTosser, and those who worked on its `main` after version d148.
* **VODKA**, which it began from (v0.7.0): skuza and contributors. **larp**, which that began from: its authors and contributors.
* **larp more-better** 0.7.0: the rules by which the game's own ray tracing becomes ray queries of Direct3D (`crates/larp-shader/src/emit/sites`).
* The corrections of the graphics programs in the first lines of `CHANGELOG.md`: contributors of Hustler (FTP and others), after work in **larp more-better** (ZakME, Pina Colada, Bionov) and **DropItLikeItsHot** (RicerBoy and contributors).
* **larp-dilih** 1.2.2 and **Darner**: frame generation and Reflex (`crates/hustler-pc/src/render/framegen.rs`, `streamline.rs`).
* **HD4s0**: Windows 10, and Windows 11 before 24H2 (`crates/hustler-pc/src/render/nvapi.rs` and where it is used, `apps/shadermaker/build.rs`).
* **outcome** (VI-Ultrawide 0.1.9): pictures that are not 16:9 (`crates/larp-ultrawide`); the bars of cutscenes after DriveLab and weedude12.
* **808squigg** (Fidelity, its branch for Hustler): Ray Reconstruction (`crates/fidelity-shader`, `crates/hustler-pc/src/render/rr`, `render/fidelity`, `render/parts.rs`, `render/water.rs`, `shaders/fidelity`), with those whom Fidelity's own credits name for parts of it.
* **Thanontos** (CNF - Inevitable Build 1.0.17): the sharp edges of the sun's shadows.
* **fxceless** (bbc-mods): the entries in the pause menu (`crates/bbc-mods`).
* `apps/shadermaker` and `crates/larp-gpu/src/packmake.rs`: made for this release.

All of these are GPL-3.0-or-later or GPL-3.0. What came from where in detail stands in the comments of the source and in `CHANGELOG.md`; those notes were kept.

Libraries: libdeflate 1.27 (MIT), Opus 1.5.2 (BSD-3-Clause), D3D12 Memory Allocator (MIT, AMD), and the Rust crates in `THIRD-PARTY-LICENSES.txt`.

## The menu (F10)

`crates/larp-overlay` is VODKA's own drawing of its menu (GPL-3.0-or-later). Its letters are under the SIL Open Font License (`crates/larp-overlay/assets/OFL.txt`); they are drawn with `ab_glyph` (Apache-2.0).

## Options

How the title's lens flares, film grain and other screen values are changed (`crates/hustler-pc/src/engine/lens_flares.rs`) is adapted from larp 1.4 (`larp_hle::screenfx`, GPL-3.0-or-later). Where the title keeps the qualities of its ambient lighting, its particles' lighting and the ray marching of its fog was found by larp-more-better (GPL-3.0-or-later).
