//! Frame generation and Reflex on the card, with a window on the screen for some seconds: how many frames it shows for each of ours.
use std::sync::atomic::Ordering::*;
use std::time::Duration;

use windows::Win32::UI::WindowsAndMessaging::{WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_VISIBLE};

use super::*;
use crate::render::{card, framegen, reflex, streamline};

fn seen([width, height]: [u32; 2]) -> Option<usize> {
    let how = WS_EX_NOACTIVATE | WS_EX_TOPMOST;
    // SAFETY: as `hidden`.
    unsafe { CreateWindowExW(how, w!("STATIC"), w!("frame generation test"), WS_POPUP | WS_VISIBLE, 0, 0, width as i32, height as i32, None, None, None, None) }
        .ok()
        .map(|w| w.0 as usize)
}

/// Fills a target that is at home with one colour, in a list that is open.
unsafe fn clear(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, tex: &Tex, format: i32, colour: [f32; 4], rect: Option<RECT>) {
    unsafe {
        let heap: ID3D12DescriptorHeap =
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() }).unwrap();
        let at = heap.GetCPUDescriptorHandleForHeapStart();
        let desc = D3D12_RENDER_TARGET_VIEW_DESC { Format: DXGI_FORMAT(format), ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D, ..Default::default() };
        device.CreateRenderTargetView(&tex.resource, Some(&desc), at);
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_RENDER_TARGET);
        list.ClearRenderTargetView(at, &colour, rect.as_ref().map(std::slice::from_ref));
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COMMON);
    }
}

extern "system" fn updates(_: usize) -> usize {
    framegen_turns();
    std::thread::sleep(Duration::from_millis(12));
    7
}
fn framegen_turns() {
    reflex::built();
}

#[test]
#[ignore = "shows a window, and wants LARP_PC_STREAMLINE=1 and NVIDIA's files"]
fn the_window_shows_more_frames_than_there_are() {
    streamline::generate(Some(2.0));
    card::make().unwrap();
    assert!(framegen::on(), "{:?}", streamline::offered());
    let c = card::get().unwrap();
    let gpu = Gpu { device: c.device.clone(), queue: c.graphics.clone() };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), seen, |_| Vec::new()).unwrap();
    let (size, render) = ([1920u32, 1080], [1280u32, 720]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let (scene, over) = (0x100usize, 0x200usize);
    let picture = textures.of(scene, &shape(size, 28, 5)).unwrap();
    let interface = textures.of(over, &shape(size, 28, 5)).unwrap();
    let depth = textures.of(0x300, &shape(render, 40, 2)).unwrap();
    let motion = textures.of(0x400, &shape(render, 34, 5)).unwrap();
    reflex::TICKS.store(updates as *const () as usize, Release);
    let began = Instant::now();
    let mut n = 0;
    while began.elapsed() < Duration::from_secs(6) {
        n += 1;
        assert_eq!(reflex::tick(1), 7);
        reflex::posted(0);
        reflex::submits();
        let mut copies = None;
        gpu.run(|list| unsafe {
            let x = (n * 8 % 1600) as i32;
            clear(&gpu.device, list, &picture, 28, [0.1, 0.2, 0.3, 1.0], None);
            clear(&gpu.device, list, &picture, 28, [0.9, 0.6, 0.1, 1.0], Some(RECT { left: x, top: 400, right: x + 200, bottom: 600 }));
            clear(&gpu.device, list, &interface, 28, [0.0; 4], None);
            clear(&gpu.device, list, &interface, 28, [0.0, 0.5, 0.0, 1.0], Some(RECT { left: 40, top: 40, right: 240, bottom: 100 }));
            clear(&gpu.device, list, &motion, 34, [-8.0 / 1.5, 0.0, 0.0, 0.0], None);
            copies = Some(framegen::copies(list, &depth.resource, &motion.resource).unwrap());
        });
        let said = framegen::Said {
            render,
            motion_size: render,
            motion_scale: [1.0, 1.0],
            jitter: [0.0; 2],
            reset: n == 1,
            planes: [1000.0, 0.1],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        };
        framegen::recorded(n, copies.unwrap(), said);
        framegen::went(n);
        let planes = [plane(&scene, 0), plane(&over, 0)];
        // SAFETY: pictures of the test's, there for the call.
        unsafe { screen.show(2, planes.as_ptr()) };
    }
    println!("{n} frames in {:.1} s\n{}\n{}\n{}", began.elapsed().as_secs_f64(), framegen::line().unwrap(), reflex::line().unwrap(), screen.line());
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
    let shown = streamline::shown_each();
    println!("shown for the last: {shown}");
    assert_eq!(shown, streamline::count() + 1);
}

