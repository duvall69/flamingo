//! What the player's settings make of a pad before the game gets it: which button presses which, how the sticks answer, and buttons that change to
//! the first person's view. From our VODKA (GPL-3.0-or-later), whose rules these are: only while the game is played (menus, the map and the wheel get
//! the pad as it is), a button keeps what it pressed until it is let go, and keys and mouse come in afterwards.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use crate::pad::*;
use crate::vehicle::Seat;

/// The buttons in the order of the settings; L2 and R2 are the triggers.
const COUNT: usize = 16;
const BUTTONS: [u32; COUNT] =
    [A, B, X, Y, LEFT_SHOULDER, RIGHT_SHOULDER, 0, 0, LEFT_STICK, RIGHT_STICK, UP, DOWN, LEFT, RIGHT, MENU, VIEW];
const L2: usize = 6;
const R2: usize = 7;
/// On foot, in a car, in a boat, in the air, with a drone.
pub const SEATS: usize = 5;

/// What each button presses for each seat: 1 to 16, 0 for itself.
static PRESSES: [[AtomicU8; COUNT]; SEATS] = [const { [const { AtomicU8::new(0) }; COUNT] }; SEATS];

/// Button `button` presses `to` (1 to 16; none: itself) in `seat`.
pub fn press(seat: usize, button: usize, to: Option<u8>) {
    if let Some(place) = PRESSES.get(seat).and_then(|s| s.get(button)) {
        place.store(to.filter(|&to| usize::from(to) <= COUNT).unwrap_or(0), Relaxed);
    }
}

/// A seat none of whose buttons is chosen has those of a walk.
fn presses(seat: Seat) -> [usize; COUNT] {
    let of = |seat: usize| PRESSES[seat].each_ref().map(|p| usize::from(p.load(Relaxed)));
    let own = of(match seat {
        Seat::None | Seat::Passenger => 0,
        Seat::Driver => 1,
        Seat::BoatDriver => 2,
        Seat::AircraftPilot => 3 + usize::from(crate::vehicle::flies_drone()),
    });
    let chosen = if own == [0; COUNT] { of(0) } else { own };
    std::array::from_fn(|at| if chosen[at] == 0 { at } else { chosen[at] - 1 })
}

/// A trigger below this is let go; one that presses a button does so from the second on, until it is back under the third.
const REST: f32 = 0.05;
const PRESS: f32 = 0.5;
const LIFT: f32 = 0.3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Held {
    #[default]
    No,
    As(usize),
    /// Down since something of ours had the input: it does nothing until it is let go.
    Passed,
}

#[derive(Default)]
struct Remap {
    held: [Held; COUNT],
    pulled: [bool; 2],
}

fn pull(pad: &PadState, at: usize) -> f32 {
    if at == L2 { pad.left_trigger } else { pad.right_trigger }
}

fn down(pad: &PadState, at: usize) -> bool {
    if at == L2 || at == R2 { pull(pad, at) > REST } else { pad.buttons & BUTTONS[at] != 0 }
}

impl Remap {
    /// `raw` as the game gets it; `out`: something of ours has the input, and `real` is what the pad holds all the same.
    fn apply(&mut self, real: &PadState, raw: PadState, out: bool, play: impl Fn() -> bool, wanted: &[usize; COUNT]) -> PadState {
        for at in 0..COUNT {
            if !down(real, at) {
                self.held[at] = Held::No;
            } else if out || !down(&raw, at) {
                self.held[at] = Held::Passed;
            } else if self.held[at] == Held::No {
                self.held[at] = Held::As(if wanted[at] == at || !play() { at } else { wanted[at] });
            }
        }
        for (at, pulled) in [L2, R2].into_iter().zip(&mut self.pulled) {
            *pulled = pull(real, at) >= if *pulled { LIFT } else { PRESS };
        }
        let presses = |at: usize| match self.held[at] {
            Held::As(to) => Some(to),
            Held::No | Held::Passed => (wanted[at] == at).then_some(at),
        };
        let other = || (0..COUNT).filter(|&at| presses(at) != Some(at));
        let mut pad = raw;
        for at in other() {
            match at {
                L2 => pad.left_trigger = 0.0,
                R2 => pad.right_trigger = 0.0,
                _ => pad.buttons &= !BUTTONS[at],
            }
        }
        for at in other().filter(|&at| down(&raw, at)) {
            let Some(to) = presses(at) else { continue };
            let trigger = at == L2 || at == R2;
            if !trigger || self.pulled[at - L2] {
                pad.buttons |= BUTTONS[to];
            }
            // (A trigger for the other keeps how far it is pulled.)
            let far = if trigger { pull(&raw, at) } else { 1.0 };
            match to {
                L2 => pad.left_trigger = pad.left_trigger.max(far),
                R2 => pad.right_trigger = pad.right_trigger.max(far),
                _ => {}
            }
        }
        pad
    }
}

