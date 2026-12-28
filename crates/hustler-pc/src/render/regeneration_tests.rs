use super::*;

#[test]
fn the_engines_programs_are_known_by_their_numbers() {
    assert_eq!(At::of(Some(0x6338_1c32_50b2_87fa)), Some(At::Filter));
    assert_eq!(At::of(Some(0x7188_3e40_620a_567a)), Some(At::Resolve));
    assert_eq!(At::of(Some(0x4031_c6c0_5fa7_ec48)), Some(At::Whole));
    assert!(!wanted_at(At::Whole));
    assert_eq!(At::of(Some(0x9a33_a94e_2820_9a2f)), Some(At::Water));
    assert_eq!([At::of(Some(1)), At::of(None)], [None, None]);
}

#[test]
fn a_little_water_rests_and_comes_back_only_with_more() {
    let size = [1488, 832];
    assert!(rests(false, 0, size) && rests(false, 200, size) && !rests(false, 700, size));
    assert!(rests(true, 1000, size) && !rests(true, 1300, size));
}

#[test]
fn the_camera_loses_its_jitter_and_keeps_where_it_was() {
    let now = Camera::of(&view_words([10.0, 0.0, 0.0], [0.002, -0.004])).unwrap();
    let before = Camera::of(&view_words([9.0, 0.0, 0.0], [0.0, 0.0])).unwrap();
    assert_eq!(now.projection[2][..2], [0.0, 0.0]);
    assert_eq!((now.jitter, now.delta(&before)), ([-0.002, 0.004], [-1.0, 0.0, 0.0]));
    assert!(!now.cut(&before));
    assert!(now.cut(&Camera::of(&view_words([90.0, 0.0, 0.0], [0.0, 0.0])).unwrap()));
}

#[test]
fn performance_runs_at_half_and_quality_does_until_it_is_made() {
    let whole = Shape { size: [1281, 720], traced: [640, 360], compute: false, half: false, water: false };
    let half = Shape { half: true, ..whole };
    assert_eq!((whole.inner(), half.inner()), ([1281, 720], [641, 360]));
    assert!(whole.serves(&half) && half.serves(&whole) && !whole.serves(&Shape { size: [1280, 720], ..half }));
}

