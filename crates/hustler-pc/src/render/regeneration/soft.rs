//! What FSR Ray Regeneration cleans besides reflections: the game's distant ray-traced shadows and its indirect light.
//!
//! - Shadows: the game traces one pixel of each four and blends the frame before in, in one program. Several such programs fill the mask, each its own
//!   tiles. For a frame that is cleaned here ours in their place (`shaders/fidelity`) are told to trace alone ([`TRACE_ALONE`]), and the denoiser runs
//!   over the mask once the last of them is recorded.
//! - Light: right in front of the game's temporal resolve of its screen probes, the light that resolve is about to read is cleaned in place. The
//!   resolve then runs as ever, its history with it.
//!
//! The denoiser runs over the shadow mask's own size, and for light over a quarter of the picture's each way: light from probes changes slowly over a
//! surface, and `soft_apply` spreads it by depth and normals. Whatever is missing leaves the game's own.
//!
//! From VODKA's `crates/larp-gpu/src/rr/rayregen_soft.rs`, which is after PengVIn's `setup/rr` (GPL-3.0-or-later).
use super::*;

const DISPATCH_AMBIENT_OCCLUSION: u64 = 0x0005_0043;
const DISPATCH_INDIRECT_DIFFUSE: u64 = 0x0005_0047;
const SIGNAL_AMBIENT_OCCLUSION: u32 = 1;
const SIGNAL_INDIRECT_DIFFUSE: u32 = 1 << 4;

/// In the first constant of the game's distant shadow programs, which they do not read: ours leave out the frame before.
pub(crate) const TRACE_ALONE: u32 = 0x5941_5254;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Shadows,
    Light,
}

/// What a program of the engine's has to do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    /// Traces distant shadows, one pixel of four, with the frame before (`CS_RTDistantShadowTrace[LeakPlug]TemporalUpsample4X32_Tiled`).
    Traces,
    /// Traces tiles of the same mask whole (`CS_RTDistantShadowTrace[LeakPlug]32_Tiled`).
    Tiles,
    /// Puts the light of the probes together over time (`CS_ScreenProbes_TemporalResolve[_ReflectiveCaustics]`).
    Light,
}

impl Does {
    pub(crate) fn of(program: Option<u64>) -> Option<Does> {
        match program? {
            0x1782_9ac7_1aab_4e8d | 0xafee_a48b_bb99_13ad => Some(Does::Traces),
            0xa1b2_0bc4_7e3c_9597 | 0xe8c9_6235_8d86_2e3f => Some(Does::Tiles),
            0x2bed_88a0_3a2f_5558 | 0x5053_352a_c437_0ca1 | 0x34fb_51b8_a031_2e82 | 0x2fc5_d11e_ce80_c884 => Some(Does::Light),
            _ => None,
        }
    }
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Shadows => "shadows",
            Part::Light => "indirect light",
        }
    }

    /// Pixels of the picture to one of the denoiser's, each way.
    fn stride(self) -> u32 {
        match self {
            Part::Shadows => 2,
            Part::Light => 4,
        }
    }

    pub(super) fn inner(self, size: [u32; 2]) -> [u32; 2] {
        size.map(|s| s.div_ceil(self.stride()))
    }
}

/// (Shadows only when asked for: `Target::RayRegenerationShadows`.)
static ON: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(true)];
static PASSES: OnceLock<Result<[Passes; 2], String>> = OnceLock::new();

/// It is to clean this, or not.
pub(crate) fn wants_part(part: Part, on: bool) {
    ON[part as usize].store(on, Relaxed);
    if !on {
        let_go(part);
    }
}

pub(super) fn let_go(part: Part) {
    let mut state = lock(&STATES[part as usize]);
    let asks = state.asks;
    let old = std::mem::replace(&mut *state, State { asks, ..State::new() });
    drop(state);
    over(old.soft);
}

pub(super) fn let_all_go() {
    [Part::Shadows, Part::Light].into_iter().for_each(let_go);
}

pub(super) fn over(of: Option<Arc<Soft>>) {
    lock(&OVER).extend(of.map(|d| (Instant::now(), d)));
}

/// A test asks for the light, whatever runs.
#[cfg(test)]
pub(crate) static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn wants(part: Part) -> bool {
    #[cfg(test)]
    if part == Part::Light && ASKED.load(Relaxed) {
        return true;
    }
    on() && ON[part as usize].load(Relaxed)
}

/// Whether any of it goes through here.
pub(crate) fn wants_any() -> bool {
    wants(Part::Shadows) || wants(Part::Light)
}