/// A square that goes 16 pixels to the right with every frame: in the picture between two it is half way, and the interface is where it was.
#[test]
#[ignore = "shows a window, and wants LARP_FSR_PATH"]
fn fsr_puts_a_picture_half_way_between_two() {
    half_way(false);
}

/// The same on the compute queue.
#[test]
#[ignore = "shows a window, and wants LARP_FSR_PATH"]
fn fsr_puts_a_picture_half_way_between_two_beside() {
    half_way(true);
}

fn half_way(beside: bool) {
    use crate::render::fsrfg;
    fsrfg::beside(beside);
    crate::upscaler::ffx::prepare().unwrap();
    card::make().unwrap();
    fsrfg::whose(Some(2.0));
    fsrfg::generate(Some(1.0));
    assert!(fsrfg::on() && framegen::on());
    let c = card::get().unwrap();
    let gpu = Gpu { device: c.device.clone(), queue: c.graphics.clone() };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), seen, |_| Vec::new()).unwrap();
    let (size, render) = ([1920u32, 1080], [1280u32, 720]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let (scene, over) = (0x100usize, 0x200usize);
    let picture = textures.of(scene, &shape(size, 28, 5)).unwrap();
    let interface = textures.of(over, &shape(size, 28, 5)).unwrap();
    let depth = textures.of(0x300, &shape(render, 40, 2)).unwrap();
    let motion = textures.of(0x400, &shape(render, 34, 5)).unwrap();
    let began = Instant::now();
    let frames = 90u64;
    for n in 1..=frames {
        let x = 100 + n as i32 * 16;
        let mut copies = None;
        gpu.run(|list| unsafe {
            clear(&gpu.device, list, &picture, 28, [0.1, 0.2, 0.3, 1.0], None);
            clear(&gpu.device, list, &picture, 28, [0.9, 0.6, 0.1, 1.0], Some(RECT { left: x, top: 400, right: x + 200, bottom: 600 }));
            clear(&gpu.device, list, &interface, 28, [0.0; 4], None);
            clear(&gpu.device, list, &interface, 28, [0.0, 0.5, 0.0, 1.0], Some(RECT { left: 40, top: 40, right: 240, bottom: 100 }));
            clear(&gpu.device, list, &motion, 34, [0.0; 4], None);
            let at = |v: i32| (v as f32 / 1.5) as i32;
            clear(&gpu.device, list, &motion, 34, [-16.0 / 1.5, 0.0, 0.0, 0.0], Some(RECT { left: at(x), top: at(400), right: at(x + 200), bottom: at(600) }));
            copies = Some(framegen::copies(list, &depth.resource, &motion.resource).unwrap());
        });
        let said = framegen::Said {
            render,
            motion_size: render,
            motion_scale: [1.0, 1.0],
            jitter: [0.0; 2],
            reset: n == 1,
            planes: [1000.0, 0.1],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        };
        framegen::recorded_standing(n, copies.unwrap(), said);
        framegen::went(n);
        let planes = [plane(&scene, 0), plane(&over, 0)];
        // SAFETY: pictures of the test's, there for the call.
        unsafe { screen.show(2, planes.as_ptr()) };
        std::thread::sleep(Duration::from_millis(12));
    }
    shown(&screen);
    println!("{:.1} s\n{:?}\n{}", began.elapsed().as_secs_f64(), framegen::line(), screen.line());
    assert_eq!(lock(&screen.0).beside.is_some(), beside);
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
    let two = finished(&gpu, &screen, 2);
    let left = |s: &Shot| (0..size[0]).find(|&x| eight(at(s, x, 500))[0] > 128).expect("a square");
    let (between, newest) = (left(&two[0]) as i32, left(&two[1]) as i32);
    println!("the square begins at {between}, and at {newest} in the engine's");
    assert_eq!(newest, 100 + frames as i32 * 16);
    assert!((newest - 8 - between).abs() <= 3);
    assert!(near(eight(at(&two[0], 100, 70)), eight(at(&two[1], 100, 70)), 1), "the interface is the same");
    let made = framegen::line().unwrap();
    assert!([frames - 1, 2 * (frames - 1)].iter().any(|n| made.contains(&format!(" {n} pictures made"))), "{made}");
}

