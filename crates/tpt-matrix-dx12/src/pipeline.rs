// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Shaders, root signatures, compute pipelines and descriptor sets.
//!
//! Binding `i` uses register number `i` of its kind. A storage buffer is a root UAV
//! (`u{i}`) and a uniform buffer is a root CBV (`b{i}`). Both go straight into the root
//! signature. A storage image is a UAV descriptor (`u{i}`) and a sampler is a sampler
//! descriptor (`s{i}`). Each is read through a one-entry descriptor table, and its
//! descriptor lives in a shader-visible heap that the descriptor set creates.

use std::sync::Arc;

use tpt_matrix_core::{Error, Result};

use crate::device::{Device, DeviceInner};
use tpt_matrix_device::SamplerDesc;

use crate::ffi::{
    self, method, vt, ComPtr, ComputePipelineStateDesc, D3dSamplerDesc, DescriptorRange, Hresult,
    Ptr, RootParameter, RootSignatureDesc, ShaderBytecode, UavDesc, D3D_ROOT_SIGNATURE_VERSION_1_0,
    DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, DESCRIPTOR_HEAP_TYPE_SAMPLER, DESCRIPTOR_RANGE_OFFSET_APPEND,
    DESCRIPTOR_RANGE_TYPE_SAMPLER, DESCRIPTOR_RANGE_TYPE_UAV, PIPELINE_STATE_FLAG_NONE,
    ROOT_PARAMETER_TYPE_CBV, ROOT_PARAMETER_TYPE_UAV, ROOT_SIGNATURE_FLAG_NONE,
};
use crate::resource::{
    dxgi_format, BufferRes, ImageRes, Sampler, StorageBuffer, StorageImage, UniformBuffer,
};

/// Most bindings one pipeline may declare. Each root descriptor costs 2 of the 64 DWORDs
/// a root signature may use, so 32 is the limit.
pub(crate) const MAX_BINDINGS: usize = 32;

/// A compiled DXIL shader container.
pub struct ShaderModule {
    bytes: Vec<u8>,
}

impl ShaderModule {
    /// Wraps DXIL bytes, as produced by `dxc -T cs_6_0`. The size and the `DXBC` container
    /// header are checked here. The driver checks the shader when the pipeline is created.
    pub fn from_dxil(_device: &Device, dxil: &[u8]) -> Result<Self> {
        check_dxil(dxil)?;
        Ok(Self {
            bytes: dxil.to_vec(),
        })
    }
}

/// Checks the DXBC container header of a DXIL blob, without touching the driver.
fn check_dxil(dxil: &[u8]) -> Result<()> {
    // A DXBC container header is 32 bytes: magic, hash, version, total size, part count.
    if dxil.len() < 32 || &dxil[..4] != b"DXBC" {
        return Err(Error::InvalidArgument(
            "not a DXIL container (missing DXBC header)",
        ));
    }
    let total = u32::from_le_bytes([dxil[24], dxil[25], dxil[26], dxil[27]]) as usize;
    if total != dxil.len() {
        return Err(Error::InvalidArgument(
            "DXIL container size does not match its header",
        ));
    }
    Ok(())
}

/// Fuzzing entry point: runs the container check on arbitrary bytes. Built only under
/// `cargo fuzz` (`--cfg fuzzing`), so it is not part of the public API.
#[cfg(fuzzing)]
#[doc(hidden)]
pub fn fuzz_check_dxil(dxil: &[u8]) -> bool {
    check_dxil(dxil).is_ok()
}

/// The resource type a shader binding expects. Binding `i` takes the kind at index `i`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingKind {
    /// A read-write buffer (`RWByteAddressBuffer` or `RWStructuredBuffer` in HLSL).
    StorageBuffer,
    /// A read-only parameter block (`cbuffer` in HLSL).
    UniformBuffer,
    /// A storage image (`RWTexture2D` in HLSL).
    StorageImage,
    /// A sampler (`SamplerState` in HLSL).
    Sampler,
}

