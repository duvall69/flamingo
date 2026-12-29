//! Loops whose limit is met in the branch before their last block (`lower::loop_exit`), run on
//! the host's card or, with `LARP_WARP=1`, on WARP. The console programs are Xiaohu's
//! (GPL-3.0-or-later): lanes that never leave a loop by its own test must not hold back, or
//! change, what the other lanes do.

use super::{Container, HostShader, emit_program, lower, validator::Validator};
use crate::native::{ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::{io, ir, resource, structure};

mod short_form_tests;

const EMPTY: Container<'static> = Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };

const THREADS: u32 = 64;
const GROUPS: u32 = 4;
/// A compute loop's limit (`lower::Lower::count_ahead`).
#[cfg(feature = "host")]
const LIMIT: u32 = 1 << 12;
const EXEC_LO: u32 = 126;
const VCC_LO: u32 = 106;

const fn s_mov_b32(sdst: u32, src0: u32) -> u32 {
    0xBE80_0300 | sdst << 16 | src0
}
const fn s_and_b32(sdst: u32, src0: u32, src1: u32) -> u32 {
    0x8000_0000 | 0x0E << 23 | sdst << 16 | src1 << 8 | src0
}
/// SOPP with a branch offset in dwords from the next instruction.
const fn sopp(op: u32, offset: i16) -> u32 {
    0xBF80_0000 | op << 16 | offset as u16 as u32
}
const fn vop1_mov(vdst: u32, src0: u32) -> u32 {
    0x7E00_0200 | vdst << 17 | src0
}
const fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
    op << 25 | vdst << 17 | (vsrc1 & 0xFF) << 9 | src0
}
const fn vopc(op: u32, src0: u32, vsrc1: u32) -> u32 {
    0x7C00_0000 | op << 17 | (vsrc1 & 0xFF) << 9 | src0
}
const V: u32 = 256;
const fn inline(n: u32) -> u32 {
    128 + n
}
const V_LSHLREV_B32: u32 = 0x1A;
const V_AND_B32: u32 = 0x1B;
const V_OR_B32: u32 = 0x1C;
const V_ADD_NC_U32: u32 = 0x25;
const V_CMP_EQ_U32: u32 = 0xC2;
const V_CMP_GT_U32: u32 = 0xC4;
const S_BRANCH: u32 = 0x02;
const S_CBRANCH_EXECZ: u32 = 0x08;

/// The console program (see the module notes). User SGPRs: s0..s3 root constants, s4 the
/// table of the output buffer; s5 the group id.
fn program() -> Vec<u32> {
    let mut w = vec![
        s_mov_b32(21, 5), // s21 = group id
        s_mov_b32(5, inline(0)),
    ];
    // s_load_dwordx4 s[8:11], s[4:5], 0
    w.extend([0x3D << 26 | 0x02 << 18 | 8 << 6 | 4 >> 1, 125 << 25]);
    w.extend([
        vop1_mov(1, inline(0)),           // v1 = loop A count
        vop1_mov(3, inline(0)),           // v3 = loop B count
        vop2(V_AND_B32, 2, inline(3), V), // v2 = tid & 3
        vop2(V_OR_B32, 2, 21, V + 2),     // v2 |= group
        s_mov_b32(20, EXEC_LO),           // s20 = exec
        // A: header
        vop2(V_ADD_NC_U32, 1, inline(1), V + 1),
        vopc(V_CMP_EQ_U32, inline(0), V + 2), // stay while v2 == 0
        s_and_b32(EXEC_LO, EXEC_LO, VCC_LO),
        sopp(S_CBRANCH_EXECZ, 1), // -> A exit
        sopp(S_BRANCH, -5),       // A latch -> A header
        // A exit
        s_mov_b32(EXEC_LO, 20),
        // B: header
        vop2(V_ADD_NC_U32, 3, inline(1), V + 3),
        vopc(V_CMP_GT_U32, inline(8), V + 3), // stay while 8 > v3
        s_and_b32(EXEC_LO, EXEC_LO, VCC_LO),
        sopp(S_CBRANCH_EXECZ, 1), // -> B exit
        sopp(S_BRANCH, -5),       // B latch -> B header
        // B exit
        s_mov_b32(EXEC_LO, 20),
        vop2(V_LSHLREV_B32, 4, inline(4), V + 1), // v4 = A << 4
        vop2(V_OR_B32, 4, V + 4, V + 3),           // v4 |= B
        vop1_mov(5, 21),                           // v5 = group
        vop2(V_LSHLREV_B32, 5, inline(6), V + 5),  // v5 = group * 64
        vop2(V_ADD_NC_U32, 5, V + 5, V),           // v5 += tid
        vop2(V_LSHLREV_B32, 5, inline(2), V + 5),  // v5 *= 4
    ]);
    // buffer_store_dword v4, v5, s[8:11], 0 offen
    w.extend([
        0xE000_0000 | 0x1C << 18 | 1 << 12,
        0x80 << 24 | (8 >> 2) << 16 | 4 << 8 | 5,
    ]);
    w.push(sopp(0x01, 0)); // s_endpgm
    w
}

