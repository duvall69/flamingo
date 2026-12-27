//! DLSS and Ray Reconstruction on a card that has them, in lists and with textures of ours, without the game: a pattern that stands still, drawn a
//! little beside the pixels' middles every time as the engine does it, and a wall in a light that is all noise.
//!
//! `LARP_DLSS_PATH=<folder with nvngx_dlss.dll and nvngx_dlssd.dll> cargo test -p hustler-pc --lib upscale -- --ignored --nocapture --test-threads=1`,
//! with `HUSTLER_D3D_DEBUG=1` for what the debug layer has to say of it.
use super::sheet::fill;
use super::*;
use crate::engine::camera;
use crate::render::layouts::{self, Bound, Layout, Range};
use crate::render::rr;
use crate::render::testgpu::committed;
use crate::render::textures::Tex;
use crate::upscaler::{FsrTrial, Made, Makes, Trial};

const FULL: u32 = 10;

/// The pattern at a place of the output: waves of so many pixels.
fn wave(at: f32, pixels: f32) -> f32 {
    (at * std::f32::consts::TAU / pixels).sin()
}
fn scene(x: f32, y: f32) -> f32 {
    0.5 + 0.4 * x * y
}

/// A number of 16 bits; `v` is between nothing and two.
pub(super) fn half(v: f32) -> u16 {
    ((v.to_bits() >> 13) as i32 - (112 << 10)).max(0) as u16
}
pub(super) fn whole(v: u16) -> f32 {
    if v & 0x7FFF == 0 { 0.0 } else { f32::from_bits((u32::from(v & 0x7FFF) << 13) + (112 << 23)) * if v >> 15 == 1 { -1.0 } else { 1.0 } }
}

/// The bytes of a row in a buffer.
fn pitch(width: u32, bytes: u32) -> usize {
    (width * bytes).next_multiple_of(256) as usize
}
/// Where a texture's rows are in a buffer of its size (of a format of so many bytes a pixel).
fn rows(buffer: &ID3D12Resource, [w, h]: [u32; 2], (format, bytes): (u32, u32), copy: impl FnOnce(&D3D12_TEXTURE_COPY_LOCATION)) {
    let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        Offset: 0,
        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT(format as i32), Width: w, Height: h, Depth: 1, RowPitch: pitch(w, bytes) as u32 },
    };
    copy(&D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: the buffer, only lent for the call.
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
    });
}
fn all_of(t: &Tex) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: the texture, only lent for the call.
        pResource: unsafe { std::mem::transmute_copy(&t.resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    }
}

/// What is drawn, and who makes it large.
#[derive(Clone, Copy, Debug)]
struct How {
    /// What is said of the jitter, times that.
    said: f32,

    /// The pattern's waves, of so many pixels of the output; else a grey wall.
    pattern: Option<f32>,
    /// The pattern is the surface's colour in an even light; else it is the light on a grey surface.
    painted: bool,
    /// Every pixel of every picture is lit by something between nothing and twice the light.
    noise: bool,
    rays: bool,
}

const PATTERN: How = How { said: 1.0, pattern: Some(6.0), painted: false, noise: false, rays: false };

impl How {
    /// What is there at a place of the output.
    fn there(&self, x: f32, y: f32) -> f32 {
        self.pattern.map_or(0.5, |pixels| scene(wave(x, pixels), wave(y, pixels)))
    }
}

