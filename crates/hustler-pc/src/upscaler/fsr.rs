//! AMD's FSR on what the engine hands over. The engine speaks AMD's own interface to its upscaler, so what it says is said on: with the card's objects in
//! the place of the engine's, and with our list.
//!
//! As with DLSS ([`super::dlss`]) what is made for a size stays when the engine makes its upscaler anew with every loading screen, until another size is
//! wanted, and goes when the card is through with the lists it was used in.
//!
//! After larp's `crates/larp-gpu/src/fsr.rs` (GPL-3.0-or-later).
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Resource};

use super::described::{Picture, Wanted};
use super::dlss::Memory;
use super::ffx::{self, Header};

const CREATE: u64 = 0x1_0000;
const DISPATCH: u64 = 0x1_0001;
const VERSION: u64 = 0x1_000B;

#[repr(C)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    message: Option<Message>,
}

#[repr(C)]
struct UpscaleVersion {
    header: Header,
    version: u32,
}

type Message = unsafe extern "C" fn(kind: u32, text: *const u16);

#[repr(C)]
struct DispatchUpscale {
    header: Header,
    list: *mut c_void,
    /// Colour, depth, motion, exposure, what is not to be trusted, what is seen through, output.
    resources: [ffx::Resource; 7],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    render: [u32; 2],
    upscale: [u32; 2],
    sharpen: u8,
    sharpness: f32,
    milliseconds: f32,
    exposed: f32,
    reset: u8,
    planes: [f32; 2],
    angle: f32,
    meters: f32,
    flags: u32,
}

const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<ffx::Resource>() == 0x30 && size_of::<CreateUpscale>() == 0x30);
    assert!(offset_of!(DispatchUpscale, jitter) == 0x168 && offset_of!(DispatchUpscale, sharpness) == 0x18C);
    assert!(offset_of!(DispatchUpscale, reset) == 0x198 && offset_of!(DispatchUpscale, meters) == 0x1A8);
    assert!(size_of::<DispatchUpscale>() == 0x1B0);
};

/// What the runtime has to say, the first times.
unsafe extern "C" fn message(kind: u32, text: *const u16) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if text.is_null() || SAID.fetch_add(1, Relaxed) >= 50 {
        return;
    }
    // SAFETY: the runtime passes a terminated text that is there for the call.
    let text = unsafe { windows::core::PCWSTR(text).to_string() }.unwrap_or_default();
    tracing::warn!("FSR: the runtime says ({}): {}", if kind == 0 { "error" } else { "warning" }, text.trim_end());
}

/// What a context is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct For {
    how: u32,
    drawn: [u32; 2],
    output: [u32; 2],
    version: Option<u32>,
}

struct Made {
    handle: usize,
    made_for: For,
    memory: Memory,
    used: Instant,
}

impl Drop for Made {
    fn drop(&mut self) {
        let mut handle = self.handle as ffx::Context;
        if let Some(api) = ffx::api() {
            // SAFETY: a context of the runtime's that no list still to run names.
            let code = unsafe { (api.destroy)(&mut handle, std::ptr::null()) };
            if code != ffx::OK {
                tracing::warn!("FSR: a context could not be ended ({code})");
            }
        }
    }
}

/// The API's objects of the pictures; an input may be missing where it says so.
#[derive(Clone, Copy)]
pub(super) struct Pictures<'a> {
    pub(super) colour: &'a ID3D12Resource,
    pub(super) depth: &'a ID3D12Resource,
    pub(super) motion: &'a ID3D12Resource,
    pub(super) exposure: Option<&'a ID3D12Resource>,
    /// Where the picture before is not to be trusted, and what is seen through.
    pub(super) masks: [Option<&'a ID3D12Resource>; 2],
    pub(super) output: &'a ID3D12Resource,
}

pub(super) struct Fsr {
    device: ID3D12Device,
    versions: Vec<String>,
    made: Vec<Made>,
    refused: Option<For>,
}

/// How much AMD's own sharpening does, of nothing to one: the bits of a number.
static SHARPNESS: AtomicU32 = AtomicU32::new(0);

pub(super) fn sharpen(much: f32) {
    SHARPNESS.store(if much.is_finite() { much.clamp(0.0, 1.0) } else { 0.0 }.to_bits(), Relaxed);
}

impl Fsr {
    pub(super) fn begin(device: &ID3D12Device) -> Result<Fsr, String> {
        ffx::prepare()?;
        let versions = ffx::versions(device, CREATE);
        if versions.is_empty() {
            return Err("AMD's runtime has no upscaler for this card".into());
        }
        Ok(Fsr { device: device.clone(), versions, made: Vec::new(), refused: None })
    }

    pub(super) fn line(&self) -> String {
        format!("FSR is there: {}", self.versions.join(", "))
    }

    fn make(&self, made_for: For) -> Result<Made, String> {
        let api = ffx::api().ok_or("AMD's runtime is not there")?;
        let mut version = UpscaleVersion { header: Header::new(VERSION), version: made_for.version.unwrap_or(0) };
        let mut backend = ffx::backend(&self.device);
        if made_for.version.is_some() {
            backend.header.next = &mut version.header;
        }
        let For { how, drawn, output, .. } = made_for;
        let mut d = CreateUpscale { header: Header::new(CREATE), flags: how, max_render: drawn, max_upscale: output, message: Some(message) };
        d.header.next = &mut backend.header;
        let mut handle: ffx::Context = std::ptr::null_mut();
        // SAFETY: descriptions of the interface's layout that are there for the call.
        let code = unsafe { (api.create)(&mut handle, &mut d.header, std::ptr::null()) };
        if code != ffx::OK || handle.is_null() {
            return Err(format!("AMD's runtime refused an upscaler for {drawn:?} to {output:?} ({how:#x}): {code}"));
        }
        let runs = ffx::provider(&mut handle).unwrap_or_else(|| "?".into());
        tracing::info!("the upscaler: FSR {runs} made for {drawn:?} to {output:?} ({how:#x})");
        Ok(Made { handle: handle as usize, made_for, memory: Memory::default(), used: Instant::now() })
    }

