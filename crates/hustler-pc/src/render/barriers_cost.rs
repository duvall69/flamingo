//! Times for people: what the kinds of barriers cost on this card (a measurement, not a test of anything).
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::pipelines::tests::compiled;
use super::testgpu::{Gpu, committed};

const EACH: u32 = 400;

fn signature(device: &ID3D12Device) -> ID3D12RootSignature {
    let p = |kind, register| D3D12_ROOT_PARAMETER {
        ParameterType: kind,
        Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: register, RegisterSpace: 0 } },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let all = [p(D3D12_ROOT_PARAMETER_TYPE_UAV, 0)];
    let desc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 1, pParameters: all.as_ptr(), ..Default::default() };
    let mut blob: Option<ID3DBlob> = None;
    // SAFETY: the description lives for the call; the blob is read while it is held.
    unsafe {
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).unwrap();
        let blob = blob.unwrap();
        device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize())).unwrap()
    }
}

fn texture(device: &ID3D12Device, format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC1 {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: 2560,
        Height: 1440,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    let mut r: Option<ID3D12Resource> = None;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let device: ID3D12Device10 = windows::core::Interface::cast(device).unwrap();
    // SAFETY: a plain creation.
    unsafe { device.CreateCommittedResource3(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_BARRIER_LAYOUT_COMMON, None, None, None, &mut r) }.unwrap();
    r.unwrap()
}

type Way = (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS, D3D12_BARRIER_LAYOUT);

/// Several textures in one call, with a barrier for everything or without.
fn some(list: &ID3D12GraphicsCommandList7, from: Way, to: Way, textures: &[ID3D12Resource], global: bool) {
    let g = D3D12_GLOBAL_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_ALL,
        SyncAfter: D3D12_BARRIER_SYNC_ALL,
        AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
        AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
    };
    let of = |t: &ID3D12Resource| D3D12_TEXTURE_BARRIER {
        SyncBefore: from.0,
        SyncAfter: to.0,
        AccessBefore: from.1,
        AccessAfter: to.1,
        LayoutBefore: from.2,
        LayoutAfter: to.2,
        // SAFETY: lent for the call.
        pResource: unsafe { std::mem::transmute_copy(t) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    };
    let these: Vec<_> = textures.iter().map(of).collect();
    let mut groups = Vec::new();
    if global {
        groups.push(D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &g } });
    }
    let (kind, n) = (D3D12_BARRIER_TYPE_TEXTURE, these.len() as u32);
    groups.push(D3D12_BARRIER_GROUP { Type: kind, NumBarriers: n, Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: these.as_ptr() } });
    // SAFETY: the descriptions live for the call.
    unsafe { list.Barrier(&groups) };
}

fn all(list: &ID3D12GraphicsCommandList7, from: Way, to: Way, texture: Option<&ID3D12Resource>, global: bool) {
    let g = D3D12_GLOBAL_BARRIER { SyncBefore: from.0, SyncAfter: to.0, AccessBefore: from.1, AccessAfter: to.1 };
    let t = texture.map(|t| D3D12_TEXTURE_BARRIER {
        SyncBefore: from.0,
        SyncAfter: to.0,
        AccessBefore: from.1,
        AccessAfter: to.1,
        LayoutBefore: from.2,
        LayoutAfter: to.2,
        // SAFETY: lent for the call.
        pResource: unsafe { std::mem::transmute_copy(t) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    });
    let mut groups = Vec::new();
    if global {
        groups.push(D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &g } });
    }
    if let Some(t) = &t {
        groups.push(D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_TEXTURE, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: t } });
    }
    // SAFETY: the descriptions live for the call.
    unsafe { list.Barrier(&groups) };
}

