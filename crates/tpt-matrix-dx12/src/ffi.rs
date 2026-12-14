// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Hand-written Direct3D 12 declarations for the compute subset.
//!
//! Every vtable index, struct layout and constant here was checked against the
//! Windows SDK 10.0.22621.0 headers (`d3d12.h`, `d3dcommon.h`, `winerror.h`).
//! There is no bindgen and no build script. `d3d12.dll` is loaded at run time,
//! the same way the Vulkan loader works.

#![allow(clippy::missing_safety_doc)]

use core::ffi::c_void;

/// A raw COM interface or resource pointer.
pub type Ptr = *mut c_void;
/// A Windows `HRESULT`.
pub type Hresult = i32;

pub const S_OK: Hresult = 0;
pub const E_OUTOFMEMORY: Hresult = 0x8007_000E_u32 as i32;
pub const DXGI_ERROR_DEVICE_REMOVED: Hresult = 0x887A_0005_u32 as i32;
pub const DXGI_ERROR_DEVICE_HUNG: Hresult = 0x887A_0006_u32 as i32;
pub const DXGI_ERROR_DEVICE_RESET: Hresult = 0x887A_0007_u32 as i32;

pub const WAIT_OBJECT_0: u32 = 0;
pub const WAIT_TIMEOUT: u32 = 0x102;
pub const INFINITE: u32 = 0xFFFF_FFFF;

// Enumerations (d3d12.h, d3dcommon.h).
pub const D3D_FEATURE_LEVEL_11_0: u32 = 0xB000;
pub const D3D_ROOT_SIGNATURE_VERSION_1_0: u32 = 1;

pub const COMMAND_LIST_TYPE_DIRECT: u32 = 0;
pub const HEAP_TYPE_DEFAULT: u32 = 1;
pub const HEAP_TYPE_UPLOAD: u32 = 2;
pub const HEAP_TYPE_READBACK: u32 = 3;
pub const HEAP_TYPE_CUSTOM: u32 = 4;
pub const CPU_PAGE_PROPERTY_UNKNOWN: u32 = 0;
pub const CPU_PAGE_PROPERTY_WRITE_BACK: u32 = 3;
pub const MEMORY_POOL_UNKNOWN: u32 = 0;
pub const MEMORY_POOL_L0: u32 = 1;
/// `D3D12_FEATURE_ARCHITECTURE`: reports unified memory and cache coherence.
pub const FEATURE_ARCHITECTURE: u32 = 1;
pub const HEAP_FLAG_NONE: u32 = 0;

pub const RESOURCE_DIMENSION_BUFFER: u32 = 1;
pub const TEXTURE_LAYOUT_ROW_MAJOR: u32 = 1;
pub const RESOURCE_FLAG_NONE: u32 = 0;
pub const RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS: u32 = 0x4;
pub const DXGI_FORMAT_UNKNOWN: u32 = 0;

pub const RESOURCE_STATE_COPY_DEST: u32 = 0x400;
pub const RESOURCE_STATE_COPY_SOURCE: u32 = 0x800;
pub const RESOURCE_STATE_UNORDERED_ACCESS: u32 = 0x8;
pub const RESOURCE_STATE_GENERIC_READ: u32 = 0x0AC3;

pub const RESOURCE_BARRIER_TYPE_TRANSITION: u32 = 0;
pub const RESOURCE_BARRIER_TYPE_UAV: u32 = 1;
pub const RESOURCE_BARRIER_FLAG_NONE: u32 = 0;

pub const ROOT_PARAMETER_TYPE_CBV: u32 = 2;
pub const ROOT_PARAMETER_TYPE_UAV: u32 = 4;
pub const SHADER_VISIBILITY_ALL: u32 = 0;
pub const ROOT_SIGNATURE_FLAG_NONE: u32 = 0;

pub const PIPELINE_STATE_FLAG_NONE: u32 = 0;
pub const COMMAND_QUEUE_FLAG_NONE: u32 = 0;
pub const FENCE_FLAG_NONE: u32 = 0;

