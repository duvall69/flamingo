//! Steps of ours in the programs that trace the sun's shadow, for while Ray Reconstruction takes the frames.
//!
//! The game cleans that shadow itself: it keeps a mean of a pixel's last results, blurs each block of 8 x 8 by a width the program writes, and lets
//! the rays follow one pattern of noise over the whole screen. Ray Reconstruction is a denoiser of its own, and wants the samples as they are. So while
//! user word 0, which none of these programs reads, holds [`ON`], a mean holds one result, the width is 0, and each pixel draws its own texel of the
//! noise in each frame, from user word 1. With any other word there the program does what the game's does.
//!
//! The two that trace one pixel in two (a41f0b553a07e79d, ffd9788ba9fec033) are the game's own, unchanged: they give the other pixels their history, and
//! without the mean and the blur those stand still while a shadow moves.
//!
//! None of this has been seen on an NVIDIA card. Three more rays a pixel, which Fidelity traces here, are left out.
//!
//! (What to change, and why, is from Fidelity's `sun_rr.hlsli`, GPL-3.0-or-later. Here each change is a step between two instructions of the game's own
//! program, by the place of the second.)

use super::lower::sun::Step;
use crate::ShaderError;
use crate::gfx10::{Encoding, Instruction};
use crate::ir::{Inst, NONE, Program, Reg};

/// What user word 0 holds while Ray Reconstruction takes the frames.
pub(super) const ON: u32 = 0x5252_3173;

const EXEC: u8 = 126;
const VNOP: u32 = 0x7E00_0000;
const MARK: u32 = 0x5353_4851;

/// The steps of a program by its hash: before which instruction each stands.
const STEPS: &[(u64, &[(usize, Step)])] = &[
    (0x1250_dc06_56b3_c091, &[
        (0xb38, Step::Noise { index: 35, x: 19, y: 20 }),
        (0x9dfc, Step::Noise { index: 32, x: 4, y: 5 }),
        (0x128bc, Step::Cap(24)),
        (0x12fc0, Step::Width(24)),
        (0x1378c, Step::Noise { index: 35, x: 19, y: 20 }),
        (0x1ca04, Step::Noise { index: 32, x: 4, y: 5 }),
        (0x2548c, Step::Cap(24)),
        (0x25b90, Step::Width(21)),
        (0x262d4, Step::Noise { index: 24, x: 4, y: 5 }),
        (0x2f540, Step::Noise { index: 8, x: 4, y: 5 }),
        (0x37f94, Step::Cap(7)),
        (0x38698, Step::Width(6)),
    ]),
    (0x43ce_3255_529b_200a, &[
        (0x924, Step::Noise { index: 26, x: 14, y: 15 }),
        (0x5c14, Step::Noise { index: 28, x: 4, y: 5 }),
        (0xaa14, Step::Cap(19)),
        (0xb114, Step::Width(16)),
        (0xb7b0, Step::Noise { index: 21, x: 4, y: 5 }),
        (0x10ad0, Step::Noise { index: 9, x: 4, y: 5 }),
        (0x158dc, Step::Cap(7)),
        (0x15fe0, Step::Width(6)),
    ]),
    (0x534b_3645_dd34_4ab2, &[
        (0xb30, Step::Noise { index: 32, x: 19, y: 20 }),
        (0x5c30, Step::Noise { index: 27, x: 4, y: 5 }),
        (0xa68c, Step::Width(22)),
        (0xae70, Step::Noise { index: 32, x: 19, y: 20 }),
        (0xff48, Step::Noise { index: 27, x: 4, y: 5 }),
        (0x14994, Step::Width(20)),
        (0x150f8, Step::Noise { index: 22, x: 4, y: 5 }),
        (0x1a1cc, Step::Noise { index: 8, x: 4, y: 5 }),
        (0x1ec24, Step::Width(5)),
    ]),
    (0x8137_8347_8ebb_80e6, &[
        (0xb24, Step::Noise { index: 33, x: 19, y: 20 }),
        (0x5c28, Step::Noise { index: 31, x: 4, y: 5 }),
        (0xa698, Step::Cap(24)),
        (0xad9c, Step::Width(24)),
        (0xb568, Step::Noise { index: 33, x: 19, y: 20 }),
        (0x10658, Step::Noise { index: 31, x: 4, y: 5 }),
        (0x150c0, Step::Cap(24)),
        (0x157c4, Step::Width(21)),
        (0x15f08, Step::Noise { index: 24, x: 4, y: 5 }),
        (0x1aff8, Step::Noise { index: 8, x: 4, y: 5 }),
        (0x1fa4c, Step::Cap(7)),
        (0x20150, Step::Width(6)),
    ]),
    (0x8816_46f6_29ed_5b13, &[
        (0x91c, Step::Noise { index: 23, x: 14, y: 15 }),
        (0x3b44, Step::Noise { index: 22, x: 4, y: 5 }),
        (0x6958, Step::Width(15)),
        (0x6ff4, Step::Noise { index: 17, x: 4, y: 5 }),
        (0xa22c, Step::Noise { index: 9, x: 4, y: 5 }),
        (0xd04c, Step::Width(5)),
    ]),
    (0xb1e1_f8b5_8b12_a8bb, &[
        (0x92c, Step::Noise { index: 25, x: 14, y: 15 }),
        (0x3b4c, Step::Noise { index: 27, x: 4, y: 5 }),
        (0x6948, Step::Cap(19)),
        (0x7048, Step::Width(16)),
        (0x76e4, Step::Noise { index: 19, x: 4, y: 5 }),
        (0xa920, Step::Noise { index: 9, x: 4, y: 5 }),
        (0xd714, Step::Cap(7)),
        (0xde18, Step::Width(6)),
    ]),
    (0xe9c3_9e7e_fe3c_508d, &[
        (0x91c, Step::Noise { index: 24, x: 14, y: 15 }),
        (0x5c08, Step::Noise { index: 23, x: 4, y: 5 }),
        (0xaa08, Step::Width(15)),
        (0xb0a4, Step::Noise { index: 18, x: 4, y: 5 }),
        (0x103b4, Step::Noise { index: 9, x: 4, y: 5 }),
        (0x151c8, Step::Width(5)),
    ]),
    (0xfb51_5ca9_5d69_4c18, &[
        (0xb48, Step::Noise { index: 33, x: 19, y: 20 }),
        (0x9e18, Step::Noise { index: 28, x: 4, y: 5 }),
        (0x128a4, Step::Width(22)),
        (0x13088, Step::Noise { index: 33, x: 19, y: 20 }),
        (0x1c310, Step::Noise { index: 28, x: 4, y: 5 }),
        (0x24d94, Step::Width(20)),
        (0x254f4, Step::Noise { index: 22, x: 4, y: 5 }),
        (0x2e740, Step::Noise { index: 8, x: 4, y: 5 }),
        (0x37164, Step::Width(5)),
    ]),
];