/// How the left stick answers and the right one: percent, and whether small moves are softer.
static SENSITIVITY: [AtomicU32; 2] = [const { AtomicU32::new(100) }; 2];
static SOFTER: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

pub fn stick(right: bool, sensitivity: f64) {
    SENSITIVITY[usize::from(right)].store((sensitivity * 100.0).round() as u32, Relaxed);
}

pub fn stick_softer(right: bool, on: bool) {
    SOFTER[usize::from(right)].store(on, Relaxed);
}

/// The way stays the same; only how far changes. (Most pads reach past 1 at a slant: that is the full push there.)
fn shape(x: f32, y: f32, percent: u32, softer: bool) -> (f32, f32) {
    let reach = x.hypot(y);
    if (percent, softer) == (100, false) || reach == 0.0 || !reach.is_finite() {
        return (x, y);
    }
    let pushed = reach.min(1.0);
    let eased = if softer { pushed * pushed } else { pushed };
    let scale = (eased * percent as f32 / 100.0).min(1.0) / pushed;
    (x * scale, y * scale)
}

/// Which buttons change to the first person's view and back: 0 none, else one of [`CHORDS`].
static CHORD: AtomicU8 = AtomicU8::new(1);
static CHANGES_VIEW: OnceLock<fn()> = OnceLock::new();
/// What is held, and what is then pressed.
const CHORDS: [(u32, u32); 4] = [(VIEW, RIGHT_STICK), (VIEW, UP), (LEFT_SHOULDER, RIGHT_STICK), (LEFT_STICK, RIGHT_STICK)];

pub fn first_person_buttons(which: u8) {
    CHORD.store(which, Relaxed);
}

/// `change` is called when the player presses them.
pub fn on_first_person(change: fn()) {
    let _ = CHANGES_VIEW.set(change);
}

#[derive(Default)]
struct Chord {
    /// They were pressed, and the game does not get them before they are let go.
    kept: u32,
}

impl Chord {
    /// The buttons the game gets of `buttons`, and whether the two were pressed just now.
    fn pass(&mut self, buttons: u32, chord: Option<(u32, u32)>) -> (u32, bool) {
        self.kept &= buttons;
        let pressed = chord.is_some_and(|(held, then)| self.kept & then == 0 && buttons & held != 0 && buttons & then != 0);
        if let Some((held, then)) = chord.filter(|_| pressed) {
            self.kept |= held | then;
        }
        (buttons & !self.kept, pressed)
    }
}

/// What is kept from one frame to the next.
#[derive(Default)]
pub(crate) struct Ours {
    remap: Remap,
    chord: Chord,
}

