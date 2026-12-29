# FSR 3.1 frame generation: the player's car

What `src/render/fgcar` puts in place of two of AMD's passes, and the program that marks the car. The fix is by c0ldpiston
([skuza-oss/vodka#1604](https://github.com/skuza-oss/vodka/pull/1604)), taken from VODKA Continued 1.1.3 (GPL-3.0-or-later).

`ffx` holds the thirteen files of AMD's [FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) 2.4.0 (commit
`7539ae8b6568ad29ed78a753404351daf3b5cca7`) that the two passes are made of, with the fix in them. They are AMD's, under the MIT licence each of them carries.

Compiled with `dxc` 1.9.2602.17 (Windows SDK 10.0.26100.0), in `ffx/Kits/FidelityFX/framegeneration/fsr3`:

```
dxc -T cs_6_2 -E CS -O3 -HV 2018 -Qstrip_rootsignature -DFFX_GPU=1 -DFFX_HLSL=1 -DFFX_HALF=0 -I include/gpu -Fo X internal/shaders/Y
```

| X | Y | also |
|---|---|---|
| `disocclusion.dxil` | `ffx_frameinterpolation_disocclusion_mask_pass.hlsl` | |
| `disocclusion-inverted.dxil` | the same | `-DFFX_FRAMEINTERPOLATION_OPTION_INVERTED_DEPTH=1` |
| `interpolation.dxil` | `ffx_frameinterpolation_pass.hlsl` | |
| `interpolation-no-edge.dxil` | the same | `-DLARP_NO_EDGE_FADE=1` |

And `mask_N.dxil`, N from 0 to 6: `dxc -T cs_6_0 -E main -O3 -HV 2018 -Qstrip_reflect -Qstrip_debug -DPASS=N -Fo mask_N.dxil mask.hlsl`

## FSR 4

`under.hlsl` is ours, after Xiaohu's `earlier.hlsl` (GPL-3.0): the motion FSR 4 is given for a vehicle's shadow and lower edge. `under_N.dxil`, N 0 and 1, are
compiled as `mask_N.dxil`.
