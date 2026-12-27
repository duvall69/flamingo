//! AMD's FSR Ray Regeneration (`amd_fidelityfx_denoiser_dx12.dll`, 1.2.1): what the Ray Reconstruction setting runs where FSR makes the picture large.
//!
//! Unlike NVIDIA's it neither makes the picture large nor takes the finished one. It cleans one kind of light, here the reflections the game traced, in
//! the size that is drawn and before the game lights the picture with them:
//! - behind the game's filter ([`At::Filter`]) the noisy reflections it read are copied;
//! - behind the program that puts them together over time ([`At::Resolve`], [`At::Water`]), which ran as ever, what the denoiser wants is made in
//!   textures of ours, it runs, and what it made takes the place of that program's in the game's own texture, where the game has reflections at all.
//!
//! With [`performance`] it looks at half as many pixels each way. Whatever is missing or refused leaves the game's own result standing. AMD's library
//! runs on RDNA 4 and later; for others the loader does not name it. What the recorder does for it is in `rr/behind.rs`.
//!
//! From VODKA's `crates/larp-gpu/src/rr/rayregen.rs` (GPL-3.0-or-later).
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

pub(crate) mod soft;

use super::layouts;
use super::rays::own_buffer;
use super::rr::guides::state;
use super::rr::{self, Now};
use super::textures::{Tex, as_desc};
use crate::upscaler::ffx::{self, Header};

const CREATE_DENOISER: u64 = 0x0005_0001;
const DISPATCH_DENOISER: u64 = 0x0005_0041;
const DISPATCH_INDIRECT_SPECULAR: u64 = 0x0005_0048;
const CONFIGURE_KEY: u64 = 0x0005_0021;
/// `FFX_API_CONFIGURE_DENOISER_KEY_STABILITY_BIAS`, `.._RADIANCE_CLIP_STD_K` and
/// `.._DISOCCLUSION_THRESHOLD`, and what they are set to. As they come (1, 50 and 0.01) a lamp's reflection on a polished floor kept a fifth of its light, and
/// one that moved trailed by its history; the light a surface sends on, small on most, made it less
/// still. With these nine tenths stay, and the noise left is the same part of the light. By the
/// last, a floor the camera goes along kept no history and each ray alone was a bright point; at
/// 0.03 the reflection was drawn along instead
/// (`a_lamps_reflection_keeps_its_light_and_place_on_the_card`).
const TUNING: [(u64, f32); 3] = [(2, 0.5), (4, 150.0), (6, 0.02)];
/// `FFX_DENOISER_VERSION`, 1.2.1: the header these layouts are from.
const VERSION: u32 = (1 << 22) | (2 << 12) | 1;
const SIGNAL_INDIRECT_SPECULAR: u32 = 1 << 5;
const DISPATCH_RESET: u32 = 1;

#[repr(C)]
struct CreateDenoiser {
    header: Header,
    version: u32,
    max_render: [u32; 2],
    signals: u32,
    checkerboard: u32,
    flags: u32,
}

#[repr(C)]
#[derive(Default)]
struct MemoryUsage {
    total: u64,
    aliasable: u64,
}

#[repr(C)]
struct QueryGpuMemory {
    header: Header,
    device: *mut c_void,
    max_render: [u32; 2],
    signals: u32,
    checkerboard: u32,
    flags: u32,
    usage: *mut MemoryUsage,
}

/// `ffxDispatchDescDenoiserIndirectSpecular`.
#[repr(C)]
struct IndirectSpecular {
    header: Header,
    input: ffx::Resource,
    output: ffx::Resource,
    checkerboard_origin: u32,
}

/// `ffxConfigureDescDenoiserKeyValue`.
#[repr(C)]
struct KeyValue {
    header: Header,
    key: u64,
    count: u64,
    data: *const f32,
}

/// `ffxDispatchDescDenoiser`.
#[repr(C)]
struct DispatchDenoiser {
    header: Header,
    command_list: *mut c_void,
    linear_depth: ffx::Resource,
    motion: ffx::Resource,
    normals: ffx::Resource,
    specular_albedo: ffx::Resource,
    diffuse_albedo: ffx::Resource,
    motion_scale: [f32; 3],
    jitter: [f32; 2],
    position_delta: [f32; 3],
    view: [[f32; 4]; 4],
    projection: [[f32; 4]; 4],
    depth_bounds: [f32; 2],
    render: [u32; 2],
    frame: u32,
    flags: u32,
}

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<ffx::Resource>() == 48);
    assert!(size_of::<CreateDenoiser>() == 40 && offset_of!(CreateDenoiser, max_render) == 20);
    assert!(size_of::<QueryGpuMemory>() == 56 && offset_of!(QueryGpuMemory, usage) == 48);
    assert!(size_of::<IndirectSpecular>() == 120 && offset_of!(IndirectSpecular, output) == 64);
    assert!(offset_of!(DispatchDenoiser, linear_depth) == 24 && offset_of!(DispatchDenoiser, motion_scale) == 264);
    assert!(offset_of!(DispatchDenoiser, view) == 296 && offset_of!(DispatchDenoiser, depth_bounds) == 424);
    assert!(size_of::<DispatchDenoiser>() == 448);
};

/// Reflections farther than this are left as they came.
const DEPTH_BOUNDS: [f32; 2] = [0.0, 8192.0];
/// Refused dispatches in a row before the run does without the denoiser.
const GIVE_UP_AFTER: u32 = 3;
/// Reflections of another size are denoised once that many came in a row: a second small view now
/// and then does not make the denoiser again each time.
const SETTLED: u32 = 30;
/// Frames without reflections after which the denoiser's history is no use.
const GAP: u64 = 3;
/// The camera's move in one frame, in the title's units, that is a cut.
const CUT: f32 = 20.0;

const RAW: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const DEPTH: DXGI_FORMAT = DXGI_FORMAT_R32_FLOAT;
const SURFACE: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const GROUP: u32 = 8;
const WORDS: usize = 40;

/// The views of a pass: eight it reads, six it writes.
const READS: usize = 8;
const VIEWS: usize = 14;
/// The tables of one turn, and so many turns before the first one's are used again. (A frame has three at the most, and few frames are on their way.)
const TABLES: usize = 4;
const TURNS: usize = 32;
/// Of the engine's constants: where each of the three is in a turn's part of our buffer, and its bytes.
const BUFFERS: [(u64, u64); 3] = [(0, 16), (256, 96), (512, 43 * 16)];
const BUFFERS_EACH: u64 = 1280;

/// The engine's programs behind which something is done, by their hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum At {
    /// Filters the rays of surfaces' reflections.
    Filter,
    /// Puts them together over time (`CS_TemporalResolve2_Opaque_FrameStatistics`).
    Resolve,
    /// The same of the water's, which filters them itself (`TemporalResolve2_Water`).
    Water,
    /// Puts them together where every point has a ray of its own (`CS_TemporalResolveOpaque_FrameStatistics`): only the camera is read there.
    Whole,
}

