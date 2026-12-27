//! The programs that are Fidelity's here, and what each does another way (`docs/FIDELITY.md`, "Programs").
//!
//! Only what Ray Reconstruction is better for: all else Fidelity changed is not here, and none of these serves without it ([`serves`]). These are for
//! every run: the one that paints blood and dirt ([`PAINTS_MIXED_TILES`]) those that say what the sun's tiles are ([`SUN_TILES`]) and
//! those that draw the light of lamps far away ([`FAR_LAMPS`]), those of glass ([`GLASS`]), and
//! those of the light in water ([`WATER_LIGHT`]).
use super::super::desc::Stage::{self, Compute, Pixel};
use super::written::Written;

/// Those Fidelity's translator makes another way, by its rules for single programs (`larp-shader`, `emit/by_hash`).
const TRANSLATED: &[(u64, Stage)] = &[
    // The sun's shadow: every tile with rays is of the fullest class, so that it comes to the programs below, which trace each pixel (CS_CalcRT-
    // ClassificationListCounts, and the one that sorts the tiles into the classes' lists).
    (0x6735_3810_417f_6c19, Compute),
    (0x4e9b_58cc_637d_9272, Compute),
    // Which pixels are to have reflections: both halves of a tile agree.
    (0xf0c9_1b4d_2578_f5bf, Compute),
    // What the tiles of the sun's shadow are: the byte that says it does not run over (`SUN_TILE_PACK` in the translator).
    (SUN_TILES[0], Compute),
    (SUN_TILES[1], Compute),
    // The sun's shadow, drawn tile by tile.
    (SUN_DRAWN[0], Compute),
    (SUN_DRAWN[1], Compute),
    (SUN_DRAWN[2], Compute),
    (SUN_DRAWN[3], Compute),
    (SUN_DRAWN[4], Compute),
    (SUN_DRAWN[5], Compute),
    (SUN_DRAWN[6], Compute),
    (SUN_DRAWN[7], Compute),
    (SUN_DRAWN[8], Compute),
    (SUN_DRAWN[9], Compute),
    (SUN_DRAWN[10], Compute),
    (SUN_DRAWN[11], Compute),
    (SUN_DRAWN[12], Compute),
    (SUN_DRAWN[13], Compute),
    (SUN_DRAWN[14], Compute),
    (SUN_DRAWN[15], Compute),
    (SUN_DRAWN[16], Compute),
    (SUN_DRAWN[17], Compute),
    // Glass and clear plastic: their reflections, and what is seen through them.
    (GLASS[0], Compute),
    (GLASS[1], Compute),
    (GLASS[2], Compute),
    (GLASS[3], Compute),
    (GLASS[4], Compute),
    // The light of lamps far away.
    (FAR_LAMPS[0], Pixel),
    (FAR_LAMPS[1], Pixel),
    (FAR_LAMPS[2], Pixel),
    (FAR_LAMPS[3], Pixel),
    (FAR_LAMPS[4], Pixel),
    (FAR_LAMPS[5], Pixel),
];

/// Lamps and tubes far away: on surfaces, in mist, under water. Each has a profile of how it shines, one cube of an array, which the pack's read as
/// an array of flat pictures. (PandaChanMan, VODKA 0.8.0, and larp-more-better.)
const FAR_LAMPS: [u64; 6] =
    [0x55e5_2a40_b5d7_9b20, 0xa885_ba5d_98ce_46bf, 0x5d43_8990_2b7a_1230, 0x84d6_9062_8d0f_4d29, 0x3418_d12b_aef0_2f3c, 0x9ef4_880c_6edb_2123];

/// CS_DepthProcessingHBO and CS_DepthProcessing. With the pack's, tiles far away were lit where they lie in shadow, and moved with the camera.
const SUN_TILES: [u64; 2] = [0x2f03_a2df_1050_3cef, 0x6298_cb5b_feb3_8e94];