/// A colour as the surfaces keep it.
fn srgb(v: f32) -> u8 {
    ((if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
}

/// Something between nothing and one, another for every place and picture.
fn chance(x: usize, y: usize, n: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ n.wrapping_mul(0xC2B2_AE3D);
    for _ in 0..2 {
        v = (v ^ v >> 15).wrapping_mul(0x2C1B_3C6D);
        v ^= v >> 13;
    }
    v as f32 / u32::MAX as f32
}

/// A picture, of which only the green is looked at.
struct Seen {
    size: [usize; 2],
    pixels: Vec<f32>,
}

impl Seen {
    /// How far (the mean square) it is from what is there.
    fn off_by(&self, how: &How) -> f32 {
        let [w, h] = self.size;
        // (Away from the edges, beyond which nobody knows anything. The steps have nothing in common with a wave, else only its peaks are looked at.)
        let places = (64..h - 64).step_by(5).flat_map(|y| (64..w - 64).step_by(7).map(move |x| (x, y)));
        let (mut sum, mut n) = (0.0f64, 0u32);
        for (x, y) in places {
            let off = self.pixels[y * w + x] - how.there(x as f32 + 0.5, y as f32 + 0.5);
            sum += f64::from(off * off);
            n += 1;
        }
        (sum / f64::from(n)) as f32
    }

    /// Of the pattern in a square of 96 pixels: how much of its contrast is there, and how far it was moved to the right and down. (By half a wave both
    /// ways it is the same again.)
    fn pattern(&self, how: &How, [left, top]: [usize; 2]) -> [f32; 3] {
        let turn = std::f32::consts::TAU / how.pattern.expect("a pattern");
        // Its share of the four products of the waves with those a quarter of a wave aside.
        let mut of = [[0.0f32; 2]; 2];
        for y in top..top + 96 {
            for x in left..left + 96 {
                let v = self.pixels[y * self.size[0] + x] / (96.0 * 96.0 * 0.4 / 4.0);
                let ([sx, cx], [sy, cy]) = ([x, y].map(|at| <[f32; 2]>::from(((at as f32 + 0.5) * turn).sin_cos()))).into();
                [[sx * sy, sx * cy], [cx * sy, cx * cy]].into_iter().enumerate().for_each(|(n, s)| (0..2).for_each(|m| of[n][m] += v * s[m]));
            }
        }
        let [[ss, sc], [cs, cc]] = of;
        let (sum, difference) = ((-cs - sc).atan2(ss - cc), (sc - cs).atan2(ss + cc));
        [(ss * ss + sc * sc + cs * cs + cc * cc).sqrt(), (sum + difference) / 2.0 / turn, (sum - difference) / 2.0 / turn]
    }
}

/// A direction as the engine packs it into three bytes: twelve bits for each of two, folded over the corners of an octahedron.
fn packed(n: [f32; 3]) -> [u8; 3] {
    let all = n.iter().map(|v| v.abs()).sum::<f32>();
    let (x, y) = (n[0] / all, n[1] / all);
    let sign = |v: f32| if v >= 0.0 { 1.0 } else { -1.0 };
    let (x, y) = if n[2] >= 0.0 { (x, y) } else { ((1.0 - y.abs()) * sign(x), (1.0 - x.abs()) * sign(y)) };
    let bits = (2047.5 * x + 2047.5) as u32 | ((2047.5 * y + 2047.5) as u32) << 12;
    [0, 8, 16].map(|shift| (bits >> shift) as u8)
}

/// What is made of `pictures` pictures.
fn made_of(d: &mut Desk, dlss: &mut impl Makes, sizes: [[u32; 2]; 2], pictures: u32, how: How, upscaler: u64) -> Seen {
    let How { said, noise, rays, .. } = how;
    let [drawn, output] = sizes;
    // (Objects nobody made, but memory that can be read: what they are is looked up.)
    let first = Box::leak(Box::new([0u64; 0x200])).as_ptr() as usize;
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let these = [shape(drawn, FULL, TARGET), shape(drawn, 40, DEPTH), shape(drawn, 34, TARGET), shape([1, 1], 41, TARGET), shape(output, FULL, UNORDERED)];
    let mut t: Vec<Arc<Tex>> = these.iter().enumerate().map(|(n, s)| d.r.textures.of(first + 0x100 * n, s).expect("a texture")).collect();
    // The surfaces: a grey wall across the view that is rather rough.
    let formats = [29, 28, 28, 28, 34, 28];
    let of_surfaces: [usize; 3] = std::array::from_fn(|n| first + 0x100 * (these.len() + n));
    t.extend((0..3).map(|n| d.r.textures.of(of_surfaces[n], &shape(drawn, formats[n], TARGET)).expect("a texture")));
    camera::OF_A_TEST.set(Some(camera::tests::camera()));
    let r = d.r.clone();
    let buffer = |heap, [w, h]: [u32; 2], bytes| committed(&d.gpu.device, heap, pitch(w, bytes) as u64 * u64::from(h), D3D12_RESOURCE_FLAG_NONE);
    let (up, back, paint) = (buffer(D3D12_HEAP_TYPE_UPLOAD, drawn, 8), buffer(D3D12_HEAP_TYPE_READBACK, output, 8), buffer(D3D12_HEAP_TYPE_UPLOAD, drawn, 4));
    let mut rec = std::mem::replace(&mut d.rec, Recorder::new(d.r.clone(), d.ctx, false, Arc::default()).unwrap());
    let count = 8 * (output[0] / drawn[0]).pow(2);
    let row = |b: u32| {
        move |mut n: u32| {
            let (mut digit, mut sum) = (1.0f32, 0.0f32);
            while n > 0 {
                digit /= b as f32;
                sum += digit * (n % b) as f32;
                n /= b;
            }
            sum - 0.5
        }
    };
    for n in 0..pictures {
        let jitter = [row(2)(n % count + 1), row(3)(n % count + 1)];
        // A pixel shows what is under its middle, the picture having been moved by the jitter (to the right, and down).
        let along = |axis: usize| -> Vec<f32> {
            let scale = output[axis] as f32 / drawn[axis] as f32;
            (0..drawn[axis]).map(|p| wave((p as f32 + 0.5 - jitter[axis]) * scale, how.pattern.unwrap_or(1.0))).collect()
        };
        let (xs, ys) = (along(0), along(1));
        let there = |x: usize, y: usize| if how.pattern.is_some() { scene(xs[x], ys[y]) } else { 0.5 };
        // SAFETY: the buffers' own memory; the list before has run.
        unsafe {
            let mut p = [std::ptr::null_mut(); 2];
            up.Map(0, None, Some(&mut p[0])).unwrap();
            paint.Map(0, None, Some(&mut p[1])).unwrap();
            let ([wide, narrow], lines) = ([pitch(drawn[0], 8) / 8, pitch(drawn[0], 4) / 4], drawn[1] as usize);
            let light = std::slice::from_raw_parts_mut(p[0].cast::<[u16; 4]>(), wide * lines);
            let colour = std::slice::from_raw_parts_mut(p[1].cast::<[u8; 4]>(), narrow * lines);
            for (y, (light, colour)) in light.chunks_exact_mut(wide).zip(colour.chunks_exact_mut(narrow)).enumerate() {
                for x in 0..drawn[0] as usize {
                    let v = half(there(x, y) * if noise { 2.0 * chance(x, y, n) } else { 1.0 });
                    light[x] = [v, v, v, 0x3C00];
                    if how.painted {
                        let v = srgb(there(x, y));
                        colour[x] = [v, v, v, 0xFF];
                    }
                }
            }
            up.Unmap(0, None);
            paint.Unmap(0, None);
        }
        let mut made = Err("nothing was recorded".to_owned());
        // (The engine draws its surfaces in every frame: with what the call reads of motion and depth. Two of them nobody looks at.)
        let of = |n: usize| (first + 0x100 * n, t[n].clone());
        let wall = |n: usize| (of_surfaces[n], t[these.len() + n].clone());
        let (objects, bound): (Vec<usize>, Vec<Bound>) =
            [wall(0), wall(1), wall(2), wall(1), of(2), wall(1), of(1)].into_iter().map(|(object, tex)| (object, Bound { range: Range::whole(&tex), tex, layout: Layout::Target })).unzip();
        rr::gbuffer::bound(rr::now(&r), &formats, &objects, &bound);
        let said_of_it = jitter.map(|j| j * said);
        let plan = rays.then(|| dlss.plan(&r, [0, 1, 2, 3].map(|n| Some(&t[n])), sizes, said_of_it, upscaler).expect("a plan"));
        let all: Vec<Arc<Tex>> = t.iter().cloned().chain(plan.iter().flat_map(rr::Plan::textures)).collect();
        // SAFETY: the context's thread; textures and buffers that stay until the list has run, which `AtOnce` waits for.
        let done = unsafe {
            rec.aside(&all, |list| {
                if n == 0 {
                    fill(d, list, &t[1], [0.5; 4]);
                    fill(d, list, &t[2], [0.0; 4]);
                    fill(d, list, &t[3], [1.0; 4]);
                    let [a, b, c] = packed([-1.0, 0.0, 0.0]).map(|v| f32::from(v) / 255.0);
                    [[0.5, 0.5, 0.5, 1.0], [0.3, a, b, c], [0.38, 0.38, 0.38, 1.0]].into_iter().enumerate().for_each(|(n, v)| fill(d, list, &t[these.len() + n], v));
                }
                rows(&up, drawn, (FULL, 8), |from| list.CopyTextureRegion(&all_of(&t[0]), 0, 0, 0, from, None));
                if how.painted {
                    rows(&paint, drawn, (formats[0], 4), |from| list.CopyTextureRegion(&all_of(&t[these.len()]), 0, 0, 0, from, None));
                }
                let all = D3D12_GLOBAL_BARRIER { SyncBefore: D3D12_BARRIER_SYNC_ALL, SyncAfter: D3D12_BARRIER_SYNC_ALL, AccessBefore: D3D12_BARRIER_ACCESS_COMMON, AccessAfter: D3D12_BARRIER_ACCESS_COMMON };
                list.Barrier(&[D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all } }]);
                layouts::written(list, [&t[4]], || made = dlss.picture(list, [0, 1, 2, 3].map(|n| Some(&*t[n])), &t[4], sizes, said_of_it, plan.as_ref().map(Ok), upscaler));
                if n + 1 == pictures {
                    // (NVIDIA's leaves the list as it likes; a copy asks for nothing of it.)
                    rows(&back, output, (FULL, 8), |to| list.CopyTextureRegion(to, 0, 0, 0, &all_of(&t[4]), None));
                }
            })
        };
        assert!(done);
        r.ends.frame(Instant::now(), |_| true);
        assert_eq!(made, Ok(Made { went_on: n > 0, by_rays: rays }), "picture {n}");
    }
    d.rec = rec;
    let ([w, h], line) = (output.map(|n| n as usize), pitch(output[0], 8) / 8);
    // SAFETY: the buffer's own memory; the list that wrote it has run.
    let made = unsafe {
        let mut p = std::ptr::null_mut();
        back.Map(0, None, Some(&mut p)).unwrap();
        std::slice::from_raw_parts(p.cast::<[u16; 4]>(), line * h)
    };
    Seen { size: [w, h], pixels: made.chunks_exact(line).flat_map(|line| line[..w].iter().map(|p| whole(p[1]))).collect() }
}