#[test]
#[ignore = "a measurement"]
fn what_barriers_cost() {
    let Some(gpu) = Gpu::get() else { return };
    let d = &gpu.device;
    let Some(code) = compiled(
        "cs_6_6",
        "RWStructuredBuffer<uint> o : register(u0); [numthreads(8, 8, 1)] void main(uint3 i : SV_DispatchThreadID) { uint v = i.x * 3 + i.y; [loop] for (uint n = 0; n < 24; n++) v = v * 1664525 + 1013904223; o[(i.x + i.y * 64) & 4095] = v; }",
    ) else {
        return;
    };
    let root = signature(d);
    // SAFETY: plain creations and lists of our own, run to their end; every barrier says what the texture is.
    unsafe {
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pso: ID3D12PipelineState = d.CreateComputePipelineState(&desc).unwrap();
        std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
        let buffer = committed(d, D3D12_HEAP_TYPE_DEFAULT, 65536, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let written = texture(d, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let target = texture(d, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        let depth = texture(d, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        let heap = |kind| -> ID3D12DescriptorHeap { d.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: 1, ..Default::default() }).unwrap() };
        let (rtv, dsv) = (heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV), heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV));
        let (rtv_at, dsv_at) = (rtv.GetCPUDescriptorHandleForHeapStart(), dsv.GetCPUDescriptorHandleForHeapStart());
        d.CreateRenderTargetView(&target, None, rtv_at);
        d.CreateDepthStencilView(&depth, None, dsv_at);
        let mut queries: Option<ID3D12QueryHeap> = None;
        d.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 }, &mut queries).unwrap();
        let queries = queries.unwrap();
        let times = committed(d, D3D12_HEAP_TYPE_DEFAULT, 16, D3D12_RESOURCE_FLAG_NONE);
        let rate = gpu.queue.GetTimestampFrequency().unwrap() as f64;

        use D3D12_BARRIER_ACCESS_COMMON as ANY;
        use D3D12_BARRIER_LAYOUT_COMMON as HOME;
        use D3D12_BARRIER_SYNC_ALL as ALL;
        const CS: D3D12_BARRIER_SYNC = D3D12_BARRIER_SYNC_COMPUTE_SHADING;
        const UAV: D3D12_BARRIER_ACCESS = D3D12_BARRIER_ACCESS_UNORDERED_ACCESS;
        const SRV: D3D12_BARRIER_ACCESS = D3D12_BARRIER_ACCESS_SHADER_RESOURCE;
        let both = D3D12_BARRIER_ACCESS(UAV.0 | SRV.0);
        let most = D3D12_BARRIER_ACCESS(UAV.0 | SRV.0 | D3D12_BARRIER_ACCESS_INDIRECT_ARGUMENT.0 | D3D12_BARRIER_ACCESS_CONSTANT_BUFFER.0);
        let shading = D3D12_BARRIER_SYNC(D3D12_BARRIER_SYNC_ALL_SHADING.0 | D3D12_BARRIER_SYNC_EXECUTE_INDIRECT.0);
        const WRITTEN: D3D12_BARRIER_LAYOUT = D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS;
        const READ: D3D12_BARRIER_LAYOUT = D3D12_BARRIER_LAYOUT_SHADER_RESOURCE;
        let nothing = |_: &ID3D12GraphicsCommandList7| {};
        let six: Vec<ID3D12Resource> = (0..6).map(|_| texture(d, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)).collect();
        let clears = D3D12_BARRIER_SYNC(D3D12_BARRIER_SYNC_ALL_SHADING.0 | D3D12_BARRIER_SYNC_CLEAR_UNORDERED_ACCESS_VIEW.0);
        const ANYONE: Way = (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON, D3D12_BARRIER_LAYOUT_COMMON);
        const RT: Way = (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET);
        let z = D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE;
        let zs: Way = (D3D12_BARRIER_SYNC_DEPTH_STENCIL, z, D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE);
        let readers: Way = (
            D3D12_BARRIER_SYNC(D3D12_BARRIER_SYNC_ALL_SHADING.0 | D3D12_BARRIER_SYNC_COPY.0),
            D3D12_BARRIER_ACCESS(SRV.0 | D3D12_BARRIER_ACCESS_COPY_SOURCE.0 | D3D12_BARRIER_ACCESS_COPY_DEST.0),
            HOME,
        );
        let ways: Vec<(&str, Box<dyn Fn(&ID3D12GraphicsCommandList7)>)> = vec![
            ("nothing between", Box::new(nothing)),
            ("everything for everything (ours today)", Box::new(|l| all(l, (ALL, ANY, HOME), (ALL, ANY, HOME), None, true))),
            ("compute writes for compute", Box::new(move |l| all(l, (CS, UAV, HOME), (CS, both, HOME), None, true))),
            ("compute writes for compute, all it reads", Box::new(move |l| all(l, (CS, UAV, HOME), (CS, most, HOME), None, true))),
            ("compute writes for all shading and indirect", Box::new(move |l| all(l, (CS, UAV, HOME), (shading, most, HOME), None, true))),
            ("all shading's writes for all shading and indirect", Box::new(move |l| all(l, (D3D12_BARRIER_SYNC_ALL_SHADING, UAV, HOME), (shading, most, HOME), None, true))),
            ("all shading's writes for everything", Box::new(move |l| all(l, (D3D12_BARRIER_SYNC_ALL_SHADING, UAV, HOME), (ALL, ANY, HOME), None, true))),
            ("a legacy barrier for writes", Box::new(|l| {
                let b = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
                l.ResourceBarrier(&[b]);
            })),
            ("a texture written and home again (ours today, two)", Box::new({
                let w = written.clone();
                move |l| {
                    all(l, (ALL, ANY, HOME), (ALL, ANY, WRITTEN), Some(&w), true);
                    all(l, (ALL, ANY, WRITTEN), (ALL, ANY, HOME), Some(&w), true);
                }
            })),
            ("a texture written and read, exactly (two)", Box::new({
                let w = written.clone();
                move |l| {
                    all(l, (CS, SRV, READ), (CS, UAV, WRITTEN), Some(&w), false);
                    all(l, (CS, UAV, WRITTEN), (CS, SRV, READ), Some(&w), false);
                }
            })),
            ("  the same, home for read", Box::new({
                let w = written.clone();
                move |l| {
                    all(l, (CS, SRV, HOME), (CS, UAV, WRITTEN), Some(&w), false);
                    all(l, (CS, UAV, WRITTEN), (CS, SRV, HOME), Some(&w), false);
                }
            })),
            ("  the same, home for read, any access", Box::new({
                let w = written.clone();
                move |l| {
                    all(l, (CS, ANY, HOME), (CS, UAV, WRITTEN), Some(&w), false);
                    all(l, (CS, UAV, WRITTEN), (CS, ANY, HOME), Some(&w), false);
                }
            })),
            ("  the same, exact layouts, waits for everything", Box::new({
                let w = written.clone();
                move |l| {
                    all(l, (ALL, SRV, READ), (ALL, UAV, WRITTEN), Some(&w), false);
                    all(l, (ALL, UAV, WRITTEN), (ALL, SRV, READ), Some(&w), false);
                }
            })),
            ("  the same, exact layouts, any access, everything", Box::new({
                let w = written.clone();
                move |l| {
                    all(l, (ALL, ANY, READ), (ALL, ANY, WRITTEN), Some(&w), false);
                    all(l, (ALL, ANY, WRITTEN), (ALL, ANY, READ), Some(&w), false);
                }
            })),
            ("  the same, direct queue's layouts, all shading", Box::new({
                let w = written.clone();
                let s = D3D12_BARRIER_SYNC_ALL_SHADING;
                let (r, u) = (D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_SHADER_RESOURCE, D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_UNORDERED_ACCESS);
                move |l| {
                    all(l, (s, SRV, r), (s, UAV, u), Some(&w), false);
                    all(l, (s, UAV, u), (s, SRV, r), Some(&w), false);
                }
            })),
            ("  the same, general read, all shading and copies", Box::new({
                let w = written.clone();
                let s = D3D12_BARRIER_SYNC(D3D12_BARRIER_SYNC_ALL_SHADING.0 | D3D12_BARRIER_SYNC_COPY.0);
                let a = D3D12_BARRIER_ACCESS(SRV.0 | D3D12_BARRIER_ACCESS_COPY_SOURCE.0);
                let r = D3D12_BARRIER_LAYOUT_GENERIC_READ;
                move |l| {
                    all(l, (s, a, r), (CS, UAV, WRITTEN), Some(&w), false);
                    all(l, (CS, UAV, WRITTEN), (s, a, r), Some(&w), false);
                }
            })),
            ("a target and home again (ours today, two)", Box::new({
                let t = target.clone();
                move |l| {
                    all(l, (ALL, ANY, HOME), (ALL, ANY, D3D12_BARRIER_LAYOUT_RENDER_TARGET), Some(&t), true);
                    all(l, (ALL, ANY, D3D12_BARRIER_LAYOUT_RENDER_TARGET), (ALL, ANY, HOME), Some(&t), true);
                }
            })),
            ("a target and read, exactly (two)", Box::new({
                let t = target.clone();
                let ps = D3D12_BARRIER_SYNC_PIXEL_SHADING;
                move |l| {
                    all(l, (ps, SRV, READ), (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET), Some(&t), false);
                    all(l, (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET), (ps, SRV, READ), Some(&t), false);
                }
            })),
            ("  the same, home for read", Box::new({
                let t = target.clone();
                let ps = D3D12_BARRIER_SYNC_PIXEL_SHADING;
                const RT: Way = (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET);
                move |l| {
                    all(l, (ps, SRV, HOME), RT, Some(&t), false);
                    all(l, RT, (ps, SRV, HOME), Some(&t), false);
                }
            })),
            ("  the same, home, any access, everything", Box::new({
                let t = target.clone();
                const RT: Way = (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET);
                move |l| {
                    all(l, (ALL, ANY, HOME), RT, Some(&t), false);
                    all(l, RT, (ALL, ANY, HOME), Some(&t), false);
                }
            })),
            ("NEW written: exact there, anyone at home, with the one for everything (two)", Box::new({
                let w = [written.clone()];
                move |l| {
                    some(l, ANYONE, (clears, UAV, WRITTEN), &w, true);
                    some(l, (clears, UAV, WRITTEN), ANYONE, &w, true);
                }
            })),
            ("NEW written: the same without the one for everything", Box::new({
                let w = [written.clone()];
                move |l| {
                    some(l, ANYONE, (clears, UAV, WRITTEN), &w, false);
                    some(l, (clears, UAV, WRITTEN), ANYONE, &w, false);
                }
            })),
            ("NEW written: readers and copies at home, without", Box::new({
                let w = [written.clone()];
                move |l| {
                    some(l, readers, (clears, UAV, WRITTEN), &w, false);
                    some(l, (clears, UAV, WRITTEN), readers, &w, false);
                }
            })),
            ("six targets, ours today (two)", Box::new({
                let t = six.clone();
                move |l| {
                    some(l, ANYONE, (ALL, ANY, D3D12_BARRIER_LAYOUT_RENDER_TARGET), &t, true);
                    some(l, (ALL, ANY, D3D12_BARRIER_LAYOUT_RENDER_TARGET), ANYONE, &t, true);
                }
            })),
            ("NEW six targets, with the one for everything", Box::new({
                let t = six.clone();
                move |l| {
                    some(l, ANYONE, RT, &t, true);
                    some(l, RT, ANYONE, &t, true);
                }
            })),
            ("NEW six targets, without", Box::new({
                let t = six.clone();
                move |l| {
                    some(l, ANYONE, RT, &t, false);
                    some(l, RT, ANYONE, &t, false);
                }
            })),
            ("NEW depth, with the one for everything (two)", Box::new({
                let t = [depth.clone()];
                move |l| {
                    some(l, ANYONE, zs, &t, true);
                    some(l, zs, ANYONE, &t, true);
                }
            })),
            ("NEW depth, without", Box::new({
                let t = [depth.clone()];
                move |l| {
                    some(l, ANYONE, zs, &t, false);
                    some(l, zs, ANYONE, &t, false);
                }
            })),
            ("depth and home again (ours today, two)", Box::new({
                let t = depth.clone();
                move |l| {
                    all(l, (ALL, ANY, HOME), (ALL, ANY, D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE), Some(&t), true);
                    all(l, (ALL, ANY, D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE), (ALL, ANY, HOME), Some(&t), true);
                }
            })),
        ];
        // The exact ways begin and end in another layout than home.
        let around = |l: &ID3D12GraphicsCommandList7, name: &str, there: bool| {
            let (t, other) = if name.starts_with("a texture written and read") || name.contains("exact layouts") {
                (&written, READ)
            } else if name.contains("direct queue") {
                (&written, D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_SHADER_RESOURCE)
            } else if name.contains("general read") {
                (&written, D3D12_BARRIER_LAYOUT_GENERIC_READ)
            } else if name.starts_with("a target and read") {
                (&target, READ)
            } else {
                return;
            };
            let (from, to) = if there { (HOME, other) } else { (other, HOME) };
            all(l, (ALL, ANY, from), (ALL, ANY, to), Some(t), false);
        };
        for (what, groups) in [("one small group each", [1u32, 1]), ("64x64 groups each", [64, 64])] {
            println!("{EACH} dispatches of {what}:");
            let mut bare = 0.0;
            for (name, way) in &ways {
                let mut least = f64::MAX;
                for _ in 0..5 {
                    gpu.run(|l| {
                        around(l, name, true);
                        l.SetComputeRootSignature(&root);
                        l.SetPipelineState(&pso);
                        l.SetComputeRootUnorderedAccessView(0, buffer.GetGPUVirtualAddress());
                        all(l, (ALL, ANY, HOME), (ALL, ANY, HOME), None, true);
                        l.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                        for _ in 0..EACH {
                            way(l);
                            l.Dispatch(groups[0], groups[1], 1);
                        }
                        l.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                        around(l, name, false);
                        l.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &times, 0);
                    });
                    let t: Vec<u64> = gpu.read_buffer(&times, 0, 16).chunks(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
                    least = least.min((t[1] - t[0]) as f64 / rate * 1e6 / f64::from(EACH));
                }
                if bare == 0.0 {
                    bare = least;
                }
                println!("  {least:7.2} us ({:+6.2})  {name}", least - bare);
            }
        }
    }
    let said = gpu.complaints();
    println!("{} complaints{}", said.len(), said.first().map_or(String::new(), |s| format!(": {s}")));
}

