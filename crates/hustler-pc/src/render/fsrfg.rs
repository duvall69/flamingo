//! AMD's FSR frame generation: one picture between two of the engine's, made by AMD's runtime ([`crate::upscaler::ffx`]), which takes the newest version
//! the card has. It is a [`Between`]: the present lays the interface over what it makes and shows it in time.
//!
//! It is driven by hand: AMD's own swap chain is not made. A frame is three calls, in the order FSR 4 wants (`frame-interpolation-ml.md`): the
//! configuration, the preparation with depth, motion and camera, and the generation. A step in the frames' numbers or a reset begins anew.
//!
//! From VODKA's `crates/larp-gpu/src/fsrfg.rs` (GPL-3.0-or-later).
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::between::{Between, Newest};
use super::{fgcar, framegen, streamline};
use crate::upscaler::ffx::{self, Header, OK, Resource};

const CREATE_FRAMEGENERATION: u64 = 0x0002_0001;
const CONFIGURE_FRAMEGENERATION: u64 = 0x0002_0002;
const DISPATCH_FRAMEGENERATION: u64 = 0x0002_0003;
const DISPATCH_FRAMEGENERATION_PREPARE_V2: u64 = 0x0002_000C;
const CREATE_FRAMEGENERATION_VERSION: u64 = 0x0002_000E;
const REGISTER_DISTORTION: u64 = 0x0002_0008;

/// `FfxApiCreateContextFramegenerationFlags`.
const MOTION_VECTORS_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;
const HIGH_DYNAMIC_RANGE: u32 = 1 << 5;
/// `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`.
const NO_SWAP_CHAIN: u32 = 1 << 3;
/// `FFX_FRAMEGENERATION_VERSION`: the headers these descriptions are from (4.0.2).
const HEADERS_VERSION: u32 = (4 << 22) | 2;
/// `FfxApiBackbufferTransferFunction`.
const TRANSFER_SRGB: u32 = 0;
const TRANSFER_PQ: u32 = 1;
const TRANSFER_SCRGB: u32 = 2;
/// The card may still be at what so many frames before this one used.
const KEPT: usize = 8;

/// `ffxCreateContextDescFrameGeneration`.
#[repr(C)]
struct CreateDesc {
    header: Header,
    flags: u32,
    display: [u32; 2],
    max_render: [u32; 2],
    format: u32,
}

/// `ffxCreateContextDescFrameGenerationVersion`.
#[repr(C)]
struct CreateVersion {
    header: Header,
    version: u32,
}

/// `ffxConfigureDescFrameGeneration`.
#[repr(C)]
struct Configure {
    header: Header,
    swap_chain: *mut c_void,
    present_callback: *const c_void,
    present_callback_context: *mut c_void,
    generation_callback: *const c_void,
    generation_callback_context: *mut c_void,
    enabled: bool,
    allow_async: bool,
    hudless: Resource,
    flags: u32,
    only_generated: bool,
    rect: [i32; 4],
    frame: u64,
}

/// `ffxConfigureDescFrameGenerationRegisterDistortionFieldResource`.
#[repr(C)]
struct RegisterDistortion {
    header: Header,
    resource: Resource,
}