/// The driver objects of a pipeline, shared with pending work.
pub(crate) struct PipelineRes {
    pub(crate) root_signature: ComPtr,
    pub(crate) pso: ComPtr,
    pub(crate) bindings: Vec<BindingKind>,
    pub(crate) device: Arc<DeviceInner>,
}

/// A compute pipeline: a shader, its root signature, and the binding kinds.
pub struct ComputePipeline {
    pub(crate) res: Arc<PipelineRes>,
}

impl ComputePipeline {
    /// Creates a pipeline from `shader`. The entry point must be `"main"`. The HLSL must
    /// be compiled with `-E main`.
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        entry: &str,
        bindings: &[BindingKind],
    ) -> Result<Self> {
        if entry != "main" {
            return Err(Error::InvalidArgument(
                "the Direct3D 12 backend requires the entry point to be \"main\"",
            ));
        }
        if bindings.is_empty() {
            return Err(Error::InvalidArgument(
                "a compute pipeline needs at least one binding",
            ));
        }
        if bindings.len() > MAX_BINDINGS {
            return Err(Error::InvalidArgument("at most 32 bindings are supported"));
        }

        // Descriptor ranges for the table bindings. They are built first, so the pointers the
        // root parameters take stay valid (the vector is not changed after this point).
        let mut ranges: Vec<DescriptorRange> = Vec::new();
        for (i, kind) in bindings.iter().enumerate() {
            let range_type = match kind {
                BindingKind::StorageImage => DESCRIPTOR_RANGE_TYPE_UAV,
                BindingKind::Sampler => DESCRIPTOR_RANGE_TYPE_SAMPLER,
                _ => continue,
            };
            ranges.push(DescriptorRange {
                range_type,
                num_descriptors: 1,
                base_shader_register: i as u32,
                register_space: 0,
                offset_in_descriptors: DESCRIPTOR_RANGE_OFFSET_APPEND,
            });
        }

        let mut parameters = Vec::with_capacity(bindings.len());
        let mut next_range = 0usize;
        for (i, kind) in bindings.iter().enumerate() {
            let parameter = match kind {
                BindingKind::StorageBuffer => {
                    RootParameter::root_descriptor(ROOT_PARAMETER_TYPE_UAV, i as u32)
                }
                BindingKind::UniformBuffer => {
                    RootParameter::root_descriptor(ROOT_PARAMETER_TYPE_CBV, i as u32)
                }
                BindingKind::StorageImage | BindingKind::Sampler => {
                    let table =
                        RootParameter::descriptor_table(&ranges[next_range..next_range + 1]);
                    next_range += 1;
                    table
                }
            };
            parameters.push(parameter);
        }

        let desc = RootSignatureDesc {
            num_parameters: parameters.len() as u32,
            parameters: parameters.as_ptr(),
            num_static_samplers: 0,
            static_samplers: core::ptr::null(),
            flags: ROOT_SIGNATURE_FLAG_NONE,
        };
        let mut blob_raw: Ptr = core::ptr::null_mut();
        let mut error_raw: Ptr = core::ptr::null_mut();
        // SAFETY: `desc` points at `parameters`, which lives for the call. The out pointers are valid.
        let hr = unsafe {
            (device.inner.serialize_fn())(
                &desc,
                D3D_ROOT_SIGNATURE_VERSION_1_0,
                &mut blob_raw,
                &mut error_raw,
            )
        };
        let _error_blob = ComPtr::from_raw(error_raw);
        let blob = ComPtr::from_raw(blob_raw);
        ffi::check("D3D12SerializeRootSignature", hr)?;

        // SAFETY: the blob is live. Index 3 is ID3DBlob::GetBufferPointer.
        let data = unsafe {
            let f: unsafe extern "system" fn(Ptr) -> *mut std::ffi::c_void =
                method(blob.as_ptr(), ffi::vt::BLOB_GET_POINTER);
            f(blob.as_ptr())
        };
        // SAFETY: the blob is live. Index 4 is ID3DBlob::GetBufferSize.
        let size = unsafe {
            let f: unsafe extern "system" fn(Ptr) -> usize =
                method(blob.as_ptr(), ffi::vt::BLOB_GET_SIZE);
            f(blob.as_ptr())
        };

        let mut root_raw: Ptr = core::ptr::null_mut();
        // SAFETY: the device is live; `data` and `size` describe the blob, which is alive. Index 16 is CreateRootSignature.
        let hr = unsafe {
            let f: unsafe extern "system" fn(
                Ptr,
                u32,
                *const std::ffi::c_void,
                usize,
                *const ffi::Guid,
                *mut Ptr,
            ) -> Hresult = method(
                device.inner.device.as_ptr(),
                vt::DEVICE_CREATE_ROOT_SIGNATURE,
            );
            f(
                device.inner.device.as_ptr(),
                0,
                data,
                size,
                &ffi::IID_ID3D12ROOTSIGNATURE,
                &mut root_raw,
            )
        };
        let root_signature = ComPtr::from_raw(root_raw);
        ffi::check("ID3D12Device::CreateRootSignature", hr)?;

        let pso_desc = ComputePipelineStateDesc {
            root_signature: root_signature.as_ptr(),
            cs: ShaderBytecode {
                bytecode: shader.bytes.as_ptr() as *const std::ffi::c_void,
                length: shader.bytes.len(),
            },
            node_mask: 0,
            cached_blob: core::ptr::null(),
            cached_blob_size: 0,
            flags: PIPELINE_STATE_FLAG_NONE,
        };
        let mut pso_raw: Ptr = core::ptr::null_mut();
        // SAFETY: the device and root signature are live; `pso_desc` points at the shader bytes,
        // which live for the call. Index 11 is CreateComputePipelineState.
        let hr = unsafe {
            let f: unsafe extern "system" fn(
                Ptr,
                *const ComputePipelineStateDesc,
                *const ffi::Guid,
                *mut Ptr,
            ) -> Hresult = method(
                device.inner.device.as_ptr(),
                vt::DEVICE_CREATE_COMPUTE_PIPELINE_STATE,
            );
            f(
                device.inner.device.as_ptr(),
                &pso_desc,
                &ffi::IID_ID3D12PIPELINESTATE,
                &mut pso_raw,
            )
        };
        let pso = ComPtr::from_raw(pso_raw);
        ffi::check("ID3D12Device::CreateComputePipelineState", hr)?;

        Ok(Self {
            res: Arc::new(PipelineRes {
                root_signature,
                pso,
                bindings: bindings.to_vec(),
                device: device.inner.clone(),
            }),
        })
    }

    /// The binding kinds, in binding order.
    pub fn bindings(&self) -> &[BindingKind] {
        &self.res.bindings
    }
}

