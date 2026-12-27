//! Upscalers for a PC in the place of AMD's library for the smaller console (`docs/PC_SYSTEM.md`, "Upscalers"). The engine asks that for four things:
//! make an upscaler, end it, answer a question about it, and make a picture large. When the player wants one of ours, the engine goes that way
//! ([`crate::engine::upscaler`]), and these four are ours: they read what it says ([`described`]), have the renderer give them its list and our
//! textures ([`crate::render::upscale`]) and have DLSS do it ([`dlss`], through NVIDIA's NGX, [`ngx`]); or Ray Reconstruction in its place, if the player
//! wants that and the engine's surfaces are known of the picture ([`crate::render::rr`]). On a Radeon it is AMD's own library for the PC ([`fsr`],
//! [`ffx`]), whose interface is the one the engine speaks; there AMD's Ray Regeneration cleans the reflections ([`crate::render::regeneration`]).
//!
//! Made of larp's (`crates/larp-gpu/src/dlss.rs` on `prior-base`; GPL-3.0-or-later).
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList7;
use windows::core::Interface;

mod described;
mod dlss;
pub(crate) mod ffx;
mod fsr;
mod ngx;

use crate::engine::upscaler::{self as engines, Who};
use crate::render::{Named, Renderer, framegen, regeneration, rr, textures::Tex};
use described::{DONE, Description, FAILED, NEAR_IS_ONE, NO_SENSE, NOT_KNOWN, PICTURE, Picture, UPSCALER, Wanted};
use dlss::{Dlss, Kind, Objects};
use fsr::{Fsr, Pictures};

/// So many pictures one after the other that could not be made: the engine does it itself again.
const TOO_MANY: u32 = 60;

static DLSS: Mutex<Option<Dlss>> = Mutex::new(None);
/// Whether it could be begun.
static BEGUN: OnceLock<Result<(), String>> = OnceLock::new();
/// The same of AMD's.
static FSR: Mutex<Option<Fsr>> = Mutex::new(None);
static FSR_BEGUN: OnceLock<Result<(), String>> = OnceLock::new();
/// It could be begun, and then did not do it.
static GAVE_UP: AtomicBool = AtomicBool::new(false);

static MADE: AtomicU64 = AtomicU64::new(0);
static PICTURES: AtomicU64 = AtomicU64::new(0);
static BEGAN_ANEW: AtomicU64 = AtomicU64::new(0);
static MISSED: AtomicU64 = AtomicU64::new(0);
static MISSED_NOW: AtomicU32 = AtomicU32::new(0);
static LAST: Mutex<([u32; 2], [u32; 2])> = Mutex::new(([0; 2], [0; 2]));
/// The first of [`LAST`] in one word, for every draw to ask: its width above its height.
static DRAWN: AtomicU64 = AtomicU64::new(0);

/// Whether the engine draws its picture at this size. (Never without an upscaler of ours.)
pub(crate) fn draws_at([w, h]: [u32; 2]) -> bool {
    w != 0 && DRAWN.load(Relaxed) == u64::from(w) << 32 | u64::from(h)
}

/// How many pictures were made, the size the last was drawn at and the one it was made; and whether it was given up.
pub(crate) fn so_far() -> (u64, [u32; 2], [u32; 2], bool) {
    let (drawn, made) = *lock(&LAST);
    (PICTURES.load(Relaxed), drawn, made, GAVE_UP.load(Relaxed))
}

/// Ray Reconstruction: whether the player wants it, and whether there is one.
static WANTS_RAYS: AtomicBool = AtomicBool::new(false);
static RECONSTRUCTS: OnceLock<Result<(), String>> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `who` can do it.
pub(crate) fn ready(who: Who) -> bool {
    let begun = match who {
        Who::Engine => return true,
        Who::Dlss => &BEGUN,
        Who::Fsr => &FSR_BEGUN,
    };
    matches!(begun.get(), Some(Ok(()))) && !GAVE_UP.load(Relaxed)
}