fn off_by(d: &mut Desk, dlss: &mut impl Makes, sizes: [[u32; 2]; 2], pictures: u32, how: How, upscaler: u64) -> f32 {
    made_of(d, dlss, sizes, pictures, how, upscaler).off_by(&how)
}

/// What the tests below say of a picture is so.
#[test]
fn a_pattern_that_was_moved_is_seen_to_be() {
    for (how, [dx, dy]) in [(PATTERN, [0.75, -1.25]), (How { pattern: Some(24.0), ..PATTERN }, [-3.0, 5.0])] {
        let size = [400, 300];
        let made = |contrast: f32| {
            let of = |x: usize, y: usize| 0.5 + contrast * (how.there(x as f32 + 0.5 - dx, y as f32 + 0.5 - dy) - 0.5);
            Seen { size, pixels: (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (x, y))).map(|(x, y)| of(x, y)).collect() }
        };
        let [contrast, right, down] = made(0.25).pattern(&how, [101, 77]);
        assert!((contrast - 0.25).abs() < 1e-3 && (right - dx).abs() < 1e-2 && (down - dy).abs() < 1e-2, "{contrast} {right} {down}");
        assert!((made(0.0).off_by(&how) - 0.04).abs() < 2e-3);
    }
}

#[test]
#[ignore = "needs an RTX card and NVIDIA's nvngx_dlss.dll (`LARP_DLSS_PATH` names its folder)"]
fn dlss_makes_a_large_picture_of_small_ones() {
    let mut d = Desk::new("upscale", &[], &[]).expect("a card");
    let mut dlss = Trial::begin(&d.gpu.device).expect("DLSS");
    // Grey all over would be this far off.
    let grey = 0.4f32.powi(2) / 4.0;
    for (n, (mode, sizes, pictures)) in [("performance", [[1920, 1088], [3840, 2160]], 48), ("DLAA", [[1920, 1080]; 2], 24)].into_iter().enumerate() {
        let how = |said| How { said, ..PATTERN };
        let [right, wrong] = [1.0, -1.0].map(|said| off_by(&mut d, &mut dlss, sizes, pictures, how(said), 2 * n as u64 + u64::from(said < 0.0)));
        println!("{mode}: off by {right:.6}, told the opposite jitter {wrong:.6}, grey {grey:.6}");
        assert!(right < grey / 4.0, "{mode}: the pattern is not there");
        assert!(right < wrong, "{mode}: the jitter is the wrong way round");
    }
    dlss.end();
    d.quiet();
}

