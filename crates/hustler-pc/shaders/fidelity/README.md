# Programs written by hand

Compute programs that run in the place of the game's own (`src/render/fidelity/`). In this repository there are only those that people wrote anew to do the same work: nothing here is a copy or a
decompilation of the game's program. Everything else is a rule in the translators (`crates/larp-shader`, `crates/fidelity-shader`), which work on the player's own copy.

- `<hash>.compute.hlsl`: the program. `<hash>`: the sixteen digits of the game's own that it stands in for.
- `<hash>.compute.views`: the structures for rays it traces, where its interface has more than the translation of the game's own.
- `<hash>.compute.dxil`: what Microsoft's compiler makes of it. After a change:

      dxc -T cs_6_6 -E main -O3 -Qstrip_reflect -Qstrip_debug -Fo <hash>.compute.dxil <hash>.compute.hlsl

A new one also wants its line in `src/render/fidelity/list.rs`. Do not add a program that was decompiled from the game's.