/// The folder with the models: beside the program (`scripts/get-runtimes.ps1` puts it there), or another.
pub(crate) fn folder() -> std::io::Result<std::path::PathBuf> {
    match std::env::var_os("LARP_DLSS_PATH").filter(|p| !p.is_empty()) {
        Some(path) => Ok(path.into()),
        None => Ok(std::env::current_exe()?.with_file_name("dlss")),
    }
}

/// Finds one of ours, unless that was done; the error says why there is none. The card's device is there. (Asked for again, it is tried again.)
pub(crate) fn prepare(who: Who) -> Result<(), String> {
    let done = match who {
        Who::Engine => return Ok(()),
        Who::Dlss => begin_dlss(),
        Who::Fsr => begin_fsr(),
    };
    if done.is_ok() && GAVE_UP.swap(false, Relaxed) {
        MISSED_NOW.store(0, Relaxed);
    }
    done
}

fn begin_fsr() -> Result<(), String> {
    let begin = || {
        let fsr = Fsr::begin(crate::render::device().ok_or("there is no card yet")?)?;
        tracing::info!("the upscaler: {}", fsr.line());
        *lock(&FSR) = Some(fsr);
        Ok(())
    };
    FSR_BEGUN.get_or_init(begin).clone()
}

/// Whether AMD's files are there.
pub(crate) fn has_fsr() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| ffx::folder().is_ok_and(|f| f.join(ffx::LOADER).is_file()))
}

/// How much FSR's own sharpening does, of nothing to one.
pub(crate) fn sharpen(much: f32) {
    fsr::sharpen(much);
}

fn begin_dlss() -> Result<(), String> {
    let done = BEGUN.get_or_init(|| {
        let device = crate::render::device().ok_or("there is no card yet")?;
        let dlss = Dlss::begin(device, &folder().map_err(|e| e.to_string())?)?;
        tracing::info!("the upscaler: {}", dlss.line());
        let _ = RECONSTRUCTS.set(dlss.reconstructs());
        *lock(&DLSS) = Some(dlss);
        Ok(())
    });
    done.clone()
}

/// The same for what cleans what rays lit: Ray Reconstruction, which comes with DLSS, or AMD's Ray Regeneration.
pub(crate) fn prepare_rays() -> Result<(), String> {
    if engines::wanted() == Who::Fsr {
        return regeneration::prepare();
    }
    prepare(Who::Dlss)?;
    RECONSTRUCTS.get().cloned().unwrap_or(Ok(()))
}

/// Ray Reconstruction is to make DLSS's pictures, or not. A run that began without it goes on without: what the engine traces for it, and with which
/// programs, is settled before the engine runs ([`begin_rays`]).
pub(crate) fn wants_rays(on: bool) {
    WANTS_RAYS.store(on, Relaxed);
    if engines::wanted() == Who::Fsr {
        regeneration::wants(on);
    } else if on && ready(Who::Dlss) && !rr::on() {
        tracing::info!("the upscaler: Ray Reconstruction counts from the next start on");
    }
}

/// Ray Reconstruction is made ready if the player wants it. Before the engine runs.
pub(crate) fn begin_rays() {
    if !WANTS_RAYS.load(Relaxed) {
        return;
    }
    if engines::wanted() == Who::Fsr {
        if let Err(why) = regeneration::prepare() {
            tracing::warn!("no FSR Ray Regeneration in this run: {why}. The game cleans its reflections itself");
        }
        return;
    }
    let done = prepare_rays().and_then(|()| rr::start(crate::render::device().ok_or("there is no card yet")?));
    if let Err(why) = done {
        tracing::warn!("the upscaler: no Ray Reconstruction in this run: {why}. DLSS makes the picture large");
    }
}

/// Whether it is to make them now.
fn reconstructs() -> bool {
    WANTS_RAYS.load(Relaxed) && rr::on() && engines::now() == Who::Dlss
}