// Images, samplers and descriptor heaps.
pub const RESOURCE_DIMENSION_TEXTURE2D: u32 = 3;
pub const TEXTURE_LAYOUT_UNKNOWN: u32 = 0;
pub const RESOURCE_STATE_COMMON: u32 = 0;
pub const DXGI_FORMAT_R32_FLOAT: u32 = 41;
pub const DXGI_FORMAT_R32G32B32A32_FLOAT: u32 = 2;
pub const DXGI_FORMAT_R8G8B8A8_UNORM: u32 = 28;
/// Row pitch and copy offsets for texture copies must be multiples of 256 and 512 bytes.
pub const TEXTURE_DATA_PITCH_ALIGNMENT: u32 = 256;

pub const DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV: u32 = 0;
pub const DESCRIPTOR_HEAP_TYPE_SAMPLER: u32 = 1;
pub const DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE: u32 = 1;
pub const ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE: u32 = 0;
pub const DESCRIPTOR_RANGE_TYPE_UAV: u32 = 1;
pub const DESCRIPTOR_RANGE_TYPE_SAMPLER: u32 = 3;
pub const DESCRIPTOR_RANGE_OFFSET_APPEND: u32 = 0xFFFF_FFFF;
pub const UAV_DIMENSION_TEXTURE2D: u32 = 4;
pub const TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX: u32 = 0;
pub const TEXTURE_COPY_TYPE_PLACED_FOOTPRINT: u32 = 1;
pub const FILTER_MIN_MAG_MIP_POINT: u32 = 0;
pub const FILTER_MIN_MAG_MIP_LINEAR: u32 = 0x15;
pub const TEXTURE_ADDRESS_MODE_WRAP: u32 = 1;
pub const TEXTURE_ADDRESS_MODE_CLAMP: u32 = 3;
pub const COMPARISON_FUNC_NEVER: u32 = 1;
/// `D3D12_FLOAT32_MAX`, the largest LOD clamp.
pub const FLOAT32_MAX: f32 = 3.402_823_5e38;

/// A GUID, laid out as in Windows.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    Guid {
        data1,
        data2,
        data3,
        data4,
    }
}

// Interface IDs, copied from the `MIDL_INTERFACE` uuids in d3d12.h.
pub const IID_ID3D12DEVICE: Guid = guid(
    0x189819f1,
    0x1db6,
    0x4b57,
    [0xbe, 0x54, 0x18, 0x21, 0x33, 0x9b, 0x85, 0xf7],
);
pub const IID_ID3D12COMMANDQUEUE: Guid = guid(
    0x0ec870a6,
    0x5d7e,
    0x4c22,
    [0x8c, 0xfc, 0x5b, 0xaa, 0xe0, 0x76, 0x16, 0xed],
);
pub const IID_ID3D12COMMANDALLOCATOR: Guid = guid(
    0x6102dee4,
    0xaf59,
    0x4b09,
    [0xb9, 0x99, 0xb4, 0x4d, 0x73, 0xf0, 0x9b, 0x24],
);
pub const IID_ID3D12GRAPHICSCOMMANDLIST: Guid = guid(
    0x5b160d0f,
    0xac1b,
    0x4185,
    [0x8b, 0xa8, 0xb3, 0xae, 0x42, 0xa5, 0xa4, 0x55],
);
pub const IID_ID3D12RESOURCE: Guid = guid(
    0x696442be,
    0xa72e,
    0x4059,
    [0xbc, 0x79, 0x5b, 0x5c, 0x98, 0x04, 0x0f, 0xad],
);
pub const IID_ID3D12FENCE: Guid = guid(
    0x0a753dcf,
    0xc4d8,
    0x4b91,
    [0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76],
);
pub const IID_ID3D12ROOTSIGNATURE: Guid = guid(
    0xc54a6b66,
    0x72df,
    0x4ee8,
    [0x8b, 0xe5, 0xa9, 0x46, 0xa1, 0x42, 0x92, 0x14],
);
pub const IID_ID3D12PIPELINESTATE: Guid = guid(
    0x765a30f3,
    0xf624,
    0x4c6f,
    [0xa8, 0x28, 0xac, 0xe9, 0x48, 0x62, 0x24, 0x45],
);
pub const IID_ID3D12DESCRIPTORHEAP: Guid = guid(
    0x8efb471d,
    0x616c,
    0x4f49,
    [0x90, 0xf7, 0x12, 0x7b, 0xb7, 0x63, 0xfa, 0x51],
);