/// A nested pair of loops (see [`a_stuck_inner_loop_leaves_the_loop_around_it`]): loop O runs
/// 8 passes; on each, loop I runs once, or never leaves by its own test on the lanes of
/// [`program`]'s loop A. Each lane stores `I << 4 | O`, I counted over all of O's passes.
fn nested_program() -> Vec<u32> {
    let mut w = vec![
        s_mov_b32(21, 5), // s21 = group id
        s_mov_b32(5, inline(0)),
    ];
    // s_load_dwordx4 s[8:11], s[4:5], 0
    w.extend([0x3D << 26 | 0x02 << 18 | 8 << 6 | 4 >> 1, 125 << 25]);
    w.extend([
        vop1_mov(1, inline(0)),           // v1 = loop I count, all passes
        vop1_mov(6, inline(0)),           // v6 = loop O count
        vop2(V_AND_B32, 2, inline(3), V), // v2 = tid & 3
        vop2(V_OR_B32, 2, 21, V + 2),     // v2 |= group
        s_mov_b32(20, EXEC_LO),           // s20 = exec
        // O: header
        vop2(V_ADD_NC_U32, 6, inline(1), V + 6),
        s_mov_b32(22, EXEC_LO), // s22 = exec at I
        // I: header
        vop2(V_ADD_NC_U32, 1, inline(1), V + 1),
        vopc(V_CMP_EQ_U32, inline(0), V + 2), // stay while v2 == 0
        s_and_b32(EXEC_LO, EXEC_LO, VCC_LO),
        sopp(S_CBRANCH_EXECZ, 1), // -> I exit
        sopp(S_BRANCH, -5),       // I latch -> I header
        // I exit
        s_mov_b32(EXEC_LO, 22),
        vopc(V_CMP_GT_U32, inline(8), V + 6), // stay while 8 > v6
        s_and_b32(EXEC_LO, EXEC_LO, VCC_LO),
        sopp(S_CBRANCH_EXECZ, 1), // -> O exit
        sopp(S_BRANCH, -12),      // O latch -> O header
        // O exit
        s_mov_b32(EXEC_LO, 20),
        vop2(V_LSHLREV_B32, 4, inline(4), V + 1), // v4 = I << 4
        vop2(V_OR_B32, 4, V + 4, V + 6),          // v4 |= O
        vop1_mov(5, 21),                          // v5 = group
        vop2(V_LSHLREV_B32, 5, inline(6), V + 5), // v5 = group * 64
        vop2(V_ADD_NC_U32, 5, V + 5, V),          // v5 += tid
        vop2(V_LSHLREV_B32, 5, inline(2), V + 5), // v5 *= 4
    ]);
    // buffer_store_dword v4, v5, s[8:11], 0 offen
    w.extend([
        0xE000_0000 | 0x1C << 18 | 1 << 12,
        0x80 << 24 | (8 >> 2) << 16 | 4 << 8 | 5,
    ]);
    w.push(sopp(0x01, 0)); // s_endpgm
    w
}

/// `words` (a program of the shape of [`program`]) as the console's compute program.
fn native_program(words: Vec<u32>) -> NativeProgram {
    NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 8,
        layout: vec![
            RootParam {
                root: RootType::Constants,
                table_offset_dwords: 0,
                sgprs: 4,
                base_register: 0,
                user_data: 0,
                slot: 0,
            },
            RootParam {
                root: RootType::Table,
                table_offset_dwords: 0,
                sgprs: 1,
                base_register: 0,
                user_data: 4,
                slot: 1,
            },
        ],
        used: vec![UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: 0,
            lower_bound: 0,
            stride: 0,
            dwords: 4,
            user_data: 4,
            slot: 1,
        }],
        io: StageIo::Cs(ComputeIo {
            rsrc2: 5 << 1 | 1 << 7, // 5 user SGPRs (s0..s4), the group id in s5
            threads: [THREADS, 1, 1],
        }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    }
}