/// One that the engine made.
struct Its {
    /// Told apart for good.
    number: u64,
    wanted: Wanted,
    /// The version of AMD's interface it says it speaks.
    version: Option<u32>,
    pictures: AtomicU64,
    /// Where its first pictures were drawn in their pixels, for the log: that has to change from one to the next.
    jitters: Mutex<Vec<[f32; 2]>>,
}

/// So many of them are written down.
const JITTERS: usize = 8;

/// One more of the first pictures: all of them, with the last one.
fn jitters(so_far: &mut Vec<[f32; 2]>, jitter: [f32; 2]) -> Option<String> {
    if so_far.len() >= JITTERS {
        return None;
    }
    so_far.push(jitter);
    (so_far.len() == JITTERS).then(|| so_far.iter().map(|[x, y]| format!("({x:.3}, {y:.3})")).collect::<Vec<_>>().join(" "))
}

/// Runs one of the four: nothing unwinds into the engine.
fn answer(f: impl FnOnce() -> u32) -> u32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(FAILED)
}

fn not_known(d: Description) -> u32 {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!("the upscaler: the engine asks for {:#x}, which is not known", d.of());
    }
    NOT_KNOWN
}

/// `ffxCreateContext`. (The engine does not look at the answer.)
extern "system" fn make(to: *mut *mut Its, at: *const u8, _memory: *const c_void) -> u32 {
    answer(|| {
        // SAFETY: the engine's description.
        let Some(d) = (unsafe { Description::at(at) }).filter(|_| !to.is_null()) else { return NO_SENSE };
        if d.of() != UPSCALER {
            return not_known(d);
        }
        // SAFETY: as above.
        let version = fsr::version(at);
        let its = Its { number: MADE.fetch_add(1, Relaxed) + 1, wanted: Wanted::of(d), version, pictures: AtomicU64::new(0), jitters: Mutex::default() };
        let Wanted { how, drawn: [w, h], output: [out_w, out_h] } = its.wanted;
        tracing::info!("the upscaler: the engine makes one for up to {w}x{h} to {out_w}x{out_h} ({how:#x})");
        rr::anew("the engine makes its upscaler");
        // SAFETY: the engine's place for it.
        unsafe { to.write(Box::into_raw(Box::new(its))) };
        DONE
    })
}

/// `ffxDestroyContext`. (What DLSS made for it stays for the next one: [`dlss`].)
extern "system" fn end(at: *mut *mut Its, _memory: *const c_void) -> u32 {
    // SAFETY: the engine's place, with what `make` wrote there.
    let its = if at.is_null() { std::ptr::null_mut() } else { unsafe { at.replace(std::ptr::null_mut()) } };
    if its.is_null() {
        return NO_SENSE;
    }
    rr::anew("the engine gives its upscaler up");
    // SAFETY: of `make`, and ended once.
    drop(unsafe { Box::from_raw(its) });
    DONE
}

/// `ffxQuery`.
extern "system" fn ask(_of: *mut *mut Its, d: *mut u8) -> u32 {
    // SAFETY: the engine's description.
    let Some(d) = (unsafe { Description::at(d) }) else { return NO_SENSE };
    // SAFETY: with the engine's places for the answer.
    match unsafe { described::answer(d) } {
        NOT_KNOWN => not_known(d),
        code => code,
    }
}

/// `ffxDispatch`.
extern "system" fn picture(of: *mut *mut Its, d: *const u8) -> u32 {
    answer(|| {
        // SAFETY: the engine's description, and its place with what `make` wrote there.
        let (d, its) = unsafe { (Description::at(d), of.as_ref().and_then(|its| its.as_ref())) };
        let (Some(d), Some(its)) = (d, its) else { return NO_SENSE };
        if d.of() != PICTURE {
            return not_known(d);
        }
        match enlarge(its, &Picture::of(d)) {
            Ok(()) => {
                MISSED_NOW.store(0, Relaxed);
                DONE
            }
            Err(why) => {
                missed(&why);
                FAILED
            }
        }
    })
}