#[test]
#[ignore = "needs an RTX card and NVIDIA's nvngx_dlss.dll and nvngx_dlssd.dll (`LARP_DLSS_PATH` names their folder)"]
fn ray_reconstruction_takes_the_noise_out() {
    let mut d = Desk::new("rays", &[], &[]).expect("a card");
    let mut dlss = Trial::begin(&d.gpu.device).expect("DLSS");
    dlss.reconstructs().expect("Ray Reconstruction");
    rr::start(&d.gpu.device).expect("the pass before it");
    let grey = 0.4f32.powi(2) / 4.0;
    for (n, (mode, sizes, pictures)) in [("performance", [[1920, 1088], [3840, 2160]], 48), ("DLAA", [[1920, 1080]; 2], 24)].into_iter().enumerate() {
        let mut upscaler = 8 * n as u64;
        // (The pattern is paint: such fine light the model takes for noise, see below.)
        let mut off = |said, pattern: bool, rays| {
            upscaler += 1;
            let how = How { said, pattern: pattern.then_some(6.0), painted: pattern, noise: !pattern, rays };
            off_by(&mut d, &mut dlss, sizes, pictures, how, upscaler)
        };
        let (right, wrong) = (off(1.0, true, true), off(-1.0, true, true));
        println!("{mode}: Ray Reconstruction off by {right:.6}, told the opposite jitter {wrong:.6}, grey {grey:.6}");
        let (by_rays, by_dlss) = (off(1.0, false, true), off(1.0, false, false));
        println!("{mode}: of a wall in noise (off by {:.6} itself) Ray Reconstruction is off by {by_rays:.6}, DLSS by {by_dlss:.6}", 0.25 / 3.0);
        assert!(right < grey / 2.0 && right < wrong, "{mode}: the pattern is not there, or the jitter is the wrong way round");
        assert!(by_rays < by_dlss / 4.0, "{mode}: the noise is still there");
    }
    dlss.end();
    d.quiet();
}

