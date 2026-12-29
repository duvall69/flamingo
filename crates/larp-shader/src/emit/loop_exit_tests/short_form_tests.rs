//! The short forms of `by_hash::OWN_FLOATS` and `by_hash::LISTS_OF_16` against the long ones, bit by
//! bit, on the host's card or, with `LARP_WARP=1`, on WARP.

use super::*;
use crate::emit::by_hash::{Lowering, enter_lowering};

const M0: u32 = 124;
const LITERAL: u32 = 255;

/// Group id in s21, the output's descriptor in s[8:11], `64 * group + thread` in v5.
fn head() -> Vec<u32> {
    let mut w = vec![s_mov_b32(21, 5), s_mov_b32(5, inline(0))];
    w.extend([0x3D << 26 | 0x02 << 18 | 8 << 6 | 4 >> 1, 125 << 25]);
    w.extend([
        vop1_mov(5, 21),
        vop2(V_LSHLREV_B32, 5, inline(6), V + 5),
        vop2(V_ADD_NC_U32, 5, V + 5, V),
    ]);
    w
}

/// Stores v4 for the thread and ends.
fn tail(w: &mut Vec<u32>) {
    w.push(vop2(V_LSHLREV_B32, 5, inline(2), V + 5));
    w.extend([0xE000_0000 | 0x1C << 18 | 1 << 12, 0x80 << 24 | (8 >> 2) << 16 | 4 << 8 | 5]);
    w.push(sopp(0x01, 0));
}

fn literal(reg: u32, bits: u32) -> [u32; 2] {
    [vop1_mov(reg, LITERAL), bits]
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    HalfNearest,
    HalfCut,
    Max(u32),
    Min(u32),
    Clamp,
}

/// `of` applied to the f32 whose top 8 bits are the thread's number and whose others are `low`.
fn floats(of: Of, low: u32) -> Vec<u32> {
    let mut w = head();
    w.push(vop2(V_LSHLREV_B32, 6, inline(24), V + 5));
    w.extend([vop2(V_OR_B32, 6, LITERAL, V + 6), low]);
    match of {
        Of::HalfNearest => w.push(0x7E00_0000 | 4 << 17 | 0x0A << 9 | (V + 6)),
        Of::HalfCut => {
            // s_setreg_imm32_b32 hwreg(HW_REG_MODE, 2, 2), 3
            w.extend([0xB000_0000 | 0x15 << 23 | 1 | 2 << 6 | 1 << 11, 3]);
            w.push(0x7E00_0000 | 4 << 17 | 0x0A << 9 | (V + 6));
        }
        Of::Max(b) | Of::Min(b) => {
            w.extend(literal(7, b));
            let op = if matches!(of, Of::Max(_)) { 0x10 } else { 0x0F };
            w.push(vop2(op, 4, V + 6, V + 7));
        }
        // v_med3_f32 v4, v6, 0, 1.0
        Of::Clamp => w.extend([0xD400_0000 | 0x157 << 16 | 4, (V + 6) | inline(0) << 9 | 242 << 18]),
    }
    tail(&mut w);
    w
}

/// 16 registers from v10, one of them read, or written, at the group's number past `base`.
fn list(write: bool, base: i32) -> Vec<u32> {
    let mut w = head();
    for k in 0..20 {
        w.extend(literal(10 + k, if write { 0 } else { 0x1_0001 * (k + 1) }));
    }
    // s_add_i32 m0, s21, base
    w.extend([0x8000_0000 | 0x02 << 23 | M0 << 16 | LITERAL << 8 | 21, base as u32]);
    if write {
        w.push(vop1_mov(4, inline(1)));
        w.push(0x7E00_0000 | 10 << 17 | 0x42 << 9 | (V + 4));
        w.push(vop1_mov(4, inline(0)));
        for k in 0..16 {
            w.push(vop2(V_LSHLREV_B32, 6, inline(k), V + 10 + k));
            w.push(vop2(V_OR_B32, 4, V + 4, V + 6));
        }
    } else {
        w.push(0x7E00_0000 | 4 << 17 | 0x43 << 9 | (V + 10));
    }
    tail(&mut w);
    w
}

fn made(words: Vec<u32>, short: bool) -> HostShader {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            lower::TEST_OWN_FLOATS.set(None);
        }
    }
    lower::TEST_OWN_FLOATS.set(Some(short));
    let _back = Back;
    let _rule = enter_lowering(Lowering { finite_products: true, lists_of_16: short, ..Default::default() });
    let mut native = native_program(words);
    native.vgprs = 32;
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let io = io::raise(&p, &native).expect("io::raise");
    lower::take_needs();
    let shader = emit_program(&EMPTY, &native, &p, &st, &io, &res).expect("emit").0.shader;
    lower::take_needs();
    if let Ok(mut v) = Validator::load(Validator::default_path().as_deref()) {
        v.validate(&mut shader.dxil.clone()).expect("DXIL validation");
    }
    shader
}