/// A picture that was not made: the output keeps what it had.
fn missed(why: &str) {
    if MISSED.fetch_add(1, Relaxed) == 0 {
        tracing::warn!("the upscaler: a picture was not made: {why} (said once, and counted)");
    }
    if MISSED_NOW.fetch_add(1, Relaxed) + 1 == TOO_MANY && !GAVE_UP.swap(true, Relaxed) {
        tracing::error!("the upscaler: {TOO_MANY} pictures one after the other were not made: {why}. The engine does it itself again");
    }
}

/// How a texture is, for the log.
fn told(t: Option<&Tex>) -> String {
    t.map_or("none".into(), |t| format!("{}x{} (format {})", t.title.width, t.title.height, t.format))
}

/// Whether `what` has room for a picture of `size`.
fn holds(what: &str, t: &Tex, size: [u32; 2]) -> Result<(), String> {
    let [w, h] = size;
    if t.title.samples == 1 && t.title.width >= w.into() && t.title.height >= h && w.min(h) > 0 {
        Ok(())
    } else {
        Err(format!("{what} is {}, and {w}x{h} is wanted of it", told(Some(t))))
    }
}

/// How a picture came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Made {
    /// With the pictures before it in mind.
    pub(crate) went_on: bool,
    /// By Ray Reconstruction; else by DLSS.
    pub(crate) by_rays: bool,
}

fn enlarge(its: &Its, p: &Picture) -> Result<(), String> {
    let number = (its.number, its.pictures.fetch_add(1, Relaxed) + 1);
    let by_rays = reconstructs();
    let by_fsr = engines::now() == Who::Fsr;
    // (DLSS has no use for the masks.)
    let [doubtful, clear] = if by_fsr { p.masks } else { [0; 2] };
    let named = Named { read: [p.colour, p.depth, p.motion, p.exposure, doubtful, clear], written: p.output };
    let mut copies = None;
    let (made, in_list) = crate::render::upscale(p.list, &named, |r, [colour, depth, motion, exposure, ..]| by_rays.then(|| planned(&its.wanted, p, r, [colour, depth, motion, exposure], number)), |list, read, output, plan| {
        let [a, b, c, d, masks @ ..] = read;
        let read = [a, b, c, d];
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            let [colour, depth, motion, exposure] = read.map(told);
            tracing::info!("the upscaler: the engine hands over: colour {colour}, depth {depth}, motion {motion}, exposure {exposure}, masks {} and {}, output {}; {p:?}", told(masks[0]), told(masks[1]), told(Some(output)));
        }
        if let (true, [_, Some(depth), Some(motion), _]) = (framegen::on(), read) {
            // SAFETY: an open list both are at home for, which keeps them.
            copies = unsafe { framegen::copies(list, &depth.resource, &motion.resource) }.inspect_err(|why| framegen::failed(why)).ok();
        }
        if by_fsr {
            let mut fsr = lock(&FSR);
            // SAFETY: as below.
            return unsafe { record_fsr(fsr.as_mut().ok_or("FSR was not begun")?, list, its, p, read, masks, output, number) };
        }
        let mut dlss = lock(&DLSS);
        // SAFETY: a list of ours that is open, and textures in it as shaders read and write them, which stay until the card has run it.
        unsafe { record(dlss.as_mut().ok_or("DLSS was not begun")?, list, &its.wanted, p, read, output, plan, number) }
    })?;
    if let Some(copies) = copies {
        let is = |what: u32| its.wanted.how & what != 0;
        let said = framegen::Said {
            render: p.drawn,
            motion_size: if is(described::MOTION_OF_OUTPUT) { p.upscaled } else { p.drawn },
            motion_scale: p.motion_scale,
            jitter: p.jitter,
            reset: p.anew,
            planes: p.planes,
            fov: p.angle,
            depth_inverted: is(NEAR_IS_ONE),
            motion_jittered: is(described::MOTION_WITH_JITTER),
        };
        framegen::recorded(in_list, copies, said);
    }
    if let Some(all) = jitters(&mut lock(&its.jitters), p.jitter) {
        tracing::info!("the upscaler: its first {JITTERS} pictures were drawn so far off their pixels' middles: {all}");
    }
    PICTURES.fetch_add(1, Relaxed);
    BEGAN_ANEW.fetch_add(u64::from(!made.went_on), Relaxed);
    *lock(&LAST) = (p.drawn, p.upscaled);
    DRAWN.store(u64::from(p.drawn[0]) << 32 | u64::from(p.drawn[1]), Relaxed);
    Ok(())
}