/// Fine paint, wide paint and wide light stay, and where they are. Light as fine as that paint goes with the noise, also at full size: the model is made
/// so, and it is only printed here.
#[test]
#[ignore = "needs an RTX card and NVIDIA's nvngx_dlss.dll and nvngx_dlssd.dll (`LARP_DLSS_PATH` names their folder)"]
fn ray_reconstruction_keeps_what_is_not_noise() {
    let mut d = Desk::new("rays", &[], &[]).expect("a card");
    let mut dlss = Trial::begin(&d.gpu.device).expect("DLSS");
    dlss.reconstructs().expect("Ray Reconstruction");
    rr::start(&d.gpu.device).expect("the pass before it");
    let kinds = [(6.0, false), (6.0, true), (24.0, false), (24.0, true)];
    let sizes = [[[1920, 1088], [3840, 2160]], [[1920, 1080]; 2]];
    for (n, ([drawn, output], (pixels, painted))) in sizes.into_iter().flat_map(|s| kinds.map(|k| (s, k))).enumerate() {
        let how = How { pattern: Some(pixels), painted, rays: true, ..PATTERN };
        let made = made_of(&mut d, &mut dlss, [drawn, output], 32, how, 32 + n as u64);
        let [w, h] = made.size;
        // (At the top left, in the middle, at the bottom right.)
        let places = [[96, 96], [w / 2, h / 2], [w - 192, h - 192]].map(|at| made.pattern(&how, at));
        let what = format!("{drawn:?} to {output:?}, waves of {pixels} pixels in the {}", if painted { "paint" } else { "light" });
        println!("{what}: off by {:.6}, contrast and way {places:.2?}", made.off_by(&how));
        if painted || pixels > 6.0 {
            assert!(places.iter().all(|[contrast, right, down]| (0.4..1.2).contains(contrast) && right.abs().max(down.abs()) < 0.25), "{what}: lost or moved");
        }
    }
    dlss.end();
    d.quiet();
}

#[test]
#[ignore = "needs AMD's FidelityFX libraries (`LARP_FSR_PATH` names their folder)"]
fn fsr_makes_a_large_picture_of_small_ones() {
    let mut d = Desk::new("fsr", &[], &[]).expect("a card");
    let mut fsr = FsrTrial::begin(&d.gpu.device).expect("FSR");
    let grey = 0.4f32.powi(2) / 4.0;
    for (n, (mode, sizes, pictures)) in [("quality", [[1706, 960], [2560, 1440]], 32), ("native", [[1920, 1080]; 2], 24)].into_iter().enumerate() {
        let how = |said| How { said, ..PATTERN };
        let [right, wrong] = [1.0, -1.0].map(|said| off_by(&mut d, &mut fsr, sizes, pictures, how(said), 2 * n as u64 + u64::from(said < 0.0)));
        println!("{mode}: off by {right:.6}, told the opposite jitter {wrong:.6}, grey {grey:.6}");
        assert!(right < grey / 4.0, "{mode}: the pattern is not there");
        assert!(right < wrong, "{mode}: the jitter is the wrong way round");
    }
    d.quiet();
}

/// The whole way behind the engine's two programs, with textures as the engine has them: light that is all noise goes in, and what comes out in the place
/// of the engine's result has its mean and hardly any of the noise, and only where there are reflections.
#[test]
#[ignore = "needs a Radeon RX 9000 and AMD's FidelityFX libraries (`LARP_FSR_PATH` names their folder)"]
fn regeneration_takes_the_noise_out() {
    noise_goes("regeneration", [320, 192]);
}

/// The same with a ray to every pixel (`full_reflections`).
#[test]
#[ignore = "needs a Radeon RX 9000 and AMD's FidelityFX libraries (`LARP_FSR_PATH` names their folder)"]
fn regeneration_takes_the_noise_out_of_a_ray_to_every_pixel() {
    noise_goes("regeneration-whole", [640, 384]);
}