#[test]
fn the_short_forms_are_valid_and_shorter() {
    let all = [Of::HalfNearest, Of::HalfCut, Of::Max(0), Of::Min(0), Of::Clamp].map(|of| floats(of, 0));
    for words in all.into_iter().chain([list(false, 0), list(true, 0)]) {
        assert!(made(words.clone(), true).dxil.len() < made(words, false).dxil.len());
    }
}

/// The console's f32 to f16.
#[cfg(feature = "host")]
fn half(x: u32, cut: bool) -> u32 {
    let (sign, a) = (x >> 16 & 0x8000, x & 0x7FFF_FFFF);
    let bits = if a > 0x7F80_0000 {
        a >> 13 & 0x3FF | 0x7E00
    } else if a == 0x7F80_0000 {
        0x7C00
    } else {
        // In units of the half's last place.
        let v = f64::from(f32::from_bits(a));
        let e = ((a >> 23) as i32 - 127).max(-14);
        let steps = v / f64::from(e - 10).exp2();
        let n = if cut { steps.trunc() } else { steps.round_ties_even() } as u32;
        let n = n + ((e + 14) as u32) * 0x400;
        if n >= 0x7C00 { if cut { 0x7BFF } else { 0x7C00 } } else { n }
    };
    bits | sign
}

#[cfg(feature = "host")]
const LOW: [u32; 24] = [
    0, 1, 0xFFF, 0x1000, 0x1001, 0x1FFF, 0x2000, 0x2FFF, 0x3000, 0x3001, 0x40_0000, 0x7F_EFFF, 0x7F_F000, 0x7F_FFFF, 0x80_0000, 0x80_0001,
    0x80_1000, 0x80_3000, 0x80_3001, 0xAA_AAAB, 0xC0_0000, 0xFF_EFFF, 0xFF_F000, 0xFF_FFFF,
];

#[cfg(feature = "host")]
fn compare(of: Of) {
    let warp = std::env::var("LARP_WARP").is_ok_and(|w| w == "1");
    for low in LOW {
        let (long, short) = (super::run::dispatch(&made(floats(of, low), false)), super::run::dispatch(&made(floats(of, low), true)));
        for (i, (&l, &s)) in (0u32..).zip(long.iter().zip(&short)) {
            let x = i << 24 | low;
            // WARP keeps other bits of a NaN than the RX 9000, the only cards that take the form.
            let nan = |h: u32| h & 0x7C00 == 0x7C00 && h & 0x3FF != 0;
            if warp && matches!(of, Of::HalfNearest | Of::HalfCut) && nan(s) && nan(l) {
                continue;
            }
            assert_eq!(s, l, "{of:?} of {x:08x}: short {s:08x}, long {l:08x}");
            if matches!(of, Of::HalfNearest | Of::HalfCut) {
                assert_eq!(s & 0xFFFF, half(x, of == Of::HalfCut), "{of:?} of {x:08x}");
            }
        }
    }
}

#[cfg(feature = "host")]
#[test]
#[ignore = "runs on the card; see each_lane_leaves_on_its_own"]
fn halves_have_the_same_bits() {
    compare(Of::HalfNearest);
    compare(Of::HalfCut);
}

#[cfg(feature = "host")]
#[test]
#[ignore = "runs on the card; see each_lane_leaves_on_its_own"]
fn maximum_minimum_and_clamp_have_the_same_bits() {
    // WARP does not order the two zeros as the RX 9000 does, and never gets the form.
    if std::env::var("LARP_WARP").is_ok_and(|w| w == "1") {
        return;
    }
    for b in [0, 0x8000_0000, 0x7FC0_0000] {
        compare(Of::Max(b));
        compare(Of::Min(b));
    }
    compare(Of::Clamp);
}

#[cfg(feature = "host")]
#[test]
#[ignore = "runs on the card; see each_lane_leaves_on_its_own"]
fn lists_give_the_same_register() {
    for write in [false, true] {
        for base in [-1, 3, 7, 11, 12] {
            let (long, short) = (super::run::dispatch(&made(list(write, base), false)), super::run::dispatch(&made(list(write, base), true)));
            assert_eq!(long, short, "write {write} base {base}");
            for (i, &s) in (0i32..).zip(&short) {
                let at = base + i / THREADS as i32;
                let want = match (write, at) {
                    (_, -1) => 0,
                    (false, k) => 0x1_0001 * (k as u32 + 1),
                    (true, k) => 1 << k,
                };
                assert_eq!(s, want, "write {write} register {at}");
            }
        }
    }
}