/// What Ray Reconstruction is to know besides of the picture `number`, or why it cannot make it. On the thread that hands the picture over: the engine's
/// camera is that one's.
fn planned(wanted: &Wanted, p: &Picture, r: &Renderer, read: [Option<&Arc<Tex>>; 4], number: (u64, u64)) -> Result<rr::Plan, String> {
    let [_, Some(depth), Some(motion), _] = read else { return Err("nothing is known of the picture's depth or motion".into()) };
    let is = |what: u32| wanted.how & what != 0;
    let sound = p.sound();
    let asked = rr::Asked {
        context: number.0 as usize,
        hdr: is(described::BRIGHT),
        objects: [p.depth, p.motion],
        depth,
        motion,
        motion_scale: sound.motion_scale,
        motion_at_output: is(described::MOTION_OF_OUTPUT),
        motion_jittered: is(described::MOTION_WITH_JITTER),
        jitter: sound.jitter,
        render: p.drawn,
        output: p.upscaled,
        planes: p.planes,
        angle: p.angle,
        inverted: is(NEAR_IS_ONE),
        reset: p.anew,
    };
    rr::plan(r, &asked)
}

/// Whether what the engine names has room for what it says.
fn sound<'a>(wanted: &Wanted, p: &Picture, read: [Option<&'a Tex>; 4], output: &Tex) -> Result<[&'a Tex; 3], String> {
    let [Some(colour), Some(depth), Some(motion), _] = read else {
        let [colour, depth, motion, _] = read.map(told);
        return Err(format!("nothing is known of a picture it reads (colour {colour}, depth {depth}, motion {motion})"));
    };
    holds("the picture", colour, p.drawn)?;
    holds("the depth", depth, p.drawn)?;
    holds("the motion", motion, if wanted.how & described::MOTION_OF_OUTPUT != 0 { p.upscaled } else { p.drawn })?;
    holds("the output", output, p.upscaled)?;
    if !output.written() {
        return Err("shaders may not write its output".into());
    }
    Ok([colour, depth, motion])
}

/// Has FSR make the picture large.
///
/// # Safety
/// As for [`record`], of the `masks` too.
#[expect(clippy::too_many_arguments, reason = "all that belongs to one picture")]
unsafe fn record_fsr(
    fsr: &mut Fsr,
    list: &ID3D12GraphicsCommandList7,
    its: &Its,
    p: &Picture,
    read: [Option<&Tex>; 4],
    masks: [Option<&Tex>; 2],
    output: &Tex,
    number: (u64, u64),
) -> Result<Made, String> {
    let [colour, depth, motion] = sound(&its.wanted, p, read, output)?;
    // (A mask that is too small is none.)
    let masks = masks.map(|t| t.filter(|t| holds("a mask", t, p.drawn).is_ok()).map(|t| &t.resource));
    let of = Pictures { colour: &colour.resource, depth: &depth.resource, motion: &motion.resource, exposure: read[3].map(|t| &t.resource), masks, output: &output.resource };
    // SAFETY: by contract.
    unsafe { fsr.run(list.as_raw(), &its.wanted, its.version, p, of, number) }.map(|went_on| Made { went_on, by_rays: false })
}

