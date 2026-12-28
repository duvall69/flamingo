//! AMD's FidelityFX runtime for the PC: the loader `amd_fidelityfx_loader_dx12.dll` and the libraries of the effects beside it, in the folder `fsr`
//! beside the program (or `LARP_FSR_PATH`). FSR ([`super::fsr`]) and the cleaning of reflections ([`crate::render::regeneration`]) go through it.
//!
//! It is loaded and called by place, not linked: nothing of AMD's is part of this program. The loader takes for each effect the newest version the card
//! has (FSR 4 on the Radeons that have it, else FSR 3.1).
//!
//! From larp's `crates/larp-gpu/src/ffx.rs` (GPL-3.0-or-later).
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::core::Interface;

pub(crate) const OK: u32 = 0;
const QUERY_GET_VERSIONS: u64 = 4;
const OVERRIDE_VERSION: u64 = 5;
const QUERY_GET_PROVIDER_VERSION: u64 = 6;
const CREATE_BACKEND_DX12: u64 = 2;
pub(crate) const STATE_UNORDERED_ACCESS: u32 = 1 << 1;
pub(crate) const STATE_COMPUTE_READ: u32 = 1 << 2;

/// `FfxApiResourceDescription`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct ResourceDescription {
    pub(crate) kind: u32,
    pub(crate) format: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) depth: u32,
    pub(crate) mip_count: u32,
    pub(crate) flags: u32,
    pub(crate) usage: u32,
}

/// `FfxApiResource`: a resource named in a description.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Resource {
    pub(crate) resource: *mut c_void,
    pub(crate) description: ResourceDescription,
    pub(crate) state: u32,
}

impl Resource {
    /// None named.
    pub(crate) const NONE: Resource = Resource {
        resource: std::ptr::null_mut(),
        description: ResourceDescription { kind: 0, format: 0, width: 0, height: 0, depth: 0, mip_count: 0, flags: 0, usage: 0 },
        state: 0,
    };
}

/// `ffxApiGetSurfaceFormatDX12`: a DXGI format as the runtime names it
/// (0, unknown, for the ones it has none for).
pub(crate) fn surface_format(format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT) -> u32 {
    use windows::Win32::Graphics::Dxgi::Common::*;
    match format {
        DXGI_FORMAT_R32G32B32A32_TYPELESS => 1,
        DXGI_FORMAT_R32G32B32A32_UINT => 2,
        DXGI_FORMAT_R32G32B32A32_FLOAT => 3,
        DXGI_FORMAT_R16G16B16A16_FLOAT => 4,
        DXGI_FORMAT_R32G32_FLOAT => 6,
        DXGI_FORMAT_X32_TYPELESS_G8X24_UINT | DXGI_FORMAT_X24_TYPELESS_G8_UINT | DXGI_FORMAT_R8_UINT => 7,
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_R24_UNORM_X8_TYPELESS | DXGI_FORMAT_R32_UINT => 8,
        DXGI_FORMAT_R8G8B8A8_TYPELESS => 9,
        DXGI_FORMAT_R8G8B8A8_UNORM => 10,
        DXGI_FORMAT_R8G8B8A8_SNORM => 11,
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => 12,
        DXGI_FORMAT_B8G8R8A8_TYPELESS => 13,
        DXGI_FORMAT_B8G8R8A8_UNORM => 14,
        DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => 15,
        DXGI_FORMAT_R11G11B10_FLOAT => 16,
        DXGI_FORMAT_R10G10B10A2_UNORM => 17,
        DXGI_FORMAT_R16G16_FLOAT => 18,
        DXGI_FORMAT_R16G16_UINT => 19,
        DXGI_FORMAT_R16_FLOAT => 21,
        DXGI_FORMAT_R16_UINT => 22,
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_UNORM => 23,
        DXGI_FORMAT_R16_SNORM => 24,
        DXGI_FORMAT_R8_UNORM | DXGI_FORMAT_A8_UNORM => 25,
        DXGI_FORMAT_R8G8_UNORM => 26,
        DXGI_FORMAT_R8G8_UINT => 27,
        DXGI_FORMAT_R32G8X24_TYPELESS
        | DXGI_FORMAT_D32_FLOAT_S8X24_UINT
        | DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS
        | DXGI_FORMAT_D32_FLOAT
        | DXGI_FORMAT_R32_FLOAT => 28,
        DXGI_FORMAT_R9G9B9E5_SHAREDEXP => 29,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => 30,
        DXGI_FORMAT_R32G32_TYPELESS => 31,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => 32,
        DXGI_FORMAT_R16G16_TYPELESS => 33,
        DXGI_FORMAT_R16_TYPELESS => 34,
        DXGI_FORMAT_R8_TYPELESS => 35,
        DXGI_FORMAT_R8G8_TYPELESS => 36,
        DXGI_FORMAT_R32_TYPELESS => 37,
        DXGI_FORMAT_R8_SNORM => 39,
        _ => 0,
    }
}