impl At {
    pub(crate) fn of(program: Option<u64>) -> Option<At> {
        match program? {
            0x6338_1c32_50b2_87fa | 0xff6f_df23_ce0b_9048 => Some(At::Filter),
            0x7188_3e40_620a_567a => Some(At::Resolve),
            0x9a33_a94e_2820_9a2f => Some(At::Water),
            0x4031_c6c0_5fa7_ec48 => Some(At::Whole),
            _ => None,
        }
    }
}

/// A texture of the engine's as a program has it: the format and the plane of its view.
#[derive(Clone)]
pub(crate) struct Shown {
    pub(crate) tex: Arc<Tex>,
    pub(crate) view: [u32; 2],
}

impl Shown {
    fn size(&self) -> [u32; 2] {
        [self.tex.title.width as u32, self.tex.title.height]
    }

    /// The words of a view of its first level, as the card takes them.
    fn words(&self, unordered: bool) -> Option<[u32; 10]> {
        let [format, plane] = self.view;
        let words = if unordered { [format, 4, 0, plane, 0, 0, 0, 0, 0, 0] } else { [format, 4, D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING, 0, 0, 1, plane, 0, 0, 0] };
        self.tex.view(Some(&words), unordered).map(|(words, _)| words)
    }

    fn holds(&self, what: &str, size: [u32; 2]) -> Result<(), String> {
        let ([w, h], t) = (self.size(), &self.tex.title);
        if t.samples == 1 && w >= size[0] && h >= size[1] { Ok(()) } else { Err(format!("{what} is {w}x{h}, for {}x{}", size[0], size[1])) }
    }
}

/// What the program that puts the reflections together has bound.
pub(crate) struct Resolve {
    pub(crate) depth: Shown,
    /// (Water has none, and stands still but for the camera.)
    pub(crate) motion: Option<Shown>,
    pub(crate) normals: Shown,
    pub(crate) mask: Option<Shown>,
    /// Of water: the light of its rays, their lengths and numbers.
    pub(crate) rays: Option<[Shown; 3]>,
    /// It writes one of them, as its constants say: the plain one, or the packed one (RGB9E5 in a number).
    pub(crate) outputs: [Option<Shown>; 2],
    /// The camera's words.
    pub(crate) view: Vec<u32>,
    /// Where the exposure, the camera's sizes and its own constants are.
    pub(crate) buffers: [(ID3D12Resource, u64); 3],
    /// What the surfaces reflect, and the number of each one's material in the alpha of their colours.
    pub(crate) surfaces: Option<[Arc<Tex>; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Surfaces,
    Water,
}

static WANTED: AtomicBool = AtomicBool::new(false);
static PARTS: [AtomicBool; 2] = [AtomicBool::new(true), AtomicBool::new(true)];
static HALF: AtomicBool = AtomicBool::new(false);
static READY: OnceLock<Result<(Passes, Passes), String>> = OnceLock::new();

/// The player wants it, or not.
pub(crate) fn wants(on: bool) {
    WANTED.store(on, Relaxed);
    if !on {
        [Kind::Surfaces, Kind::Water].into_iter().for_each(let_go);
        soft::let_all_go();
    }
}

/// It is to clean surfaces' reflections, or not.
pub(crate) fn wants_surfaces(on: bool) {
    wants_part(Kind::Surfaces, on);
}

/// The same of the water's.
pub(crate) fn wants_water(on: bool) {
    wants_part(Kind::Water, on);
}

fn wants_part(kind: Kind, on: bool) {
    PARTS[kind as usize].store(on, Relaxed);
    if !on {
        let_go(kind);
    }
}

/// It is to look at half as many pixels each way.
pub(crate) fn performance(on: bool) {
    HALF.store(on, Relaxed);
}

/// Whether anything of the engine's goes through here.
pub(crate) fn on() -> bool {
    WANTED.load(Relaxed) && matches!(READY.get(), Some(Ok(_))) && crate::engine::upscaler::now() == crate::engine::upscaler::Who::Fsr
}

/// Whether something is done behind this program now.
pub(crate) fn wanted_at(at: At) -> bool {
    at != At::Whole && on() && PARTS[usize::from(at == At::Water)].load(Relaxed)
}

/// Whether the card has it.
pub(crate) fn there() -> bool {
    matches!(READY.get(), Some(Ok(_)))
}

/// Finds it, once; the error says why there is none.
pub(crate) fn prepare() -> Result<(), String> {
    READY.get_or_init(|| begin(super::device().ok_or("there is no card yet")?)).as_ref().map(|_| ()).map_err(Clone::clone)
}

fn begin(device: &ID3D12Device) -> Result<(Passes, Passes), String> {
    ffx::prepare()?;
    let versions = ffx::versions(device, CREATE_DENOISER);
    if versions.is_empty() {
        return Err("amd_fidelityfx_denoiser_dx12.dll is not there, or does not run on this card (it needs a Radeon RX 9000 or later)".into());
    }
    let passes = (Passes::new(device, false)?, Passes::new(device, true)?);
    tracing::info!("FSR Ray Regeneration is there: {}", versions.join(", "));
    Ok(passes)
}

fn passes(water: bool) -> Result<&'static Passes, String> {
    let (surfaces, waters) = READY.get().and_then(|r| r.as_ref().ok()).ok_or("it was not begun")?;
    Ok(if water { waters } else { surfaces })
}

/// What a denoiser is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    /// The title's own sizes: of its picture, and of the rays.
    size: [u32; 2],
    traced: [u32; 2],
    compute: bool,
    /// Whether it runs at half the picture's size each way.
    half: bool,
    water: bool,
}

impl Shape {
    /// The size the denoiser itself runs at.
    fn inner(&self) -> [u32; 2] {
        if self.half { self.size.map(|s| s.div_ceil(2)) } else { self.size }
    }

    /// Whether a denoiser of this shape can stand in for `other` until its own is made.
    fn serves(&self, other: &Shape) -> bool {
        Shape { half: other.half, ..*self } == *other
    }
}

/// A size of the title's constants, which hold it as floats.
fn size_of_words(words: &[u32]) -> Option<[u32; 2]> {
    let one = |w: u32| {
        let f = f32::from_bits(w);
        (1.0..=16384.0).contains(&f).then_some(f as u32)
    };
    Some([one(*words.first()?)?, one(*words.get(1)?)?])
}

/// Where the camera is and looks.
#[derive(Clone, Copy, Debug)]
struct View {
    world_to_view: [[f32; 4]; 4],
    view_to_world: [[f32; 4]; 4],
    position: [f32; 3],
    scale: [f32; 2],
}