/// What is behind something else the card refuses in whole tiles, as long as it still knows the greatest depth of each. Whether it still does after
/// what our lists do with a depth texture: time for layers that are all behind what was drawn first.
#[test]
#[ignore = "a measurement"]
fn whether_a_new_list_still_refuses_by_tiles() {
    let Some(gpu) = Gpu::get() else { return };
    let d = &gpu.device;
    let vs = "cbuffer c : register(b0) { float z; } float4 main(uint i : SV_VertexID) : SV_Position { float2 p = float2((i << 1) & 2, i & 2); return float4(p * float2(2, -2) + float2(-1, 1), z, 1); }";
    let ps = "float4 main(float4 p : SV_Position) : SV_Target { float v = p.x; [loop] for (uint n = 0; n < 16; n++) v = sin(v) + p.y; return v; }";
    let (Some(vs), Some(ps)) = (compiled("vs_6_6", vs), compiled("ps_6_6", ps)) else { return };
    const LAYERS: u32 = 300;
    const SIZE: (u32, u32) = (1706, 960);
    const HOME: Way = (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON, D3D12_BARRIER_LAYOUT_COMMON);
    const WRITES: Way = (D3D12_BARRIER_SYNC_DEPTH_STENCIL, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE, D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE);
    const READS: Way = (D3D12_BARRIER_SYNC_DEPTH_STENCIL, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_READ, D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_READ);
    const TARGET: Way = (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET);
    /// What happens between the first draw and the layers behind it.
    #[derive(Clone, Copy, PartialEq)]
    enum Between {
        Nothing,
        Home,
        Reads,
        OtherDepth,
        List,
        ListHome,
        CallHome,
        /// Not between: the first is drawn while the test goes the other way round, which is said to switch the tiles off.
        Turned,
        /// Not between: the layers are in front, and all of them are drawn (what it costs without any refusal).
        InFront,
    }
    use Between::*;
    // SAFETY: plain creations and lists of our own, run to their end; every barrier says what the texture is.
    unsafe {
        let p = [D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 1 } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        }];
        let desc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 1, pParameters: p.as_ptr(), ..Default::default() };
        let mut blob: Option<ID3DBlob> = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).unwrap();
        let blob = blob.unwrap();
        let root: ID3D12RootSignature = d.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize())).unwrap();
        let mut state = |test: D3D12_COMPARISON_FUNC| -> ID3D12PipelineState {
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
                VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr().cast(), BytecodeLength: vs.len() },
                PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps.as_ptr().cast(), BytecodeLength: ps.len() },
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, DepthClipEnable: true.into(), ..Default::default() },
                DepthStencilState: D3D12_DEPTH_STENCIL_DESC { DepthEnable: true.into(), DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL, DepthFunc: test, ..Default::default() },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                DSVFormat: DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            desc.RTVFormats[0] = DXGI_FORMAT_R16G16B16A16_FLOAT;
            desc.BlendState.RenderTarget[0].RenderTargetWriteMask = 15;
            let s = d.CreateGraphicsPipelineState(&desc).unwrap();
            std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
            s
        };
        let (greater, always) = (state(D3D12_COMPARISON_FUNC_GREATER), state(D3D12_COMPARISON_FUNC_LESS));
        let target = texture(d, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        let depths = [0, 1].map(|_| texture(d, DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL));
        let heap = |kind, n| -> ID3D12DescriptorHeap { d.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: n, ..Default::default() }).unwrap() };
        let (rtv, dsv) = (heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1), heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV, 2));
        let rtv_at = rtv.GetCPUDescriptorHandleForHeapStart();
        let step = d.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_DSV) as usize;
        let dsv_at = [0, 1].map(|k| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: dsv.GetCPUDescriptorHandleForHeapStart().ptr + k * step });
        d.CreateRenderTargetView(&target, None, rtv_at);
        for (depth, at) in depths.iter().zip(dsv_at) {
            d.CreateDepthStencilView(depth, Some(&D3D12_DEPTH_STENCIL_VIEW_DESC { Format: DXGI_FORMAT_D32_FLOAT_S8X24_UINT, ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D, ..Default::default() }), at);
        }
        let mut queries: Option<ID3D12QueryHeap> = None;
        d.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 }, &mut queries).unwrap();
        let queries = queries.unwrap();
        let times = committed(d, D3D12_HEAP_TYPE_DEFAULT, 16, D3D12_RESOURCE_FLAG_NONE);
        let rate = gpu.queue.GetTimestampFrequency().unwrap() as f64;
        let new_list = || -> (ID3D12CommandAllocator, ID3D12GraphicsCommandList7) {
            let a: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let l: ID3D12GraphicsCommandList = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).unwrap();
            (a, windows::core::Interface::cast(&l).unwrap())
        };
        let begins = |l: &ID3D12GraphicsCommandList7, pso: &ID3D12PipelineState| {
            l.SetGraphicsRootSignature(&root);
            l.SetPipelineState(pso);
            l.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            l.RSSetViewports(&[D3D12_VIEWPORT { Width: SIZE.0 as f32, Height: SIZE.1 as f32, MaxDepth: 1.0, ..Default::default() }]);
            l.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: SIZE.0 as i32, bottom: SIZE.1 as i32 }]);
            l.OMSetRenderTargets(1, Some(&rtv_at), false, Some(&dsv_at[0]));
        };
        let layer = |l: &ID3D12GraphicsCommandList7, z: f32| {
            l.SetGraphicsRoot32BitConstant(0, z.to_bits(), 0);
            l.DrawInstanced(3, 1, 0, 0);
        };
        println!("{LAYERS} layers of {}x{} behind one that is there:", SIZE.0, SIZE.1);
        for (name, between) in [
            ("nothing between", Nothing),
            ("nothing between, again", Nothing),
            ("home and back in the same list", Home),
            ("only read and back in the same list", Reads),
            ("another depth texture set for a draw", OtherDepth),
            ("a new list, the texture as it was", List),
            ("a new list, home and back (ours today)", ListHome),
            ("a new call, home and back", CallHome),
            ("the first drawn with the test the other way round", Turned),
            ("nothing refused: all in front of one another", InFront),
        ] {
            let mut all_times = Vec::new();
            for _ in 0..7 {
                let (a, first) = new_list();
                let (b, second) = new_list();
                let one = matches!(between, Nothing | Home | Reads | OtherDepth | Turned | InFront);
                all(&first, HOME, TARGET, Some(&target), false);
                some(&first, HOME, WRITES, &depths, false);
                let clear = if between == Turned { 1.0 } else { 0.0 };
                for at in dsv_at {
                    first.ClearDepthStencilView(at, D3D12_CLEAR_FLAG_DEPTH | D3D12_CLEAR_FLAG_STENCIL, clear, 0, None);
                }
                begins(&first, if between == Turned { &always } else { &greater });
                layer(&first, if between == InFront { 0.001 } else { 0.9 });
                match between {
                    Home | ListHome | CallHome => some(&first, WRITES, HOME, &depths[..1], false),
                    Reads => some(&first, WRITES, READS, &depths[..1], false),
                    OtherDepth => {
                        first.OMSetRenderTargets(1, Some(&rtv_at), false, Some(&dsv_at[1]));
                        layer(&first, 0.5);
                        first.OMSetRenderTargets(1, Some(&rtv_at), false, Some(&dsv_at[0]));
                    }
                    _ => {}
                }
                let l = if one { &first } else { &second };
                match between {
                    Home | ListHome | CallHome => some(l, HOME, WRITES, &depths[..1], false),
                    Reads => some(l, READS, WRITES, &depths[..1], false),
                    _ => {}
                }
                begins(l, &greater);
                l.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                for k in 0..LAYERS {
                    layer(l, if between == InFront { 0.002 + k as f32 / 400.0 } else { 0.5 - k as f32 / 1000.0 });
                }
                l.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                some(l, WRITES, HOME, &depths, false);
                all(l, TARGET, HOME, Some(&target), false);
                l.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &times, 0);
                first.Close().unwrap();
                second.Close().unwrap();
                let list = |l: &ID3D12GraphicsCommandList7| -> Option<ID3D12CommandList> { Some(windows::core::Interface::cast(l).unwrap()) };
                match between {
                    List | ListHome => gpu.queue.ExecuteCommandLists(&[list(&first), list(&second)]),
                    CallHome => {
                        gpu.queue.ExecuteCommandLists(&[list(&first)]);
                        gpu.queue.ExecuteCommandLists(&[list(&second)]);
                    }
                    _ => gpu.queue.ExecuteCommandLists(&[list(&first)]),
                }
                // (Waits for all of it.)
                let t: Vec<u64> = gpu.read_buffer(&times, 0, 16).chunks(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
                all_times.push((t[1] - t[0]) as f64 / rate * 1e6 / f64::from(LAYERS));
                drop((a, b));
            }
            all_times.sort_by(f64::total_cmp);
            println!("  {:7.2} us a layer (middle {:7.2})  {name}", all_times[0], all_times[3]);
        }
    }
    let said = gpu.complaints();
    println!("{} complaints{}", said.len(), said.first().map_or(String::new(), |s| format!(": {s}")));
}