fn noise_goes(name: &str, traced: [u32; 2]) {
    use crate::render::regeneration::{Resolve, Shown, tests as of};
    let mut d = Desk::new(name, &[], &[]).expect("a card");
    let device = d.gpu.device.clone();
    let size = [640u32, 384];
    let first = Box::leak(Box::new([0u64; 0x200])).as_ptr() as usize;
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let these = [
        shape(size, 40, DEPTH),
        shape(size, 34, TARGET),
        shape(size, 28, TARGET),
        shape(size, 50, TARGET),
        shape(traced, FULL, TARGET),
        shape(traced, 41, TARGET),
        shape(size, FULL, UNORDERED),
        shape(size, 42, UNORDERED),
    ];
    let t: Vec<Arc<Tex>> = these.iter().enumerate().map(|(n, s)| d.r.textures.of(first + 0x100 * n, s).expect("a texture")).collect();
    let shown = |n: usize, format| Shown { tex: t[n].clone(), view: [format, 0] };
    let pixels = (size[0] * size[1]) as usize;
    // A surface that looks up; reflections in the left half alone.
    d.gpu.write_texture(&t[2].resource, 28, size, &[0u8, 8, 128, 77].repeat(pixels));
    let mask: Vec<u8> = (0..pixels).flat_map(|p| [9, u8::from((p as u32 % size[0]) < size[0] / 2)]).collect();
    d.gpu.write_texture(&t[3].resource, 50, size, &mask);
    d.gpu.write_texture(&t[5].resource, 41, traced, &(-3.0f32).to_le_bytes().repeat((traced[0] * traced[1]) as usize));
    let mut words = [0u8; 4096];
    let mut put = |at: usize, v: f32| words[4 * at..][..4].copy_from_slice(&v.to_le_bytes());
    put(0, 0.5);
    [(0, traced[0]), (1, traced[1]), (12, size[0]), (13, size[1])].into_iter().for_each(|(n, v)| put(128 + n, v as f32));
    let numbers = committed(&device, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_NONE);
    d.gpu.write_buffer(&numbers, 0, &words);
    for half_size in [false, true] {
        of::start(&device, size, traced, half_size);
        let mut rec = std::mem::replace(&mut d.rec, Recorder::new(d.r.clone(), d.ctx, false, Arc::default()).unwrap());
        for n in 1..=32u32 {
            let now = of::now(100 * u64::from(half_size) + u64::from(n));
            let light: Vec<u8> = (0..traced[0] * traced[1])
                .flat_map(|p| {
                    let v = half(2.0 * chance((p % traced[0]) as usize, (p / traced[0]) as usize, n)).to_le_bytes();
                    [v, v, v, [0, 0x3C]].concat()
                })
                .collect();
            d.gpu.write_texture(&t[4].resource, FULL, traced, &light);
            // (The engine's own result, which ours is held to: noisy still, and nothing where there are no reflections.)
            let own: Vec<u8> = (0..size[0] * size[1])
                .flat_map(|p| {
                    let (x, y) = (p % size[0], p / size[0]);
                    let v = half(if x < size[0] / 2 { 2.0 * chance(x as usize, y as usize, 1000 + n) } else { 0.0 }).to_le_bytes();
                    [v, v, v, [0, 0]].concat()
                })
                .collect();
            d.gpu.write_texture(&t[6].resource, FULL, size, &own);
            // SAFETY: the context's thread; everything stays until the list has run, which it has afterwards.
            unsafe {
                if n == 1 {
                    assert!(rec.aside(&t, |list| {
                        fill(&d, list, &t[0], [0.01; 4]);
                        fill(&d, list, &t[1], [0.0; 4]);
                    }));
                }
                let kept = of::keep(&device, now, shown(4, FULL), shown(5, 41)).expect("rays are kept");
                let textures = kept.textures.clone();
                assert!(rec.aside(&textures, |list| kept.record(list)));
                let resolve = Resolve {
                    depth: shown(0, 41),
                    motion: Some(shown(1, 34)),
                    normals: shown(2, 28),
                    mask: Some(shown(3, 50)),
                    rays: None,
                    outputs: [Some(shown(6, FULL)), Some(shown(7, 42))],
                    view: of::view_words([0.0; 3], [0.0; 2]),
                    buffers: [0u64, 256, 512].map(|at| (numbers.clone(), at)),
                    surfaces: None,
                };
                let work = of::denoise(&device, now, resolve).expect("a frame that can be denoised").expect("a denoiser");
                let textures = work.textures.clone();
                assert!(rec.aside(&textures, |list| work.record(list)));
            }
            d.r.ends.frame(Instant::now(), |_| true);
        }
        d.rec = rec;
        let made = d.gpu.read_texture(&t[6].resource, FULL, size, 8);
        let green = |x: u32, y: u32| whole(u16::from_le_bytes(made[((y * size[0] + x) * 8 + 2) as usize..][..2].try_into().unwrap()));
        let of_place = |from: u32| -> Vec<f32> { (64..size[1] - 64).flat_map(|y| (from..from + 192).map(move |x| (x, y))).map(|(x, y)| green(x, y)).collect() };
        let [left, right] = [64, 384].map(of_place);
        let mean = left.iter().sum::<f32>() / left.len() as f32;
        let noise = (left.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / left.len() as f32).sqrt();
        println!("at half the size: {half_size}: mean {mean:.3} (1.0 went in), noise {noise:.3} (0.577 went in); {:?}", of::state());
        assert!((mean - 1.0).abs() < 0.1, "the light is another");
        assert!(noise < 0.12, "the noise is still there");
        assert!(right.iter().all(|&v| v == 0.0), "something was written where there are no reflections");
    }
    of::end();
    d.quiet();
}