macro_rules! code {
    ($entry:literal) => {
        [
            include_bytes!(concat!("../../../shaders/regeneration_soft_", $entry, ".dxil")).as_slice(),
            include_bytes!(concat!("../../../shaders/regeneration_soft_", $entry, "_light.dxil")).as_slice(),
        ]
    };
}

fn passes_of(device: &ID3D12Device, part: Part) -> Result<&'static Passes, String> {
    let made = PASSES.get_or_init(|| {
        let of = |n: usize| Passes::with(device, [code!("prepare")[n], code!("prepare")[n], code!("apply")[n], code!("apply")[n]]);
        Ok([of(0)?, of(1)?])
    });
    made.as_ref().map(|p| &p[part as usize]).map_err(Clone::clone)
}

/// What the engine's program has bound.
pub(crate) struct Inputs {
    pub(crate) size: [u32; 2],
    /// The shadow mask, or the light the resolve is about to read.
    pub(crate) signal: Shown,
    pub(crate) depth: Shown,
    pub(crate) motion: Shown,
    /// Of light alone.
    pub(crate) normals: Option<Shown>,
    /// The camera's words, or those made of its lens ([`view_of`]).
    pub(crate) view: Vec<u32>,
    /// Where the lens' words are, and the exposure of light.
    pub(crate) lens: (ID3D12Resource, u64),
    pub(crate) exposure: Option<(ID3D12Resource, u64)>,
}

/// The camera's words at the last reflections, and in which frame that was.
static VIEW: Mutex<Option<(Vec<u32>, Now)>> = Mutex::new(None);

pub(crate) fn note_view(view: Vec<u32>, now: Now) {
    if known(&view) {
        *lock(&VIEW) = Some((view, now));
    }
}

/// The camera's words from the first three rows of them and those of its lens, where the rest is not there: its place is then that of the last frame's
/// reflections, and all of it is where the lens cannot be read here either.
pub(crate) fn view_of(view: &[u32], lens: &[u32], now: Now) -> Vec<u32> {
    let last = lock(&VIEW).clone();
    let Some((last, _)) = last.filter(|(_, then)| then.generation == now.generation && now.frame.saturating_sub(then.frame) <= GAP) else {
        return Vec::new();
    };
    let made = view_at(view, lens, [48, 49, 50].map(|i| f32::from_bits(last[i])));
    if known(&made) { made } else { last }
}

fn view_at(view: &[u32], lens: &[u32], place: [f32; 3]) -> Vec<u32> {
    let (Some(v), Some(l)) = (view.get(..12), lens.get(..19)) else {
        return Vec::new();
    };
    let f = f32::from_bits;
    let (scale, ray) = ([f(l[0]), f(l[1])], [f(l[6]), f(l[9]), f(l[12])]);
    if !scale.iter().all(|s| *s > 0.0 && s.is_finite()) {
        return Vec::new();
    }
    let mut m = [0f32; 120];
    for r in 0..3 {
        for c in 0..3 {
            m[r * 4 + c] = f(v[r * 4 + c]);
            m[32 + c * 4 + r] = f(v[r * 4 + c]);
        }
    }
    (m[15], m[47]) = (1.0, 1.0);
    let [across, up] = [0, 1].map(|c| (0..3).map(|r| ray[r] * m[r * 4 + c]).sum::<f32>());
    // z = lens[2] / (lens[3] + 1 - depth), and the depth is m22 * z' + m32 over -z'.
    (m[16], m[21], m[27]) = (1.0 / scale[0], 1.0 / scale[1], -1.0);
    (m[26], m[30]) = (-(f(l[3]) + 1.0), -f(l[2]));
    // `Camera::of` takes the jitter from here, times m23.
    (m[24], m[25]) = (across / scale[0], up / scale[1]);
    m[48..51].copy_from_slice(&place);
    m.map(f32::to_bits).to_vec()
}

/// Whether `view` is the camera's words, whole.
pub(crate) fn known(view: &[u32]) -> bool {
    Camera::of(view).is_some()
}

/// The size of the picture, in the lens' words.
pub(crate) fn size_of_lens(lens: &[u32]) -> Option<[u32; 2]> {
    size_of_words(lens.get(17..19)?)
}

