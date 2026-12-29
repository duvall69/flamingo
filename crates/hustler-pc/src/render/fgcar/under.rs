//! The motion FSR 4's frame generation is given: the title's, but for what lies under a vehicle and goes with it (`shaders/fgcar/under.hlsl`).

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::mask::{Inputs, VEHICLE_STENCIL, motion_view, plane_views, texture};
use crate::render::{card, framegen::turn, rr::guides};

const WHAT: &str = "the motion under vehicles for FSR frame generation";
const CODE: [&[u8]; 2] = [include_bytes!("../../../shaders/fgcar/under_0.dxil"), include_bytes!("../../../shaders/fgcar/under_1.dxil")];
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
/// t0-t5: picture, its colours, the earlier one's, motion, stencil, where vehicles were; u0-u2: colours, motion, where vehicles are.
const TABLE: u32 = 9;
const SRVS: u32 = 6;
const COLOURS: DXGI_FORMAT = DXGI_FORMAT_R11G11B10_FLOAT;
const MARK: DXGI_FORMAT = DXGI_FORMAT_R8_UNORM;
/// More frames than the card can still be at (`fsrfg::KEPT` and the one that is recorded).
const TABLES: u32 = 12;

#[repr(C)]
struct Settings {
    render: [u32; 2],
    moving: [u32; 2],
    scale: [f32; 2],
    shown: [u32; 2],
    had: u32,
    vehicle: u32,
}
const SETTINGS: u32 = (size_of::<Settings>() / 4) as u32;
const _: () = assert!(size_of::<Settings>() == 40);