/// CS_ShadowRenderTiled*: the sun's shadow from its maps, a tile of 16 x 16 pixels at a time. The pack's branch on `xor c, true` in many places, which AMD's driver can
/// compile to the wrong way round (silverspell03, VODKA #3969; there it is put right in every program for a Radeon). These branch on `c`.
pub(in crate::render) const SUN_DRAWN: [u64; 18] = [
    0x191e_caed_66ee_a3b1, 0xab54_55fc_6abb_804f, 0xce79_e9eb_a7ae_0348,
    0xd7db_5773_1ada_919b, 0xbe6c_e5d8_49d5_1127, 0x922e_1d0e_e1e1_9a85,
    0x20b7_8ee1_2ecd_b57d, 0xf133_e35e_fed2_a48a, 0x65de_113e_23fa_4fdd,
    0x31d7_0320_7b51_549a, 0x466e_c41d_3f9d_24c0, 0xfa0b_d10a_35bf_ef3c,
    0x804b_342c_b4b9_d1e9, 0x56f3_bf2d_9388_e5a7, 0x240c_b516_c1af_0bc3,
    0x1d44_a723_bdeb_bf27, 0xb4b0_4272_3270_7598, 0xabd7_a221_0689_8c66,
];

/// Glass and clear plastic: CS_RayPrePass_Alpha, TemporalResolve1_Alpha, Transmission, CS_AlphaTransmissionDepthTileGenerationMip25 and CS_AlphTransmissionPrefilterMip.
/// The pack's branch on `xor c, true` as those of [`SUN_DRAWN`] do. And the resolve is the title's own here, as in VODKA: the pack's keeps the last picture of a pixel
/// that has no ray as it is.
pub(in crate::render) const GLASS: [u64; 5] =
    [0xd2b1_69b8_2f67_ec5b, 0x3499_2f2b_65a7_89a5, 0xcad2_edef_5ece_a3ba, 0x9bdd_33d7_7fb8_ca0f, 0x2da4_beb3_8650_9b77];
/// The programs that draw glass and other see-through things. They take the corner of the light's grid they read by the lane's number, 0 to 31 on the console. A Radeon runs pixels in waves of 64:
/// the pack's programs give lanes 32 to 63 one number, so that half the rows read one corner, another each frame, and glass had bands that moved. Fidelity's and VODKA's
/// translators count anew from lane 32.
pub(in crate::render) const PANES: &[u64] = include!("panes.rs");

fn pane(hash: u64, stage: Stage) -> bool {
    stage == Pixel && PANES.binary_search(&hash).is_ok()
}

/// The glass's resolve where the light is finest. It leaves out the cleaning for Ray Reconstruction only while that takes the frames.
const FINE_GLASS: u64 = 0x1069_ceb5_74bc_92ca;

/// The reflections on all that is not see-through, polished metal above all: where their rays go, the two filters, the resolve and the blur. The pack's branch on
/// `xor c, true` as those of [`SUN_DRAWN`] do; where a surface is smooth AMD's Ray Regeneration leaves what these make as it is. What they do another way for Ray
/// Reconstruction they do only while that takes the frames ([`super::words`]).
pub(in crate::render) const POLISHED: [u64; 7] = [
    0x03e3_e267_83a5_799b, 0x7168_dd78_1ca7_efb9, 0xfd83_93c7_f4e0_e3da, 0x6338_1c32_50b2_87fa,
    0xff6f_df23_ce0b_9048, 0x7188_3e40_620a_567a, 0xdce0_85c0_7b94_14b6,
];

/// CS_RTDistantShadowTrace32_Tiled and CS_RTDistantShadowTraceLeakPlug32_Tiled.
const FAR_TILES: [u64; 2] = [0xa1b2_0bc4_7e3c_9597, 0xe8c9_6235_8d86_2e3f];

/// Programs that hand something on to each other another way than the pack's do: all of a group are Fidelity's, or none.
const TOGETHER: &[&[(u64, Stage)]] = &[
    // The sun's tiles: one counts them by class, the other writes the lists of the classes one behind the other by those counts.
    &[(0x6735_3810_417f_6c19, Compute), (0x4e9b_58cc_637d_9272, Compute)],
];