/// Shadows or light as the engine leaves them, cleaned for so many frames. `at`: depth of a pixel; `signal`: what is in one of the signal's in a frame.
fn soft(d: &mut Desk, part: crate::render::regeneration::soft::Part, frames: u32, first: usize, at: impl Fn(u32, u32) -> f32, signal: impl Fn(u32, u32, u32) -> u32) -> (Vec<Vec<u32>>, u32) {
    use crate::render::regeneration::{Shown, soft::{Inputs, Part, tests::Alone}};
    let device = d.gpu.device.clone();
    let light = part == Part::Light;
    let size = [640u32, 384];
    let area = if light { size } else { [320, 192] };
    let (format, bytes) = if light { (42, 4) } else { (57, 2) };
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let these = [shape(area, format, UNORDERED), shape(size, 41, TARGET), shape(size, 34, TARGET), shape(size, 28, TARGET)];
    let t: Vec<Arc<Tex>> = these.iter().enumerate().map(|(n, s)| d.r.textures.of(first + 0x100 * n, s).expect("a texture")).collect();
    let shown = |n: usize, format| Shown { tex: t[n].clone(), view: [format, 0] };
    let each = |[w, h]: [u32; 2]| (0..h).flat_map(move |y| (0..w).map(move |x| (x, y)));
    d.gpu.write_texture(&t[1].resource, 41, size, &each(size).flat_map(|(x, y)| at(x, y).to_le_bytes()).collect::<Vec<u8>>());
    d.gpu.write_texture(&t[2].resource, 34, size, &vec![0u8; (size[0] * size[1] * 4) as usize]);
    d.gpu.write_texture(&t[3].resource, 28, size, &[0u8, 8, 128, 77].repeat((size[0] * size[1]) as usize));
    let mut words = [0u8; 4096];
    let mut put = |at: usize, v: f32| words[4 * at..][..4].copy_from_slice(&v.to_le_bytes());
    put(0, 0.5);
    (put(64 + 17, size[0] as f32), put(64 + 18, size[1] as f32));
    let numbers = committed(&device, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_NONE);
    d.gpu.write_buffer(&numbers, 0, &words);
    let alone = Alone::new(&device, part, size);
    let mut rec = std::mem::replace(&mut d.rec, Recorder::new(d.r.clone(), d.ctx, false, Arc::default()).unwrap());
    let (mut last, mut pixels) = (Vec::new(), 0);
    for n in 1..=frames {
        let all: Vec<u8> = each(area).flat_map(|(x, y)| signal(x, y, n).to_le_bytes()[..bytes as usize].to_vec()).collect();
        d.gpu.write_texture(&t[0].resource, format, area, &all);
        let inputs = Inputs {
            size,
            signal: shown(0, format),
            depth: shown(1, 41),
            motion: shown(2, 34),
            normals: light.then(|| shown(3, 28)),
            view: Vec::new(),
            lens: (numbers.clone(), 256),
            exposure: light.then(|| (numbers.clone(), 0)),
        };
        // SAFETY: the context's thread; everything stays until the list has run, which it has afterwards.
        assert!(unsafe { rec.aside(&t, |list| alone.run(&device, list, &inputs, n)) });
        d.r.ends.frame(Instant::now(), |_| true);
        if n + 1 >= frames {
            let made = d.gpu.read_texture(&t[0].resource, format, area, bytes);
            last.push(made.chunks(bytes as usize).map(|b| b.iter().rev().fold(0, |v, b| v << 8 | u32::from(*b))).collect());
        }
        pixels = alone.pixels().unwrap_or(pixels);
    }
    d.rec = rec;
    (last, pixels)
}