/// Vtable indices. IUnknown is 0..=2, ID3D12Object adds 3..=6, and ID3D12DeviceChild adds
/// `GetDevice` at 7. Each interface lists its own methods after its base's.
pub mod vt {
    pub const RELEASE: usize = 2;
    pub const BLOB_GET_POINTER: usize = 3;
    pub const BLOB_GET_SIZE: usize = 4;

    pub const DEVICE_CREATE_COMMAND_QUEUE: usize = 8;
    pub const DEVICE_CREATE_COMMAND_ALLOCATOR: usize = 9;
    pub const DEVICE_CREATE_COMPUTE_PIPELINE_STATE: usize = 11;
    pub const DEVICE_CREATE_COMMAND_LIST: usize = 12;
    pub const DEVICE_CHECK_FEATURE_SUPPORT: usize = 13;
    pub const DEVICE_CREATE_DESCRIPTOR_HEAP: usize = 14;
    pub const DEVICE_GET_DESCRIPTOR_HANDLE_INCREMENT_SIZE: usize = 15;
    pub const DEVICE_CREATE_ROOT_SIGNATURE: usize = 16;
    pub const DEVICE_CREATE_UNORDERED_ACCESS_VIEW: usize = 19;
    pub const DEVICE_CREATE_SAMPLER: usize = 22;
    pub const DEVICE_GET_RESOURCE_ALLOCATION_INFO: usize = 25;
    pub const DEVICE_CREATE_COMMITTED_RESOURCE: usize = 27;
    pub const DEVICE_CREATE_FENCE: usize = 36;

    /// `ID3D12DescriptorHeap` methods start after `ID3D12DeviceChild::GetDevice` (index 7).
    pub const HEAP_GET_CPU_HANDLE_FOR_START: usize = 9;
    pub const HEAP_GET_GPU_HANDLE_FOR_START: usize = 10;

    pub const FACTORY_ENUM_ADAPTERS1: usize = 12;
    pub const ADAPTER1_GET_DESC1: usize = 10;

    pub const QUEUE_EXECUTE_COMMAND_LISTS: usize = 10;
    pub const QUEUE_SIGNAL: usize = 14;
    pub const QUEUE_WAIT: usize = 15;

    pub const ALLOCATOR_RESET: usize = 8;

    pub const LIST_CLOSE: usize = 9;
    pub const LIST_RESET: usize = 10;
    pub const LIST_DISPATCH: usize = 14;
    pub const LIST_COPY_BUFFER_REGION: usize = 15;
    pub const LIST_COPY_TEXTURE_REGION: usize = 16;
    pub const LIST_SET_PIPELINE_STATE: usize = 25;
    pub const LIST_RESOURCE_BARRIER: usize = 26;
    pub const LIST_SET_DESCRIPTOR_HEAPS: usize = 28;
    pub const LIST_SET_COMPUTE_ROOT_SIGNATURE: usize = 29;
    pub const LIST_SET_COMPUTE_ROOT_DESCRIPTOR_TABLE: usize = 31;
    pub const LIST_SET_COMPUTE_ROOT_CBV: usize = 37;
    pub const LIST_SET_COMPUTE_ROOT_UAV: usize = 41;

    pub const RESOURCE_MAP: usize = 8;
    pub const RESOURCE_UNMAP: usize = 9;
    pub const RESOURCE_GET_GPU_VIRTUAL_ADDRESS: usize = 11;

    pub const FENCE_GET_COMPLETED_VALUE: usize = 8;
    pub const FENCE_SET_EVENT_ON_COMPLETION: usize = 9;
}

