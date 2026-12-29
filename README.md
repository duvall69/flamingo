<p align="center"><img src="docs/images/logo.png" width="120" alt=""></p>
<h1 align="center">Flamingo</h1>
<p align="center">Makes a Windows program out of <b>your own copy</b> of the game (Xbox Series build 1.0.2.1) and draws it with native Direct3D 12.</p>

> [!IMPORTANT]
> ## Made for AMD Radeon
> Flamingo was made, tested and tuned on an **AMD Radeon** graphics card, an RX 9060 XT 16 GB. **It has not been tested on NVIDIA or Intel graphics cards,** so there is no guarantee that it works the same way there, or at all.

> **No support.** This is published as it is. There is no help desk and no chat server. New versions may come, but none is promised.
>
> **Nothing of the game is in here**, and this project does not say where to get it. See [What this project does not support](#what-this-project-does-not-support).

![The launcher](docs/images/launcher.png)

<details><summary>The menu in the game (F10), with sample numbers</summary>

![The F10 menu](docs/images/f10.png)

</details>

## Download

Both are on the [releases page](https://github.com/duvall69/flamingo/releases/latest):

| File | For whom |
|---|---|
| `Flamingo-1.0.2-win64.zip` | **New here:** the complete Flamingo. Go on with [Installing](#installing-step-by-step). |
| `Flamingo-1.0.2-Update.exe` | **You already have 1.0.0 or 1.0.1:** only the update. See [Updating](#updating). |

## What it does

- Rebuilds the game's program and all of its graphics programs for *your* card, on *your* PC, from *your* copy. After that nothing is translated while you play.
- FSR upscaling, FSR frame generation (2x) and FSR Ray Regeneration for Radeon RX 9000. The code for DLSS, Ray Reconstruction and Reflex on GeForce is there too, untested.
- A launcher that looks at your graphics card, processor and screen and proposes a complete set of settings.
- Settings in the game: `F10` for the menu, `F9` for the frame rate (a small counter at the top, in the middle; press `F9` for more, or to hide it). There is also a Flamingo page in the pause menu.
- Many picture corrections for Radeon cards: sun shadows, blood, light in water, glass, windows of distant buildings.

## What Flamingo adds

Flamingo grew from **VODKA** and from **CoinTosser's** native Direct3D 12 renderer. It brings the two together for Radeon cards, and adds:

- **Picture corrections for Radeon in one place.** Sun shadows that followed the camera, stripes on glass, squares on water and blood, and flickering windows on distant buildings. Some corrections come from VODKA and other projects, others were made here. All of them are now made on your PC, from your own copy of the game.
- **AMD Ray Regeneration in the native renderer**, with a separate switch for reflections, water, distant shadows and indirect light.
- **Settings that fit your PC.** The launcher looks at the graphics card, processor and screen and proposes a complete set: resolution, textures, distances, crowds and frame generation. There are four profiles, from 8 GB to 20 GB and more, and the smaller ones keep a memory limit.
- **"Prepare shaders" before the first game**, with progress, so that the work is not done while you play.
- **New launcher, F10 menu and F9 counter**, plus a Flamingo page in the game's pause menu.
- **Downloads only from the makers** (Microsoft, AMD, NVIDIA, SDL). No update checks and no links to other launchers.

## What you need

| | |
|---|---|
| Game | Your own legally obtained copy, Xbox Series build 1.0.2.1. Another build is refused. |
| Windows | 11, 24H2 or newer |
| Graphics card | **Made for AMD:** Radeon RX 7000 or newer with 8 GB. Only an RX 9060 XT 16 GB has been tested. NVIDIA and Intel: not tested, no guarantee. |
| Motherboard | *Resizable BAR* (also called *Smart Access Memory*) switched on in the BIOS |
| Processor | One with AVX2: any Ryzen, or Intel from 2013 on |
| Memory | 16 GB, better 32 GB |
| Disk | About 25 GB free besides the game, on an SSD |
| Also | A recent graphics driver and Microsoft's [Visual C++ runtime](https://aka.ms/vs/17/release/vc_redist.x64.exe) |

## Installing, step by step

1. **Unpack** the Flamingo folder somewhere simple, for example `C:\Flamingo`. Not inside the game's folder and not in *Program Files*.
2. **Open `Flamingo.exe`.** Windows may say it does not know the program, because it is not signed. If you would rather not trust it, [build it yourself](BUILDING.md).
3. **Choose the game's folder** when asked. Flamingo only reads it and never changes it.
4. **Wait for the downloads.** The launcher gets Direct3D 12 from Microsoft, SDL from its authors and FSR from AMD (DLSS from NVIDIA on a GeForce). Every file is compared with a fixed SHA-256.
5. **Settings → Image → Recommended for this PC → Use these settings.** This is the best place to begin.
6. **Press "Prepare shaders"** and let it finish. The first time, Flamingo rebuilds the game's graphics programs from your copy. That can take from a quarter of an hour to an hour, with the processor busy. If you stop it, it goes on from there the next time.
7. **Press "Play".** On the first start the game opens once to say what it needs: go through its menu into the game, and it closes by itself. Flamingo then prepares all of that for your card, in a window that shows how far it is, and the game opens again to be played. This is meant to happen, and happens once. After a new graphics driver only this shorter preparation comes again.

**If something goes wrong**

| What you see | What to do |
|---|---|
| "is not the build of the game this is for" | Your copy is another version. Flamingo works with 1.0.2.1 only. |
| "Direct3D 12 from Microsoft is missing" | Launcher → System → Runtimes → install. |
| Stutter in the first minutes | *Prepare shaders* was skipped or stopped. Run it again; it goes on from where it was. |
| The game closes on its own | Take the profile for a card with less memory, and look at the last lines on the *Logs* page. |
| Low frame rate | See [what costs frames](docs/PERFORMANCE.md). |

To remove Flamingo, delete its folder. Your saves are in `data` inside it: copy that first if you want them.

## Updating

1. Close the game and the launcher.
2. Open `Flamingo-1.0.2-Update.exe`. If it lies in the Flamingo folder it finds it by itself; otherwise it asks where that folder is.
3. Say *Yes*. It takes a few seconds.

Settings, saves and profiles stay as they are. The first start after the update prepares the shaders again, from your own copy of the game: let it finish, it happens once. The old programs are kept in the folder `before-1.0.2`; to go back, copy them over the new ones. The updater downloads nothing. Windows may say it does not know it, because it is not signed.

## How fast it is

Measured on this PC, in one session of 108 minutes:

| | |
|---|---|
| Graphics card | Radeon RX 9060 XT, 16 GB |
| Processor | Ryzen 7 5700 (8 cores, 16 threads, PCI Express 3) |
| Memory | 32 GB |
| Windows | 11 |
| Picture | 2560x1440, drawn at 960p by FSR *Quality* |
| Settings | Full textures, Ray Regeneration on for light and shadows, draw distance 50 %, pedestrians and traffic 10 % |

Real frames, **without** counting generated ones:

| Scene | Average | Slow tenth | Best tenth |
|---|---|---|---|
| Light: indoors, open country (up to 1500 draws) | **50 fps** | 42 | 69 (best) |
| Normal streets (1500 to 3000) | **40 fps** | 32 | 45 |
| Busy city (3000 to 5000) | **37 fps** | 31 | 42 |
| Heaviest scenes (over 5000) | **35 fps** | 31 | 38 |
| The whole session | **40 fps** | | |

Driving was noted at **33 to 41 fps**. The log records how heavy a scene is, not what the player is doing, so there are **no separate figures for shooting or explosions**; they fall among the heavier rows. There were no crashes in this session.

### Use frame generation

**Turn on 2x frame generation: it is the recommended way to play.** The screen shows up to twice as many frames, so 40 real frames look like about 80, and the game is much smoother. *Settings → Smoothness → Frame generation*, or `F10` in the game.

The author plays with it on this PC and notices **no input delay at all**. That is how it feels to play, not a measurement.

[What costs frames, and what to change first](docs/PERFORMANCE.md)

## What this project does not support

- **Piracy.** You need your own legal copy. Flamingo has no game files, does not link to any, does not remove any protection, and nobody here will help you to get the game.
- **Mods, cheats and other people's files.** Some code that can load mods came with the projects this grew from. Nothing here recommends, provides or tests any.
- **Anything illegal** where you live, or anything against the rights of the game's makers.

Do not pass on a folder that has been used: it holds programs made from your copy of the game.

Flamingo has nothing to do with the makers of the game, Microsoft, AMD or NVIDIA, and is not approved by them. All names belong to their owners.

## For developers and AI assistants

[AGENTS.md](AGENTS.md) explains how the code is laid out, the rules it follows and what was already tried without success. [BUILDING.md](BUILDING.md) says how to build it.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). Without any warranty.

<sub>Thanks to **LARP** and **VODKA**, whose work this stands on, to **CoinTosser** for the native Direct3D 12 renderer, and to everyone in [CREDITS.md](CREDITS.md).</sub>