/// Depth and stencil in a rectangle, or everywhere, of a texture that is at home.
unsafe fn clear_depth(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, tex: &Tex, depth: f32, stencil: u8, rect: Option<RECT>) {
    unsafe {
        let heap: ID3D12DescriptorHeap =
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV, NumDescriptors: 1, ..Default::default() }).unwrap();
        let at = heap.GetCPUDescriptorHandleForHeapStart();
        let desc = D3D12_DEPTH_STENCIL_VIEW_DESC { Format: DXGI_FORMAT_D32_FLOAT_S8X24_UINT, ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D, ..Default::default() };
        device.CreateDepthStencilView(&tex.resource, Some(&desc), at);
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        let rects: Vec<RECT> = rect.into_iter().collect();
        list.ClearDepthStencilView(at, D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, depth, stencil, Some(&rects));
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_DEPTH_WRITE, D3D12_RESOURCE_STATE_COMMON);
    }
}

/// A chase camera: the car stays where it is on the screen and the road streams under it. FSR 3.1 drags the car's colour over the road beside it
/// ([`crate::render::fgcar`]); with `LARP_FG_CAR_FIX=0` this says how much.
#[test]
#[ignore = "shows a window, and wants LARP_FSR_PATH and LARP_FSR_FG_VERSION=3.1"]
fn a_still_car_leaves_no_colour_on_the_road() {
    use crate::render::fsrfg;
    fsrfg::beside(std::env::var("AO_LADO").is_ok());
    crate::upscaler::ffx::prepare().unwrap();
    card::make().unwrap();
    fsrfg::whose(Some(2.0));
    fsrfg::generate(Some(1.0));
    assert!(fsrfg::on() && framegen::on());
    let c = card::get().unwrap();
    let gpu = Gpu { device: c.device.clone(), queue: c.graphics.clone() };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), seen, |_| Vec::new()).unwrap();
    let (size, render) = ([1920u32, 1080], [1280u32, 720]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let (scene, over) = (0x100usize, 0x200usize);
    let picture = textures.of(scene, &shape(size, 28, 5)).unwrap();
    let interface = textures.of(over, &shape(size, 28, 5)).unwrap();
    let depth = textures.of(0x300, &shape(render, 19, 2)).unwrap();
    let motion = textures.of(0x400, &shape(render, 34, 5)).unwrap();
    let (car, step) = (RECT { left: 780, top: 660, right: 1140, bottom: 900 }, std::env::var("PASSO").ok().and_then(|v| v.parse().ok()).unwrap_or(24i32));
    // What the engine marks and moves as the car ends above its lower edge, and its shadow is the road's: both stay with the car all the same.
    let (edge, shadow) = (RECT { top: 900, bottom: 912, ..car }, RECT { top: 912, bottom: 936, ..car });
    let small = |r: RECT| RECT { left: r.left * 2 / 3, top: r.top * 2 / 3, right: r.right * 2 / 3, bottom: r.bottom * 2 / 3 };
    let frames = 60u64;
    for n in 1..=frames {
        let mut copies = None;
        gpu.run(|list| unsafe {
            clear(&gpu.device, list, &picture, 28, [0.25, 0.25, 0.25, 1.0], None);
            // (Marks on the road, all different, so that each has one place to be found at.)
            for k in -40..12i32 {
                let y = k * 90 + n as i32 * step;
                if y + 40 > 0 && y < 1080 {
                    let shade = 0.35 + 0.05 * (k.rem_euclid(9)) as f32;
                    let left = 200 + 37 * k.rem_euclid(5);
                    clear(&gpu.device, list, &picture, 28, [shade, shade, shade, 1.0], Some(RECT { left, top: y.max(0), right: 1700 - left / 2, bottom: (y + 40).min(1080) }));
                }
            }
            clear(&gpu.device, list, &picture, 28, [0.02, 0.02, 0.02, 1.0], Some(shadow));
            clear(&gpu.device, list, &picture, 28, [0.9, 0.05, 0.05, 1.0], Some(edge));
            clear(&gpu.device, list, &picture, 28, [0.9, 0.05, 0.05, 1.0], Some(car));
            clear(&gpu.device, list, &interface, 28, [0.0; 4], None);
            clear(&gpu.device, list, &motion, 34, [0.0, -step as f32 / 1.5, 0.0, 0.0], None);
            clear(&gpu.device, list, &motion, 34, [0.0; 4], Some(small(car)));
            // (What could be given in place of the road's motion: the car's, for its lower edge and its shadow.)
            if std::env::var("MOVIMENTO_CERTO").is_ok() {
                clear(&gpu.device, list, &motion, 34, [0.0; 4], Some(small(edge)));
                clear(&gpu.device, list, &motion, 34, [0.0; 4], Some(small(shadow)));
            }
            clear_depth(&gpu.device, list, &depth, 0.004, 0, None);
            clear_depth(&gpu.device, list, &depth, 0.02, 0x42, Some(small(car)));
            copies = Some(framegen::copies(list, &depth.resource, &motion.resource).unwrap());
        });
        let said = framegen::Said {
            render,
            motion_size: render,
            motion_scale: [1.0, 1.0],
            jitter: [0.0; 2],
            reset: n == 1,
            planes: [1000.0, 0.1],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        };
        framegen::recorded_standing(n, copies.unwrap(), said);
        framegen::went(n);
        let planes = [plane(&scene, 0), plane(&over, 0)];
        // SAFETY: pictures of the test's, there for the call.
        unsafe { screen.show(2, planes.as_ptr()) };
        std::thread::sleep(Duration::from_millis(12));
    }
    shown(&screen);
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
    let two = finished(&gpu, &screen, 2);
    let red = |p: [i32; 3]| p[0] - p[1].max(p[2]);
    // What is wrong of the road within 150 pixels of the car, against the picture half way as it should be.
    let road = |x: i32, y: i32, back: i32| {
        let at = y - (frames as i32 * step - back);
        let k = at.div_euclid(90);
        let left = 200 + 37 * k.rem_euclid(5);
        let on = at.rem_euclid(90) < 40 && x >= left && x < 1700 - left / 2;
        if on { ((0.35 + 0.05 * k.rem_euclid(9) as f32) * 255.0) as i32 } else { 64 }
    };
    // (Far from the car, by how much of the step the road lies behind the newest picture.)
    let phase = (-8..=14).map(|e| e * step / 8).min_by_key(|&back| (0..1080).filter(|&y| (eight(at(&two[0], 600, y as u32))[1] - road(600, y, back)).abs() > 24).count());
    println!("the road is {phase:?} of {step} behind");
    // Places where the picture is not as it should be: of the car's lower edge and shadow, and of the road round them.
    let holds = |r: RECT, x: i32, y: i32, by: i32| x >= r.left - by && x < r.right + by && y >= r.top - by && y < r.bottom + by;
    let far = |c: [i32; 3], of: [i32; 3]| c.iter().zip(of).any(|(a, b)| (a - b).abs() > 32);
    let (mut under, mut smeared, mut wrong) = (0, 0, 0);
    for y in car.top - 150..1080.min(shadow.bottom + 100) {
        for x in car.left - 150..car.right + 150 {
            let c = eight(at(&two[0], x as u32, y as u32));
            let it = [(edge, [230, 13, 13]), (shadow, [5; 3])].into_iter().find(|(r, _)| holds(*r, x, y, -2));
            if let Some((_, of)) = it {
                under += i32::from(far(c, of));
            } else if ![car, edge, shadow].iter().any(|r| holds(*r, x, y, 3)) {
                smeared += i32::from(red(c) > 24);
                wrong += i32::from(far(c, [road(x, y, step / 2); 3]));
            }
        }
    }
    if let Ok(path) = std::env::var("RETRATO") {
        let mut out = b"P6 960 540 255\n".to_vec();
        for y in 0..540u32 {
            for x in 0..960u32 {
                out.extend(eight(at(&two[0], 480 + x, 520 + y)).map(|v| v as u8));
            }
        }
        std::fs::write(path, out).unwrap();
    }
    println!("{:?}; wrong under the car: {under}; its colour on the road: {smeared}; road that is wrong: {wrong}", framegen::line());
    if !std::env::var("LARP_FG_CAR_FIX").is_ok_and(|v| v == "0") {
        assert!(under + smeared < 1000, "{under} {smeared}");
    }
}