impl View {
    fn of_constants(words: &[u32]) -> Option<View> {
        if words.len() < 51 {
            return None;
        }
        let w = |i: usize| f32::from_bits(words[i]);
        let block = |at: usize| -> [[f32; 4]; 4] { std::array::from_fn(|r| std::array::from_fn(|c| w(at + r * 4 + c))) };
        let (rotation, inverse) = (block(0), block(32));
        let dot = |a: &[f32; 4], b: &[f32; 4]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let rotation_rows = (0..3).all(|i| {
            (0..3).all(|j| (dot(&rotation[i], &rotation[j]) - f32::from(u8::from(i == j))).abs() < 1e-3) && rotation[i][3] == 0.0
        });
        let no_translation = rotation[3] == [0.0, 0.0, 0.0, 1.0] && inverse[3] == [0.0, 0.0, 0.0, 1.0];
        let transposed = (0..3).all(|i| (0..3).all(|j| (rotation[i][j] - inverse[j][i]).abs() < 1e-4));
        let scale = [w(16), w(21)].map(|s| if s.is_finite() && s > 0.0 { s } else { 0.0 });
        if !(rotation_rows && no_translation && transposed) {
            return None;
        }
        // The resolve stores the origin relative to the eye.
        let position = [-w(48), -w(49), -w(50)];
        if !position.iter().all(|p| p.is_finite()) {
            return None;
        }
        let mut world_to_view = rotation;
        // Row-vector convention (`v_row * M`): row 3 holds `-pos * R` so `[pos, 1] * WTV == [0, 0, 0, 1]`.
        for j in 0..3 {
            world_to_view[3][j] = -(position[0] * rotation[0][j] + position[1] * rotation[1][j] + position[2] * rotation[2][j]);
        }
        world_to_view[3][3] = 1.0;
        Some(View { world_to_view, view_to_world: inverse, position, scale })
    }
}

/// The camera of a frame, as the denoiser takes it.
#[derive(Clone, Copy, Debug)]
struct Camera {
    view: View,
    /// Without the jitter.
    projection: [[f32; 4]; 4],
    /// Of the projection, in normalized device coordinates.
    jitter: [f32; 2],
}

impl Camera {
    fn of(words: &[u32]) -> Option<Camera> {
        let view = View::of_constants(words)?;
        let mut m: [[f32; 4]; 4] = std::array::from_fn(|r| std::array::from_fn(|c| f32::from_bits(words[16 + r * 4 + c])));
        let perspective = m[2][3].abs() == 1.0 && m[3][3] == 0.0 && m[3][2] != 0.0;
        if !perspective || view.scale.contains(&0.0) || !m.iter().flatten().all(|v| v.is_finite()) {
            return None;
        }
        let jitter = [m[2][0] * m[2][3], m[2][1] * m[2][3]];
        (m[2][0], m[2][1]) = (0.0, 0.0);
        Some(Camera { view, projection: m, jitter })
    }

    /// Where the camera was before, seen from here.
    fn delta(&self, before: &Camera) -> [f32; 3] {
        std::array::from_fn(|i| before.view.position[i] - self.view.position[i])
    }

    fn cut(&self, before: &Camera) -> bool {
        let d = self.delta(before);
        let (a, b) = (self.view.view_to_world[2], before.view.view_to_world[2]);
        let same_way = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        d.iter().map(|v| v * v).sum::<f32>() > CUT * CUT || same_way < 0.5
    }

    fn words(&self, before: &Camera, shape: &Shape, seed: u32, flags: u32) -> [u32; WORDS] {
        let (size, traced, inner) = (shape.size, shape.traced, shape.inner());
        let axis = |v: &View, i: usize| [v.view_to_world[i][0], v.view_to_world[i][1], v.view_to_world[i][2]];
        let (v, m) = (&self.view, &self.projection);
        let delta = self.delta(before);
        // From here to there: a point seen from here plus this is seen from there.
        let moved = delta.map(|d| -d);
        let rows = [
            (axis(v, 0), v.scale[0]),
            (axis(v, 1), v.scale[1]),
            (axis(v, 2), m[2][2]),
            (axis(&before.view, 2), m[3][2]),
            (moved, m[2][3]),
        ];
        let mut words = [0; WORDS];
        words[..4].copy_from_slice(&[size[0], size[1], traced[0], traced[1]]);
        for (i, (xyz, w)) in rows.into_iter().enumerate() {
            words[4 + i * 4..8 + i * 4].copy_from_slice(&[xyz[0], xyz[1], xyz[2], w].map(f32::to_bits));
        }
        words[24..28].copy_from_slice(&[self.jitter[0].to_bits(), self.jitter[1].to_bits(), seed, flags]);
        words[28..30].copy_from_slice(&inner);
        for (i, at) in [(0, 32), (1, 36)] {
            let [x, y, z] = axis(&before.view, i);
            words[at..at + 4].copy_from_slice(&[x, y, z, before.view.scale[i]].map(f32::to_bits));
        }
        words
    }
}