/// Has Ray Reconstruction make the picture large if it is to and what it needs besides was found (`plan`), and DLSS if it is not to or does not.
///
/// # Safety
/// `list` is open, shaders may read the textures of `read` in it (the colours, depth, motion, exposure) and the surfaces, and write `output`, and all of
/// them stay until the card has run it.
#[expect(clippy::too_many_arguments, reason = "all that belongs to one picture")]
unsafe fn record(
    dlss: &mut Dlss,
    list: &ID3D12GraphicsCommandList7,
    wanted: &Wanted,
    p: &Picture,
    read: [Option<&Tex>; 4],
    output: &Tex,
    plan: Option<Result<&rr::Plan, &str>>,
    number: (u64, u64),
) -> Result<Made, String> {
    let ([colour, depth, motion], exposure) = (sound(wanted, p, read, output)?, read[3]);
    let raw = |t: &Tex| t.resource.as_raw();
    let or_none = |t: Option<&Tex>| t.map_or(std::ptr::null_mut(), raw);
    let objects = Objects { colour: raw(colour), depth: raw(depth), motion: raw(motion), exposure: or_none(exposure), output: raw(output) };
    if let Some(plan) = plan {
        let made = plan.map_err(str::to_owned).and_then(|plan| {
            // (Its views of them are free once the card is through: `plan` is there until this list is written, and its textures some frames longer.)
            let guides = plan.record(list)?;
            // SAFETY: by contract; ours are at home, where shaders may read them.
            let went_on = unsafe { dlss.run(list.as_raw(), wanted, p, objects, Some(&guides), number) }.inspect_err(|_| rr::refused())?;
            rr::made(&guides);
            Ok(went_on)
        });
        rr::has_it(made.is_ok());
        match made {
            Ok(went_on) => return Ok(Made { went_on, by_rays: true }),
            Err(why) => rr::left(&why),
        }
    } else {
        rr::has_it(false);
    }
    // SAFETY: by contract.
    unsafe { dlss.run(list.as_raw(), wanted, p, objects, None, number) }.map(|went_on| Made { went_on, by_rays: false })
}

/// DLSS by itself, for a test that has a card ([`crate::render`]'s `upscale_tests`).
#[cfg(test)]
pub(crate) struct Trial(Dlss, u64);

/// FSR by itself, the same way.
#[cfg(test)]
pub(crate) struct FsrTrial(Fsr, u64);

#[cfg(test)]
impl FsrTrial {
    pub(crate) fn begin(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Result<FsrTrial, String> {
        let fsr = Fsr::begin(device)?;
        println!("{}", fsr.line());
        Ok(FsrTrial(fsr, 0))
    }
}

/// Whoever makes the pictures of such a test.
#[cfg(test)]
pub(crate) trait Makes {
    fn plan(&self, r: &Renderer, read: [Option<&Arc<Tex>>; 4], sizes: [[u32; 2]; 2], jitter: [f32; 2], upscaler: u64) -> Result<rr::Plan, String>;
    /// # Safety
    /// As for [`record`].
    #[expect(clippy::too_many_arguments, reason = "all that belongs to one picture")]
    unsafe fn picture(
        &mut self,
        list: &ID3D12GraphicsCommandList7,
        read: [Option<&Tex>; 4],
        output: &Tex,
        sizes: [[u32; 2]; 2],
        jitter: [f32; 2],
        plan: Option<Result<&rr::Plan, &str>>,
        upscaler: u64,
    ) -> Result<Made, String>;
}

#[cfg(test)]
impl Makes for FsrTrial {
    fn plan(&self, _: &Renderer, _: [Option<&Arc<Tex>>; 4], _: [[u32; 2]; 2], _: [f32; 2], _: u64) -> Result<rr::Plan, String> {
        Err("it has none".into())
    }