/// `ffxDispatchDescFrameGenerationPrepareV2`.
#[repr(C)]
struct Prepare {
    header: Header,
    frame: u64,
    flags: u32,
    list: *mut c_void,
    render: [u32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    frame_ms: f32,
    reset: bool,
    near: f32,
    far: f32,
    fov: f32,
    meters: f32,
    depth: Resource,
    vectors: Resource,
    position: [f32; 3],
    up: [f32; 3],
    right: [f32; 3],
    forward: [f32; 3],
}

/// `ffxDispatchDescFrameGeneration`.
#[repr(C)]
struct Generate {
    header: Header,
    list: *mut c_void,
    picture: Resource,
    outputs: [Resource; 4],
    count: u32,
    reset: bool,
    transfer: u32,
    luminance: [f32; 2],
    rect: [i32; 4],
    frame: u64,
}

// The headers' layouts on x64.
const _: () = {
    assert!(size_of::<Resource>() == 48);
    assert!(size_of::<CreateDesc>() == 40);
    assert!(size_of::<Configure>() == 144);
    assert!(size_of::<Prepare>() == 232);
    assert!(size_of::<Generate>() == 312);
};

/// What the player chose: how many pictures, and whose (1: NVIDIA's, 2: AMD's, 3: Intel's; 0: whoever there is).
static COUNT: AtomicU32 = AtomicU32::new(0);
static WHOSE: AtomicU32 = AtomicU32::new(0);
/// It cannot be made here.
static FAILED: AtomicBool = AtomicBool::new(false);
static MADE: AtomicU64 = AtomicU64::new(0);
static ALONE: AtomicU64 = AtomicU64::new(0);
/// Pictures made with the player's car marked ([`fgcar`]).
static MARKED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn generate(count: Option<f64>) {
    COUNT.store(count.unwrap_or(0.0) as u32, Relaxed);
}
/// They are made on a compute queue, while the engine draws its next frame (`frame_generation_parallel`).
static BESIDE: AtomicBool = AtomicBool::new(false);

pub(crate) fn beside(on: bool) {
    BESIDE.store(on, Relaxed);
}
pub(crate) fn whose(generator: Option<f64>) {
    WHOSE.store(generator.unwrap_or(0.0) as u32, Relaxed);
}

/// Whether the card has it. (AMD's files are loaded for FSR anyway.)
/// So many pictures the window shows for one of the engine's, over about the last second; nothing while none are made. (For one caller.)
pub(crate) fn shown_for_one() -> Option<f32> {
    static SEEN: std::sync::Mutex<VecDeque<(Instant, u64, u64)>> = std::sync::Mutex::new(VecDeque::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let now = (Instant::now(), super::frames::now(), MADE.load(Relaxed));
    seen.push_back(now);
    while seen.len() > 2 && now.0 - seen[1].0 >= std::time::Duration::from_secs(1) {
        seen.pop_front();
    }
    let (_, frames, made) = seen[0];
    let of = now.1.checked_sub(frames).filter(|&n| n > 0)?;
    let made = now.2.saturating_sub(made);
    (made > 0).then(|| 1.0 + made as f32 / of as f32)
}

pub(crate) fn there() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    let Some(card) = super::card::get() else { return false };
    *HAS.get_or_init(|| {
        if ffx::prepare().is_err() {
            return false;
        }
        let versions = ffx::versions(&card.device, CREATE_FRAMEGENERATION);
        tracing::info!("frame generation: FSR's is {}", if versions.is_empty() { "not there".into() } else { format!("there: {}", versions.join(", ")) });
        !versions.is_empty()
    })
}

/// Whether it is to make pictures.
pub(crate) fn on() -> bool {
    let chosen = match WHOSE.load(Relaxed) {
        0 => !streamline::there(),
        whose => whose == 2,
    };
    chosen && COUNT.load(Relaxed) > 0 && !FAILED.load(Relaxed) && there()
}

/// How many pictures it made; without a number if it was given up. Nothing if they are not its to make.
pub(crate) fn so_far() -> Option<Option<u64>> {
    if FAILED.load(Relaxed) {
        return Some(None);
    }
    on().then(|| Some(MADE.load(Relaxed)))
}

pub(super) fn line() -> Option<String> {
    let [made, alone, marked] = [&MADE, &ALONE, &MARKED].map(|n| n.load(Relaxed));
    let marked = if marked > 0 { format!(", {marked} with the player's car marked") } else { String::new() };
    (made + alone > 0).then(|| format!("FSR frame generation: {made} pictures made, {alone} frames alone{marked}{}", if FAILED.load(Relaxed) { "; given up" } else { "" }))
}

/// What a context is made for.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Of {
    size: [u32; 2],
    render: [u32; 2],
    format: DXGI_FORMAT,
    flags: u32,
    /// Its lists are a compute queue's: its own textures are not carried from one kind to the other.
    beside: bool,
}