struct Passes {
    signature: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    prepare: ID3D12PipelineState,
    before: ID3D12PipelineState,
    apply: ID3D12PipelineState,
    /// Views, and the engine's constants, in turns.
    heap: ID3D12DescriptorHeap,
    step: usize,
    constants: ID3D12Resource,
    turn: AtomicU32,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Passes {}
// SAFETY: as above.
unsafe impl Sync for Passes {}

macro_rules! code {
    ($entry:literal) => {
        [
            include_bytes!(concat!("../../shaders/regeneration_", $entry, ".dxil")).as_slice(),
            include_bytes!(concat!("../../shaders/regeneration_", $entry, "_water.dxil")).as_slice(),
        ]
    };
}

const WHAT: &str = "FSR Ray Regeneration";

impl Passes {
    fn new(device: &ID3D12Device, water: bool) -> Result<Passes, String> {
        let of = |code: [&'static [u8]; 2]| code[usize::from(water)];
        Self::with(device, [of(code!("keep")), of(code!("prepare")), of(code!("before")), of(code!("apply"))])
    }

    fn with(device: &ID3D12Device, [keep, prepare, before, apply]: [&[u8]; 4]) -> Result<Passes, String> {
        let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE1 {
            RangeType: kind,
            NumDescriptors: count,
            Flags: D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE | D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE,
            OffsetInDescriptorsFromTableStart: at,
            ..Default::default()
        };
        let reads = READS as u32;
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, reads, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, VIEWS as u32 - reads, reads)];
        let buffer = |kind, register| D3D12_ROOT_PARAMETER1 {
            ParameterType: kind,
            Anonymous: D3D12_ROOT_PARAMETER1_0 { Descriptor: D3D12_ROOT_DESCRIPTOR1 { ShaderRegister: register, Flags: D3D12_ROOT_DESCRIPTOR_FLAG_DATA_VOLATILE, ..Default::default() } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let parameters = [
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: WORDS as u32, ..Default::default() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 { NumDescriptorRanges: 2, pDescriptorRanges: ranges.as_ptr() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            buffer(D3D12_ROOT_PARAMETER_TYPE_CBV, 1),
            buffer(D3D12_ROOT_PARAMETER_TYPE_CBV, 2),
            buffer(D3D12_ROOT_PARAMETER_TYPE_CBV, 3),
            buffer(D3D12_ROOT_PARAMETER_TYPE_UAV, 15),
        ];
        let signature = rr::guides::signature(device, &parameters, WHAT)?;
        let made = |code: &[u8]| state(device, &signature, code, WHAT);
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: (TURNS * TABLES * VIEWS) as u32,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        };
        // SAFETY: plain questions and a plain creation.
        let (heap, step) = unsafe {
            (
                device.CreateDescriptorHeap(&desc).map_err(|e| format!("no room for its views: {e}"))?,
                device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize,
            )
        };
        Ok(Passes {
            keep: made(keep)?,
            prepare: made(prepare)?,
            before: made(before)?,
            apply: made(apply)?,
            constants: own_buffer(device, TURNS as u64 * BUFFERS_EACH)?,
            turn: AtomicU32::new(0),
            signature,
            heap,
            step,
        })
    }

    fn turn(&self) -> usize {
        self.turn.fetch_add(1, Relaxed) as usize % TURNS
    }

    /// Table `n` of a turn, with nothing in any of its places.
    fn table<'a>(&'a self, device: &'a ID3D12Device, turn: usize, n: usize) -> Table<'a> {
        let table = Table { device, passes: self, first: (turn * TABLES + n) * VIEWS };
        let reads = [DEPTH, DXGI_FORMAT_R16G16_FLOAT, SURFACE, DXGI_FORMAT_R8G8_UINT, RAW, DEPTH, SURFACE, SURFACE];
        reads.into_iter().enumerate().for_each(|(i, format)| table.read(i, None, format));
        let writes = [RAW, DEPTH, RAW, SURFACE, RAW, DXGI_FORMAT_R32_UINT];
        writes.into_iter().enumerate().for_each(|(i, format)| table.write(i, None, format));
        table
    }
}

struct Table<'a> {
    device: &'a ID3D12Device,
    passes: &'a Passes,
    first: usize,
}

impl Table<'_> {
    fn at(&self, n: usize) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: a heap that lives.
        let start = unsafe { self.passes.heap.GetCPUDescriptorHandleForHeapStart() };
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + (self.first + n) * self.passes.step }
    }

    fn on_card(&self) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        // SAFETY: a heap that lives.
        let start = unsafe { self.passes.heap.GetGPUDescriptorHandleForHeapStart() };
        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: start.ptr + (self.first * self.passes.step) as u64 }
    }

    fn read(&self, n: usize, of: Option<&ID3D12Resource>, format: DXGI_FORMAT) {
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        };
        // SAFETY: a texture of ours in its own format, or none; a place of this turn.
        unsafe { self.device.CreateShaderResourceView(of, Some(&desc), self.at(n)) };
    }

    fn write(&self, n: usize, of: Option<&ID3D12Resource>, format: DXGI_FORMAT) {
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() };
        // SAFETY: as in [`Self::read`].
        unsafe { self.device.CreateUnorderedAccessView(of, None, Some(&desc), self.at(READS + n)) };
    }

    /// One of the engine's.
    fn reads(&self, n: usize, what: &str, of: &Shown) -> Result<(), String> {
        let words = of.words(false).ok_or_else(|| format!("{what} of format {} cannot be read as {:?}", of.tex.format, of.view))?;
        // SAFETY: a texture and a description it was asked about; a place of this turn.
        unsafe { self.device.CreateShaderResourceView(&of.tex.resource, Some(&as_desc::<D3D12_SHADER_RESOURCE_VIEW_DESC, 10>(&words)), self.at(n)) };
        Ok(())
    }

    fn writes(&self, n: usize, what: &str, of: &Shown) -> Result<(), String> {
        let words = of.words(true).ok_or_else(|| format!("{what} of format {} cannot be written as {:?}", of.tex.format, of.view))?;
        let resource = of.tex.viewed(true, of.view[1]);
        // SAFETY: as above.
        unsafe { self.device.CreateUnorderedAccessView(resource, None, Some(&as_desc::<D3D12_UNORDERED_ACCESS_VIEW_DESC, 10>(&words)), self.at(READS + n)) };
        Ok(())
    }
}

/// The runtime's context, destroyed once the last list that names it has run.
struct Context(Mutex<usize>);

impl Drop for Context {
    fn drop(&mut self) {
        let mut handle = *self.0.get_mut().unwrap_or_else(|e| e.into_inner()) as ffx::Context;
        if let Some(api) = ffx::api() {
            // SAFETY: a context of the runtime's, named by nothing any more.
            unsafe { (api.destroy)(&mut handle, std::ptr::null()) };
        }
    }
}

/// Everything made for reflections of one size. The textures of ours rest readable by compute
/// shaders alone: a compute list may name no other state.
struct Denoiser {
    shape: Shape,
    context: Context,
    passes: &'static Passes,
    raw: ID3D12Resource,
    motion: ID3D12Resource,
    /// This frame's and the last one's, by turns ([`Denoiser::depth`]).
    depths: [ID3D12Resource; 2],
    normals: ID3D12Resource,
    albedo: ID3D12Resource,
    signal: ID3D12Resource,
    output: ID3D12Resource,
    /// The title's own result ([`Bound::hold`]).
    own: ID3D12Resource,
    counts: Counts,
}
// SAFETY: D3D12 objects are free-threaded; the context is used under its lock.
unsafe impl Send for Denoiser {}
unsafe impl Sync for Denoiser {}

impl Denoiser {
    /// What `prepare` makes the depth of `frame` in.
    fn depth(&self, frame: u32) -> &ID3D12Resource {
        &self.depths[frame as usize & 1]
    }
}

const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

/// What `apply` did, counted on the card now and then and read here some frames later: pixels
/// written, passes counted, and the title's own sizes in the last of them; and when the passes of
/// that frame began and ended.
struct Counts {
    times: ID3D12QueryHeap,
    card: ID3D12Resource,
    read: ID3D12Resource,
    /// The totals at the last reading.
    last: Mutex<[u32; 2]>,
}

const COUNTS: u64 = 32;
/// The two times, after the counts in the buffer that is read.
const TIMES: u64 = 16;

/// A reading of [`Counts`].
struct Counted {
    /// Pixels written a pass since the last reading.
    pixels: u32,
    /// The title's size and traced size.
    sizes: Option<[[u32; 2]; 2]>,
    /// From the first pass to the end of the last, in ticks of the queue's clock.
    ticks: Option<u64>,
}

/// One pass in so many is counted.
const COUNT_EACH: u32 = 32;

