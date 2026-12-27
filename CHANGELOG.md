# Changelog

## 1.0.0

The first public version. The renderer is Hustler's (by CoinTosser, from VODKA 0.7.0); what follows is what Flamingo adds. All of it was made and tried on one Radeon RX 9060 XT.

### Picture on Radeon cards
- Every graphics program is written with the shape of branches that AMD's driver reads correctly. This ended sun shadows that followed the camera, stripes on glass and squares on surfaces.
- Glass and other see-through materials count all 64 lanes. Half of the lines had used another point of the light grid.
- Rays on RDNA 4: values of a hit are read only where there is one.
- Blood and dirt where a tile shows several objects; light in water near lamps; lit windows of distant buildings; lamps far away; blocky sun shadows in the distance.
- The corrections are rules in the translator. Each PC makes the corrected programs from its own copy of the game.

### AMD
- FSR upscaling and FSR frame generation (2x).
- FSR Ray Regeneration on Radeon RX 9000, with a switch each for reflections, water, distant shadows and indirect light.

### NVIDIA, not tested
- For eight programs of the sun's shadows, raw shadows for Ray Reconstruction (`emit/sun_rr.rs`). `AGENTS.md` says what is left out.

### Smoothness and stability
- An object whose graphics program is not ready is left out for a moment, instead of stopping the game.
- *Prepare shaders* does the whole work before the game is opened.
- Guards against several crashes of the game's own: full record pools, large record sets, a full list of visible objects, two in missions.
- A limit for the card's memory that the game's streaming respects.

### Launcher and menus
- New launcher, `F10` menu and `F9` overlay, light and dark, and a Flamingo page in the pause menu.
- Profiles by the card's memory, and a recommendation from graphics card, processor and screen.
- Render resolution from 35 % to 100 %, lens flares, film grain, chromatic aberration, fog detail and others.
- Controller: buttons and sticks to choose, trigger vibration, and button pictures that all change together between keyboard and controller.
- Downloads come only from Microsoft, AMD, NVIDIA, Intel and SDL. There is no update check and no link to other launchers.