struct Context {
    handle: ffx::Context,
    of: Of,
    /// Its passes that are ours ([`fgcar`]).
    patched: fgcar::swap::Passes,
    /// FSR 4's, which is given its own motion for what lies under vehicles ([`fgcar::under`]).
    learned: bool,
}

/// The version to run: the newest the card has, or the newest that begins as `LARP_FSR_FG_VERSION` does (`3.1` on a card that has FSR 4, to see
/// what the others see), then with its number.
fn version(device: &ID3D12Device) -> (Option<u64>, String) {
    let all = ffx::versions_by_id(device, CREATE_FRAMEGENERATION);
    let asked = std::env::var("LARP_FSR_FG_VERSION").ok().filter(|v| !v.trim().is_empty());
    let found = asked.and_then(|v| all.iter().find(|(_, name)| name.starts_with(v.trim())));
    match found {
        Some((id, name)) => (Some(*id), name.clone()),
        None => (None, all.into_iter().next().map_or_else(String::new, |(_, name)| name)),
    }
}
// SAFETY: the runtime's handle, used by whoever holds the present's state.
unsafe impl Send for Context {}

impl Context {
    fn new(device: &ID3D12Device, of: Of) -> Result<Context, String> {
        let api = ffx::prepare()?;
        let ([w, h], [rw, rh]) = (of.size, of.render);
        let format = ffx::surface_format(of.format);
        if w == 0 || h == 0 || rw == 0 || rh == 0 || rw > w || rh > h || format == 0 {
            return Err(format!("nothing is made for {of:?}"));
        }
        let mut backend = ffx::backend(device);
        let mut version = CreateVersion { header: Header { kind: CREATE_FRAMEGENERATION_VERSION, next: &mut backend.header }, version: HEADERS_VERSION };
        let mut desc = CreateDesc {
            header: Header { kind: CREATE_FRAMEGENERATION, next: &mut version.header },
            flags: of.flags,
            display: of.size,
            max_render: of.render,
            format,
        };
        let (number, runs) = self::version(device);
        let mut chosen = ffx::OverrideVersion::new(number.unwrap_or(0));
        if number.is_some() {
            chosen.header.next = desc.header.next;
            desc.header.next = &mut chosen.header;
        }
        // (What trails behind the player's car is FSR 3.1's: FSR 4 is left alone, and the device too.)
        let wanted = if runs.starts_with("3.") { fgcar::wanted() } else { Default::default() };
        if wanted.any() {
            fgcar::swap::install(device);
        }
        let mut handle: ffx::Context = std::ptr::null_mut();
        // SAFETY: a chain of descriptions that live until the call returns.
        let create = || unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
        let (result, patched) = fgcar::swap::creating(device, of.flags & DEPTH_INVERTED != 0, wanted, create);
        if result != OK || handle.is_null() {
            return Err(format!("no context (FidelityFX {result})"));
        }
        let provider = ffx::provider(&mut handle).unwrap_or_else(|| "?".into());
        tracing::info!("frame generation: FSR {provider} makes one picture between two, {w}x{h} from {rw}x{rh}");
        if wanted.any() {
            use fgcar::swap::Outcome;
            match fgcar::swap::outcome(wanted, patched) {
                Outcome::Active => tracing::info!("frame generation: FSR's passes for the player's car and the picture's edges are ours"),
                Outcome::CarOff { missing } => tracing::warn!("frame generation: no fix for the player's car: FSR's {} pass is another", missing.name()),
                Outcome::NotFound => tracing::warn!("frame generation: no fix for the player's car: FSR's passes are others"),
            }
        }
        // (By the runtime's own name for it: what was asked for may not be there.)
        let learned = provider.starts_with("4.") && fgcar::wanted().car;
        if learned {
            tracing::info!("frame generation: what lies under vehicles is given their motion");
        }
        Ok(Context { handle, of, patched, learned })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: a context the runtime made; the card is through with it ([`KEPT`], and the present settles before its state goes).
        if let Some(api) = ffx::api()
            && unsafe { (api.destroy)(&mut self.handle, std::ptr::null()) } != OK
        {
            tracing::warn!("frame generation: FSR's context could not be destroyed");
        }
    }
}

