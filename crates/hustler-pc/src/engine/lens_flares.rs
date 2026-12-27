//! The strength of the title's lens flares, and its film grain and chromatic aberration left out, build 1.0.2.1 only: the settings' `lens_flares`,
//! `film_grain` and `chromatic_aberration` rows.
//!
//! From our VODKA, which has it after larp 1.4 (`larp_hle::screenfx`, GPL-3.0-or-later), which can leave them out.
//!
//! Once a frame the title builds its post-processing settings from the frame's time-of-day
//! values (one `f32` a variable). The one call that does it is redirected: below 100%
//! `postfx_lens_flares_intensity` is made that part of itself before it, and is put back when
//! it returns, so nothing else the title does with the value changes. No shader is touched: a
//! change shows at once. At 100% the call runs as it is. The grain and the aberration are made nought in the same way when they are left out;
//! nought is their default in the title's own table of these values (0x1465d9a20: index, hash of the name, default).

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use larp_game::settings::ScreenEffect;
use larp_loader::callhook::{self, Regs};

/// `0x14162dda4: call 0x14162ddb0`, the post-processing settings built.
const BUILD_CALL_SITE: usize = 0x0162_dda4;
const BUILDER: usize = 0x0162_ddb0;
/// The frame's values, one `f32` a variable, by the variable's index.
const VALUES: usize = 0x0ab4_8d40;
/// `postfx_lens_flares_intensity`.
const INTENSITY: usize = 0x33c;
/// `postfx_noise`.
const GRAIN: usize = 0x28f;
/// `chrom_aberration_coeff` and `chrom_aberration_coeff2`.
const ABERRATION: [usize; 2] = [0x336, 0x337];
/// What is changed, in the order of [`Own`].
const CHANGED: [usize; 4] = [INTENSITY, GRAIN, ABERRATION[0], ABERRATION[1]];
/// The title's own of each.
type Own = [f32; 4];

static NO_GRAIN: AtomicBool = AtomicBool::new(false);
static NO_ABERRATION: AtomicBool = AtomicBool::new(false);

/// The part of the title's strength that is kept, 0.0 to 1.0 (`f32` bits).
static PART: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
/// Where the title has the frame's values; 0 while nothing is hooked.
static AT: AtomicUsize = AtomicUsize::new(0);
static RETURN_STUB: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// While the builder runs: where it returns to, and the title's values.
    static UNDER_WAY: Cell<(u64, Own)> = const { Cell::new((0, [0.0; 4])) };
}

/// The option's value; `None` is the title's own strength.
pub fn set(part: Option<f32>) {
    let part = part.filter(|p| p.is_finite()).unwrap_or(1.0).clamp(0.0, 1.0);
    PART.store(part.to_bits(), Ordering::Relaxed);
}

/// The part of the title's strength that is kept.
pub fn part() -> f32 {
    f32::from_bits(PART.load(Ordering::Relaxed))
}

/// Whether the title's values can be changed.
pub fn there() -> bool {
    AT.load(Ordering::Relaxed) != 0
}

/// Whether the player wants the grain or the aberration.
pub fn keep(effect: ScreenEffect, kept: bool) {
    match effect {
        ScreenEffect::FilmGrain => NO_GRAIN.store(!kept, Ordering::Relaxed),
        ScreenEffect::ChromaticAberration => NO_ABERRATION.store(!kept, Ordering::Relaxed),
        _ => {}
    }
}

/// Before the builder: the values made what is wanted.
unsafe extern "C" fn building(regs: *mut Regs) {
    let part = part();
    let (no_grain, no_aberration) = (NO_GRAIN.load(Ordering::Relaxed), NO_ABERRATION.load(Ordering::Relaxed));
    let at = AT.load(Ordering::Acquire);
    if at == 0 || part >= 1.0 && !no_grain && !no_aberration {
        return;
    }
    // SAFETY: the title's value, of the build `install` checked; `regs` is
    // `callhook`'s saved registers, whose `ret` may be replaced with its stub.
    unsafe {
        let values = at as *mut f32;
        let own = CHANGED.map(|i| values.add(i).read());
        UNDER_WAY.set(((*regs).ret, own));
        values.add(INTENSITY).write(own[0] * part);
        if no_grain {
            values.add(GRAIN).write(0.0);
        }
        if no_aberration {
            ABERRATION.into_iter().for_each(|i| values.add(i).write(0.0));
        }
        (*regs).ret = RETURN_STUB.load(Ordering::Acquire) as u64;
    }
}