/// A resource passed to a binding.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Resource<'a> {
    /// For a [`BindingKind::StorageBuffer`] binding.
    StorageBuffer(&'a StorageBuffer),
    /// For a [`BindingKind::UniformBuffer`] binding.
    UniformBuffer(&'a UniformBuffer),
    /// For a [`BindingKind::StorageImage`] binding.
    StorageImage(&'a StorageImage),
    /// For a [`BindingKind::Sampler`] binding.
    Sampler(&'a Sampler),
}

/// A shader-visible descriptor heap that a descriptor set owns.
pub(crate) struct HeapRes {
    pub(crate) heap: ComPtr,
    pub(crate) heap_type: u32,
}

/// Descriptors bound to every binding of one pipeline.
pub struct DescriptorSet {
    pub(crate) pipeline: Arc<PipelineRes>,
    pub(crate) entries: Vec<EntryView>,
    /// The heaps the entries' descriptors live in: at most one per heap type.
    pub(crate) heaps: Vec<Arc<HeapRes>>,
}

/// One binding of a descriptor set, as the recorder reads it.
pub(crate) enum EntryView {
    /// A root descriptor: the buffer's address goes straight into the root signature.
    Buffer {
        kind: BindingKind,
        buffer: Arc<BufferRes>,
    },
    /// A descriptor table entry for a storage image.
    Image {
        gpu_handle: u64,
        image: Arc<ImageRes>,
    },
    /// A descriptor table entry for a sampler.
    Sampler { gpu_handle: u64 },
}

impl DescriptorSet {
    /// Binds `resources` to `pipeline`, one per binding in order.
    ///
    /// Fails with [`Error::InvalidArgument`] if the count or any kind does not match the
    /// pipeline's bindings, or if a resource belongs to another device.
    pub fn new(pipeline: &ComputePipeline, resources: &[Resource<'_>]) -> Result<Self> {
        let kinds = &pipeline.res.bindings;
        if resources.len() != kinds.len() {
            return Err(Error::InvalidArgument("one resource is needed per binding"));
        }
        let device = &pipeline.res.device;
        let image_count = kinds
            .iter()
            .filter(|k| **k == BindingKind::StorageImage)
            .count();
        let sampler_count = kinds.iter().filter(|k| **k == BindingKind::Sampler).count();

        // One heap per descriptor type that the set uses. A heap is created only when needed.
        let uav_heap = if image_count > 0 {
            Some(Arc::new(HeapRes {
                heap: device
                    .create_descriptor_heap(DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, image_count as u32)?,
                heap_type: DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            }))
        } else {
            None
        };
        let sampler_heap = if sampler_count > 0 {
            Some(Arc::new(HeapRes {
                heap: device
                    .create_descriptor_heap(DESCRIPTOR_HEAP_TYPE_SAMPLER, sampler_count as u32)?,
                heap_type: DESCRIPTOR_HEAP_TYPE_SAMPLER,
            }))
        } else {
            None
        };

        let mut entries: Vec<EntryView> = Vec::with_capacity(resources.len());
        let mut next_uav = 0u32;
        let mut next_sampler = 0u32;
        for (kind, resource) in kinds.iter().zip(resources) {
            let entry = match (kind, resource) {
                (BindingKind::StorageBuffer, Resource::StorageBuffer(b)) => {
                    check_device(device, &b.res.device)?;
                    EntryView::Buffer {
                        kind: *kind,
                        buffer: b.res.clone(),
                    }
                }
                (BindingKind::UniformBuffer, Resource::UniformBuffer(b)) => {
                    check_device(device, &b.res.device)?;
                    EntryView::Buffer {
                        kind: *kind,
                        buffer: b.res.clone(),
                    }
                }
                (BindingKind::StorageImage, Resource::StorageImage(image)) => {
                    check_device(device, &image.res.device)?;
                    let heap = uav_heap.as_ref().ok_or(Error::InvalidArgument(
                        "internal: no descriptor heap for storage images",
                    ))?;
                    let slot = next_uav;
                    next_uav += 1;
                    write_image_view(device, heap, slot, &image.res)?;
                    EntryView::Image {
                        gpu_handle: gpu_handle(device, heap, slot),
                        image: image.res.clone(),
                    }
                }
                (BindingKind::Sampler, Resource::Sampler(sampler)) => {
                    check_device(device, &sampler.device)?;
                    let heap = sampler_heap.as_ref().ok_or(Error::InvalidArgument(
                        "internal: no descriptor heap for samplers",
                    ))?;
                    let slot = next_sampler;
                    next_sampler += 1;
                    write_sampler(device, heap, slot, sampler.desc);
                    EntryView::Sampler {
                        gpu_handle: gpu_handle(device, heap, slot),
                    }
                }
                _ => {
                    return Err(Error::InvalidArgument(
                        "resource kind does not match the binding",
                    ))
                }
            };
            entries.push(entry);
        }
        let heaps = uav_heap.into_iter().chain(sampler_heap).collect();
        Ok(Self {
            pipeline: pipeline.res.clone(),
            entries,
            heaps,
        })
    }
}

/// Fails if `resource` was created on a different device than the pipeline.
fn check_device(device: &Arc<DeviceInner>, resource: &Arc<DeviceInner>) -> Result<()> {
    if Arc::ptr_eq(device, resource) {
        Ok(())
    } else {
        Err(Error::InvalidArgument(
            "resource belongs to a different device",
        ))
    }
}

/// The CPU handle of descriptor `slot` in `heap`.
fn cpu_handle(device: &DeviceInner, heap: &HeapRes, slot: u32) -> usize {
    // The SDK returns this handle through a hidden buffer, passed as the second argument.
    // Index 9 is
    // ID3D12DescriptorHeap::GetCPUDescriptorHandleForHeapStart.
    let mut start = 0usize;
    // SAFETY: the heap is live, and `start` is the return buffer the callee writes.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, *mut usize) -> *mut usize =
            method(heap.heap.as_ptr(), vt::HEAP_GET_CPU_HANDLE_FOR_START);
        f(heap.heap.as_ptr(), &mut start);
    }
    start + (slot * device.descriptor_increment(heap.heap_type)) as usize
}

/// The GPU handle of descriptor `slot` in `heap`. Only shader-visible heaps have one.
fn gpu_handle(device: &DeviceInner, heap: &HeapRes, slot: u32) -> u64 {
    // As for the CPU handle, the result comes back through a hidden buffer. Index 10 is ID3D12DescriptorHeap::GetGPUDescriptorHandleForHeapStart.
    let mut start = 0u64;
    // SAFETY: the heap is live and shader-visible, and `start` is the return buffer.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, *mut u64) -> *mut u64 =
            method(heap.heap.as_ptr(), vt::HEAP_GET_GPU_HANDLE_FOR_START);
        f(heap.heap.as_ptr(), &mut start);
    }
    start + (slot * device.descriptor_increment(heap.heap_type)) as u64
}

/// Writes a UAV descriptor for `image` into `slot` of `heap`.
fn write_image_view(
    device: &Arc<DeviceInner>,
    heap: &HeapRes,
    slot: u32,
    image: &ImageRes,
) -> Result<()> {
    let desc = UavDesc {
        format: dxgi_format(image.format),
        view_dimension: ffi::UAV_DIMENSION_TEXTURE2D,
        // Texture2D's MipSlice and PlaneSlice are both zero: the first mip of the first plane.
        union_words: [0; 4],
    };
    let dest = cpu_handle(device, heap, slot);
    // SAFETY: the device and resource are live; `desc` is valid for the call. A null counter
    // resource is allowed for images. Index 19 is CreateUnorderedAccessView.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, Ptr, Ptr, *const UavDesc, usize) = method(
            device.device.as_ptr(),
            vt::DEVICE_CREATE_UNORDERED_ACCESS_VIEW,
        );
        f(
            device.device.as_ptr(),
            image.resource.as_ptr(),
            core::ptr::null_mut(),
            &desc,
            dest,
        );
    }
    Ok(())
}