struct Loops;

impl Loops {
    fn set(on: bool) -> Self {
        lower::TEST_AMD_LOOPS.set(Some(on));
        Self
    }
}

impl Drop for Loops {
    fn drop(&mut self) {
        lower::TEST_AMD_LOOPS.set(None);
    }
}

fn translated(words: Vec<u32>, folded: bool) -> HostShader {
    let _loops = Loops::set(folded);
    let native = native_program(words);
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let io = io::raise(&p, &native).expect("io::raise");
    lower::take_needs();
    let shader = emit_program(&EMPTY, &native, &p, &st, &io, &res).expect("emit").0.shader;
    lower::take_needs();
    if let Ok(mut v) = Validator::load(Validator::default_path().as_deref()) {
        v.validate(&mut shader.dxil.clone()).expect("DXIL validation");
    }
    shader
}

/// Both forms are made, valid, and not the same.
#[test]
fn folded_loops_are_valid_programs_of_their_own() {
    for words in [program(), nested_program()] {
        assert_ne!(translated(words.clone(), true).dxil, translated(words, false).dxil);
    }
}

#[cfg(feature = "host")]
mod run {
    use super::*;
    use crate::emit::host::Host;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::core::Interface;

    fn buffer(device: &ID3D12Device, bytes: u64, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let props = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: if heap == D3D12_HEAP_TYPE_DEFAULT {
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
            } else {
                D3D12_RESOURCE_FLAG_NONE
            },
            ..Default::default()
        };
        let mut r: Option<ID3D12Resource> = None;
        // SAFETY: valid descriptions and out pointer.
        unsafe { device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r) }
            .expect("CreateCommittedResource");
        r.expect("a buffer")
    }

    fn transition(r: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
        D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    // SAFETY: a borrowed pointer the barrier never releases.
                    pResource: unsafe { std::mem::transmute_copy(r) },
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: from,
                    StateAfter: to,
                }),
            },
        }
    }


    fn raw_uav(words: u32) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
        D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV { NumElements: words, Flags: D3D12_BUFFER_UAV_FLAG_RAW, ..Default::default() },
            },
        }
    }

    /// Runs `GROUPS` groups of `shader`; the dword each lane stored. Heap slot 0 is the output,
    /// 1 a buffer of zeros (so the table's list names slot 0), 2 a scratch output.
    pub(super) fn dispatch(shader: &HostShader) -> Vec<u32> {
        assert!(shader.promoted_table_srvs.is_empty() && shader.promoted_table_uavs.is_empty() && shader.promoted_cbvs.is_empty() && shader.promoted_srvs.is_empty());
        let host = Host::new().expect("a device");
        let (root, pso) = host.compute_pipeline(shader).expect("pipeline");
        let device = &host.device;
        let words = THREADS * GROUPS;
        let bytes = 4 * u64::from(words);
        // SAFETY: D3D12 calls on live objects with valid descriptions; everything the list uses
        // lives until the fence says it finished.
        unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None).unwrap();
            let target = buffer(device, bytes, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let zeros = buffer(device, 1 << 16, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
            let spare = buffer(device, 1 << 16, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let back = buffer(device, bytes, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
            let heap: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 3,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .unwrap();
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let cpu = |n: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: heap.GetCPUDescriptorHandleForHeapStart().ptr + (n * step) as usize };
            let gpu = |n: u32| D3D12_GPU_DESCRIPTOR_HANDLE { ptr: heap.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(n * step) };
            device.CreateUnorderedAccessView(&target, None, Some(&raw_uav(words)), cpu(0));
            let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV { NumElements: 1 << 14, Flags: D3D12_BUFFER_SRV_FLAG_RAW, ..Default::default() },
                },
            };
            device.CreateShaderResourceView(&zeros, Some(&srv), cpu(1));
            device.CreateUnorderedAccessView(&spare, None, Some(&raw_uav(1 << 14)), cpu(2));
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetComputeRootSignature(&root);
            list.SetPipelineState(&pso);
            // Root views follow the user data, by slot then kind, as `Host::root_signature_for` lays them.
            let mut views: Vec<(u8, u8)> = (shader.root_cbvs.iter().map(|&r| (r, 0)))
                .chain(shader.root_srvs.iter().map(|&r| (r, 1)))
                .chain(shader.root_uavs.iter().map(|&r| (r, 2)))
                .collect();
            views.sort_unstable();
            views.dedup();
            for (param, &(slot, kind)) in (1..).zip(&views) {
                match kind {
                    0 => list.SetComputeRootConstantBufferView(param, zeros.GetGPUVirtualAddress()),
                    1 if slot == crate::emit::SLOT_TABLES => list.SetComputeRootDescriptorTable(param, gpu(1)),
                    1 => list.SetComputeRootShaderResourceView(param, zeros.GetGPUVirtualAddress()),
                    _ if slot < 64 => list.SetComputeRootDescriptorTable(param, gpu(2)),
                    _ => list.SetComputeRootUnorderedAccessView(param, spare.GetGPUVirtualAddress()),
                }
            }
            let user = vec![0u32; shader.user_data_dwords().max(1) as usize];
            list.SetComputeRoot32BitConstants(0, user.len() as u32, user.as_ptr().cast(), 0);
            list.Dispatch(GROUPS, 1, 1);
            list.ResourceBarrier(&[transition(&target, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.CopyBufferRegion(&back, 0, &target, 0, bytes);
            list.Close().unwrap();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>().unwrap())]);
            queue.Signal(&fence, 1).unwrap();
            let start = std::time::Instant::now();
            while fence.GetCompletedValue() == 0 {
                // Leaves the process, not the objects the card may still use.
                if start.elapsed().as_secs() > 30 {
                    eprintln!("the list did not finish in 30 s");
                    std::process::abort();
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            device.GetDeviceRemovedReason().expect("the device was removed");
            let mut p = std::ptr::null_mut();
            back.Map(0, None, Some(&mut p)).unwrap();
            let out = std::slice::from_raw_parts(p.cast::<u32>(), words as usize).to_vec();
            back.Unmap(0, None);
            out
        }
    }

    /// `cargo test -p larp-shader --features host --lib loop_exit_tests -- --ignored --nocapture --test-threads=1`
    #[test]
    #[ignore = "runs on the card; needs LARP_PROMOTE_{BINDINGS,CBVS,SAMPLERS,SRVS,TABLE_SRVS,TABLE_UAVS}=0"]
    fn each_lane_leaves_on_its_own() {
        for folded in [false, true] {
            let got = dispatch(&translated(program(), folded));
            eprintln!("folded {folded}: {:x?}", &got[..8]);
            for (i, &w) in (0..).zip(&got) {
                let (lane, group, a, b) = (i % THREADS, i / THREADS, w >> 4, w & 15);
                if lane & 3 == 0 && group == 0 {
                    // Without the fold the program ends at the limit, and nothing is stored.
                    assert!(if folded { a + 1 >= LIMIT && b == 1 } else { w == 0 || a + 1 >= LIMIT }, "lane {lane}: A {a} B {b}");
                } else {
                    assert_eq!((a, b), (1, 8), "folded {folded} group {group} lane {lane}");
                }
            }
        }
    }

    #[test]
    #[ignore = "runs on the card; needs LARP_PROMOTE_{BINDINGS,CBVS,SAMPLERS,SRVS,TABLE_SRVS,TABLE_UAVS}=0"]
    fn a_lane_stuck_inside_leaves_the_loop_around_it() {
        let got = dispatch(&translated(nested_program(), true));
        eprintln!("{:x?}", &got[..8]);
        for (i, &w) in (0..).zip(&got) {
            let (lane, group, inner, outer) = (i % THREADS, i / THREADS, w >> 4, w & 15);
            if lane & 3 == 0 && group == 0 {
                assert!(inner + 1 >= LIMIT && inner <= LIMIT + 1 && outer == 1, "lane {lane}: I {inner} O {outer}");
            } else {
                assert_eq!((inner, outer), (8, 8), "group {group} lane {lane}");
            }
        }
    }
}
