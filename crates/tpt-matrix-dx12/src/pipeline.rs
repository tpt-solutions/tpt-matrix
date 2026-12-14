// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Shaders, root signatures, compute pipelines and descriptor sets.
//!
//! Every binding is a root parameter, so no descriptor heap is needed. Binding `i` is
//! a root UAV on register `u{i}` for a storage buffer, or a root CBV on register
//! `b{i}` for a uniform buffer.

use std::sync::Arc;

use tpt_matrix_core::{Error, Result};

use crate::device::{Device, DeviceInner};
use crate::ffi::{
    self, method, vt, ComPtr, ComputePipelineStateDesc, Hresult, Ptr, RootParameter,
    RootSignatureDesc, ShaderBytecode, D3D_ROOT_SIGNATURE_VERSION_1_0, PIPELINE_STATE_FLAG_NONE,
    ROOT_PARAMETER_TYPE_CBV, ROOT_PARAMETER_TYPE_UAV, ROOT_SIGNATURE_FLAG_NONE,
};
use crate::resource::{BufferRes, StorageBuffer, UniformBuffer};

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
        Ok(Self {
            bytes: dxil.to_vec(),
        })
    }
}

/// The resource type a shader binding expects. Binding `i` takes the kind at index `i`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingKind {
    /// A read-write buffer (`RWByteAddressBuffer` or `RWStructuredBuffer` in HLSL).
    StorageBuffer,
    /// A read-only parameter block (`cbuffer` in HLSL).
    UniformBuffer,
    /// A storage image. Not implemented for Direct3D 12 yet.
    StorageImage,
    /// A sampler. Not implemented for Direct3D 12 yet.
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

        let mut parameters = Vec::with_capacity(bindings.len());
        for (i, kind) in bindings.iter().enumerate() {
            let parameter = match kind {
                BindingKind::StorageBuffer => {
                    RootParameter::root_descriptor(ROOT_PARAMETER_TYPE_UAV, i as u32)
                }
                BindingKind::UniformBuffer => {
                    RootParameter::root_descriptor(ROOT_PARAMETER_TYPE_CBV, i as u32)
                }
                BindingKind::StorageImage | BindingKind::Sampler => {
                    return Err(Error::Unsupported(
                        "storage images and samplers are not implemented for Direct3D 12 yet",
                    ));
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

/// A buffer passed to a binding.
#[derive(Clone, Copy)]
pub enum Resource<'a> {
    /// For a [`BindingKind::StorageBuffer`] binding.
    StorageBuffer(&'a StorageBuffer),
    /// For a [`BindingKind::UniformBuffer`] binding.
    UniformBuffer(&'a UniformBuffer),
}

/// Buffers bound to every binding of one pipeline.
pub struct DescriptorSet {
    pub(crate) pipeline: Arc<PipelineRes>,
    pub(crate) entries: Vec<EntryView>,
}

/// One binding of a descriptor set, as the recorder reads it.
pub(crate) struct EntryView {
    pub(crate) kind: BindingKind,
    pub(crate) buffer: Arc<BufferRes>,
}

impl DescriptorSet {
    /// Binds `resources` to `pipeline`, one per binding in order.
    ///
    /// Fails with [`Error::InvalidArgument`] if the count or any kind does not match the
    /// pipeline's bindings.
    pub fn new(pipeline: &ComputePipeline, resources: &[Resource<'_>]) -> Result<Self> {
        let kinds = &pipeline.res.bindings;
        if resources.len() != kinds.len() {
            return Err(Error::InvalidArgument("one resource is needed per binding"));
        }
        let mut entries: Vec<EntryView> = Vec::with_capacity(resources.len());
        for (kind, resource) in kinds.iter().zip(resources) {
            let buffer = match (kind, resource) {
                (BindingKind::StorageBuffer, Resource::StorageBuffer(b)) => b.res.clone(),
                (BindingKind::UniformBuffer, Resource::UniformBuffer(b)) => b.res.clone(),
                _ => {
                    return Err(Error::InvalidArgument(
                        "resource kind does not match the binding",
                    ))
                }
            };
            if !Arc::ptr_eq(&buffer.device, &pipeline.res.device) {
                return Err(Error::InvalidArgument(
                    "resource belongs to a different device",
                ));
            }
            entries.push(EntryView {
                kind: *kind,
                buffer,
            });
        }
        Ok(Self {
            pipeline: pipeline.res.clone(),
            entries,
        })
    }
}