    /// Makes the picture large in `list`. `number`: the engine's upscaler, and the how manieth picture of it; `version`: of the interface the engine
    /// speaks. `Ok(true)`: with what was before in mind.
    ///
    /// # Safety
    /// `list` is open; the objects are pictures of at least the sizes that `p` says, readable by shaders (the output: writable) at this place of
    /// the list, and stay until the card has run it.
    pub(super) unsafe fn run(&mut self, list: *mut c_void, wanted: &Wanted, version: Option<u32>, p: &Picture, of: Pictures, number: (u64, u64)) -> Result<bool, String> {
        let larger = |a: [u32; 2], b: [u32; 2]| [a[0].max(b[0]), a[1].max(b[1])];
        let made_for = For { how: wanted.how, drawn: larger(wanted.drawn, p.drawn), output: larger(wanted.output, p.upscaled), version };
        let n = match self.made.iter().position(|m| m.made_for == made_for) {
            Some(n) => n,
            None if self.refused == Some(made_for) => return Err("FSR cannot be made for these sizes".into()),
            None => {
                let made = self.make(made_for);
                self.refused = made.is_err().then_some(made_for);
                self.made.push(made?);
                self.made.len() - 1
            }
        };
        // (The last one is the one in use: [`Self::tidy`].)
        let last = self.made.len() - 1;
        self.made.swap(n, last);
        let m = &mut self.made[last];
        let anew = p.anew || m.memory.is_of_another(number);
        let p = p.sound();
        let sharpness = f32::from_bits(SHARPNESS.load(Relaxed));
        let read = |t: Option<&ID3D12Resource>| t.map_or(ffx::Resource::NONE, |t| ffx::resource(t, ffx::STATE_COMPUTE_READ));
        let d = DispatchUpscale {
            header: Header::new(DISPATCH),
            list,
            resources: [
                read(Some(of.colour)),
                read(Some(of.depth)),
                read(Some(of.motion)),
                read(of.exposure),
                read(of.masks[0]),
                read(of.masks[1]),
                ffx::resource(of.output, ffx::STATE_UNORDERED_ACCESS),
            ],
            jitter: p.jitter,
            motion_scale: p.motion_scale,
            render: p.drawn,
            upscale: p.upscaled,
            sharpen: u8::from(sharpness > 0.0),
            sharpness,
            milliseconds: p.milliseconds,
            exposed: p.exposed,
            reset: u8::from(anew),
            planes: p.planes,
            angle: p.angle,
            meters: p.meters,
            flags: p.wishes,
        };
        let api = ffx::api().ok_or("AMD's runtime is not there")?;
        let mut handle = m.handle as ffx::Context;
        // SAFETY: by contract; a context that is there, which this thread has alone.
        let code = unsafe { (api.dispatch)(&mut handle, &d.header) };
        m.memory.got(number, code == ffx::OK);
        m.used = Instant::now();
        if code == ffx::OK { Ok(!anew) } else { Err(format!("FSR refused a picture ({code})")) }
    }

    /// Those that are over go once the card is through with them. `all`: none is in use any more.
    pub(super) fn tidy(&mut self, all: bool, through: impl Fn(Instant) -> bool) {
        let keep = if all { usize::MAX } else { self.made.len().wrapping_sub(1) };
        let mut n = 0;
        self.made.retain(|m| {
            let stays = n == keep || !through(m.used);
            n += 1;
            stays
        });
    }
}

/// The version of the interface the engine's description is of, if it says one.
pub(super) fn version(d: *const u8) -> Option<u32> {
    // SAFETY: the engine's description, which begins with its header.
    let mut next = unsafe { d.cast::<Header>().read_unaligned() }.next;
    for _ in 0..8 {
        if next.is_null() {
            return None;
        }
        // SAFETY: a description of the engine's chain.
        let header = unsafe { next.read_unaligned() };
        if header.kind == VERSION {
            // SAFETY: that is what it is then.
            return Some(unsafe { next.cast::<UpscaleVersion>().read_unaligned() }.version);
        }
        next = header.next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_found_behind_the_consoles_own_description() {
        let mut version_of = UpscaleVersion { header: Header::new(VERSION), version: 0x40_1002 };
        let mut backend = Header { kind: 0x1234, next: &mut version_of.header };
        let with = CreateUpscale { header: Header { kind: CREATE, next: &mut backend }, flags: 0, max_render: [0; 2], max_upscale: [0; 2], message: None };
        assert_eq!(version((&raw const with).cast()), Some(0x40_1002));
        let without = CreateUpscale { header: Header::new(CREATE), ..with };
        assert_eq!(version((&raw const without).cast()), None);
    }

    #[test]
    fn the_sharpening_is_a_part_of_one() {
        let of = |much| {
            sharpen(much);
            f32::from_bits(SHARPNESS.load(Relaxed))
        };
        assert_eq!([0.5, 1.0, 7.0, -1.0, f32::NAN, 0.0].map(of), [0.5, 1.0, 1.0, 0.0, 0.0, 0.0]);
    }
}