/// `ffxApiGetResourceDX12`: a texture of the host device in `state`, as a
/// description names it.
pub(crate) fn resource(texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, state: u32) -> Resource {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESOURCE_DIMENSION_TEXTURE1D, D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_DIMENSION_TEXTURE3D,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    };
    use windows::Win32::Graphics::Dxgi::Common::*;
    // SAFETY: a live resource.
    let desc = unsafe { texture.GetDesc() };
    /// `FfxApiResourceUsage`.
    const DEPTH_TARGET: u32 = 1 << 2;
    const STENCIL_TARGET: u32 = 1 << 5;
    const UAV: u32 = 1 << 1;
    let mut usage = match desc.Format {
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_D32_FLOAT => DEPTH_TARGET,
        DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => DEPTH_TARGET | STENCIL_TARGET,
        _ => 0,
    };
    if desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) {
        usage |= UAV;
    }
    // `FfxApiResourceType` (`ffxApiGetResourceDX12`): buffer 0, 1D 1, 2D 2,
    // cube 3 (a 2D texture of six layers), 3D 4.
    let kind = match (desc.Dimension, desc.DepthOrArraySize) {
        (D3D12_RESOURCE_DIMENSION_TEXTURE1D, _) => 1,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, 6) => 3,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, _) => 2,
        (D3D12_RESOURCE_DIMENSION_TEXTURE3D, _) => 4,
        _ => 0,
    };
    Resource {
        resource: texture.as_raw(),
        description: ResourceDescription {
            kind,
            format: surface_format(desc.Format),
            width: desc.Width as u32,
            height: desc.Height,
            depth: u32::from(desc.DepthOrArraySize),
            mip_count: u32::from(desc.MipLevels),
            flags: 0,
            usage,
        },
        state,
    }
}

/// `ffxApiHeader`: every description starts with one.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Header {
    pub(crate) kind: u64,
    pub(crate) next: *mut Header,
}

impl Header {
    pub(crate) const fn new(kind: u64) -> Self {
        Self { kind, next: std::ptr::null_mut() }
    }
}

/// `ffxCreateBackendDX12Desc`: chained to an effect's creation, the device
/// it runs on.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct BackendDx12 {
    pub(crate) header: Header,
    pub(crate) device: *mut c_void,
}

/// `ffxQueryDescGetVersions`.
#[repr(C)]
struct GetVersions {
    header: Header,
    create_desc_type: u64,
    device: *mut c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const u8,
}

/// `ffxOverrideVersion`: chained to an effect's creation, the version it is to run.
#[repr(C)]
pub(crate) struct OverrideVersion {
    pub(crate) header: Header,
    id: u64,
}

impl OverrideVersion {
    pub(crate) fn new(id: u64) -> Self {
        Self { header: Header::new(OVERRIDE_VERSION), id }
    }
}

/// `ffxQueryGetProviderVersion`.
#[repr(C)]
pub(crate) struct ProviderVersion {
    pub(crate) header: Header,
    pub(crate) id: u64,
    pub(crate) name: *const u8,
}

pub(crate) type Context = *mut c_void;
type Create = unsafe extern "C" fn(*mut Context, *mut Header, *const c_void) -> u32;
type Destroy = unsafe extern "C" fn(*mut Context, *const c_void) -> u32;
type Configure = unsafe extern "C" fn(*mut Context, *const Header) -> u32;
type Query = unsafe extern "C" fn(*mut Context, *mut Header) -> u32;
type Dispatch = unsafe extern "C" fn(*mut Context, *const Header) -> u32;

/// The runtime's five calls. A context is not thread-safe
/// (`frame-interpolation-api.md`, "Thread safety"): each is used under a
/// lock of its own.
pub(crate) struct Api {
    pub(crate) create: Create,
    pub(crate) destroy: Destroy,
    pub(crate) configure: Configure,
    pub(crate) query: Query,
    pub(crate) dispatch: Dispatch,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// The runtime, once [`prepare`] loaded it.
pub(crate) fn api() -> Option<&'static Api> {
    API.get()?.as_ref().ok()
}