impl Ours {
    /// `pad`, as the game's input would be, by the player's settings. `real`: what the pads read; `out`: something of ours has the input.
    pub(crate) fn pad(&mut self, real: &PadState, pad: PadState, out: bool) -> PadState {
        let play = crate::mouselook::menu_or_paused().is_none() && crate::vehicle::in_world();
        let chord = CHORDS.get(usize::from(CHORD.load(Relaxed)).wrapping_sub(1)).copied();
        let (buttons, changes) = self.chord.pass(pad.buttons, chord.filter(|_| play && !out));
        if changes && let Some(change) = CHANGES_VIEW.get() {
            change();
        }
        let pad = PadState { buttons, ..pad };
        let chosen = PRESSES.iter().flatten().any(|p| p.load(Relaxed) != 0);
        let wanted = if chosen { presses(crate::vehicle::seat()) } else { std::array::from_fn(|at| at) };
        let mut pad = self.remap.apply(real, pad, out, || play, &wanted);
        let [left, right] = [0, 1].map(|i| (SENSITIVITY[i].load(Relaxed), SOFTER[i].load(Relaxed)));
        if (left, right) != ((100, false), (100, false)) && play && !crate::mouselook::radial_wheel_active() {
            (pad.left_x, pad.left_y) = shape(pad.left_x, pad.left_y, left.0, left.1);
            (pad.right_x, pad.right_y) = shape(pad.right_x, pad.right_y, right.0, right.1);
        }
        pad
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(buttons: u32) -> PadState {
        PadState { buttons, ..PadState::REST }
    }

    fn own() -> [usize; COUNT] {
        std::array::from_fn(|at| at)
    }

    #[test]
    fn a_button_presses_another_until_it_is_let_go() {
        let mut wanted = own();
        (wanted[0], wanted[L2], wanted[4]) = (1, 5, R2);
        let mut remap = Remap::default();
        let mut now = |pad: PadState, play: bool| remap.apply(&pad, pad, false, || play, &wanted);
        assert_eq!(now(with(A), true), with(B));
        // The menu opened meanwhile: it is still B, and only the next press is A.
        assert_eq!(now(with(A), false), with(B));
        assert_eq!(now(with(0), false), with(0));
        assert_eq!(now(with(A), false), with(A));
        now(with(0), true);
        let left = |far| PadState { left_trigger: far, ..PadState::REST };
        assert_eq!(now(left(0.4), true), with(0));
        assert_eq!(now(left(0.6), true), with(RIGHT_SHOULDER));
        assert_eq!(now(left(0.4), true), with(RIGHT_SHOULDER));
        now(with(0), true);
        assert_eq!(now(with(LEFT_SHOULDER | X), true), PadState { right_trigger: 1.0, ..with(X) });
    }

    #[test]
    fn what_closed_a_panel_of_ours_is_not_pressed_as_another() {
        let mut wanted = own();
        wanted[1] = 2;
        let mut remap = Remap::default();
        assert_eq!(remap.apply(&with(B), PadState::REST, true, || true, &wanted), with(0));
        assert_eq!(remap.apply(&with(B), with(0), false, || true, &wanted), with(0));
        remap.apply(&with(0), with(0), false, || true, &wanted);
        assert_eq!(remap.apply(&with(B), with(B), false, || true, &wanted), with(X));
    }

    #[test]
    fn nothing_chosen_changes_nothing() {
        let pad = PadState { buttons: A | VIEW, left_trigger: 0.02, right_trigger: 0.7, left_x: -0.3, ..PadState::REST };
        assert_eq!(Remap::default().apply(&pad, pad, false, || true, &own()), pad);
        assert_eq!(shape(0.013, -0.2, 100, false), (0.013, -0.2));
    }

    #[test]
    fn a_stick_keeps_its_way_and_ends_at_the_full_push() {
        assert_eq!(shape(0.5, 0.0, 100, true), (0.25, 0.0));
        assert_eq!(shape(0.0, -1.0, 100, true), (0.0, -1.0));
        assert_eq!(shape(1.0, 0.0, 50, false), (0.5, 0.0));
        assert_eq!(shape(0.8, 0.0, 200, false), (1.0, 0.0));
        assert_eq!(shape(0.0, 0.0, 200, true), (0.0, 0.0));
    }

    #[test]
    fn the_two_buttons_change_the_view_once_and_the_game_does_not_get_them() {
        let two = Some(CHORDS[0]);
        let mut chord = Chord::default();
        assert_eq!(chord.pass(RIGHT_STICK, two), (RIGHT_STICK, false));
        assert_eq!(chord.pass(VIEW, two), (VIEW, false));
        assert_eq!(chord.pass(VIEW | RIGHT_STICK | A, two), (A, true));
        assert_eq!(chord.pass(VIEW | RIGHT_STICK, two), (0, false));
        assert_eq!(chord.pass(VIEW, two), (0, false));
        assert_eq!(chord.pass(VIEW | RIGHT_STICK, two), (0, true), "again, with the first still held");
        assert_eq!(chord.pass(0, two), (0, false));
        assert_eq!(chord.pass(VIEW | RIGHT_STICK, None), (VIEW | RIGHT_STICK, false), "in a menu they are the menu's");
    }
}