impl Counts {
    fn new(device: &ID3D12Device) -> Result<Counts, String> {
        let mut times: Option<ID3D12QueryHeap> = None;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
        // SAFETY: a plain query heap.
        unsafe { device.CreateQueryHeap(&desc, &mut times) }.map_err(|e| format!("no queries for its time: {e}"))?;
        let make = |heap, flags, state, width| -> Result<ID3D12Resource, String> {
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: a plain buffer.
            unsafe {
                device.CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: width,
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        Flags: flags,
                        ..Default::default()
                    },
                    state,
                    None,
                    &mut made,
                )
            }
            .map_err(|e| format!("no buffer to count in: {e}"))?;
            made.ok_or_else(|| "no buffer to count in".to_owned())
        };
        Ok(Counts {
            times: times.ok_or("no queries for its time")?,
            // A buffer starts in the common state whatever is asked, and is promoted by its first use.
            card: make(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON, COUNTS)?,
            read: make(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST, COUNTS + TIMES)?,
            last: Mutex::new([0; 2]),
        })
    }

    /// The time on the card once what was recorded before is done: 0 the beginning, 1 the end.
    fn time(&self, list: &ID3D12GraphicsCommandList7, which: u32) {
        // SAFETY: an open list; a live heap of two queries, held with the denoiser.
        unsafe { list.EndQuery(&self.times, D3D12_QUERY_TYPE_TIMESTAMP, which) };
    }

    fn copy(&self, list: &ID3D12GraphicsCommandList7) {
        // SAFETY: an open list; live buffers, held with the denoiser. The pass before left the
        // card's as unordered access. The times go first: the counts say they are there.
        unsafe {
            list.ResolveQueryData(&self.times, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.read, COUNTS);
            list.ResourceBarrier(&[transition(&self.card, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.CopyBufferRegion(&self.read, 0, &self.card, 0, COUNTS);
            list.ResourceBarrier(&[transition(&self.card, D3D12_RESOURCE_STATE_COPY_SOURCE, WRITE)]);
        }
    }

    /// None while no other pass has been counted.
    fn take(&self) -> Option<Counted> {
        let mut at = std::ptr::null_mut();
        // SAFETY: a readback buffer; the card may write it meanwhile, each word whole.
        let words: [u32; 12] = unsafe {
            self.read.Map(0, None, Some(&mut at)).ok()?;
            let words = std::array::from_fn(|i| at.cast::<u32>().add(i).read_volatile());
            self.read.Unmap(0, Some(&D3D12_RANGE::default()));
            words
        };
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let passes = words[1].wrapping_sub(last[1]);
        if passes == 0 {
            return None;
        }
        let pixels = words[0].wrapping_sub(last[0]) / passes;
        *last = [words[0], words[1]];
        let time = |at: usize| u64::from(words[at]) | u64::from(words[at + 1]) << 32;
        Some(Counted {
            pixels,
            sizes: size_of_words(&words[4..]).zip(size_of_words(&words[6..])).map(|(a, b)| [a, b]),
            ticks: time(10).checked_sub(time(8)).filter(|&t| t > 0),
        })
    }
}

fn transition(of: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: only lent for the call the barrier is made for.
                pResource: unsafe { std::mem::transmute_copy(of) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    }
}

/// All that was written before is seen by all that comes.
fn settle(list: &ID3D12GraphicsCommandList7) {
    let all = D3D12_GLOBAL_BARRIER { SyncBefore: D3D12_BARRIER_SYNC_ALL, SyncAfter: D3D12_BARRIER_SYNC_ALL, AccessBefore: D3D12_BARRIER_ACCESS_COMMON, AccessAfter: D3D12_BARRIER_ACCESS_COMMON };
    // SAFETY: an open list; the barrier lives for the call.
    unsafe { list.Barrier(&[D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all } }]) };
}

/// A texture of ours. AMD's library knows the older kind of barriers alone, so these are in one of its states, and rest readable.
fn texture(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: size[0].into(),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a plain creation.
    unsafe { device.CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &desc, READ, None, &mut made) }
        .map_err(|e| format!("no {}x{} texture of format {}: {e}", size[0], size[1], format.0))?;
    made.ok_or_else(|| "no texture".into())
}

fn create(device: &ID3D12Device, shape: Shape) -> Result<Denoiser, String> {
    let (Shape { size, traced, compute, water, .. }, inner) = (shape, shape.inner());
    let api = ffx::api().ok_or("AMD's runtime is not there")?;
    let mut backend = ffx::backend(device);
    let mut desc = CreateDenoiser {
        header: Header::new(CREATE_DENOISER),
        version: VERSION,
        max_render: inner,
        signals: SIGNAL_INDIRECT_SPECULAR,
        checkerboard: 0,
        flags: 0,
    };
    desc.header.next = &mut backend.header;
    let mut handle: ffx::Context = std::ptr::null_mut();
    // SAFETY: descriptions of the interface's layout that are there for the call.
    let code = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
    if code != ffx::OK || handle.is_null() {
        return Err(format!("AMD's runtime refused a denoiser for {inner:?} ({code})"));
    }
    let provider = ffx::provider(&mut handle).unwrap_or_else(|| "?".into());
    for (key, value) in TUNING {
        let set = KeyValue { header: Header::new(CONFIGURE_KEY), key, count: 1, data: &value };
        // SAFETY: the context just made; a description and its value that are there for the call.
        let code = unsafe { (api.configure)(&mut handle, &set.header) };
        if code != ffx::OK {
            tracing::warn!("{WHAT}: setting {key} was not taken ({code})");
        }
    }
    let context = Context(Mutex::new(handle as usize));
    let make = |size, format| texture(device, size, format);
    let made = Denoiser {
        shape,
        context,
        passes: passes(water)?,
        raw: make(traced, RAW)?,
        motion: make(inner, RAW)?,
        depths: [make(inner, DEPTH)?, make(inner, DEPTH)?],
        normals: make(inner, RAW)?,
        albedo: make(inner, SURFACE)?,
        signal: make(inner, RAW)?,
        output: make(inner, RAW)?,
        own: make(size, RAW)?,
        counts: Counts::new(device)?,
    };
    tracing::info!(%provider, ?size, ?traced, ?inner, compute, water, "{WHAT}: ready");
    Ok(made)
}

struct State {
    denoiser: Option<Arc<Denoiser>>,
    /// Counts the asks for one that is made on a thread of its own; the answer to an older is dropped.
    making: Option<u64>,
    asks: u64,
    failed: Option<String>,
    /// Another shape asked for, and how often in a row.
    other: Option<(Shape, u32)>,
    /// The size of the rays the last filter read, by its textures.
    seen: Option<[u32; 2]>,
    /// The frame whose rays [`Denoiser::raw`] has, until they are taken.
    kept: Option<Now>,
    /// The camera of the last frame denoised, and that frame.
    before: Option<(Camera, Now)>,
    frame: u32,
    refused: u32,
    /// Pixels a pass has written, as last counted on the card.
    pixels: Option<u32>,
    /// With hardly any water in view: how many frames so. Then only one in [`PROBE_EACH`] is counted, and the game's own result stays.
    idle: Option<u32>,
    /// The engine's own sizes where they are not its textures': these ([size, traced]), then those.
    sizes: Option<[[[u32; 2]; 2]; 2]>,
    /// What it takes of the card, in milliseconds, smoothed; and of how many readings.
    cost: (f32, u32),
}

impl State {
    const fn new() -> State {
        State {
            denoiser: None,
            making: None,
            asks: 0,
            failed: None,
            other: None,
            seen: None,
            kept: None,
            before: None,
            frame: 0,
            refused: 0,
            pixels: None,
            idle: None,
            sizes: None,
            cost: (0.0, 0),
        }
    }

    /// Whether one of this shape is to be made now.
    fn wants(&mut self, shape: Shape) -> bool {
        if self.making.is_some() || self.failed.is_some() {
            return false;
        }
        if self.denoiser.is_none() {
            return true;
        }
        let count = match self.other {
            Some((other, n)) if other == shape => n + 1,
            _ => 1,
        };
        self.other = Some((shape, count));
        count >= SETTLED
    }
}