/// Writes a sampler descriptor for `desc` into `slot` of `heap`.
fn write_sampler(device: &Arc<DeviceInner>, heap: &HeapRes, slot: u32, desc: SamplerDesc) {
    let (filter, address) = (
        match desc.filter {
            tpt_matrix_device::Filter::Nearest => ffi::FILTER_MIN_MAG_MIP_POINT,
            tpt_matrix_device::Filter::Linear => ffi::FILTER_MIN_MAG_MIP_LINEAR,
            _ => unreachable!(
                "unhandled filter variant: this backend predates the tpt-matrix-device enum"
            ),
        },
        match desc.address {
            tpt_matrix_device::AddressMode::Repeat => ffi::TEXTURE_ADDRESS_MODE_WRAP,
            tpt_matrix_device::AddressMode::ClampToEdge => ffi::TEXTURE_ADDRESS_MODE_CLAMP,
            _ => unreachable!(
                "unhandled address mode variant: this backend predates the tpt-matrix-device enum"
            ),
        },
    );
    let d3d = D3dSamplerDesc {
        filter,
        address_u: address,
        address_v: address,
        address_w: address,
        mip_lod_bias: 0.0,
        max_anisotropy: 1,
        comparison_func: ffi::COMPARISON_FUNC_NEVER,
        border_color: [0.0; 4],
        min_lod: 0.0,
        max_lod: ffi::FLOAT32_MAX,
    };
    let dest = cpu_handle(device, heap, slot);
    // SAFETY: the device is live; `d3d` is valid for the call. Index 22 is CreateSampler.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, *const D3dSamplerDesc, usize) =
            method(device.device.as_ptr(), vt::DEVICE_CREATE_SAMPLER);
        f(device.device.as_ptr(), &d3d, dest);
    }
}