/// One for a context; the caller keeps it until the last list it recorded into has run.
pub(crate) struct Under {
    /// The picture's size and format, and the motion texture's size.
    of: ([u32; 2], DXGI_FORMAT, [u32; 2]),
    root: ID3D12RootSignature,
    pipelines: [ID3D12PipelineState; 2],
    views: ID3D12DescriptorHeap,
    /// This picture's and the earlier one's, by turns.
    lights: [ID3D12Resource; 2],
    vehicles: [ID3D12Resource; 2],
    motion: ID3D12Resource,
    next: usize,
    had: bool,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Under {}

fn size_of_texture(texture: &ID3D12Resource) -> ([u32; 2], DXGI_FORMAT) {
    // SAFETY: a plain query of a live texture.
    let desc = unsafe { texture.GetDesc() };
    ([desc.Width as u32, desc.Height], desc.Format)
}

impl Under {
    pub(crate) fn new(shown: [u32; 2], format: DXGI_FORMAT, vectors: &ID3D12Resource) -> Result<Under, String> {
        let device = &card::get().ok_or("there is no device")?.device;
        let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE1 {
            RangeType: kind,
            NumDescriptors: count,
            Flags: D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE | D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE,
            OffsetInDescriptorsFromTableStart: at,
            ..Default::default()
        };
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, SRVS, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, TABLE - SRVS, SRVS)];
        let params = [
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: SETTINGS, ..Default::default() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 { NumDescriptorRanges: 2, pDescriptorRanges: ranges.as_ptr() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let root = guides::signature(device, &params, WHAT)?;
        let pipeline = |code: &[u8]| {
            // SAFETY: the description points at the live code and root signature through the call.
            unsafe {
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            }
            .map_err(|e| format!("its pipeline ({e})"))
        };
        let pipelines = [pipeline(CODE[0])?, pipeline(CODE[1])?];
        // SAFETY: a plain creation.
        let views = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: TABLE * TABLES,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .map_err(|e| format!("its heap ({e})"))?;
        let moving = size_of_texture(vectors).0;
        let light = || texture(shown, COLOURS, REST, "a picture's colours");
        let mark = || texture(moving, MARK, REST, "where vehicles are");
        Ok(Under {
            of: (shown, format, moving),
            root,
            pipelines,
            views,
            lights: [light()?, light()?],
            vehicles: [mark()?, mark()?],
            motion: texture(moving, DXGI_FORMAT_R16G16_FLOAT, REST, "the motion under vehicles")?,
            next: 0,
            had: false,
        })
    }

    pub(crate) fn fits(&self, shown: [u32; 2], format: DXGI_FORMAT, vectors: &ID3D12Resource) -> bool {
        self.of == (shown, format, size_of_texture(vectors).0)
    }

    /// Records the motion to give in place of `f`'s; it is left as shaders read it. `picture` is in that state, too, and stays in it.
    pub(crate) fn record(&mut self, list: &ID3D12GraphicsCommandList7, picture: &ID3D12Resource, f: &Inputs) -> Result<&ID3D12Resource, String> {
        let device = &card::get().ok_or("there is no device")?.device;
        let depth_format = size_of_texture(f.depth).1;
        let (_, stencil_format) = plane_views(depth_format).ok_or_else(|| format!("the depth (format {}) has no stencil", depth_format.0))?;
        let vectors_format = size_of_texture(f.vectors).1;
        let motion_format = motion_view(vectors_format).ok_or_else(|| format!("motion vectors of format {}", vectors_format.0))?;
        let (shown, format, whole) = self.of;
        let now = self.next % 2;
        let settings = Settings {
            render: f.render.map(|v| v.max(1)),
            moving: [f.vectors_size[0].clamp(1, whole[0]), f.vectors_size[1].clamp(1, whole[1])],
            scale: f.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
            shown,
            had: u32::from(self.had && !f.reset),
            vehicle: VEHICLE_STENCIL,
        };
        let slot = (self.next as u32 % TABLES) * TABLE;
        // SAFETY: plain queries of a live heap and device.
        let (cpu, gpu, step) = unsafe {
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            (self.views.GetCPUDescriptorHandleForHeapStart().ptr, self.views.GetGPUDescriptorHandleForHeapStart().ptr, step)
        };
        let place = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu + ((slot + at) * step) as usize };
        let srv = |resource: &ID3D12Resource, format: DXGI_FORMAT, plane: u32, at: u32| {
            let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, PlaneSlice: plane, ..Default::default() } },
            };
            // SAFETY: a live resource and a slot of our heap that no list on the card names.
            unsafe { device.CreateShaderResourceView(resource, Some(&desc), place(at)) };
        };
        let uav = |resource: &ID3D12Resource, format: DXGI_FORMAT, at: u32| {
            let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
            };
            // SAFETY: as above.
            unsafe { device.CreateUnorderedAccessView(resource, None::<&ID3D12Resource>, Some(&desc), place(at)) };
        };
        srv(picture, format, 0, 0);
        srv(&self.lights[now], COLOURS, 0, 1);
        srv(&self.lights[1 - now], COLOURS, 0, 2);
        srv(f.vectors, motion_format, 0, 3);
        srv(f.depth, stencil_format, 1, 4);
        srv(&self.vehicles[1 - now], MARK, 0, 5);
        uav(&self.lights[now], COLOURS, 6);
        uav(&self.motion, DXGI_FORMAT_R16G16_FLOAT, 7);
        uav(&self.vehicles[now], MARK, 8);
        // SAFETY: an open list; ours are at rest between lists, and kept until the last has run.
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetComputeRoot32BitConstants(0, SETTINGS, (&raw const settings).cast(), 0);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu + u64::from(slot * step) });
            let written = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
            turn(list, &self.vehicles[now], REST, written);
            for (pipeline, out, size) in [(&self.pipelines[0], &self.lights[now], shown), (&self.pipelines[1], &self.motion, settings.moving)] {
                turn(list, out, REST, written);
                list.SetPipelineState(pipeline);
                list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
                turn(list, out, written, REST);
            }
            turn(list, &self.vehicles[now], written, REST);
        }
        self.next += 1;
        self.had = true;
        Ok(&self.motion)
    }
}