/// Three metres over still water: near the eye the denoiser's light is taken, and far off, where a pixel has whole waves in it, the engine's own.
#[test]
#[ignore = "needs a card"]
fn far_water_keeps_the_engines_reflections() {
    let gpu = crate::render::testgpu::Gpu::get().expect("a card");
    let device = &gpu.device;
    let shape = Shape { size: [64, 832], traced: [64, 832], compute: false, half: false, water: true };
    let [w, h] = shape.size;
    let camera = Camera::of(&view_words([0.0; 3], [0.0; 2])).unwrap();
    let away = |y: u32| 3.0 * (16.0 / 9.0) / ((2 * y + 1) as f32 / h as f32 - 1.0);
    let fill = |of: &dyn Fn(u32, u32) -> Vec<u8>| -> Vec<u8> { (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| of(x, y)).collect() };
    // Halves of numbers that are 0 or from 2^-14 up.
    let half = |v: f32| if v == 0.0 { 0u16 } else { ((v.to_bits() >> 13) - (112 << 10)) as u16 };
    let whole = |v: u16| if v == 0 { 0.0 } else { f32::from_bits((u32::from(v) + (112 << 10)) << 13) };
    let halves = |v: f32| [v, v, v, 1.0].iter().flat_map(|&v| half(v).to_le_bytes()).collect::<Vec<_>>();
    // The engine's own by turns 0 and 2, the denoiser's 1.
    let own = |x: u32, y: u32| if (x + y) % 2 == 0 { 0.0 } else { 2.0 };
    let given = [
        (0, DEPTH, fill(&|_, y| if y > h / 2 { 0.1 / away(y) } else { 0.0f32 }.to_le_bytes().to_vec())),
        (1, RAW, fill(&|_, _| halves(0.5))),
        (2, SURFACE, fill(&|_, _| vec![0, 8, 128, 13])),
        (4, RAW, fill(&|_, _| halves(1.0))),
        (7, RAW, fill(&|x, y| halves(own(x, y)))),
    ];
    let passes = Passes::new(device, true).unwrap();
    let counts = Counts::new(device).unwrap();
    let turn = passes.turn();
    let table = passes.table(device, turn, 0);
    let common = |of: &ID3D12Resource, back: bool| {
        let (from, to) = if back { (D3D12_RESOURCE_STATE_COMMON, READ) } else { (READ, D3D12_RESOURCE_STATE_COMMON) };
        // SAFETY: an open list and a texture of ours.
        gpu.run(|l| unsafe { l.ResourceBarrier(&[transition(of, from, to)]) });
    };
    let mut kept = Vec::new();
    for (n, format, bytes) in given {
        let t = texture(device, shape.size, format).unwrap();
        common(&t, false);
        gpu.write_texture(&t, format.0 as u32, shape.size, &bytes);
        common(&t, true);
        table.read(n, Some(&t), format);
        kept.push(t);
    }
    let out = texture(device, shape.size, RAW).unwrap();
    table.write(4, Some(&out), RAW);
    let mut constants = vec![0u8; BUFFERS_EACH as usize];
    let mut put = |at: usize, v: f32| constants[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(0, 1.0);
    for row in [2, 5] {
        put(512 + 16 * row, w as f32);
        put(516 + 16 * row, h as f32);
    }
    gpu.write_buffer(&passes.constants, turn as u64 * BUFFERS_EACH, &constants);
    let words = camera.words(&camera, &shape, 1, 2 | 128);
    gpu.run(|l| run(l, (&passes, &counts), &passes.apply, &table, &words, shape.size, turn, &[&out]));
    common(&out, false);
    let made = gpu.read_texture(&out, RAW.0 as u32, shape.size, 8);
    let light = |x: u32, y: u32| whole(u16::from_le_bytes(made[((y * w + x) * 8) as usize..][..2].try_into().unwrap()));
    // What is left of the engine's pattern: 1 all of it, 0 the denoiser's alone.
    let left = |y: u32| (8..w - 8).map(|x| (light(x, y) - 1.0).abs()).sum::<f32>() / (w - 16) as f32;
    let row = |metres: f32| (h / 2 + 1..h).min_by(|&a, &b| (away(a) - metres).abs().total_cmp(&(away(b) - metres).abs())).unwrap();
    let seen = [8.0, 12.0, 20.0, 30.0, 60.0, 200.0].map(|m| (m, left(row(m))));
    println!("how much of the engine's own is left, by metres: {seen:.2?}");
    assert!(seen[0].1 < 0.02 && seen[1].1 < 0.02, "near water is not cleaned any more");
    assert!(seen[4].1 > 0.98 && seen[5].1 > 0.98, "far water is the denoiser's");
    assert!(seen.windows(2).all(|p| p[0].1 <= p[1].1 + 0.01), "it does not go over by and by");
}

/// The camera's words as the engine has them: reversed depth without an end, looking down -z.
pub(crate) fn view_words(position: [f32; 3], jitter: [f32; 2]) -> Vec<u32> {
    let mut m = [0f32; 120];
    for n in 0..4 {
        (m[n * 5], m[32 + n * 5]) = (1.0, 1.0);
    }
    (m[16], m[21], m[27], m[30]) = (1.0, 16.0 / 9.0, -1.0, 0.1);
    (m[24], m[25]) = (jitter[0], jitter[1]);
    // What is added to a point of the world to see it from the eye.
    m[48..51].copy_from_slice(&position.map(|p| -p));
    m.map(f32::to_bits).to_vec()
}

// For the test that has a card (`upscale_tests.rs`), where nobody waits for one that is made on another thread.
pub(crate) fn now(frame: u64) -> Now {
    Now { frame, generation: 1 }
}

pub(crate) fn start(device: &ID3D12Device, size: [u32; 2], traced: [u32; 2], half: bool) {
    READY.get_or_init(|| begin(device)).as_ref().expect("Ray Regeneration");
    end();
    HALF.store(half, Relaxed);
    let made = create(device, Shape { size, traced, compute: false, half, water: false }).expect("a denoiser");
    lock(&STATES[0]).denoiser = Some(Arc::new(made));
}

pub(crate) use super::keep;

pub(crate) fn denoise(device: &ID3D12Device, now: Now, r: Resolve) -> Result<Option<Work>, String> {
    super::denoise(device, now, false, r)
}

pub(crate) fn state() -> (Option<u32>, Option<String>, Option<String>) {
    let s = lock(&STATES[0]);
    let (pixels, failed) = (s.pixels, s.failed.clone());
    drop(s);
    (pixels, failed, line())
}

pub(crate) fn end() {
    let_go(Kind::Surfaces);
    frame(|_| true);
}