pub(super) struct Soft {
    part: Part,
    size: [u32; 2],
    compute: bool,
    context: Context,
    passes: &'static Passes,
    motion: ID3D12Resource,
    depth: ID3D12Resource,
    normals: ID3D12Resource,
    albedo: Option<ID3D12Resource>,
    signal: ID3D12Resource,
    output: ID3D12Resource,
    counts: Counts,
}
// SAFETY: as [`Denoiser`].
unsafe impl Send for Soft {}
// SAFETY: as above.
unsafe impl Sync for Soft {}

impl Soft {
    /// What it carries the signal in.
    fn carried(&self) -> DXGI_FORMAT {
        carried(self.part)
    }
}

fn carried(part: Part) -> DXGI_FORMAT {
    if part == Part::Light { RAW } else { DXGI_FORMAT_R16_FLOAT }
}

fn create(device: &ID3D12Device, part: Part, size: [u32; 2], compute: bool) -> Result<Soft, String> {
    let api = ffx::api().ok_or("AMD's runtime is not there")?;
    let passes = passes_of(device, part)?;
    let inner = part.inner(size);
    let mut backend = ffx::backend(device);
    let mut desc = CreateDenoiser {
        header: Header::new(CREATE_DENOISER),
        version: VERSION,
        max_render: inner,
        signals: if part == Part::Light { SIGNAL_INDIRECT_DIFFUSE } else { SIGNAL_AMBIENT_OCCLUSION },
        checkerboard: 0,
        flags: 0,
    };
    desc.header.next = &mut backend.header;
    let mut handle: ffx::Context = std::ptr::null_mut();
    // SAFETY: descriptions of the interface's layout that are there for the call.
    let code = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
    if code != ffx::OK || handle.is_null() {
        return Err(format!("AMD's runtime refused a denoiser of {} for {inner:?} ({code})", part.name()));
    }
    let context = Context(Mutex::new(handle as usize));
    let make = |format| texture(device, inner, format);
    let made = Soft {
        part,
        size,
        compute,
        context,
        passes,
        motion: make(RAW)?,
        depth: make(DEPTH)?,
        normals: make(RAW)?,
        albedo: (part == Part::Light).then(|| make(SURFACE)).transpose()?,
        signal: make(carried(part))?,
        output: make(carried(part))?,
        counts: Counts::new(device)?,
    };
    tracing::info!(part = part.name(), ?size, ?inner, compute, "{WHAT}: ready");
    Ok(made)
}

struct State {
    soft: Option<Arc<Soft>>,
    making: Option<u64>,
    asks: u64,
    failed: Option<String>,
    /// Another size asked for, and how often in a row.
    other: Option<([u32; 2], u32)>,
    before: Option<(Camera, Now)>,
    /// The frame that has had its turn.
    claimed: Option<Now>,
    frame: u32,
    refused: u32,
    used: u64,
    pixels: u32,
    /// Milliseconds on the card, smoothed.
    cost: Option<f32>,
}

impl State {
    const fn new() -> State {
        State { soft: None, making: None, asks: 0, failed: None, other: None, before: None, claimed: None, frame: 0, refused: 0, used: 0, pixels: 0, cost: None }
    }

    /// Whether a denoiser of this size is to be made now.
    fn wants(&mut self, size: [u32; 2]) -> bool {
        if self.making.is_some() || self.failed.is_some() {
            return false;
        }
        if self.soft.is_none() {
            return true;
        }
        let count = match self.other {
            Some((other, n)) if other == size => n + 1,
            _ => 1,
        };
        self.other = Some((size, count));
        count >= SETTLED
    }
}

static STATES: [Mutex<State>; 2] = [Mutex::new(State::new()), Mutex::new(State::new())];
static OVER: Mutex<Vec<(Instant, Arc<Soft>)>> = Mutex::new(Vec::new());

/// As [`super::frame`].
pub(super) fn frame(through: &impl Fn(Instant) -> bool) {
    drop(those_gone(&mut lock(&OVER), through));
}

/// The frames that had each part cleaned, and what it costs the card (ms).
pub(super) fn so_far() -> [(u64, Option<f32>); 2] {
    [Part::Shadows, Part::Light].map(|part| {
        let s = lock(&STATES[part as usize]);
        (s.used, s.cost)
    })
}

/// For the log.
pub(super) fn line() -> Option<String> {
    let of = |part: Part| {
        let s = lock(&STATES[part as usize]);
        (s.used != 0).then(|| format!("{} {} frames ({:.2} ms, {} pixels)", part.name(), s.used, s.cost.unwrap_or(0.0), s.pixels))
    };
    let all: Vec<String> = [Part::Shadows, Part::Light].into_iter().filter_map(of).collect();
    (!all.is_empty()).then(|| all.join(", "))
}

