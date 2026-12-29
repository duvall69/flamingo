# Changelog

## 1.0.2

**More frames per second on Radeon cards, steadier shadows, and no more trails behind the car.**

### Before you update

- You already have 1.0.0 or 1.0.1? `Flamingo-1.0.2-Update.exe` is all you need. Your settings and saves stay.
- **The first start takes longer, once.** The translator got better, so Flamingo prepares the shaders again from your own copy of the game.

### Faster

- **Lighter shaders on Radeon cards.** The translator leaves out work that was done twice or was not needed.
- **Bounced light costs about a quarter less.** Its two shaders went from 0.92 to 0.67 ms and from 0.96 to 0.73 ms in a test on the RX 9060 XT.
- **FSR frame generation now runs in parallel, on by default.** The card makes the extra frames while it draws the next one, instead of stopping for them. It gave about 1 FPS more in a heavy scene. To turn it off: `F10`, *Frame generation in parallel*.
- **Less waiting between the graphics card and the processor.** Data going back to the processor is copied while the card keeps drawing.

On the author's PC (RX 9060 XT), these changes together went with 3 to 7 more FPS than on 26 December, before frame generation. These were different drives through the city, not a benchmark, and part of it comes from the new shadow settings below.

### Better picture

- **No more trails under and behind the car** with FSR 4 frame generation.
- **Distant shadows are firmer and steadier.** The game now blends them itself. The old way is still in `F10`.
- **Sharper sun shadows** by default: 200 instead of the game's 100.
- **Less flickering light on metal and floors** in the *Essential* and *Balanced* profiles, which now keep reflections at medium.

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