/// Those that do another thing than the pack's only while Ray Reconstruction takes the frames ([`super::words`]): what they hand on is then the rays'
/// own, not cleaned of noise before it is cleaned.
const FOR_RAY_RECONSTRUCTION: &[(u64, Stage)] = &[
    (0x03e3_e267_83a5_799b, Compute), // CS_RayBudgeting_Cull_RayBinning
    (0x7168_dd78_1ca7_efb9, Compute), // CS_RayPrePass_Opaque_SSR
    (0xfd83_93c7_f4e0_e3da, Compute), // the opaque ray pre-pass
    (0x6338_1c32_50b2_87fa, Compute), // SpatialFilter_Std
    (0xff6f_df23_ce0b_9048, Compute), // SpatialFilter
    (0x7188_3e40_620a_567a, Compute), // CS_TemporalResolve2_Opaque_FrameStatistics
    (0x4031_c6c0_5fa7_ec48, Compute), // CS_TemporalResolveOpaque_FrameStatistics
    (0xdce0_85c0_7b94_14b6, Compute), // BilateralBlur
    (0x1069_ceb5_74bc_92ca, Compute), // CS_TemporalResolveAlpha (glass)
    // The water's reflections: their resolve, and the two that place their rays. (None of them draws the water itself.)
    (0x441c_0b39_40dd_fa2d, Compute),
    (0x0494_59e0_c78e_0d50, Compute),
    (0x1127_6d0c_8bbe_180a, Compute),
];

/// CS_ProjDecalResolve_Vectorized paints decals (blood, dirt, marks) where a tile of 8 x 8 pixels shows more than one object. The pack's takes one over
/// nothing for nothing everywhere in it (`larp-shader`, `FiniteDecal::RootsAndReciprocals`). A decal with a hard edge divides by the width of that edge,
/// which is 0, and counts on infinity: it was not painted, and tiles without blood stood behind a necklace. This one is VODKA's, which keeps
/// the console's answer there and none that is no number. (larp-more-better and Tequila keep it too, but for three places.)
const PAINTS_MIXED_TILES: u64 = 0xc418_3d3c_bee2_8e8e;

/// The light in water (CS_TransmissionVolumetrics): GenerateTiles, which sorts its tiles into those with lamps and those without, Tiled_LocalLights
/// and VolumePortalsOnly. (The whole grid and Submerged are the pack's: the game's own do not translate here, so nobody knows what they read.) With the pack's, tiles within the reach of a lamp stood dark on the water. These are VODKA's.
pub(in crate::render) const WATER_LIGHT: [u64; 3] = [0x1aa2_47ed_3653_b616, 0x6f22_5b64_1c5b_0708, 0xa101_79ab_7eda_0dc3];

/// Those written by hand, all of them compute programs. Their text comes from the game's own, so this source has none of them: `build.rs` lists
/// those that lie in `shaders/fidelity/` on the PC that builds (`<hash>.compute.dxil`). One that is not there stays the pack's ([`has`]).
const WRITTEN: &[(u64, Written)] = include!(concat!(env!("OUT_DIR"), "/written.rs"));

/// Whether a program is ours in a run that expects Ray Reconstruction, or AMD's Ray Regeneration (`expects`, in this order). Two serve AMD's alone. The
/// one that says which pixels have reflections serves both: AMD's denoiser was fitted to the game's own noise there, which the pack's has not.
pub(super) fn serves(hash: u64, expects: [bool; 2]) -> bool {
    match hash {
        PAINTS_MIXED_TILES | FINE_GLASS => true,
        _ if WATER_LIGHT.contains(&hash) => true,
        _ if GLASS.contains(&hash) || POLISHED.contains(&hash) || pane(hash, Pixel) => true,
        _ if SUN_TILES.contains(&hash) || SUN_DRAWN.contains(&hash) || FAR_TILES.contains(&hash) || FAR_LAMPS.contains(&hash) => true,
        0x1782_9ac7_1aab_4e8d | 0xafee_a48b_bb99_13ad => expects[1],
        0xf0c9_1b4d_2578_f5bf => expects[0] || expects[1],
        _ => expects[0],
    }
}

pub(super) fn has(hash: u64, stage: Stage) -> bool {
    pane(hash, stage) || TRANSLATED.contains(&(hash, stage)) || FOR_RAY_RECONSTRUCTION.contains(&(hash, stage)) || (stage == Compute && WRITTEN.iter().any(|w| w.0 == hash))
}

pub(super) fn written(hash: u64, stage: Stage) -> Option<&'static Written> {
    WRITTEN.iter().find(|w| w.0 == hash && stage == Compute).map(|w| &w.1)
}