/// The builder returned: the title's values back, and on to its caller.
unsafe extern "C" fn built(_rax: u64, back_to: *mut u64) {
    let (back, own) = UNDER_WAY.get();
    // SAFETY: what `building` kept on this thread; `back_to` is the stub's
    // slot for the return address.
    unsafe {
        let values = AT.load(Ordering::Acquire) as *mut f32;
        CHANGED.into_iter().zip(own).for_each(|(i, v)| values.add(i).write(v));
        *back_to = back;
    }
}

/// Redirects the call that builds the post-processing settings.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(base: usize) {
    let done = callhook::after_stub(built).and_then(|stub| {
        RETURN_STUB.store(stub, Ordering::Release);
        // SAFETY: the caller's promise; the bytes are checked to be that call first.
        unsafe { callhook::redirect_call(base + BUILD_CALL_SITE, base + BUILDER, building) }
    });
    match done {
        Ok(()) => {
            AT.store(base + VALUES, Ordering::Release);
            tracing::info!("lens flares, film grain, chromatic aberration: hook installed");
        }
        Err(e) => tracing::warn!(error = %e, "lens flares: not hooked, the lens_flares, film_grain and chromatic_aberration options do nothing"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one test that touches the statics.
    #[test]
    fn the_strength_is_scaled_for_the_builder_and_put_back() {
        let mut values = vec![0.25f32; 0x400];
        values[INTENSITY] = 0.8;
        AT.store(values.as_mut_ptr() as usize, Ordering::Release);
        RETURN_STUB.store(0x1234, Ordering::Release);
        // SAFETY: plain numbers.
        let mut regs: Regs = unsafe { std::mem::zeroed() };
        let value = |i: usize| unsafe { (AT.load(Ordering::Acquire) as *const f32).add(i).read_volatile() };
        let read = || value(INTENSITY);

        for value in [None, Some(1.0), Some(f32::NAN), Some(7.0)] {
            set(value);
            regs.ret = 0x99;
            // SAFETY: our value and registers.
            unsafe { building(&mut regs) };
            assert_eq!((regs.ret, read()), (0x99, 0.8), "{value:?} leaves the title's own");
        }
        for (value, seen) in [(0.5, 0.4), (0.1, 0.08), (0.0, 0.0), (-3.0, 0.0)] {
            set(Some(value));
            regs.ret = 0x99;
            // SAFETY: our value and registers.
            unsafe { building(&mut regs) };
            assert_eq!(regs.ret, 0x1234);
            assert!((read() - seen).abs() < 1e-6, "{value}");
            // Changed while the builder runs: the title's strength still comes back.
            set(None);
            let mut back = 0;
            // SAFETY: our slot.
            unsafe { built(0, &mut back) };
            assert_eq!((back, read()), (0x99, 0.8));
        }
        // The grain and the aberration, each alone: nothing but its own values, and they come back.
        for (effect, its) in [(ScreenEffect::FilmGrain, &[GRAIN][..]), (ScreenEffect::ChromaticAberration, &ABERRATION[..])] {
            keep(effect, false);
            regs.ret = 0x99;
            // SAFETY: our values and registers.
            unsafe { building(&mut regs) };
            assert_eq!(regs.ret, 0x1234);
            for i in 0..0x400 {
                let own = if i == INTENSITY { 0.8 } else { 0.25 };
                assert_eq!(value(i), if its.contains(&i) { 0.0 } else { own }, "{effect:?} {i:#x}");
            }
            keep(effect, true);
            let mut back = 0;
            // SAFETY: our slot.
            unsafe { built(0, &mut back) };
            assert!(back == 0x99 && (0..0x400).all(|i| value(i) == if i == INTENSITY { 0.8 } else { 0.25 }), "{effect:?}");
        }
        AT.store(0, Ordering::Release);
    }
}