/// With hardly any water in view, how often it is looked for.
const PROBE_EACH: u32 = 16;

/// Whether so few pixels of water are left to the title's own denoiser: a pass over the whole
/// picture costs the same for a few of them far away. More must come back than went.
fn rests(resting: bool, pixels: u32, size: [u32; 2]) -> bool {
    let few = size[0] * size[1] / 2000;
    pixels < if resting { few * 2 } else { few }
}

static STATES: [Mutex<State>; 2] = [Mutex::new(State::new()), Mutex::new(State::new())];
static USED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static LEFT: AtomicU64 = AtomicU64::new(0);
/// Those that are over, and since when: they go when the card is through with them.
static OVER: Mutex<Vec<(Instant, Arc<Denoiser>)>> = Mutex::new(Vec::new());

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn over(d: Option<Arc<Denoiser>>) {
    lock(&OVER).extend(d.map(|d| (Instant::now(), d)));
}

/// As at the start, but that what is being made now is no longer asked for.
fn let_go(kind: Kind) {
    let mut state = lock(&STATES[kind as usize]);
    let asks = state.asks;
    let old = std::mem::replace(&mut *state, State { asks, ..State::new() });
    drop(state);
    over(old.denoiser);
}

/// A frame is over. `through`: whether the card is through with every list begun before a moment.
pub(crate) fn frame(through: impl Fn(Instant) -> bool) {
    let gone = those_gone(&mut lock(&OVER), &through);
    drop(gone);
    soft::frame(&through);
}

/// Those nobody else has and the card is through with.
fn those_gone<T>(all: &mut Vec<(Instant, Arc<T>)>, through: &impl Fn(Instant) -> bool) -> Vec<(Instant, Arc<T>)> {
    let mut gone = Vec::new();
    for n in (0..all.len()).rev() {
        if Arc::strong_count(&all[n].1) > 1 {
            all[n].0 = Instant::now();
        } else if through(all[n].0) {
            gone.push(all.swap_remove(n));
        }
    }
    gone
}

/// How many frames had their reflections, their water, their shadows and their light cleaned, and what each costs the card (ms).
pub(crate) fn so_far() -> [(u64, Option<f32>); 4] {
    let of = |kind: Kind| (USED[kind as usize].load(Relaxed), Some(lock(&STATES[kind as usize]).cost.0).filter(|&ms| ms > 0.0));
    let [shadows, light] = soft::so_far();
    [of(Kind::Surfaces), of(Kind::Water), shadows, light]
}

/// For the log.
pub(crate) fn line() -> Option<String> {
    let [surfaces, water] = [&USED[0], &USED[1]].map(|n| n.load(Relaxed));
    let left = LEFT.load(Relaxed);
    let soft = soft::line();
    if surfaces + water + left == 0 && soft.is_none() {
        return None;
    }
    let of = |kind: Kind| {
        let s = lock(&STATES[kind as usize]);
        let how = if s.denoiser.as_ref().is_some_and(|d| d.shape.half) { "performance" } else { "quality" };
        format!("{how}, {:.2} ms, {} pixels", s.cost.0, s.pixels.unwrap_or(0))
    };
    Some(format!("{WHAT}: reflections {surfaces} frames ({}), water {water} ({}), {}, {left} left to the game", of(Kind::Surfaces), of(Kind::Water), soft.unwrap_or_else(|| "no shadows or light".into())))
}

static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn said() -> Vec<String> {
    lock(&SAID).clone()
}

/// A frame is left to the game's own. Each reason is said once.
pub(crate) fn left(why: &str) {
    LEFT.fetch_add(1, Relaxed);
    let mut said = lock(&SAID);
    if said.len() < 32 && !said.iter().any(|s| s == why) {
        tracing::info!("{WHAT}: a frame is left to the game's own: {why} (said once)");
        said.push(why.to_owned());
    }
}

fn make_beside(state: &mut State, kind: Kind, shape: Shape) {
    state.asks += 1;
    let ask = state.asks;
    state.making = Some(ask);
    state.other = None;
    let run = move || {
        let device = super::device().ok_or_else(|| "there is no card".to_owned());
        let made = std::panic::catch_unwind(|| device.and_then(|d| create(d, shape))).unwrap_or_else(|_| Err("it panicked".into()));
        let mut state = lock(&STATES[kind as usize]);
        if state.making != Some(ask) {
            return;
        }
        state.making = None;
        (state.kept, state.before, state.cost) = (None, None, (0.0, 0));
        let old = match made {
            Ok(made) => state.denoiser.replace(Arc::new(made)),
            Err(why) => {
                tracing::warn!("{WHAT}: not used, the game's own stays: {why}");
                state.failed = Some(why);
                state.denoiser.take()
            }
        };
        drop(state);
        over(old);
    };
    if let Err(e) = std::thread::Builder::new().name("hustler-regeneration".into()).spawn(run) {
        state.making = None;
        state.failed = Some(format!("no thread to make it on: {e}"));
    }
}

/// Something to record into a list of its own, with the engine's textures it needs at home.
pub(crate) struct Work {
    pub(crate) textures: Vec<Arc<Tex>>,
    kind: Kind,
    now: Now,
    run: Box<dyn FnOnce(&ID3D12GraphicsCommandList7) -> Result<(), String>>,
    camera: Option<Camera>,
}

impl Work {
    /// Into a list that is open, for the queue the work was planned for.
    pub(crate) fn record(self, list: &ID3D12GraphicsCommandList7) {
        let Work { kind, now, run, camera, .. } = self;
        let done = run(list);
        let Some(camera) = camera else {
            // (Rays were kept, and nothing else.)
            match done {
                Ok(()) => lock(&STATES[kind as usize]).kept = Some(now),
                Err(why) => left(&why),
            }
            return;
        };
        let mut state = lock(&STATES[kind as usize]);
        match done {
            Ok(()) => {
                state.refused = 0;
                state.before = Some((camera, now));
                USED[kind as usize].fetch_add(1, Relaxed);
            }
            Err(why) => {
                state.before = None;
                state.refused += 1;
                let gone = if state.refused >= GIVE_UP_AFTER {
                    state.failed = Some(why.clone());
                    state.denoiser.take()
                } else {
                    None
                };
                drop(state);
                over(gone);
                left(&why);
            }
        }
    }
}

/// Runs one of our passes over `area`, with those of ours it `writes` writable for it.
#[expect(clippy::too_many_arguments, reason = "all that belongs to one pass")]
fn run(list: &ID3D12GraphicsCommandList7, (passes, counts): (&Passes, &Counts), pass: &ID3D12PipelineState, table: &Table, words: &[u32; WORDS], area: [u32; 2], turn: usize, writes: &[&ID3D12Resource]) {
    let barriers = |from, to| writes.iter().map(|t| transition(t, from, to)).collect::<Vec<_>>();
    // SAFETY: an open list; objects that live as long as the program, or until the card is through with the denoiser's lists.
    unsafe {
        if !writes.is_empty() {
            list.ResourceBarrier(&barriers(READ, WRITE));
        }
        list.SetDescriptorHeaps(&[Some(passes.heap.clone())]);
        list.SetComputeRootSignature(&passes.signature);
        list.SetPipelineState(pass);
        list.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, table.on_card());
        let constants = passes.constants.GetGPUVirtualAddress() + turn as u64 * BUFFERS_EACH;
        for (i, (at, _)) in (2..).zip(BUFFERS) {
            list.SetComputeRootConstantBufferView(i, constants + at);
        }
        list.SetComputeRootUnorderedAccessView(5, counts.card.GetGPUVirtualAddress());
        list.Dispatch(area[0].div_ceil(GROUP), area[1].div_ceil(GROUP), 1);
        if !writes.is_empty() {
            list.ResourceBarrier(&barriers(WRITE, READ));
        }
    }
}

