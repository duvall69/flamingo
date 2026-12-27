//! The motors an Xbox One or Series pad has in its triggers, which XInput cannot turn: feedback made from the car the player drives. (Darner's
//! `impulse`, GPL-3.0-or-later; the model is ImpulseTriggersVI's by okone1995, GPL-3.0-or-later.) The game itself asks for nothing here: this
//! build's code sets its two trigger levels to zero before it hands them on.
//!
//! - left: a light hum while braking, and pulses when the wheels slip or lock under the brakes;
//! - right: wheelspin, sliding sideways, a pulse at each upshift (guessed from the speed);
//! - both: a short pulse on impacts and landings.
//!
//! Darner asks the game's script functions about the vehicle, from a hook on its script update. Here everything comes from the wheels
//! ([`wheels`]), read as the frame's input is: nothing of the game is changed for it. What has no wheels gives no feedback.
//!
//! The four motors go out through Windows.Gaming.Input every 12 ms while exactly one Xbox pad is there; otherwise the grips stay with XInput.
//! Bluetooth pads may not show Windows their trigger motors.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Gaming::Input::{Gamepad, GamepadVibration};

use crate::feedback::{Feedback, Motors};
use crate::vehicle::{self, Seat};
use crate::{frame, xinput};

mod wheels;

/// The output period (about 80 Hz) and how often the pad is looked for.
const OUTPUT: Duration = Duration::from_millis(12);
const LOOK_FOR_PAD: Duration = Duration::from_secs(2);
/// The vehicle's levels end when none came for so long: no frame is made.
const STALE_MS: u64 = 250;
/// Wheels off the ground for so long are a jump: a kerb is none.
const JUMP_MS: u64 = 150;

/// An Xbox pad's four motors are ours.
static DRIVING: AtomicBool = AtomicBool::new(false);
static OVER: AtomicBool = AtomicBool::new(false);
/// The vehicle's trigger levels, `f32` bits, and when they came.
static VEHICLE_LT: AtomicU32 = AtomicU32::new(0);
static VEHICLE_RT: AtomicU32 = AtomicU32::new(0);
static VEHICLE_AT: AtomicU64 = AtomicU64::new(0);
/// The grips' motors as the pads are told of them.
static GRIP: Mutex<Motors> = Mutex::new(Motors::NONE);
/// The model's state and the wheels'.
static MODEL: Mutex<Car> = Mutex::new(Car { engine: Engine::NEW, wheels: wheels::Detector::NEW, touched_ms: 0, speed: 0.0 });
/// How strong, by the player's settings (`f32` bits; 0: off).
static GAIN: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

/// How strong the triggers answer; 0 leaves them alone.
pub fn strength(gain: f32) {
    GAIN.store(if gain.is_finite() { gain.clamp(0.0, 2.0) } else { 0.0 }.to_bits(), Ordering::Relaxed);
}

fn now_ms() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64
}