/// What the end of one list and the beginning of the next cost, as many as a heavy frame has: in one list, in lists of one call, in the calls and
/// signals of a frame, and those with the clock's timestamps in each.
#[test]
#[ignore = "a measurement"]
fn what_lists_cost() {
    const LISTS: usize = 125;
    const CALLS: usize = 21;
    let Some(gpu) = Gpu::get() else { return };
    let d = &gpu.device;
    let Some(code) = compiled(
        "cs_6_6",
        "RWStructuredBuffer<uint> o : register(u0); [numthreads(8, 8, 1)] void main(uint3 i : SV_DispatchThreadID) { uint v = i.x * 3 + i.y; [loop] for (uint n = 0; n < 60; n++) v = v * 1664525 + 1013904223; o[(i.x + i.y * 512) & 16383] = v; }",
    ) else {
        return;
    };
    let root = signature(d);
    // SAFETY: plain creations and lists of our own, run to their end before anything goes.
    unsafe {
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pso: ID3D12PipelineState = d.CreateComputePipelineState(&desc).unwrap();
        std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
        let buffer = committed(d, D3D12_HEAP_TYPE_DEFAULT, 65536, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let answers = committed(d, D3D12_HEAP_TYPE_READBACK, 65536, D3D12_RESOURCE_FLAG_NONE);
        let mut marks: Option<ID3D12QueryHeap> = None;
        d.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 512, NodeMask: 0 }, &mut marks).unwrap();
        let marks = marks.unwrap();
        let heap: ID3D12DescriptorHeap = d
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 1000,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })
            .unwrap();
        let rate = gpu.queue.GetTimestampFrequency().unwrap() as f64 / 1e6;
        let new_list = || -> (ID3D12CommandAllocator, ID3D12GraphicsCommandList7) {
            let a: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let l: ID3D12GraphicsCommandList = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).unwrap();
            (a, l.cast().unwrap())
        };
        let ways = |sync, access| (sync, access, D3D12_BARRIER_LAYOUT_UNDEFINED);
        let any = ways(D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON);
        let begin = |l: &ID3D12GraphicsCommandList7| {
            l.SetDescriptorHeaps(&[Some(heap.clone())]);
            l.SetComputeRootSignature(&root);
            l.SetPipelineState(&pso);
            l.SetComputeRootUnorderedAccessView(0, buffer.GetGPUVirtualAddress());
        };
        // Four dispatches with a wait behind each: about what a list of the engine's of medium size takes.
        let work = |l: &ID3D12GraphicsCommandList7| {
            for _ in 0..4 {
                l.Dispatch(64, 64, 1);
                all(l, any, any, None, true);
            }
        };
        let fence: ID3D12Fence = d.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let between: ID3D12Fence = d.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let (mut n, mut m) = (0u64, 0u64);
        for round in 0..3 {
            for (name, single, calls, signals, clock) in [
                ("one list", true, 1, false, false),
                ("lists of one call", false, 1, false, false),
                ("lists in the calls of a frame", false, CALLS, false, false),
                ("the same with signals between", false, CALLS, true, false),
                ("the same with the clock", false, CALLS, true, true),
            ] {
                let mut times = Vec::new();
                for _ in 0..12 {
                    let mut keep = Vec::new();
                    let (first, last) = (new_list(), new_list());
                    first.1.EndQuery(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                    first.1.Close().unwrap();
                    last.1.EndQuery(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                    last.1.ResolveQueryData(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &answers, 0);
                    last.1.Close().unwrap();
                    keep.push(first);
                    if single {
                        let l = new_list();
                        begin(&l.1);
                        (0..LISTS).for_each(|_| work(&l.1));
                        l.1.Close().unwrap();
                        keep.push(l);
                    } else {
                        for i in 0..LISTS as u32 {
                            let l = new_list();
                            begin(&l.1);
                            if clock {
                                l.1.EndQuery(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 2 + 2 * i);
                            }
                            work(&l.1);
                            if clock {
                                l.1.EndQuery(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 3 + 2 * i);
                                l.1.ResolveQueryData(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 2 + 2 * i, 2, &answers, 16 + 16 * u64::from(i));
                            }
                            l.1.Close().unwrap();
                            keep.push(l);
                        }
                    }
                    keep.push(last);
                    let lists: Vec<Option<ID3D12CommandList>> = keep.iter().map(|l| Some(l.1.cast().unwrap())).collect();
                    // (Everything is there before the card begins: what is told is the card's own.)
                    n += 1;
                    let gate: ID3D12Fence = d.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
                    gpu.queue.Wait(&gate, 1).unwrap();
                    for part in lists.chunks(lists.len().div_ceil(calls)) {
                        gpu.queue.ExecuteCommandLists(part);
                        if signals {
                            m += 1;
                            gpu.queue.Signal(&between, m).unwrap();
                        }
                    }
                    gpu.queue.Signal(&fence, n).unwrap();
                    gate.Signal(1).unwrap();
                    fence.SetEventOnCompletion(n, Default::default()).unwrap();
                    let mut p = std::ptr::null_mut();
                    answers.Map(0, None, Some(&mut p)).unwrap();
                    let at = std::slice::from_raw_parts(p.cast::<u64>(), 2 + 2 * LISTS);
                    let whole = (at[1] - at[0]) as f64 / rate;
                    let gaps: u64 = if clock { (1..LISTS).map(|i| at[2 + 2 * i].saturating_sub(at[1 + 2 * i])).sum() } else { 0 };
                    times.push((whole, gaps as f64 / rate));
                    answers.Unmap(0, None);
                }
                times.sort_by(|a, b| a.0.total_cmp(&b.0));
                println!("round {round}: {name}: {:.0} us, the least {:.0}; the clock tells of {:.0} us between lists", times[6].0, times[0].0, times[6].1);
            }
        }
    }
}