fn make_beside(state: &mut State, part: Part, size: [u32; 2], compute: bool) {
    state.asks += 1;
    let ask = state.asks;
    (state.making, state.other) = (Some(ask), None);
    let run = move || {
        let device = super::super::device().ok_or_else(|| "there is no card".to_owned());
        let made = std::panic::catch_unwind(|| device.and_then(|d| create(d, part, size, compute))).unwrap_or_else(|_| Err("it panicked".into()));
        let mut state = lock(&STATES[part as usize]);
        if state.making != Some(ask) {
            return;
        }
        (state.making, state.before, state.cost) = (None, None, None);
        let old = match made {
            Ok(made) => state.soft.replace(Arc::new(made)),
            Err(why) => {
                tracing::warn!(part = part.name(), "{WHAT}: not used, the game's own stays: {why}");
                state.failed = Some(why);
                state.soft.take()
            }
        };
        drop(state);
        over(old);
    };
    if let Err(e) = std::thread::Builder::new().name("hustler-regeneration".into()).spawn(run) {
        (state.making, state.failed) = (None, Some(format!("no thread to make it on: {e}")));
    }
}

/// What a frame is cleaned with, decided before the engine's program runs.
pub(crate) struct Ready {
    device: ID3D12Device,
    soft: Arc<Soft>,
    camera: Camera,
    inputs: Inputs,
    now: Now,
    pub(crate) textures: Vec<Arc<Tex>>,
}

/// In front of the engine's program: `inputs` are read only where the part is on. `None`: this frame is the game's own, as the denoiser is not there
/// yet, or the frame has had its turn.
pub(crate) fn ready(device: &ID3D12Device, now: Now, compute: bool, part: Part, inputs: impl FnOnce() -> Result<Inputs, String>) -> Option<Ready> {
    if !wants(part) || lock(&STATES[part as usize]).failed.is_some() {
        return None;
    }
    let found = inputs().and_then(|i| {
        let camera = Camera::of(&i.view).ok_or_else(|| format!("its camera is not one that is known ({} words)", i.view.len()))?;
        // (Whatever cannot be used is found out here: shadows that were traced alone want to be cleaned.)
        let area = if part == Part::Light { i.size } else { part.inner(i.size) };
        i.signal.holds("its signal", area)?;
        i.depth.holds("the depth", i.size)?;
        i.motion.holds("the motion", i.size)?;
        i.normals.as_ref().map_or(Ok(()), |n| n.holds("the normals", i.size))?;
        i.signal.words(true).ok_or_else(|| format!("its signal of format {} cannot be written as {:?}", i.signal.tex.format, i.signal.view))?;
        Ok((i, camera))
    });
    let (inputs, camera) = match found {
        Ok(found) => found,
        Err(why) => {
            left(&format!("{}: {why}", part.name()));
            return None;
        }
    };
    let mut state = lock(&STATES[part as usize]);
    let there = state.soft.clone().filter(|d| d.size == inputs.size && d.compute == compute);
    if there.is_some() {
        state.other = None;
    } else if state.wants(inputs.size) {
        make_beside(&mut state, part, inputs.size, compute);
    }
    let soft = there?;
    if state.claimed.replace(now) == Some(now) {
        drop(state);
        left(&format!("{}: twice in one frame", part.name()));
        return None;
    }
    drop(state);
    let mut textures: Vec<Arc<Tex>> = Vec::new();
    for t in [Some(&inputs.signal), Some(&inputs.depth), Some(&inputs.motion), inputs.normals.as_ref()].into_iter().flatten() {
        if !textures.iter().any(|o| o.id == t.tex.id) {
            textures.push(t.tex.clone());
        }
    }
    Some(Ready { device: device.clone(), soft, camera, inputs, now, textures })
}