#[repr(C)]
pub struct ResourceDesc {
    pub dimension: u32,
    pub alignment: u64,
    pub width: u64,
    pub height: u32,
    pub depth_or_array_size: u16,
    pub mip_levels: u16,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub layout: u32,
    pub flags: u32,
}

#[repr(C)]
pub struct HeapProperties {
    pub heap_type: u32,
    pub cpu_page_property: u32,
    pub memory_pool_preference: u32,
    pub creation_node_mask: u32,
    pub visible_node_mask: u32,
}

/// `D3D12_FEATURE_DATA_ARCHITECTURE`. Each field is a Windows BOOL (4 bytes).
#[repr(C)]
pub struct FeatureDataArchitecture {
    pub node_index: u32,
    pub tile_based_renderer: i32,
    pub uma: i32,
    pub cache_coherent_uma: i32,
}

#[repr(C)]
pub struct Range {
    pub begin: usize,
    pub end: usize,
}

/// `D3D12_RESOURCE_BARRIER`. The union holds a transition or a UAV barrier; both
/// fit this layout, with the resource pointer at offset 8.
#[repr(C)]
pub struct ResourceBarrier {
    pub barrier_type: u32,
    pub flags: u32,
    pub resource: Ptr,
    pub subresource: u32,
    pub state_before: u32,
    pub state_after: u32,
}

/// `DXGI_ERROR_NOT_FOUND`: `EnumAdapters1` ran past the last adapter.
pub const DXGI_ERROR_NOT_FOUND: Hresult = 0x887A_0002_u32 as i32;

/// `DXGI_ADAPTER_FLAG_SOFTWARE`: the adapter is a software renderer (WARP).
pub const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;