/// Behind the engine's filter: the noisy light it read, and how far its rays went. `None`: nothing is to be done.
pub(crate) fn keep(device: &ID3D12Device, now: Now, light: Shown, hit: Shown) -> Option<Work> {
    let mut state = lock(&STATES[Kind::Surfaces as usize]);
    let mut size = light.size();
    state.seen = Some(size);
    if let Some([[_, own], [_, textures]]) = state.sizes
        && textures == size
    {
        size = own;
    }
    let d = state.denoiser.clone().filter(|d| d.shape.traced == size)?;
    drop(state);
    let device = device.clone();
    let textures = vec![light.tex.clone(), hit.tex.clone()];
    let run = Box::new(move |list: &ID3D12GraphicsCommandList7| {
        let turn = d.passes.turn();
        record_keep(&device, list, &d, [&light, &hit], None, size, turn)
    });
    Some(Work { textures, kind: Kind::Surfaces, now, run, camera: None })
}

fn record_keep(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, d: &Denoiser, [light, hit]: [&Shown; 2], numbers: Option<&Shown>, size: [u32; 2], turn: usize) -> Result<(), String> {
    light.holds("the traced light", size)?;
    hit.holds("the rays' length", size)?;
    let table = d.passes.table(device, turn, 3);
    if let Some(numbers) = numbers {
        table.reads(3, "the rays' numbers", numbers)?;
    }
    table.reads(4, "the traced light", light)?;
    table.reads(5, "the rays' length", hit)?;
    table.write(0, Some(&d.raw), RAW);
    let mut words = [0; WORDS];
    words[..2].copy_from_slice(&size);
    run(list, (d.passes, &d.counts), &d.passes.keep, &table, &words, size, turn, &[&d.raw]);
    Ok(())
}

/// Whether a view of `format` gives a shader integers.
fn integers(format: u32) -> bool {
    // RGBA32, RGBA16, RGB10A2, RGBA8, RG16, R32, RG8, R16 and R8 UINT.
    // And the stencil of both depth formats that have one, in green.
    matches!(format, 3 | 12 | 22 | 25 | 30 | 36 | 42 | 47 | 50 | 57 | 62)
}

/// Behind the program that puts the reflections together. `compute`: for the compute queue. `None`: nothing is to be done.
pub(crate) fn denoise(device: &ID3D12Device, now: Now, compute: bool, r: Resolve) -> Result<Option<Work>, String> {
    let water = r.rays.is_some();
    let kind = if water { Kind::Water } else { Kind::Surfaces };
    let mut state = lock(&STATES[kind as usize]);
    let output = r.outputs.iter().flatten().next().ok_or("it has no output")?;
    // (Water's rays are taken with the rest; of surfaces the last filter's in front of it are its own.)
    let (kept, traced) = match &r.rays {
        Some([light, ..]) => (Some(now), light.size()),
        None => (state.kept.take(), state.seen.ok_or("the game has filtered no traced reflections")?),
    };
    let textures = [output.size(), traced];
    let [size, traced] = match state.sizes {
        Some([own, of]) if of == textures => own,
        _ => {
            state.sizes = None;
            textures
        }
    };
    let shape = Shape { size, traced, compute, half: HALF.load(Relaxed), water };
    let there = state.denoiser.clone();
    if there.as_ref().is_some_and(|d| d.shape == shape) {
        state.other = None;
    } else if state.wants(shape) {
        make_beside(&mut state, kind, shape);
    }
    // One of the other quality does until the one asked for is made.
    let Some(d) = there.filter(|d| d.shape.serves(&shape)) else { return Ok(None) };
    if let Some(counted) = d.counts.take() {
        noted(&mut state, &d, counted, textures);
    }
    if let Some(idle) = state.idle.as_mut() {
        *idle += 1;
        if *idle % PROBE_EACH != 0 {
            return Ok(None);
        }
    }
    let dry = state.idle.is_some();
    if kept.is_none_or(|then| then.generation != now.generation || now.frame.saturating_sub(then.frame) > 1) {
        return Err("no traced reflections were kept in front of it".into());
    }
    let camera = Camera::of(&r.view).ok_or("its camera is not one that is known")?;
    let before = state.before.filter(|(_, then)| then.generation == now.generation && now.frame.saturating_sub(then.frame) <= GAP).map(|(c, _)| c);
    let reset = before.is_none_or(|b| camera.cut(&b));
    let before = before.filter(|_| !reset).unwrap_or(camera);
    state.frame = state.frame.wrapping_add(1);
    let frame = state.frame;
    drop(state);
    for (t, name) in [(r.mask.as_ref(), "mask"), (r.rays.as_ref().map(|[_, _, numbers]| numbers), "rays' numbers")] {
        if let Some(format) = t.and_then(|t| t.words(false)).map(|w| w[0]).filter(|&f| !integers(f)) {
            return Err(format!("its {name} is of format {format}"));
        }
    }
    r.depth.holds("the depth", size)?;
    r.normals.holds("the normals", size)?;
    static SAID: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    if !SAID[usize::from(water)].swap(true, Relaxed) {
        tracing::info!(?size, ?traced, water, compute, materials = r.surfaces.is_some(), "{WHAT}: cleans the game's traced reflections");
    }
    let all = [Some(&r.depth), r.motion.as_ref(), Some(&r.normals), r.mask.as_ref(), r.outputs[0].as_ref(), r.outputs[1].as_ref()];
    let rays = r.rays.iter().flatten();
    let its = all.into_iter().flatten().chain(rays).map(|s| s.tex.clone()).chain(r.surfaces.iter().flatten().cloned());
    let mut textures: Vec<Arc<Tex>> = Vec::new();
    its.for_each(|t| {
        if !textures.iter().any(|o| o.id == t.id) {
            textures.push(t);
        }
    });
    let device = device.clone();
    let run = Box::new(move |list: &ID3D12GraphicsCommandList7| record(&device, list, &d, &r, (&camera, &before), frame, reset, dry));
    Ok(Some(Work { textures, kind, now, run, camera: Some(camera) }))
}