impl Ready {
    /// Cleans it, in a list that is open: shadows behind the engine's last program of them, light in front of its resolve.
    pub(crate) fn record(self, list: &ID3D12GraphicsCommandList7) {
        let Ready { device, soft, camera, inputs, now, .. } = self;
        let part = soft.part;
        let mut state = lock(&STATES[part as usize]);
        if let Some(Counted { pixels, ticks, .. }) = soft.counts.take() {
            // SAFETY: a plain question.
            let hertz = super::super::card::get().and_then(|c| unsafe { c.graphics.GetTimestampFrequency() }.ok()).filter(|&h| h > 0);
            if let Some(ms) = ticks.zip(hertz).map(|(t, h)| (t as f64 * 1000.0 / h as f64) as f32).filter(|&ms| ms < 100.0) {
                if state.cost.is_none() {
                    tracing::info!(part = part.name(), card_ms = ms, pixels, "{WHAT}: its time on the card");
                }
                state.cost = Some(state.cost.map_or(ms, |c| c + (ms - c) * 0.25));
            }
            state.pixels = pixels;
        }
        let before = state.before.filter(|(_, then)| then.generation == now.generation && now.frame.saturating_sub(then.frame) <= GAP).map(|(c, _)| c);
        let reset = before.is_none_or(|b| camera.cut(&b));
        let before = before.filter(|_| !reset).unwrap_or(camera);
        state.frame = state.frame.wrapping_add(1);
        let frame = state.frame;
        match write(&device, list, &soft, &inputs, (&camera, &before), frame, reset) {
            Ok(()) => {
                (state.refused, state.before) = (0, Some((camera, now)));
                state.used += 1;
                if state.used == 1 {
                    tracing::info!(size = ?soft.size, compute = soft.compute, "{WHAT}: cleans the game's {}", part.name());
                }
            }
            Err(why) => {
                state.before = None;
                // (A mask that was traced alone and is not cleaned is noise: not for long.)
                state.refused += 1;
                let gone = if state.refused >= GIVE_UP_AFTER {
                    state.failed = Some(why.clone());
                    state.soft.take()
                } else {
                    None
                };
                drop(state);
                over(gone);
                left(&format!("{}: {why}", part.name()));
            }
        }
    }
}

pub(super) fn write(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, d: &Soft, i: &Inputs, (camera, before): (&Camera, &Camera), frame: u32, reset: bool) -> Result<(), String> {
    let (passes, turn) = (d.passes, d.passes.turn());
    let (inner, light) = (d.part.inner(d.size), d.part == Part::Light);
    let [first, second] = [0, 1].map(|n| passes.table(device, turn, n));
    first.reads(0, "the depth", &i.depth)?;
    first.reads(1, "the motion", &i.motion)?;
    if let Some(normals) = &i.normals {
        first.reads(2, "the normals", normals)?;
        second.reads(2, "the normals", normals)?;
    }
    let mut made = vec![&d.motion, &d.depth, &d.normals, &d.signal];
    for (n, t, format) in [(0, &d.motion, RAW), (1, &d.depth, DEPTH), (2, &d.normals, RAW), (4, &d.signal, d.carried())] {
        first.write(n, Some(t), format);
    }
    if let Some(albedo) = &d.albedo {
        first.write(3, Some(albedo), SURFACE);
        made.push(albedo);
    }
    first.writes(5, "its signal", &i.signal)?;
    second.writes(5, "its signal", &i.signal)?;
    second.read(4, Some(&d.output), d.carried());
    if light {
        second.reads(0, "the depth", &i.depth)?;
        second.read(5, Some(&d.depth), DEPTH);
        second.read(6, Some(&d.normals), RAW);
    } else {
        second.read(5, Some(&d.signal), d.carried());
    }

    // The engine's constants, which the card may have written: a copy of ours. (Shadows have no exposure.)
    settle(list);
    let [exposure, lens, _] = BUFFERS;
    for ((from, place), (at, len)) in [(i.exposure.as_ref().unwrap_or(&i.lens), exposure), (&i.lens, lens)] {
        // SAFETY: an open list; bytes the program reads, and room of ours for them.
        unsafe { list.CopyBufferRegion(&passes.constants, turn as u64 * BUFFERS_EACH + at, from, *place, len) };
    }
    settle(list);
    let counted = frame % COUNT_EACH == 1;
    let shape = Shape { size: d.size, traced: inner, compute: d.compute, half: false, water: false };
    let mut words = camera.words(before, &shape, frame, u32::from(counted));
    words[28..30].copy_from_slice(&inner);
    if counted {
        d.counts.time(list, 0);
    }
    let by = (passes, &d.counts);
    let mut done = Ok(());
    layouts::written(list, [&*i.signal.tex], || {
        run(list, by, &passes.prepare, &first, &words, inner, turn, &made);
        done = dispatch(list, d, inner, (camera, before), frame, reset);
        if done.is_ok() {
            settle(list);
            run(list, by, &passes.apply, &second, &words, if light { d.size } else { inner }, turn, &[]);
        }
    });
    if counted {
        d.counts.time(list, 1);
        d.counts.copy(list);
    }
    settle(list);
    done
}