/// IDs for IDXGIFactory1 (dxgi.h).
pub const IID_IDXGIFACTORY1: Guid = guid(
    0x770a_ae78,
    0xf26f,
    0x4dba,
    [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
);

/// `DXGI_ADAPTER_DESC1` (dxgi.h). Used for names and memory sizes.
#[repr(C)]
pub struct AdapterDesc1 {
    pub description: [u16; 128],
    pub vendor_id: u32,
    pub device_id: u32,
    pub sub_sys_id: u32,
    pub revision: u32,
    pub dedicated_video_memory: usize,
    pub dedicated_system_memory: usize,
    pub shared_system_memory: usize,
    pub luid_low: u32,
    pub luid_high: i32,
    pub flags: u32,
}

/// `CreateDXGIFactory1`, exported by dxgi.dll.
pub type CreateDxgiFactory1Fn = unsafe extern "system" fn(*const Guid, *mut Ptr) -> Hresult;

/// `D3D12_RESOURCE_ALLOCATION_INFO`, returned by `GetResourceAllocationInfo`.
#[repr(C)]
pub struct AllocationInfo {
    pub size_in_bytes: u64,
    pub alignment: u64,
}

/// `D3D12_ROOT_PARAMETER`. The 16-byte union holds the descriptor table, constants
/// or root descriptor; a root descriptor uses its first 8 bytes.
#[repr(C)]
pub struct RootParameter {
    pub parameter_type: u32,
    _pad0: u32,
    pub shader_register: u32,
    pub register_space: u32,
    _union_tail: u64,
    pub shader_visibility: u32,
    _pad1: u32,
}

impl RootParameter {
    pub fn root_descriptor(parameter_type: u32, shader_register: u32) -> Self {
        Self {
            parameter_type,
            _pad0: 0,
            shader_register,
            register_space: 0,
            _union_tail: 0,
            shader_visibility: SHADER_VISIBILITY_ALL,
            _pad1: 0,
        }
    }

    /// A descriptor table over `ranges`. The union holds `NumDescriptorRanges` at offset 8
    /// and `pDescriptorRanges` at offset 16, which is where `shader_register` and
    /// `_union_tail` sit in this layout. The ranges must outlive the serialize call.
    pub fn descriptor_table(ranges: &[DescriptorRange]) -> Self {
        Self {
            parameter_type: ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            _pad0: 0,
            shader_register: ranges.len() as u32,
            register_space: 0,
            _union_tail: ranges.as_ptr() as usize as u64,
            shader_visibility: SHADER_VISIBILITY_ALL,
            _pad1: 0,
        }
    }
}

/// `D3D12_DESCRIPTOR_RANGE`: one run of descriptors in a table.
#[repr(C)]
pub struct DescriptorRange {
    pub range_type: u32,
    pub num_descriptors: u32,
    pub base_shader_register: u32,
    pub register_space: u32,
    pub offset_in_descriptors: u32,
}

#[repr(C)]
pub struct RootSignatureDesc {
    pub num_parameters: u32,
    pub parameters: *const RootParameter,
    pub num_static_samplers: u32,
    pub static_samplers: *const c_void,
    pub flags: u32,
}

/// `D3D12_DESCRIPTOR_HEAP_DESC`.
#[repr(C)]
pub struct DescriptorHeapDesc {
    pub heap_type: u32,
    pub num_descriptors: u32,
    pub flags: u32,
    pub node_mask: u32,
}

/// `D3D12_UNORDERED_ACCESS_VIEW_DESC`. The union is 32 bytes, the size of its largest
/// member (the buffer view). Only the 2D texture member is used here.
#[repr(C)]
pub struct UavDesc {
    pub format: u32,
    pub view_dimension: u32,
    pub union_words: [u64; 4],
}

/// `D3D12_SAMPLER_DESC`.
#[repr(C)]
pub struct D3dSamplerDesc {
    pub filter: u32,
    pub address_u: u32,
    pub address_v: u32,
    pub address_w: u32,
    pub mip_lod_bias: f32,
    pub max_anisotropy: u32,
    pub comparison_func: u32,
    pub border_color: [f32; 4],
    pub min_lod: f32,
    pub max_lod: f32,
}

/// `D3D12_SUBRESOURCE_FOOTPRINT` plus the buffer offset, as used by a placed copy.
#[repr(C)]
pub struct PlacedFootprint {
    pub offset: u64,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub row_pitch: u32,
}

/// `D3D12_TEXTURE_COPY_LOCATION`. The union is the placed footprint, which is the
/// only member used here.
#[repr(C)]
pub struct TextureCopyLocation {
    pub resource: Ptr,
    pub location_type: u32,
    pub placed: PlacedFootprint,
}

#[repr(C)]
pub struct ShaderBytecode {
    pub bytecode: *const c_void,
    pub length: usize,
}

#[repr(C)]
pub struct ComputePipelineStateDesc {
    pub root_signature: Ptr,
    pub cs: ShaderBytecode,
    pub node_mask: u32,
    pub cached_blob: *const c_void,
    pub cached_blob_size: usize,
    pub flags: u32,
}

#[repr(C)]
pub struct CommandQueueDesc {
    pub command_queue_type: u32,
    pub priority: i32,
    pub flags: u32,
    pub node_mask: u32,
}

// Functions exported by d3d12.dll.
pub type D3d12CreateDeviceFn =
    unsafe extern "system" fn(Ptr, u32, *const Guid, *mut Ptr) -> Hresult;
pub type D3d12SerializeRootSignatureFn =
    unsafe extern "system" fn(*const RootSignatureDesc, u32, *mut Ptr, *mut Ptr) -> Hresult;

// Functions exported by kernel32.dll, used for fence waits.
#[link(name = "kernel32")]
extern "system" {
    pub fn CreateEventW(
        attributes: Ptr,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> Ptr;
    pub fn WaitForSingleObject(handle: Ptr, milliseconds: u32) -> u32;
    pub fn CloseHandle(handle: Ptr) -> i32;
}

/// Reads entry `index` of the COM object's vtable and returns it as `F`.
///
/// # Safety
/// `obj` must be a live COM interface pointer. `F` must be an `extern "system"`
/// function pointer whose signature matches vtable entry `index`.
pub unsafe fn method<F: Copy>(obj: Ptr, index: usize) -> F {
    debug_assert_eq!(
        core::mem::size_of::<F>(),
        core::mem::size_of::<*const c_void>()
    );
    // SAFETY: a COM object begins with a pointer to its vtable, and the caller
    // guarantees `index` is in range for that interface.
    unsafe {
        let vtable = *(obj as *const *const *const c_void);
        core::mem::transmute_copy::<*const c_void, F>(&*vtable.add(index))
    }
}

/// Releases one reference to a COM object. A null pointer is ignored.
///
/// # Safety
/// `obj` must be null or a COM interface pointer this caller owns one reference to.
pub unsafe fn release(obj: Ptr) {
    if obj.is_null() {
        return;
    }
    // SAFETY: IUnknown::Release is at index 2 for every interface.
    unsafe {
        let f: unsafe extern "system" fn(Ptr) -> u32 = method(obj, vt::RELEASE);
        f(obj);
    }
}

/// Maps an `HRESULT` to a tpt-matrix error, with the failing API's name.
pub fn check(api: &'static str, hr: Hresult) -> tpt_matrix_core::Result<()> {
    use tpt_matrix_core::Error;
    if hr >= S_OK {
        return Ok(());
    }
    Err(match hr {
        DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_HUNG | DXGI_ERROR_DEVICE_RESET => {
            Error::DeviceLost
        }
        E_OUTOFMEMORY => Error::OutOfDeviceMemory,
        _ => Error::Backend { api, code: hr },
    })
}

/// Owns one reference to a COM interface and releases it on drop.
pub struct ComPtr(Ptr);

impl ComPtr {
    /// Takes ownership of one reference. `p` may be null.
    pub fn from_raw(p: Ptr) -> Self {
        ComPtr(p)
    }

    /// The raw pointer. The handle still owns the reference.
    pub fn as_ptr(&self) -> Ptr {
        self.0
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        // SAFETY: this handle owns one reference, and `release` ignores null.
        unsafe { release(self.0) }
    }
}

// SAFETY: D3D12 interfaces are free-threaded for reference counting. Callers in this
// crate serialize the calls that are not thread-safe (command recording, queue use).
unsafe impl Send for ComPtr {}
// SAFETY: see the Send impl above.
unsafe impl Sync for ComPtr {}

/// A Windows event handle, closed on drop.
pub struct Event(Ptr);

impl Event {
    /// Creates an auto-reset event that starts unsignaled.
    pub fn new() -> tpt_matrix_core::Result<Self> {
        // SAFETY: all arguments are null or zero, which CreateEventW accepts.
        let handle = unsafe { CreateEventW(core::ptr::null_mut(), 0, 0, core::ptr::null()) };
        if handle.is_null() {
            return Err(tpt_matrix_core::Error::Backend {
                api: "CreateEventW",
                code: -1,
            });
        }
        Ok(Event(handle))
    }

    /// The raw event handle.
    pub fn handle(&self) -> Ptr {
        self.0
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle was created by CreateEventW and is closed exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// SAFETY: an event handle may be signaled and waited on from any thread.
unsafe impl Send for Event {}
// SAFETY: see the Send impl above.
unsafe impl Sync for Event {}

#[cfg(test)]
mod tests {
    use super::*;
    use tpt_matrix_core::Error;

    #[test]
    fn removed_device_maps_to_device_lost() {
        for hr in [
            DXGI_ERROR_DEVICE_REMOVED,
            DXGI_ERROR_DEVICE_HUNG,
            DXGI_ERROR_DEVICE_RESET,
        ] {
            assert!(
                matches!(check("test", hr), Err(Error::DeviceLost)),
                "hr {hr:#x}"
            );
        }
    }

    #[test]
    fn out_of_memory_maps_to_out_of_device_memory() {
        assert!(matches!(
            check("test", E_OUTOFMEMORY),
            Err(Error::OutOfDeviceMemory)
        ));
    }

    #[test]
    fn other_failures_keep_the_api_name_and_code() {
        match check("ID3D12Device::Test", -2_147_024_809) {
            Err(Error::Backend { api, code }) => {
                assert_eq!(api, "ID3D12Device::Test");
                assert_eq!(code, -2_147_024_809);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(check("test", S_OK).is_ok());
    }
}