/// What the card counted some frames ago.
fn noted(state: &mut State, d: &Denoiser, Counted { pixels, sizes: own, ticks }: Counted, textures: [[u32; 2]; 2]) {
    let water = d.shape.water;
    // SAFETY: a plain question.
    let hertz = super::card::get().and_then(|c| unsafe { c.graphics.GetTimestampFrequency() }.ok()).filter(|&h| h > 0);
    if let Some((ticks, hertz)) = ticks.zip(hertz) {
        let ms = (ticks as f64 * 1000.0 / hertz as f64) as f32;
        if ms < 100.0 {
            let (cost, n) = state.cost;
            state.cost = (if n == 0 { ms } else { cost + (ms - cost) * 0.25 }, n + 1);
            if n + 1 == 6 {
                tracing::info!(card_ms = state.cost.0, inner = ?d.shape.inner(), water, "{WHAT}: its time on the card");
            }
        }
    }
    if state.pixels.is_none_or(|before| (before == 0) != (pixels == 0)) {
        tracing::info!(pixels, water, engines_sizes = ?own, size = ?d.shape.size, traced = ?d.shape.traced, "{WHAT}: pixels of the game's reflections that are its own");
    }
    state.pixels = Some(pixels);
    state.idle = (water && rests(state.idle.is_some(), pixels, d.shape.size)).then_some(state.idle.unwrap_or(0));
    if let Some(own) = own.filter(|&own| own != [d.shape.size, d.shape.traced]) {
        let within = |a: [u32; 2], b: [u32; 2]| a[0] <= b[0] && a[1] <= b[1];
        if within(own[0], textures[0]) && within(own[1], textures[1]) {
            // The next frames' denoiser is of the engine's own sizes.
            state.sizes = (own != textures).then_some([own, textures]);
        }
    }
}

/// The denoiser itself, over what `prepare` made.
fn dispatch(list: &ID3D12GraphicsCommandList7, d: &Denoiser, size: [u32; 2], (camera, before): (&Camera, &Camera), frame: u32, reset: bool) -> Result<(), String> {
    let api = ffx::api().ok_or("AMD's runtime is not there")?;
    let read = |t| ffx::resource(t, ffx::STATE_COMPUTE_READ);
    let mut signal = IndirectSpecular { header: Header::new(DISPATCH_INDIRECT_SPECULAR), input: read(&d.signal), output: read(&d.output), checkerboard_origin: 0 };
    let half = [size[0] as f32 * 0.5, size[1] as f32 * -0.5];
    let mut desc = DispatchDenoiser {
        header: Header::new(DISPATCH_DENOISER),
        command_list: list.as_raw(),
        linear_depth: read(d.depth(frame)),
        motion: read(&d.motion),
        normals: read(&d.normals),
        specular_albedo: read(&d.albedo),
        diffuse_albedo: ffx::Resource::NONE,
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

/// The passes over what is bound: what the denoiser reads, the denoiser, and its result to the engine's output. With `dry` that is only counted.
#[expect(clippy::too_many_arguments, reason = "all that belongs to one frame")]
fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, d: &Denoiser, r: &Resolve, (camera, before): (&Camera, &Camera), frame: u32, reset: bool, dry: bool) -> Result<(), String> {
    let (passes, turn) = (d.passes, d.passes.turn());
    let (size, inner) = (d.shape.size, d.shape.inner());
    // The views first: with one that cannot be had nothing is recorded.
    let [first, second, third] = [0, 1, 2].map(|n| passes.table(device, turn, n));
    first.reads(0, "the depth", &r.depth)?;
    first.reads(2, "the normals", &r.normals)?;
    if let Some(motion) = &r.motion {
        first.reads(1, "the motion", motion)?;
    }
    if let Some(mask) = &r.mask {
        first.reads(3, "the mask", mask)?;
        second.reads(3, "the mask", mask)?;
        third.reads(3, "the mask", mask)?;
    }
    let (mut f0, mut kinds) = (0, 0);
    if let Some([reflected, colours]) = &r.surfaces {
        let of = |t: &Arc<Tex>| Shown { tex: t.clone(), view: [SURFACE.0 as u32, 0] };
        if of(reflected).holds("", size).is_ok() && first.reads(6, "", &of(reflected)).is_ok() {
            f0 = 16;
            // (Alpha is the same in either format.)
            kinds = if first.reads(7, "", &of(colours)).is_ok() { 32 } else { 0 };
        }
    }
    first.read(4, Some(&d.raw), RAW);
    first.read(5, Some(d.depth(frame ^ 1)), DEPTH);
    let depth = d.depth(frame);
    let made = [&d.motion, depth, &d.normals, &d.albedo, &d.signal];
    made.iter().zip([RAW, DEPTH, RAW, SURFACE, RAW]).enumerate().for_each(|(i, (t, format))| first.write(i, Some(t), format));

    second.read(4, Some(&d.output), RAW);
    second.read(1, Some(&d.albedo), SURFACE);
    second.reads(0, "the depth", &r.depth)?;
    second.reads(2, "the normals", &r.normals)?;
    second.read(5, Some(depth), DEPTH);
    second.read(6, Some(&d.normals), RAW);
    second.read(7, Some(&d.own), RAW);
    let mut there = 0;
    let mut outputs = Vec::new();
    for (n, output) in r.outputs.iter().enumerate() {
        let Some(output) = output else { continue };
        if output.holds("", size).is_ok() && second.writes(4 + n, "", output).is_ok() && third.writes(4 + n, "", output).is_ok() {
            there |= 2 << n;
            outputs.push(&*output.tex);
        }
    }
    third.write(0, Some(&d.own), RAW);
    let bytes = r.buffers.iter().zip(BUFFERS);
    if there == 0 {
        return Err("its output cannot be written".into());
    }

    // The engine's constants, which the card may have written: a copy of ours.
    settle(list);
    for ((from, place), (at, len)) in bytes {
        // SAFETY: an open list; bytes the program just read, and room of ours for them.
        unsafe { list.CopyBufferRegion(&passes.constants, turn as u64 * BUFFERS_EACH + at, from, *place, len) };
    }
    settle(list);
    if let Some([light, hit, numbers]) = &r.rays {
        record_keep(device, list, d, [light, hit], Some(numbers), d.shape.traced, turn)?;
    }

    let counted = dry || frame % COUNT_EACH == 1;
    let old = if reset { 0 } else { 8 };
    let words = camera.words(before, &d.shape, frame, u32::from(counted) | there | old | f0 | kinds | if dry { 64 } else { 0 } | 128);
    if counted {
        d.counts.time(list, 0);
    }
    run(list, (d.passes, &d.counts), &passes.prepare, &first, &words, inner, turn, &made);
    dispatch(list, d, inner, (camera, before), frame, reset)?;
    let write = || {
        run(list, (d.passes, &d.counts), &passes.before, &third, &words, size, turn, &[&d.own]);
        settle(list);
        run(list, (d.passes, &d.counts), &passes.apply, &second, &words, size, turn, &[]);
    };
    match outputs[..] {
        [a, b] if a.id != b.id => layouts::written(list, [a, b], write),
        [a, ..] => layouts::written(list, [a], write),
        [] => {}
    }
    if counted {
        d.counts.time(list, 1);
        d.counts.copy(list);
    }
    settle(list);
    Ok(())
}

#[cfg(test)]
#[path = "regeneration_tests.rs"]
pub(super) mod tests;