/// The same as it is in the game at night: a dark car the camera follows, the road under it as the camera sees it, and a light under the car that goes
/// with it. What is wrong is the car's dark colour in that light, where there is only road. `VELOCIDADE`: metres a frame.
#[test]
#[ignore = "shows a window, and wants LARP_FSR_PATH"]
fn a_car_at_night_is_not_drawn_on_the_road_once_more() {
    use crate::render::fsrfg;
    crate::upscaler::ffx::prepare().unwrap();
    card::make().unwrap();
    fsrfg::whose(Some(2.0));
    fsrfg::generate(Some(1.0));
    let c = card::get().unwrap();
    let gpu = Gpu { device: c.device.clone(), queue: c.graphics.clone() };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), seen, |_| Vec::new()).unwrap();
    let (size, render) = ([1920u32, 1080], [1280u32, 720]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let (scene, over) = (0x100usize, 0x200usize);
    let picture = textures.of(scene, &shape(size, 28, 5)).unwrap();
    let interface = textures.of(over, &shape(size, 28, 5)).unwrap();
    let depth = textures.of(0x300, &shape(render, 19, 2)).unwrap();
    let motion = textures.of(0x400, &shape(render, 34, 5)).unwrap();
    let number = |name: &str, or: f32| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let speed = number("VELOCIDADE", 0.8);
    // The part of the car's lower edge that the engine does not mark.
    let strip = number("TIRA", 8.0) as i32;
    // How far it goes up and down on its springs.
    let sways = number("BALANCO", 0.0);
    let car = RECT { left: 700, top: 600, right: 1220, bottom: 900 };
    // Pixels to a metre a metre away; the camera is 1.6 metres above the road and looks straight ahead.
    let focal = 540.0 / 0.5f32.tan();
    let away = |y: f32| 1.6 * focal / (y - 540.0);
    let row = |z: f32| 540.0 + 1.6 * focal / z;
    let kept = |z: f32| 0.1 * (1000.0 - z) / (z * 999.9);
    let small = |r: RECT| RECT { left: r.left * 2 / 3, top: r.top * 2 / 3, right: r.right * 2 / 3, bottom: r.bottom * 2 / 3 };
    let light = |y: i32| (1.0 - ((y - 945).abs() as f32 / 110.0)).max(0.05) * 0.8;
    let frames = 24u64;
    for n in 1..=frames {
        let ahead = speed * n as f32;
        let up = |n: u64| (sways * (n as f32 * 1.3).sin()).round() as i32;
        let lower = |r: RECT| RECT { top: r.top + up(n), bottom: r.bottom + up(n), ..r };
        let mut copies = None;
        gpu.run(|list| unsafe {
            clear(&gpu.device, list, &picture, 28, [0.015, 0.015, 0.02, 1.0], None);
            for y in (car.bottom..1080).step_by(4) {
                let z = away(y as f32 + 2.0);
                for x in (car.left..car.right).step_by(20) {
                    let across = (x as f32 + 10.0 - 960.0) * z / focal;
                    let (i, k) = ((across / 0.12).floor() as i64, ((z + ahead) / 0.25).floor() as i64);
                    let some = (i.wrapping_mul(73_856_093) ^ k.wrapping_mul(19_349_663)).wrapping_mul(2_654_435_761).rem_euclid(1000) as f32 / 1000.0;
                    let line = (0.0..0.14).contains(&across);
                    let blue = light(y) * (0.7 + 0.3 * some);
                    let of = if line { [light(y) * 0.7, light(y) * 0.8, light(y) * 1.2, 1.0] } else { [blue * 0.08, blue * 0.12, blue, 1.0] };
                    clear(&gpu.device, list, &picture, 28, of, Some(RECT { left: x, top: y, right: x + 20, bottom: y + 4 }));
                }
            }
            clear(&gpu.device, list, &picture, 28, [0.02, 0.02, 0.03, 1.0], Some(lower(RECT { bottom: car.bottom + strip, ..car })));
            clear(&gpu.device, list, &interface, 28, [0.0; 4], None);
            clear(&gpu.device, list, &motion, 34, [0.0; 4], None);
            clear_depth(&gpu.device, list, &depth, 0.0, 0, None);
            for y in 362..720 {
                let z = away((y as f32 + 0.5) * 1.5);
                let it = RECT { left: 0, top: y, right: 1280, bottom: y + 1 };
                clear(&gpu.device, list, &motion, 34, [0.0, (row(z + speed) - row(z)) / 1.5, 0.0, 0.0], Some(it));
                clear_depth(&gpu.device, list, &depth, kept(z), 0, Some(it));
            }
            clear(&gpu.device, list, &motion, 34, [0.0, (up(n - 1) - up(n)) as f32 / 1.5, 0.0, 0.0], Some(small(lower(car))));
            clear_depth(&gpu.device, list, &depth, kept(3.7), 0x42, Some(small(lower(car))));
            copies = Some(framegen::copies(list, &depth.resource, &motion.resource).unwrap());
        });
        let said = framegen::Said {
            render,
            motion_size: render,
            motion_scale: [1.0, 1.0],
            jitter: [0.0; 2],
            reset: n == 1,
            planes: [1000.0, 0.1],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        };
        framegen::recorded_ahead(n, copies.unwrap(), said, ahead);
        framegen::went(n);
        let planes = [plane(&scene, 0), plane(&over, 0)];
        // SAFETY: pictures of the test's, there for the call.
        unsafe { screen.show(2, planes.as_ptr()) };
    }
    shown(&screen);
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
    let two = finished(&gpu, &screen, 2);
    let of = |x: i32, y: i32| eight(at(&two[0], x as u32, y as u32));
    if let Ok(path) = std::env::var("RETRATO") {
        let mut out = b"P6 960 540 255\n".to_vec();
        for y in 540..1080 {
            for x in 480..1440 {
                out.extend(of(x, y).map(|v| v as u8));
            }
        }
        std::fs::write(path, out).unwrap();
    }
    let places = (car.bottom + strip + sways as i32 + 6..1040).flat_map(|y| (car.left + 10..car.right - 10).map(move |x| (x, y)));
    let dark = places.filter(|&(x, y)| (of(x, y)[2] as f32) < light(y) * 255.0 * 0.45).count();
    println!("{:?}; wrong under the car at night: {dark}", framegen::line());
    if !std::env::var("LARP_FG_CAR_FIX").is_ok_and(|v| v == "0") {
        assert!(dark < 400, "{dark}");
    }
}
