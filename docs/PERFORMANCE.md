# What costs frames

Everything here was measured on one PC (Radeon RX 9060 XT 16 GB, Ryzen 7 5700). On another PC the numbers differ; the order is likely to be similar.

## Where a frame goes

At about 40 fps a frame takes 25 ms, and **the graphics card is busy 94 to 99 % of that time**. Almost all of it is the game's own graphics work. Flamingo itself adds about 2 ms. So a faster processor or fewer background programs change little here; what the card has to draw changes much.

## Change these first

| Setting | What it does to speed | What you lose |
|---|---|---|
| **Upscaler mode / Render resolution** | The most. Fewer pixels drawn means less of everything. | Sharpness |
| **Resolution** | Much. 1080p instead of 1440p is the usual step on 8 GB cards. | Sharpness |
| **Draw distance** | Clear gain in the city: fewer objects to draw | Detail far away |
| **Pedestrian and traffic density** | Clear gain in busy streets | A fuller city |
| **Ray Reconstruction / Ray Regeneration** | About 2 ms a frame (some 2 fps at 40) | Cleaner reflections and light |
| **Frame generation** | Recommended. Shows up to twice as many frames | Nothing the author noticed, with 35 to 50 real fps; the delay was not measured |

What Ray Regeneration costs, part by part: reflections 1.2 ms, light 0.65 ms, distant shadows 0.12 ms, water 0.8 ms. Each part has its own switch.

## Costs nothing worth mentioning

Film grain, lens flares, chromatic aberration, vignette, 16x anisotropic filtering. Choose those by taste.

## Memory of the card

When the card's memory is full the game stutters badly or closes. Texture quality is the setting that matters. Each profile keeps below its card's memory:

| Profile | For | Picture | Textures | Ray Regeneration |
|---|---|---|---|---|
| Essential | 8 GB | 1080p | One step lower | Off |
| Balanced | 12 GB | 1440p | Full | On |
| Original | 16 GB | 1440p | Full, the quality the game asks for (with 10 % of pedestrians and traffic) | On |
| Ultra | 20 GB and more | Largest | Full | On |

Ray Regeneration needs a Radeon RX 9000. On other Radeon cards it stays off.

The 8 GB profile was tried on the 16 GB card with a limit of 7168 MB: it peaked at 7001 MB at about 40 fps. It has not been run on a real 8 GB card. The 12 GB and 20 GB profiles are estimates.

## Stutter

- **The first use of a graphics program.** *Prepare shaders* does this before you play. Do it again after a new driver.
- **Memory of the card**, see above.
- **Resizable BAR switched off.** The processor then cannot write into the card's memory directly.
- **A slow disk.** Use an SSD.

## If you want exactly the game's own look

Take *Original*, set *Sun shadow sharpness* to 100, leave *Draw distance* at 100 %. That is slower, but it is what the game asks for.

## Tried without a gain

So that nobody has to repeat it: copying buffers with more threads, a compressed cache of textures on disk, keeping a processor core free, changed thread priorities, and variable rate shading. None gave a difference one could see on this PC.