/// The group a program is in, and its number.
pub(super) fn together(hash: u64, stage: Stage) -> Option<(usize, &'static [(u64, Stage)])> {
    TOGETHER.iter().copied().enumerate().find(|(_, group)| group.contains(&(hash, stage)))
}

/// All that a program here comes of besides the translator.
pub(super) fn feed(to: &mut dyn FnMut(&[u8])) {
    TRANSLATED.iter().chain(FOR_RAY_RECONSTRUCTION).for_each(|(hash, _)| to(&hash.to_le_bytes()));
    PANES.iter().for_each(|hash| to(&hash.to_le_bytes()));
    TOGETHER.iter().for_each(|group| to(&group.iter().flat_map(|(hash, _)| hash.to_le_bytes()).collect::<Vec<_>>()));
    for (hash, w) in WRITTEN {
        [&hash.to_le_bytes()[..], w.code, w.views.as_bytes()].into_iter().for_each(&mut *to);
    }
}

#[cfg(test)]
pub(super) fn all_written() -> impl Iterator<Item = (u64, &'static Written)> {
    WRITTEN.iter().map(|w| (w.0, &w.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_program_stands_in_the_list_once() {
        let mut all: Vec<(u64, Stage)> =
            TRANSLATED.iter().chain(FOR_RAY_RECONSTRUCTION).copied().chain(WRITTEN.iter().map(|w| (w.0, Compute))).chain(PANES.iter().map(|&h| (h, Pixel))).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        assert!(all.iter().all(|&(hash, stage)| has(hash, stage)));
        assert!(!has(0, Compute) && !has(all[0].0, Stage::Quad));
    }

    #[test]
    fn each_denoiser_has_its_own_programs_and_both_have_the_mask_of_the_reflections() {
        let of = |expects| [0x1782_9ac7_1aab_4e8d, 0xf0c9_1b4d_2578_f5bf, 0x7188_3e40_620a_567a].map(|hash| serves(hash, expects));
        assert_eq!([of([true, false]), of([false, true]), of([false, false])], [[false, true, true], [true, true, true], [false, false, true]]);
    }

    #[test]
    fn blood_is_painted_by_ours_in_every_run() {
        assert!([[false; 2], [true, false], [false, true]].into_iter().all(|expects| serves(PAINTS_MIXED_TILES, expects)));
    }

    #[test]
    fn the_suns_tiles_and_far_lamps_are_ours_in_every_run() {
        for (hash, stage) in SUN_TILES.map(|h| (h, Compute)).into_iter().chain(SUN_DRAWN.map(|h| (h, Compute))).chain(FAR_TILES.map(|h| (h, Compute))).chain(FAR_LAMPS.map(|h| (h, Pixel))) {
            assert!([[false; 2], [true, false], [false, true]].into_iter().all(|expects| serves(hash, expects)) && (has(hash, stage) || FAR_TILES.contains(&hash)));
        }
    }

    #[test]
    fn the_light_in_water_is_ours_in_every_run() {
        for hash in WATER_LIGHT {
            assert!([[false; 2], [true, false], [false, true]].into_iter().all(|expects| serves(hash, expects)));
        }
    }

    #[test]
    fn glass_and_metal_are_ours_in_every_run() {
        for hash in GLASS.into_iter().chain([FINE_GLASS]).chain(POLISHED) {
            assert!([[false; 2], [true, false], [false, true]].into_iter().all(|expects| serves(hash, expects)) && has(hash, Compute));
        }
    }

    #[test]
    fn panes_are_ours_in_every_run() {
        assert!(PANES.is_sorted() && PANES.contains(&0xb375_6505_5f2f_7d3b));
        for &hash in PANES {
            assert!([[false; 2], [true, false], [false, true]].into_iter().all(|expects| serves(hash, expects)) && has(hash, Pixel));
        }
    }

    #[test]
    fn a_program_is_in_one_group_at_the_most_and_none_of_a_group_is_missing() {
        let mut all: Vec<(u64, Stage)> = TOGETHER.concat();
        assert!(all.iter().all(|&(hash, stage)| has(hash, stage)));
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        assert_eq!(together(0x4e9b_58cc_637d_9272, Compute).map(|(n, group)| (n, group.len())), Some((0, 2)));
        assert_eq!(together(0x34fb_51b8_a031_2e82, Compute), None);
    }
}
