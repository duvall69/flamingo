# Changelog

## 1.0.2

Who has 1.0.0 or 1.0.1 needs only `Flamingo-1.0.2-Update.exe`. **The first start afterwards prepares the shaders again**, from your own copy of the game, because the translator got better. It takes a while, once. Settings and saves stay.

### Faster
- On Radeon cards, shaders take less work: sums that sibling branches repeat are made once, loops leave through their own exit, and views that need not be coherent are not. Nine heavy shaders are shorter on top of that, with the same result bit for bit.
- The two shaders that gather the bounced light take about a quarter less time (0.92 to 0.67 ms and 0.96 to 0.73 ms in a test on the RX 9060 XT). It is a rule in the translator, so every PC gets it from its own copy of the game.
- What the card hands back to the processor goes over the card's copy engine, beside the drawing.
- *Frame generation in parallel* (`F10`, off by default), for FSR: the generated pictures are made while the next frame is drawn.

On the RX 9060 XT these and the shadow defaults below went together with 3 to 7 more frames a second than on 26 December, before frame generation. Those were different drives through the city, so take it as a direction, not as a benchmark.

### Picture
- Frame generation with FSR 4: the car's shadow and lower edge no longer leave trails on the road.
- **Distant shadows** are now blended by the game itself instead of cleaned by Ray Regeneration: firmer and steadier. The switch is still in `F10`.
- **Sun shadow sharpness** is 200 by default. 100 is the game's own.
- The profiles *Essential* and *Balanced* keep reflections at medium: below that, light on metal and floors flickers.

## 1.0.1

Who has 1.0.0 needs only `Flamingo-1.0.1-Update.exe`: it replaces the programs and leaves settings, saves and prepared shaders alone. Shaders do not have to be prepared again.

### Fixed
- **Squares of missing light indoors**, on floors and walls near lamps. Clearing the grid of lights also erased data that lay right behind it.
- **Dull water in the distance** with *Ray Regeneration on water*. From about 15 to 35 metres on, the game's own reflections now take over, so some grain can be seen there. Tried in tests on the card, not yet in the game.
- **Trails behind the player's car** with frame generation on cards before the Radeon RX 9000, which use AMD's FSR 3.1. Two of its passes are replaced with corrected ones that hold the car, its lower edge and its shadow (by c0ldpiston, from VODKA Continued). In a test scene run with FSR 3.1 on an RX 9060 XT, the car no longer breaks into repeated bands at its lower edge. What is left is a faint blur of the road right next to the car, some of which was not there before. Not yet tried in the game on an older card. `LARP_FG_CAR_FIX=0` turns it off. RX 9000 cards use FSR 4 and are left as they were.
- **XeSS is no longer offered.** The launcher and the `F10` menu had it as upscaler and as frame generator, but this engine has neither, so nobody who chose it got generated frames. A saved XeSS choice now counts as Auto, which is FSR on Radeon and Intel cards.

### Known
- Soft patches that shimmer on polished floors, metal doors and ceilings under many thin lamps.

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