fn load(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

/// The motors of the pad in `place` as asked for; whether they are turned here.
pub(crate) fn grip(place: usize, motors: Motors) -> bool {
    if place != 0 {
        return false;
    }
    *GRIP.lock().unwrap_or_else(PoisonError::into_inner) = motors;
    DRIVING.load(Ordering::Acquire)
}

/// What is kept of the car from one frame to the next.
struct Car {
    engine: Engine,
    wheels: wheels::Detector,
    /// When a wheel last touched the ground, and how fast the car went then.
    touched_ms: u64,
    speed: f32,
}

impl Car {
    /// One reading of the wheels, none when the player drives nothing that has any.
    fn sample(&mut self, read: Option<wheels::Reading>, throttle: f32, brake: f32, now_ms: u64) -> Sample {
        let Some(read) = read else {
            (self.touched_ms, self.speed) = (now_ms, 0.0);
            return Sample::default();
        };
        if let Some(speed) = read.speed {
            self.speed = speed;
        }
        let off = now_ms.saturating_sub(self.touched_ms);
        if read.speed.is_some() {
            self.touched_ms = now_ms;
        }
        Sample { valid: true, off_ms: if off > JUMP_MS { off } else { 0 }, landed: read.speed.is_some(), speed: self.speed, throttle, brake, now_ms, slip: read.slip }
    }
}

/// The car now, once a frame, on the thread that reads the frame's input; `played`: the input is the game's.
pub(crate) fn frame(throttle: f32, brake: f32, played: bool) {
    if !DRIVING.load(Ordering::Acquire) {
        return;
    }
    let mut car = MODEL.lock().unwrap_or_else(PoisonError::into_inner);
    let now = now_ms();
    let read = if played && vehicle::seat() == Seat::Driver { car.wheels.read(throttle, brake, now) } else { None };
    let sample = car.sample(read, throttle, brake, now);
    let (lt, rt) = car.engine.update(&sample, &Config::with_gain(load(&GAIN)));
    VEHICLE_LT.store(lt.to_bits(), Ordering::Relaxed);
    VEHICLE_RT.store(rt.to_bits(), Ordering::Relaxed);
    VEHICLE_AT.store(now, Ordering::Relaxed);
}

/// The one Xbox pad there is: ours in the first place, and the only one of Windows.Gaming.Input's (the same, then).
fn find_pad() -> Option<Gamepad> {
    if load(&GAIN) == 0.0 || !xinput::only_the_first() {
        return None;
    }
    let pads = Gamepad::Gamepads().ok()?;
    if pads.Size().ok()? != 1 {
        return None;
    }
    pads.GetAt(0).ok()
}

/// Begins to look for such a pad.
pub(crate) fn start() {
    if let Err(why) = std::thread::Builder::new().name("input: impulse triggers".into()).spawn(output) {
        tracing::warn!(%why, "impulse triggers: off");
    }
}

fn output() {
    let mut pad: Option<Gamepad> = None;
    let mut looked: Option<Instant> = None;
    while !OVER.load(Ordering::Acquire) {
        std::thread::sleep(if pad.is_some() { OUTPUT } else { LOOK_FOR_PAD / 4 });
        if looked.is_none_or(|at| at.elapsed() >= LOOK_FOR_PAD) {
            looked = Some(Instant::now());
            let found = find_pad();
            match (&pad, &found) {
                (None, Some(_)) => tracing::info!("impulse triggers: an Xbox pad's trigger motors are ours (Windows.Gaming.Input)"),
                (Some(old), None) => {
                    let _ = old.SetVibration(GamepadVibration::default());
                    tracing::info!("impulse triggers: switched off, or no single Xbox pad any more");
                }
                _ => {}
            }
            pad = found;
            DRIVING.store(pad.is_some(), Ordering::Release);
        }
        if let Some(pad) = &pad {
            let _ = pad.SetVibration(levels(now_ms()));
        }
    }
    // The end: this thread told the pad last, so it says the last word.
    if let Some(pad) = pad {
        let _ = pad.SetVibration(GamepadVibration::default());
    }
    DRIVING.store(false, Ordering::Release);
}

/// The motors now. The triggers rest while something of ours has the pad, and with the game's own strength at zero, as the grips do.
fn levels(now: u64) -> GamepadVibration {
    let (low, high) = GRIP.lock().unwrap_or_else(PoisonError::into_inner).speeds();
    let (low, high) = (f32::from(low) / 65535.0, f32::from(high) / 65535.0);
    let heard = frame::is_the_games() && Feedback::current().enabled() && now.saturating_sub(VEHICLE_AT.load(Ordering::Relaxed)) < STALE_MS;
    let (lt, rt) = if heard { (load(&VEHICLE_LT), load(&VEHICLE_RT)) } else { (0.0, 0.0) };
    let [low, high, lt, rt] = [low, high, lt, rt].map(|level| f64::from(level.clamp(0.0, 1.0)));
    GamepadVibration { LeftMotor: low, RightMotor: high, LeftTrigger: lt, RightTrigger: rt }
}

/// The pad's four motors off, for good; waits a quarter of a second at most.
pub(crate) fn stop() {
    OVER.store(true, Ordering::Release);
    let until = Instant::now() + Duration::from_millis(250);
    while DRIVING.load(Ordering::Acquire) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// One reading of the player's car.
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    /// The player drives something with wheels.
    valid: bool,
    /// How long no wheel has touched the ground, up to this reading (0: none of a jump).
    off_ms: u64,
    /// A wheel touches it now.
    landed: bool,
    /// m/s, as the road goes by under the wheels.
    speed: f32,
    throttle: f32,
    brake: f32,
    now_ms: u64,
    slip: wheels::Slip,
}

/// The feedback's tuning (the defaults of the model this is ported from).
#[derive(Clone, Copy, Debug)]
struct Config {
    gain: f32,
    brake_gain: f32,
    abs_freq_hz: f32,
    drift_min_speed: f32,
    wheel_drive_gain: f32,
    wheel_side_gain: f32,
    wheel_abs_gain: f32,
    shift_gain: f32,
    impact_gain: f32,
    landing_gain: f32,
    motor_floor: f32,
    max_trigger: f32,
}

impl Config {
    fn with_gain(gain: f32) -> Self {
        Self {
            gain,
            brake_gain: 0.14,
            abs_freq_hz: 15.0,
            // About 29 km/h: below it a slow vehicle that steers by its rear
            // wheels (a forklift) slides sideways at its centre in every turn.
            drift_min_speed: 8.0,
            wheel_drive_gain: 0.55,
            wheel_side_gain: 0.35,
            wheel_abs_gain: 0.35,
            shift_gain: 0.28,
            impact_gain: 0.60,
            landing_gain: 0.55,
            motor_floor: 0.08,
            max_trigger: 1.0,
        }
    }
}

/// A pulse that fades linearly from `strength` to 0 over `[start, end)`.
#[derive(Clone, Copy, Debug, Default)]
struct Pulse {
    start: u64,
    end: u64,
    strength: f32,
}

impl Pulse {
    const NONE: Self = Self { start: 0, end: 0, strength: 0.0 };

    fn at(&self, now: u64) -> f32 {
        if self.end <= self.start || now >= self.end {
            return 0.0;
        }
        let t = (now.saturating_sub(self.start)) as f32 / (self.end - self.start) as f32;
        self.strength * (1.0 - t.clamp(0.0, 1.0))
    }

    fn start(now: u64, ms: u64, strength: f32) -> Self {
        Self { start: now, end: now + ms, strength }
    }
}

/// The vehicle feedback model: trigger levels from successive readings.
#[derive(Clone, Copy, Debug, Default)]
struct Engine {
    have_prev: bool,
    prev_ms: u64,
    prev_speed: f32,
    prev_gear: u32,
    abs_phase: f32,
    /// The wheels' part of each trigger, eased in and out.
    wheel_lt: f32,
    wheel_rt: f32,
    shift: Pulse,
    impact: Pulse,
    landing: Pulse,
}

/// A gear guessed from the speed (m/s), for upshift pulses.
fn gear_for_speed(speed: f32) -> u32 {
    match speed {
        s if s < 5.0 => 1,
        s if s < 12.0 => 2,
        s if s < 22.0 => 3,
        s if s < 35.0 => 4,
        _ => 5,
    }
}

const TAU: f32 = std::f32::consts::TAU;

/// How far `v` is from `onset` to `full`, 0 to 1, eased at both ends.
fn eased(v: f32, onset: f32, full: f32) -> f32 {
    let t = ((v - onset) / (full - onset)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `now` moved towards `to` over `dt` seconds, with one time constant up and one down.
fn follow(now: f32, to: f32, dt: f32, up: f32, down: f32) -> f32 {
    now + (to - now) * (1.0 - (-dt / if to > now { up } else { down }).exp())
}

impl Engine {
    const NEW: Self = Self {
        have_prev: false,
        prev_ms: 0,
        prev_speed: 0.0,
        prev_gear: 0,
        abs_phase: 0.0,
        wheel_lt: 0.0,
        wheel_rt: 0.0,
        shift: Pulse::NONE,
        impact: Pulse::NONE,
        landing: Pulse::NONE,
    };

    fn reset(&mut self) {
        *self = Self::default();
    }

    /// The left and right trigger levels for this reading.
    fn update(&mut self, s: &Sample, c: &Config) -> (f32, f32) {
        if !s.valid {
            self.reset();
            return (0.0, 0.0);
        }
        if !self.have_prev {
            *self = Self { have_prev: true, prev_ms: s.now_ms, prev_speed: s.speed, prev_gear: gear_for_speed(s.speed), ..Self::default() };
            return (0.0, 0.0);
        }
        let mut dt = s.now_ms.saturating_sub(self.prev_ms) as f32 / 1000.0;
        if dt <= 0.0001 || dt > 0.15 {
            dt = 1.0 / 60.0;
        }
        self.prev_ms = s.now_ms;

        let speed = s.speed.max(0.0);
        let airborne = !s.landed;
        let drop = self.prev_speed - speed;
        if !airborne && drop > 5.0 {
            self.impact = Pulse::start(s.now_ms, 250, c.impact_gain * (drop / 20.0).clamp(0.3, 1.0));
        }
        if s.off_ms > 0 && s.landed {
            // It fell for half the time it was off the ground.
            let fall = 9.8 * s.off_ms as f32 / 2000.0;
            self.landing = Pulse::start(s.now_ms, 180, c.landing_gain * (fall / 15.0).clamp(0.2, 1.0));
        }
        let gear = gear_for_speed(speed);
        if gear > self.prev_gear && s.throttle > 0.25 {
            self.shift = Pulse::start(s.now_ms, 120, c.shift_gain * s.throttle);
        }
        self.prev_gear = gear;

        let throttle = s.throttle.clamp(0.0, 1.0);
        let brake = s.brake.clamp(0.0, 1.0);

        // Left: a light hum while braking, and pulses while the wheels slip under the brakes.
        let mut lt = 0.0f32;
        if !airborne && brake > 0.18 && speed > 3.0 {
            lt = c.brake_gain * brake;
        }
        let w = &s.slip;
        let to = if !airborne && brake > 0.1 && speed > 3.0 { eased(w.brake, 0.08, 0.55) } else { 0.0 };
        self.wheel_lt = follow(self.wheel_lt, to, dt, 0.06, 0.12);
        if self.wheel_lt > 0.002 {
            self.abs_phase = (self.abs_phase + TAU * c.abs_freq_hz.max(1.0) * dt) % TAU;
            lt = lt.max(c.wheel_abs_gain * self.wheel_lt * (0.5 + 0.5 * self.abs_phase.sin()));
        }

        // Right: wheelspin, sliding sideways and upshifts.
        let mut to = 0.0f32;
        if !airborne && throttle > 0.1 && w.drive > 0.0 {
            let even = ((w.drive - 0.10) / 0.75).clamp(0.0, 1.0);
            // Half as strong from 25 m/s on.
            let fast = 1.0 - 0.5 * eased(speed, 5.0, 25.0);
            to = c.wheel_drive_gain * (0.55 * even + 0.45 * eased(w.drive, 0.10, 0.85)) * fast;
        }
        if !airborne && speed > c.drift_min_speed {
            to = to.max(c.wheel_side_gain * eased(w.side, 0.25, 0.75) * (speed / 15.0).clamp(0.0, 1.0));
        }
        self.wheel_rt = follow(self.wheel_rt, to, dt, 0.16, 0.26);
        let mut rt = self.wheel_rt;
        rt = rt.max(self.shift.at(s.now_ms));
        let both = self.impact.at(s.now_ms).max(self.landing.at(s.now_ms));
        lt = lt.max(both);
        rt = rt.max(both);

        self.prev_speed = speed;
        (shape(lt, c), shape(rt, c))
    }
}

/// Gain, a cut-off below 0.02, a floor the motors can be felt at, and the cap.
fn shape(v: f32, c: &Config) -> f32 {
    if v.is_nan() || v <= 0.0 || c.gain <= 0.0 {
        return 0.0;
    }
    let v = v * c.gain;
    if v < 0.02 {
        return 0.0;
    }
    v.max(c.motor_floor).clamp(0.0, c.max_trigger)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::wheels::{Reading, Slip};

    const GRIP: Slip = Slip { drive: 0.0, brake: 0.0, side: 0.0 };

    fn new() -> Car {
        Car { engine: Engine::NEW, wheels: wheels::Detector::NEW, touched_ms: 0, speed: 0.0 }
    }

    /// The triggers for readings 16 ms apart: the speed (none: no wheel touches the ground), the slip, gas and brake.
    fn run(of: &[(Option<f32>, Slip, f32, f32)]) -> Vec<(f32, f32)> {
        let (mut car, c) = (new(), Config::with_gain(1.0));
        let one = |(i, &(speed, slip, gas, brake)): (usize, &(Option<f32>, Slip, f32, f32))| {
            let s = car.sample(Some(Reading { speed, slip }), gas, brake, i as u64 * 16);
            car.engine.update(&s, &c)
        };
        of.iter().enumerate().map(one).collect()
    }

    fn peak(of: &[(f32, f32)]) -> (f32, f32) {
        of.iter().fold((0.0, 0.0), |(l, r), &(a, b)| (l.max(a), r.max(b)))
    }

    #[test]
    fn no_car_the_first_reading_and_a_steady_drive_are_silent() {
        let mut car = new();
        let on_foot = car.sample(None, 1.0, 1.0, 5);
        assert_eq!(car.engine.update(&on_foot, &Config::with_gain(1.0)), (0.0, 0.0));
        assert_eq!(peak(&run(&[(Some(20.0), GRIP, 0.3, 0.0); 60])), (0.0, 0.0));
    }

    #[test]
    fn light_braking_hums_the_left_trigger_only() {
        // 0.14 x 0.4 is below the floor the motor is felt at, so the floor.
        assert_eq!(*run(&[(Some(20.0), GRIP, 0.0, 0.4); 10]).last().unwrap(), (0.08, 0.0));
    }

    #[test]
    fn each_slip_turns_its_own_trigger() {
        for (slip, gas, brake, right) in [
            (Slip { drive: 0.8, ..GRIP }, 1.0, 0.0, true),
            (Slip { side: 0.8, ..GRIP }, 0.3, 0.0, true),
            (Slip { brake: 1.0, ..GRIP }, 0.0, 1.0, false),
        ] {
            let (l, r) = peak(&run(&[(Some(14.0), slip, gas, brake); 60]));
            assert!(if right { r > 0.15 && l == 0.0 } else { l > 0.25 && r == 0.0 }, "{slip:?}: {l} {r}");
        }
    }

    #[test]
    fn a_slow_turn_sliding_is_no_drift() {
        assert_eq!(peak(&run(&[(Some(6.0), Slip { side: 0.8, ..GRIP }, 0.0, 0.0); 30])), (0.0, 0.0));
    }

    #[test]
    fn an_upshift_pulses_the_right_trigger() {
        let of: Vec<_> = (0..6).map(|i| (Some(11.0 + i as f32 * 0.4), GRIP, 0.5, 0.0)).collect();
        let (l, r) = peak(&run(&of));
        assert!(l == 0.0 && r > 0.1, "{l} {r}");
    }

    #[test]
    fn an_impact_pulses_both_and_fades() {
        let mut of = vec![(Some(25.0), GRIP, 0.0, 0.0); 5];
        of.extend([(Some(5.0), GRIP, 0.0, 0.0); 20]);
        let out = run(&of);
        assert!(out[5].0 > 0.5 && out[5].1 > 0.5, "{:?}", out[5]);
        assert_eq!(*out.last().unwrap(), (0.0, 0.0), "faded after 250 ms");
    }

    #[test]
    fn a_landing_pulses_and_a_kerb_does_not() {
        let jump = |off: usize| {
            let mut of = vec![(Some(20.0), GRIP, 0.0, 0.0); 5];
            of.extend(vec![(None, GRIP, 0.0, 0.0); off]);
            of.extend([(Some(20.0), GRIP, 0.0, 0.0); 3]);
            peak(&run(&of))
        };
        assert_eq!(jump(4), (0.0, 0.0));
        let (short, long) = (jump(20), jump(120));
        assert!(short.0 > 0.0 && short.1 > 0.0 && long.0 > short.0, "{short:?} {long:?}");
    }

    #[test]
    fn gain_zero_silences_and_weak_levels_are_cut() {
        assert_eq!(shape(0.5, &Config::with_gain(0.0)), 0.0);
        let c = Config::with_gain(1.0);
        assert_eq!(shape(0.01, &c), 0.0);
        assert_eq!(shape(0.03, &c), 0.08, "raised to the floor");
        assert_eq!(shape(2.0, &c), 1.0);
    }
}