fn of_program(hash: u64) -> &'static [(usize, Step)] {
    STEPS.iter().find(|s| s.0 == hash).map_or(&[], |s| s.1)
}

/// The step an instruction is, if it is one of ours.
pub(crate) fn of(inst: &Instruction) -> Option<Step> {
    let w = &inst.words;
    if w.len() != 4 || w[0] != VNOP || w[1] != MARK {
        return None;
    }
    STEPS.get(w[2] as usize)?.1.get(w[3] as usize).map(|s| s.1)
}

/// The registers a step reads.
pub(crate) fn reads(step: Step) -> Vec<Reg> {
    let mut all: Vec<Reg> = match step {
        Step::Noise { index, x, y } => vec![Reg::V(index), Reg::V(x), Reg::V(y)],
        Step::Cap(r) | Step::Width(r) => vec![Reg::V(r)],
    };
    all.push(Reg::S(EXEC));
    all
}

fn written(step: Step) -> Reg {
    match step {
        Step::Noise { index: r, .. } | Step::Cap(r) | Step::Width(r) => Reg::V(r),
    }
}

/// `p` with its steps; None for a program that has none. All of them, or an error: with some alone the picture would be neither the game's nor ours.
pub(super) fn with_steps(hash: u64, p: &Program) -> Option<Result<Program, ShaderError>> {
    let program = STEPS.iter().position(|s| s.0 == hash)?;
    if p.wave64 {
        return Some(Err(ShaderError::Unsupported { offset: 0, what: "a sun program of 64 lanes" }));
    }
    Some(crate::ir::rebuilt(p, |blocks| {
        for (k, &(at, step)) in of_program(hash).iter().enumerate() {
            let mut found = false;
            for block in blocks.iter_mut() {
                let Some(i) = block.insts.iter().position(|i| i.machine.offset == at && of(&i.machine).is_none()) else { continue };
                let machine = Instruction { offset: at, encoding: Encoding::Vop1, opcode: 0, words: vec![VNOP, MARK, program as u32, k as u32] };
                let fields = machine.fields(false);
                let inst = Inst {
                    fields,
                    reads: reads(step).into_iter().map(|r| (r, NONE)).collect(),
                    writes: vec![(written(step), NONE)],
                    machine,
                };
                block.insts.insert(i, inst);
                found = true;
            }
            if !found {
                return Err("the place of a step in a sun program");
            }
        }
        Ok(())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sun_program_has_its_noise_and_width_and_its_steps_stand_in_order() {
        assert!(STEPS.len() == 8 && STEPS.is_sorted_by_key(|s| s.0));
        for (hash, steps) in STEPS {
            assert!(steps.is_sorted_by_key(|s| s.0), "{hash:016x}");
            let count = |f: fn(&Step) -> bool| steps.iter().filter(|s| f(&s.1)).count();
            let widths = count(|s| matches!(s, Step::Width(_)));
            // (Two rays draw from the noise in each section, and each section ends in one width.)
            assert_eq!(count(|s| matches!(s, Step::Noise { .. })), 2 * widths, "{hash:016x}");
            assert!([0, widths].contains(&count(|s| matches!(s, Step::Cap(_)))), "{hash:016x}");
        }
    }
}