/// What is chained to an effect's creation: the card it runs on.
pub(crate) fn backend(device: &ID3D12Device) -> BackendDx12 {
    BackendDx12 { header: Header::new(CREATE_BACKEND_DX12), device: device.as_raw() }
}

/// The folder with AMD's files.
pub(crate) fn folder() -> std::io::Result<PathBuf> {
    match std::env::var_os("LARP_FSR_PATH").filter(|p| !p.is_empty()) {
        Some(path) => Ok(path.into()),
        None => Ok(std::env::current_exe()?.with_file_name("fsr")),
    }
}

fn export(module: usize, name: &std::ffi::CStr) -> Result<usize, String> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    // SAFETY: a loaded module and a terminated name.
    let at = unsafe { GetProcAddress(module as _, name.as_ptr().cast()) };
    at.map(|f| f as usize).ok_or_else(|| format!("the FidelityFX loader has no {}", name.to_string_lossy()))
}

/// The file of the runtime that loads the others.
pub(crate) const LOADER: &str = "amd_fidelityfx_loader_dx12.dll";

fn load() -> Result<Api, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW};
    let path = folder().map_err(|e| e.to_string())?.join(LOADER);
    // (Windows wants a whole path for this.)
    let path = std::path::absolute(&path).map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err(format!("{} is not there", path.display()));
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a terminated path of AMD's library, which stays loaded for the whole run.
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) } as usize;
    if module == 0 {
        return Err(format!("{} cannot be loaded: {}", path.display(), std::io::Error::last_os_error()));
    }
    // SAFETY: the five functions of the runtime's public interface, by their own signatures.
    unsafe {
        Ok(Api {
            create: std::mem::transmute::<usize, Create>(export(module, c"ffxCreateContext")?),
            destroy: std::mem::transmute::<usize, Destroy>(export(module, c"ffxDestroyContext")?),
            configure: std::mem::transmute::<usize, Configure>(export(module, c"ffxConfigure")?),
            query: std::mem::transmute::<usize, Query>(export(module, c"ffxQuery")?),
            dispatch: std::mem::transmute::<usize, Dispatch>(export(module, c"ffxDispatch")?),
        })
    }
}

/// Loads it, once.
pub(crate) fn prepare() -> Result<&'static Api, String> {
    API.get_or_init(load).as_ref().map_err(Clone::clone)
}

/// The versions of an effect this card has, the newest first.
pub(crate) fn versions(device: &ID3D12Device, create: u64) -> Vec<String> {
    versions_by_id(device, create).into_iter().map(|(_, name)| name).collect()
}

/// And what the runtime calls them ([`OverrideVersion`]).
pub(crate) fn versions_by_id(device: &ID3D12Device, create: u64) -> Vec<(u64, String)> {
    let Some(api) = api() else { return Vec::new() };
    let mut count = 0u64;
    let mut q = GetVersions {
        header: Header::new(QUERY_GET_VERSIONS),
        create_desc_type: create,
        device: device.as_raw(),
        count: &mut count,
        ids: std::ptr::null_mut(),
        names: std::ptr::null_mut(),
    };
    // SAFETY: a question without a context, of the interface's layout; first how many there are, then with room for them.
    unsafe {
        if (api.query)(std::ptr::null_mut(), &mut q.header) != OK || count == 0 {
            return Vec::new();
        }
        let (mut ids, mut names) = (vec![0u64; count as usize], vec![std::ptr::null::<u8>(); count as usize]);
        (q.ids, q.names) = (ids.as_mut_ptr(), names.as_mut_ptr());
        if (api.query)(std::ptr::null_mut(), &mut q.header) != OK {
            return Vec::new();
        }
        let named = ids.into_iter().zip(names).filter(|(_, n)| !n.is_null());
        named.map(|(id, n)| (id, std::ffi::CStr::from_ptr(n.cast()).to_string_lossy().into_owned())).collect()
    }
}

/// The version a context runs.
pub(crate) fn provider(context: &mut Context) -> Option<String> {
    let mut q = ProviderVersion { header: Header::new(QUERY_GET_PROVIDER_VERSION), id: 0, name: std::ptr::null() };
    // SAFETY: a context of the runtime's and a question of its layout; the name is its own constant text.
    unsafe {
        ((api()?.query)(context, &mut q.header) == OK && !q.name.is_null()).then(|| std::ffi::CStr::from_ptr(q.name.cast()).to_string_lossy().into_owned())
    }
}