/// What rows for the title's processor cost the graphics queue: carried by it, and carried by the card's copy engine from a buffer of the card's.
#[test]
#[ignore = "a measurement"]
fn what_rows_for_the_processor_cost() {
    const MANY: usize = 28;
    let Some(gpu) = Gpu::get() else { return };
    let d = &gpu.device;
    let Some(code) = compiled(
        "cs_6_6",
        "RWStructuredBuffer<uint> o : register(u0); [numthreads(8, 8, 1)] void main(uint3 i : SV_DispatchThreadID) { uint v = i.x * 3 + i.y; [loop] for (uint n = 0; n < 60; n++) v = v * 1664525 + 1013904223; o[(i.x + i.y * 512) & 16383] = v; }",
    ) else {
        return;
    };
    let root = signature(d);
    // SAFETY: plain creations and lists of our own, run to their end before anything goes.
    unsafe {
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pso: ID3D12PipelineState = d.CreateComputePipelineState(&desc).unwrap();
        std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
        let buffer = committed(d, D3D12_HEAP_TYPE_DEFAULT, 65536, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let answers = committed(d, D3D12_HEAP_TYPE_READBACK, 65536, D3D12_RESOURCE_FLAG_NONE);
        let small = D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 384,
            Height: 216,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let textures: Vec<ID3D12Resource> = (0..MANY)
            .map(|_| {
                let mut r: Option<ID3D12Resource> = None;
                let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
                let home = D3D12_BARRIER_LAYOUT_COMMON;
                let d: ID3D12Device10 = d.cast().unwrap();
                d.CreateCommittedResource3(&heap, D3D12_HEAP_FLAG_NONE, &small, home, None, None, None, &mut r).unwrap();
                r.unwrap()
            })
            .collect();
        let each = 384 * 4 * 216u64;
        let step = each.next_multiple_of(65536);
        let whole = step * MANY as u64;
        let (rows, staged) = (committed(d, D3D12_HEAP_TYPE_READBACK, whole, D3D12_RESOURCE_FLAG_NONE), committed(d, D3D12_HEAP_TYPE_DEFAULT, whole, D3D12_RESOURCE_FLAG_NONE));
        let mut marks: Option<ID3D12QueryHeap> = None;
        d.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 4, NodeMask: 0 }, &mut marks).unwrap();
        let marks = marks.unwrap();
        let rate = gpu.queue.GetTimestampFrequency().unwrap() as f64 / 1e6;
        let copier: ID3D12CommandQueue = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COPY, ..Default::default() }).unwrap();
        let list = |kind| -> (ID3D12CommandAllocator, ID3D12GraphicsCommandList7) {
            let a: ID3D12CommandAllocator = d.CreateCommandAllocator(kind).unwrap();
            let l: ID3D12GraphicsCommandList = d.CreateCommandList(0, kind, &a, None).unwrap();
            (a, l.cast().unwrap())
        };
        let any = (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON, D3D12_BARRIER_LAYOUT_UNDEFINED);
        let work = |l: &ID3D12GraphicsCommandList7| {
            l.SetComputeRootSignature(&root);
            l.SetPipelineState(&pso);
            l.SetComputeRootUnorderedAccessView(0, buffer.GetGPUVirtualAddress());
            for _ in 0..300 {
                l.Dispatch(64, 64, 1);
                all(l, any, any, None, true);
            }
        };
        let (fence, told, came): (ID3D12Fence, ID3D12Fence, ID3D12Fence) =
            (d.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(), d.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(), d.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap());
        let mut n = 0u64;
        for round in 0..3 {
            for how in ["no rows", "rows by the graphics queue", "rows by the copy engine"] {
                let mut times = Vec::new();
                for _ in 0..15 {
                    n += 1;
                    let (first, then, beside) = (list(D3D12_COMMAND_LIST_TYPE_DIRECT), list(D3D12_COMMAND_LIST_TYPE_DIRECT), list(D3D12_COMMAND_LIST_TYPE_COPY));
                    first.1.EndQuery(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                    work(&first.1);
                    if how != "no rows" {
                        let onto = if how == "rows by the graphics queue" { &rows } else { &staged };
                        for (i, t) in textures.iter().enumerate() {
                            let lent = |r: &ID3D12Resource| std::mem::transmute_copy(r);
                            let from = D3D12_TEXTURE_COPY_LOCATION {
                                pResource: lent(t),
                                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                            };
                            let footprint = D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R8G8B8A8_UNORM, Width: 384, Height: 216, Depth: 1, RowPitch: 1536 };
                            let to = D3D12_TEXTURE_COPY_LOCATION {
                                pResource: lent(onto),
                                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: step * i as u64, Footprint: footprint } },
                            };
                            first.1.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                        }
                        all(&first.1, any, any, None, true);
                    }
                    first.1.Close().unwrap();
                    work(&then.1);
                    then.1.EndQuery(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                    then.1.ResolveQueryData(&marks, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &answers, 0);
                    then.1.Close().unwrap();
                    beside.1.CopyBufferRegion(&rows, 0, &staged, 0, whole);
                    beside.1.Close().unwrap();
                    gpu.queue.ExecuteCommandLists(&[Some(first.1.cast().unwrap())]);
                    gpu.queue.Signal(&told, n).unwrap();
                    if how == "rows by the copy engine" {
                        copier.Wait(&told, n).unwrap();
                        copier.ExecuteCommandLists(&[Some(beside.1.cast().unwrap())]);
                    }
                    copier.Signal(&came, n).unwrap();
                    gpu.queue.ExecuteCommandLists(&[Some(then.1.cast().unwrap())]);
                    gpu.queue.Signal(&fence, n).unwrap();
                    told.SetEventOnCompletion(n, Default::default()).unwrap();
                    let began = std::time::Instant::now();
                    came.SetEventOnCompletion(n, Default::default()).unwrap();
                    let late = began.elapsed().as_secs_f64() * 1e6;
                    fence.SetEventOnCompletion(n, Default::default()).unwrap();
                    let mut p = std::ptr::null_mut();
                    answers.Map(0, None, Some(&mut p)).unwrap();
                    let at = std::slice::from_raw_parts(p.cast::<u64>(), 2);
                    times.push(((at[1] - at[0]) as f64 / rate, late));
                    answers.Unmap(0, None);
                }
                times.sort_by(|a, b| a.0.total_cmp(&b.0));
                println!("round {round}: {how}: the graphics queue {:.0} us (the least {:.0}); the rows there {:.0} us after it", times[7].0, times[0].0, times[7].1);
            }
        }
    }
}