fn spread(of: &[f32]) -> [f32; 2] {
    let mean = of.iter().sum::<f32>() / of.len() as f32;
    [mean, (of.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / of.len() as f32).sqrt()]
}

#[test]
#[ignore = "needs a Radeon RX 9000 and AMD's FidelityFX libraries (`LARP_FSR_PATH` names their folder)"]
fn regeneration_cleans_distant_shadows() {
    use crate::render::regeneration::soft::Part;
    let mut d = Desk::new("soft shadows", &[], &[]).expect("a card");
    let first = Box::leak(Box::new([0u64; 0x100])).as_ptr() as usize;
    // Columns of a fifth to four fifths of the light, a ray to each block of four as the engine's program leaves them. Below, nothing was traced.
    let mask = |x: u32, y: u32, n: u32| {
        let seen = if chance((x / 2) as usize, (y / 2) as usize, n) < (x / 80 + 1) as f32 / 5.0 { 255 } else { 0 };
        if y >= 160 { seen } else { 0x5a00 | seen }
    };
    let (got, pixels) = soft(&mut d, Part::Shadows, 34, first, |_, _| 0.01, mask);
    let seen = |w: u32| ((w & 255) as f32 / 255.0).powi(2);
    for column in 0..4usize {
        let places = || (16..144usize).flat_map(move |y| (column * 80 + 14..column * 80 + 66).map(move |x| y * 320 + x));
        let [mean, noise] = spread(&places().map(|i| seen(got[1][i])).collect::<Vec<_>>());
        let change = spread(&places().map(|i| seen(got[1][i]) - seen(got[0][i])).collect::<Vec<_>>())[1];
        println!("light {}/5: {mean:.3}, noise {noise:.3}, from frame to frame {change:.3}", column + 1);
        assert!((mean - (column + 1) as f32 / 5.0).abs() < 0.08 && noise < 0.15 && change < 0.05);
    }
    assert!(got[1][..160 * 320].iter().all(|w| w & 0xff00 == 0x5a00), "the engine's own bits stay");
    assert!(got[1][160 * 320..].iter().all(|w| [0, 255].contains(w)), "nothing was traced there");
    assert_eq!(pixels, 320 * 160);
    d.quiet();
}

#[test]
#[ignore = "needs a Radeon RX 9000 and AMD's FidelityFX libraries (`LARP_FSR_PATH` names their folder)"]
fn regeneration_cleans_indirect_light() {
    use crate::render::regeneration::soft::Part;
    let mut d = Desk::new("soft light", &[], &[]).expect("a card");
    let first = Box::leak(Box::new([0u64; 0x100])).as_ptr() as usize;
    // A near wall with dim light, a far one with strong light from a column no sample is on, and the sky.
    let light = |x: u32, y: u32, n: u32| {
        let v = 2.0 * chance(x as usize, y as usize, n);
        let c = if x < 322 { [0.05, 0.1, 0.05] } else { [0.4, 0.3, 0.2] }.map(|c: f32| (c * v * 256.0) as u32);
        0x8000_0000 | c[0] | c[1] << 9 | c[2] << 18
    };
    let (got, pixels) = soft(&mut d, Part::Light, 34, first, |x, y| if y >= 320 { 0.0 } else if x < 322 { 0.05 } else { 0.01 }, light);
    let green = |w: u32| (w >> 9 & 511) as f32 * 2f32.powi((w >> 27) as i32 - 24);
    let of = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| spread(&y.flat_map(|y| x.clone().map(move |x| y * 640 + x)).map(|i| green(got[1][i])).collect::<Vec<_>>());
    let ([near, far], sky) = ([of(40..280, 40..280), of(360..600, 40..280)], of(40..280, 330..375));
    let edges = [of(310..322, 50..270)[0], of(322..334, 50..270)[0]];
    println!("near {near:?}, far {far:?}, edges {edges:?}, sky {sky:?}, {pixels} pixels");
    assert!((near[0] / 0.1 - 1.0).abs() < 0.15 && (far[0] / 0.3 - 1.0).abs() < 0.15);
    assert!(near[1] < 0.02 && far[1] < 0.06, "noise of 0.06 and 0.17 is gone");
    assert!((edges[0] / near[0] - 1.0).abs() < 0.35 && (edges[1] / far[0] - 1.0).abs() < 0.35, "each stays on its surface");
    assert!((sky[1] - 0.0577).abs() < 0.01, "the sky is not touched");
    assert_eq!(pixels, 640 * 320);
    d.quiet();
}
