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