fn dispatch(list: &ID3D12GraphicsCommandList7, d: &Soft, size: [u32; 2], (camera, before): (&Camera, &Camera), frame: u32, reset: bool) -> Result<(), String> {
    let api = ffx::api().ok_or("AMD's runtime is not there")?;
    let read = |t| ffx::resource(t, ffx::STATE_COMPUTE_READ);
    // Every signal's description is laid out as that of indirect specular light.
    let kind = if d.part == Part::Light { DISPATCH_INDIRECT_DIFFUSE } else { DISPATCH_AMBIENT_OCCLUSION };
    let mut signal = IndirectSpecular { header: Header::new(kind), input: read(&d.signal), output: read(&d.output), checkerboard_origin: 0 };
    let half = [size[0] as f32 * 0.5, size[1] as f32 * -0.5];
    let mut desc = DispatchDenoiser {
        header: Header::new(DISPATCH_DENOISER),
        command_list: list.as_raw(),
        linear_depth: read(&d.depth),
        motion: read(&d.motion),
        normals: read(&d.normals),
        specular_albedo: ffx::Resource::NONE,
        diffuse_albedo: d.albedo.as_ref().map_or(ffx::Resource::NONE, read),
        motion_scale: [1.0; 3],
        jitter: [camera.jitter[0] * half[0], camera.jitter[1] * half[1]],
        position_delta: camera.delta(before),
        view: camera.view.world_to_view,
        projection: camera.projection,
        depth_bounds: DEPTH_BOUNDS,
        render: size,
        frame,
        flags: if reset { DISPATCH_RESET } else { 0 },
    };
    desc.header.next = &mut signal.header;
    let context = lock(&d.context.0);
    let mut handle = *context as ffx::Context;
    // SAFETY: the runtime's context under its lock, an open list, textures of ours that live.
    let code = unsafe { (api.dispatch)(&mut handle, &desc.header) };
    if code == ffx::OK { Ok(()) } else { Err(format!("the denoiser refused a frame ({code})")) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_camera_made_of_its_lens_is_the_same() {
        use super::super::tests::view_words;
        let whole = view_words([3.0, 4.0, 5.0], [0.002, -0.004]);
        let of = Camera::of(&whole).unwrap();
        let mut lens = [0f32; 19];
        (lens[0], lens[1], lens[2], lens[3]) = (1.0, 9.0 / 16.0, -0.1, -1.0);
        // The ray through the middle's jitter, a column for each of the camera's axes.
        (lens[6], lens[9]) = (0.002 * lens[0], -0.004 * lens[1]);
        (lens[17], lens[18]) = (1280.0, 720.0);
        let lens = lens.map(f32::to_bits);
        assert_eq!(size_of_lens(&lens), Some([1280, 720]));
        let made = view_at(&whole[..12], &lens, [-3.0, -4.0, -5.0]);
        let made = Camera::of(&made).unwrap();
        assert_eq!((made.view.position, made.projection[3][2]), (of.view.position, of.projection[3][2]));
        assert!((0..2).all(|i| (made.jitter[i] - of.jitter[i]).abs() < 1e-6), "{:?} {:?}", made.jitter, of.jitter);
    }

    #[test]
    fn the_programs_are_known() {
        assert_eq!(Does::of(Some(0x1782_9ac7_1aab_4e8d)), Some(Does::Traces));
        assert_eq!(Does::of(Some(0xa1b2_0bc4_7e3c_9597)), Some(Does::Tiles));
        assert_eq!(Does::of(Some(0x34fb_51b8_a031_2e82)), Some(Does::Light));
        assert_eq!([Does::of(Some(1)), Does::of(None)], [None, None]);
    }

    /// For the test that has a card: a denoiser that runs over what is given, frame by frame.
    pub(crate) struct Alone(Soft, Camera);

    impl Alone {
        pub(crate) fn new(device: &ID3D12Device, part: Part, size: [u32; 2]) -> Alone {
            ffx::prepare().unwrap();
            Alone(create(device, part, size, false).unwrap(), Camera::of(&super::super::tests::view_words([0.0; 3], [0.0; 2])).unwrap())
        }

        pub(crate) fn run(&self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, i: &Inputs, frame: u32) {
            write(device, list, &self.0, i, (&self.1, &self.1), frame, frame == 1).unwrap();
        }

        pub(crate) fn pixels(&self) -> Option<u32> {
            self.0.counts.take().map(|c| c.pixels)
        }
    }
}