    unsafe fn picture(
        &mut self,
        list: &ID3D12GraphicsCommandList7,
        read: [Option<&Tex>; 4],
        output: &Tex,
        sizes: [[u32; 2]; 2],
        jitter: [f32; 2],
        _: Option<Result<&rr::Plan, &str>>,
        upscaler: u64,
    ) -> Result<Made, String> {
        self.1 += 1;
        let (wanted, p) = Trial::said(sizes, jitter);
        // SAFETY: by contract.
        unsafe { record_fsr(&mut self.0, list, &Its { wanted, number: upscaler, version: None, pictures: AtomicU64::new(0), jitters: Mutex::default() }, &p, read, [None; 2], output, (upscaler, self.1)) }
    }
}

#[cfg(test)]
impl Trial {
    pub(crate) fn begin(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Result<Trial, String> {
        let models = std::env::var_os("LARP_DLSS_PATH").ok_or("LARP_DLSS_PATH: the folder with nvngx_dlss.dll")?;
        let dlss = Dlss::begin(device, models.as_ref())?;
        println!("{}", dlss.line());
        Ok(Trial(dlss, 0))
    }

    /// What is said of the next picture, of something that does not move. `sizes`: drawn, and made of it.
    fn said(sizes: [[u32; 2]; 2], jitter: [f32; 2]) -> (Wanted, Picture) {
        let [drawn, output] = sizes;
        let d = described::tests::Written::new(PICTURE).with(0x168, jitter).with(0x170, [1.0f32; 2]).with(0x178, sizes).with(0x190, [16.7f32, 1.0]);
        let d = d.with(0x19C, [10000.0f32, 0.15, 50f32.to_radians()]);
        // SAFETY: there for the call.
        let p = Picture::of(unsafe { Description::at(d.at()) }.expect("a description"));
        // (No objects of the engine's: none may be looked up.)
        let p = Picture { depth: 0, motion: 0, ..p };
        (Wanted { how: described::BRIGHT | described::NEAR_IS_ONE, drawn, output }, p)
    }

    /// Whether there is Ray Reconstruction, or why not.
    pub(crate) fn reconstructs(&self) -> Result<(), String> {
        self.0.reconstructs()
    }

    /// Everything goes; the card is through with it.
    pub(crate) fn end(mut self) {
        self.0.tidy(|_| true, |_| true);
    }
}

#[cfg(test)]
impl Makes for Trial {
    /// What Ray Reconstruction is to know of the next picture. `upscaler`: the how manieth of the engine's.
    fn plan(&self, r: &Renderer, read: [Option<&Arc<Tex>>; 4], sizes: [[u32; 2]; 2], jitter: [f32; 2], upscaler: u64) -> Result<rr::Plan, String> {
        let (wanted, p) = Self::said(sizes, jitter);
        planned(&wanted, &p, r, read, (upscaler, self.1 + 1))
    }