/// What a frame used, until the card is through with it.
type Used = (Option<Context>, Option<ID3D12Resource>, Option<std::sync::Arc<framegen::Copies>>, Option<fgcar::mask::Mask>, Option<fgcar::mask::Table>, Option<fgcar::under::Under>);

#[derive(Default)]
pub(super) struct Fsr {
    context: Option<Context>,
    /// The engine's picture, in the format its texels are read as.
    picture: Option<ID3D12Resource>,
    /// The player's car's marks ([`fgcar`]).
    car: Option<fgcar::mask::Mask>,
    /// The motion under vehicles, for FSR 4 ([`fgcar::under`]).
    under: Option<fgcar::under::Under>,
    used: VecDeque<Used>,
    frame: u64,
    last: Option<Instant>,
    /// The frame before was given to the context.
    goes_on: bool,
}

impl Fsr {
    /// # Safety
    /// As [`Between::make`].
    unsafe fn one(&mut self, list: &ID3D12GraphicsCommandList7, newest: &Newest, to: &ID3D12Resource) -> Result<bool, String> {
        let now = Instant::now();
        let ms = self.last.replace(now).map_or(16.7, |last| now.duration_since(last).as_secs_f32() * 1000.0);
        let Some((copies, said, camera)) = newest.inputs.and_then(framegen::Inputs::seen) else {
            self.goes_on = false;
            return Ok(false);
        };
        let device = &super::card::get().ok_or("there is no device")?.device;
        let float = newest.format == DXGI_FORMAT_R16G16B16A16_FLOAT;
        let mut flags = 0;
        for (on, flag) in [(said.depth_inverted, DEPTH_INVERTED), (said.motion_jittered, MOTION_VECTORS_JITTERED), (newest.bright || float, HIGH_DYNAMIC_RANGE)] {
            flags |= if on { flag } else { 0 };
        }
        // (With the engine's own scale the drawn size changes: one for the largest there was does.)
        let had = self.context.as_ref().map(|c| c.of).filter(|of| (of.size, of.format, of.flags, of.beside) == (newest.size, newest.format, flags, newest.kept));
        let render = had.map_or(said.render, |of| [of.render[0].max(said.render[0]), of.render[1].max(said.render[1])]);
        let of = Of { size: newest.size, render, format: newest.format, flags, beside: newest.kept };
        let mut gone: Used = (None, None, Some(copies.clone()), None, None, None);
        if had != Some(of) {
            gone.0 = self.context.take();
            gone.1 = self.picture.take();
            gone.5 = self.under.take();
            self.goes_on = false;
            self.context = Some(Context::new(device, of)?);
        }
        if self.picture.is_none() && !newest.kept {
            self.picture = Some(framegen::picture(device, newest.size, newest.format)?);
        }
        let picture = if newest.kept { Some(newest.picture) } else { self.picture.as_ref() };
        let (Some(context), Some(picture)) = (&mut self.context, picture) else { return Ok(false) };
        let begins = !(self.goes_on && newest.follows) || said.reset;
        let field = if context.patched.car() { car_field(&mut self.car, &mut gone, list, copies, said, begins) } else { None };
        if context.learned && self.under.as_ref().is_some_and(|u| !u.fits(newest.size, newest.format, copies.both()[1])) {
            gone.5 = self.under.take();
        }
        self.used.push_back(gone);
        while self.used.len() > KEPT {
            self.used.pop_front();
        }
        let api = ffx::api().ok_or("no FidelityFX runtime")?;
        // (Its first picture has none before it, so nothing between them is to be shown.)
        let shows = self.goes_on && newest.follows && !said.reset;
        let reset = !shows;
        self.frame += if self.goes_on { 1 } else { 2 };
        let frame = self.frame;
        let rect = [0, 0, newest.size[0] as i32, newest.size[1] as i32];
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let mut distortion = field.as_ref().map(|field| RegisterDistortion {
            header: Header::new(REGISTER_DISTORTION),
            resource: ffx::resource(field, ffx::STATE_COMPUTE_READ),
        });
        let mut configure = Configure {
            header: Header::new(CONFIGURE_FRAMEGENERATION),
            swap_chain: std::ptr::null_mut(),
            present_callback: std::ptr::null(),
            present_callback_context: std::ptr::null_mut(),
            generation_callback: std::ptr::null(),
            generation_callback_context: std::ptr::null_mut(),
            enabled: true,
            allow_async: newest.kept,
            hudless: Resource::NONE,
            flags: NO_SWAP_CHAIN,
            only_generated: false,
            rect,
            frame,
        };
        if let Some(d) = &mut distortion {
            configure.header.next = &mut d.header;
        }
        let [depth, motion] = copies.both();
        // (Before the runtime's own work: that sets what it needs of the list itself.)
        if !newest.kept {
            // SAFETY: the caller's list and picture; ours is at rest.
            unsafe {
                framegen::turn(list, picture, read, D3D12_RESOURCE_STATE_COPY_DEST);
                list.CopyResource(picture, newest.picture);
                framegen::turn(list, picture, D3D12_RESOURCE_STATE_COPY_DEST, read);
            }
        }
        let motion = if context.learned { under_vehicles(&mut self.under, list, picture, newest, copies, said, begins) } else { None }.unwrap_or(motion);
        let prepare = Prepare {
            header: Header::new(DISPATCH_FRAMEGENERATION_PREPARE_V2),
            frame,
            flags: NO_SWAP_CHAIN,
            list: list.as_raw(),
            render: said.render,
            jitter: said.jitter,
            vectors_scale: said.motion_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
            frame_ms: ms.clamp(1.0, 200.0),
            reset,
            near: said.planes[0],
            far: said.planes[1],
            fov: said.fov,
            // (As AMD's sample: the runtime's own.)
            meters: 0.0,
            depth: ffx::resource(depth, ffx::STATE_COMPUTE_READ),
            vectors: ffx::resource(motion, ffx::STATE_COMPUTE_READ),
            position: camera[3],
            up: camera[1],
            right: camera[0],
            forward: camera[2],
        };
        let mut outputs = [Resource::NONE; 4];
        outputs[0] = ffx::resource(to, ffx::STATE_UNORDERED_ACCESS);
        let (transfer, luminance) = match (newest.bright, float) {
            (true, _) => (TRANSFER_PQ, [0.0, 10000.0]),
            (_, true) => (TRANSFER_SCRGB, [0.0, 80.0]),
            _ => (TRANSFER_SRGB, [0.0, 0.0]),
        };
        let generate = Generate {
            header: Header::new(DISPATCH_FRAMEGENERATION),
            list: list.as_raw(),
            picture: ffx::resource(picture, ffx::STATE_COMPUTE_READ),
            outputs,
            count: 1,
            reset,
            transfer,
            luminance,
            rect,
            frame,
        };
        // SAFETY: the caller's list; textures that are kept until it has run ([`Self::used`]), all left as they were; descriptions that live until each
        // call returns.
        let results = unsafe {
            framegen::turn(list, to, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let mut results = [(api.configure)(&mut context.handle, &configure.header), OK, OK];
            if results[0] == OK {
                results[1] = (api.dispatch)(&mut context.handle, &prepare.header);
            }
            if results[..2] == [OK, OK] {
                results[2] = (api.dispatch)(&mut context.handle, &generate.header);
            }
            framegen::turn(list, to, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
            results
        };
        if results != [OK; 3] {
            return Err(format!("FSR's frame generation says {results:?} (configuration, preparation, generation)"));
        }
        self.goes_on = true;
        Ok(shows)
    }
}

/// Records the player's car's marks ([`fgcar`]) into `list`; what that needs until the list has run goes to `gone`. Without them the frame is
/// made as AMD makes it.
fn car_field(
    car: &mut Option<fgcar::mask::Mask>,
    gone: &mut Used,
    list: &ID3D12GraphicsCommandList7,
    copies: &framegen::Copies,
    said: &framegen::Said,
    reset: bool,
) -> Option<ID3D12Resource> {
    static SAID: AtomicBool = AtomicBool::new(false);
    if car.as_ref().is_some_and(|c| c.size() != said.render) {
        gone.3 = car.take();
    }
    let [depth, vectors] = copies.both();
    let inputs = fgcar::mask::Inputs {
        depth,
        vectors,
        render: said.render,
        vectors_size: said.motion_size,
        vectors_scale: said.motion_scale,
        depth_inverted: said.depth_inverted,
        reset,
        fov: said.fov,
    };
    let made = match car {
        Some(mask) => Ok(mask),
        None => fgcar::mask::Mask::new(said.render).map(|mask| car.insert(mask)),
    };
    match made.and_then(|mask| mask.record(list, &inputs).map(|(field, table)| (field.clone(), table))) {
        Ok((field, table)) => {
            gone.4 = Some(table);
            MARKED.fetch_add(1, Relaxed);
            Some(field)
        }
        Err(why) => {
            if !SAID.swap(true, Relaxed) {
                tracing::warn!("frame generation: the player's car is not marked: {why} (said once)");
            }
            None
        }
    }
}

/// The motion to give FSR 4 ([`fgcar::under`]). None: the engine's, as it is.
fn under_vehicles<'a>(
    under: &'a mut Option<fgcar::under::Under>,
    list: &ID3D12GraphicsCommandList7,
    picture: &ID3D12Resource,
    newest: &Newest,
    copies: &framegen::Copies,
    said: &framegen::Said,
    reset: bool,
) -> Option<&'a ID3D12Resource> {
    static FAILS: AtomicBool = AtomicBool::new(false);
    if FAILS.load(Relaxed) {
        return None;
    }
    let [depth, vectors] = copies.both();
    let inputs = fgcar::mask::Inputs {
        depth,
        vectors,
        render: said.render,
        vectors_size: said.motion_size,
        vectors_scale: said.motion_scale,
        depth_inverted: said.depth_inverted,
        reset,
        fov: said.fov,
    };
    let made = match under {
        Some(under) => Ok(under),
        None => fgcar::under::Under::new(newest.size, newest.format, vectors).map(|made| under.insert(made)),
    };
    match made.and_then(|under| under.record(list, picture, &inputs)) {
        Ok(motion) => Some(motion),
        Err(why) => {
            FAILS.store(true, Relaxed);
            tracing::warn!("frame generation: what lies under vehicles keeps the road's motion: {why}");
            None
        }
    }
}

impl Between for Fsr {
    fn each(&mut self) -> usize {
        usize::from(on())
    }

    fn beside(&self) -> bool {
        BESIDE.load(Relaxed)
    }

    unsafe fn make(&mut self, list: &ID3D12GraphicsCommandList7, newest: &Newest, into: &[ID3D12Resource]) -> Result<bool, String> {
        let Some(to) = into.first() else { return Ok(false) };
        // SAFETY: the caller's.
        let made = unsafe { self.one(list, newest, to) }.inspect_err(|_| FAILED.store(true, Relaxed))?;
        if made { &MADE } else { &ALONE }.fetch_add(1, Relaxed);
        Ok(made)
    }
}