    /// The next picture.
    ///
    /// # Safety
    /// As for [`record`].
    #[expect(clippy::too_many_arguments, reason = "all that belongs to one picture")]
    unsafe fn picture(
        &mut self,
        list: &ID3D12GraphicsCommandList7,
        read: [Option<&Tex>; 4],
        output: &Tex,
        sizes: [[u32; 2]; 2],
        jitter: [f32; 2],
        plan: Option<Result<&rr::Plan, &str>>,
        upscaler: u64,
    ) -> Result<Made, String> {
        self.1 += 1;
        let (wanted, p) = Self::said(sizes, jitter);
        // SAFETY: by contract.
        unsafe { record(&mut self.0, list, &wanted, &p, read, output, plan, (upscaler, self.1)) }
    }
}

/// Ours, in the place of AMD's.
pub(crate) fn imports() -> Vec<crate::system::Ours> {
    const LIBRARY: &str = "amd_fidelityfx_loader_xbox.dll";
    vec![
        (LIBRARY, "ffxCreateContext", make as *const () as usize),
        (LIBRARY, "ffxDestroyContext", end as *const () as usize),
        (LIBRARY, "ffxQuery", ask as *const () as usize),
        (LIBRARY, "ffxDispatch", picture as *const () as usize),
    ]
}

/// A frame is over. `through`: whether the card is through with every list begun before a moment.
pub(crate) fn frame(through: impl Fn(Instant) -> bool) {
    regeneration::frame(&through);
    let by_rays = reconstructs();
    // (Somebody is making one just now: another time.)
    let mut dlss = match DLSS.try_lock() {
        Ok(dlss) => dlss,
        Err(TryLockError::Poisoned(dlss)) => dlss.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    if let Some(dlss) = &mut *dlss {
        let ours = engines::now() == Who::Dlss;
        dlss.tidy(|kind| !ours || kind == Kind::RayReconstruction && !by_rays, &through);
    }
    drop(dlss);
    if let Ok(mut fsr) = FSR.try_lock()
        && let Some(fsr) = &mut *fsr
    {
        fsr.tidy(engines::now() != Who::Fsr, &through);
    }
}

/// For the log.
pub(crate) fn line() -> Option<String> {
    let [pictures, missed] = [&PICTURES, &MISSED].map(|n| n.load(Relaxed));
    (pictures + missed > 0).then(|| {
        let ([w, h], [out_w, out_h]) = *lock(&LAST);
        let by = match engines::now() {
            Who::Engine => "the engine's own now, one of ours before",
            who => who.name(),
        };
        let anew = BEGAN_ANEW.load(Relaxed);
        let rays = rr::line().or_else(regeneration::line).map(|line| format!("; {line}"));
        format!("the upscaler: {by}, last {w}x{h} to {out_w}x{out_h}: {pictures} pictures, {anew} of them without the one before; {missed} not made{}", rays.unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use super::described::tests::Written;
    use super::*;

    #[test]
    fn the_first_pictures_places_are_told_once() {
        let mut so_far = Vec::new();
        let said: Vec<_> = (0..3 * JITTERS).filter_map(|n| jitters(&mut so_far, [n as f32 / 8.0, -0.25]).map(|all| (n, all))).collect();
        let [(when, all)] = &said[..] else { panic!("{said:?}") };
        assert!(*when == JITTERS - 1 && all.starts_with("(0.000, -0.250) (0.125, -0.250)") && all.ends_with("(0.875, -0.250)"), "{all}");
    }

    #[test]
    fn the_engine_makes_asks_and_ends_one() {
        let mut its: *mut Its = std::ptr::null_mut();
        let d = Written::new(UPSCALER).with(0x10, 9u32).with(0x14, [1920u32, 1088, 3840, 2160]);
        assert_eq!(make(&mut its, d.at(), std::ptr::null()), DONE);
        // SAFETY: just made.
        let first = unsafe { &*its };
        assert_eq!((first.wanted.drawn, first.wanted.output), ([1920, 1088], [3840, 2160]));
        let mut places = 0i32;
        let q = Written::new(0x1_0004).with(0x10, [1920u32, 3840]).with(0x18, &raw mut places);
        assert_eq!((ask(&mut its, q.at().cast_mut()), places), (DONE, 32));
        // What it does not know, and nothing.
        assert_eq!(ask(&mut its, Written::new(0x2_0000).at().cast_mut()), NOT_KNOWN);
        assert_eq!(make(&mut its, Written::new(0x2_0000).at(), std::ptr::null()), NOT_KNOWN);
        assert_eq!([make(std::ptr::null_mut(), d.at(), std::ptr::null()), picture(&mut its, std::ptr::null()), picture(std::ptr::null_mut(), d.at())], [NO_SENSE; 3]);
        // A picture without a renderer is one that was not made, and nothing worse.
        assert_eq!(picture(&mut its, Written::new(PICTURE).at()), FAILED);
        assert_eq!(end(&mut its, std::ptr::null()), DONE);
        assert!(its.is_null());
        assert_eq!([end(&mut its, std::ptr::null()), picture(&mut its, Written::new(PICTURE).at())], [NO_SENSE; 2]);
    }
}
