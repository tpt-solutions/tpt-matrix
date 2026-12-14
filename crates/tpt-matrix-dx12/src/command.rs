// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Command pools, command buffers and the recorder.
//!
//! Resting state: every storage buffer is in `UNORDERED_ACCESS`. A copy moves a
//! buffer to a copy state and back, so commands never leave a buffer in a state
//! another command does not expect.

use std::sync::Arc;

use tpt_matrix_core::{Error, Result};

use crate::device::{Device, DeviceInner, Keep};
use crate::ffi::{
    self, check, method, vt, ComPtr, Hresult, Ptr, ResourceBarrier, COMMAND_LIST_TYPE_DIRECT,
    RESOURCE_BARRIER_FLAG_NONE, RESOURCE_BARRIER_TYPE_TRANSITION, RESOURCE_BARRIER_TYPE_UAV,
    RESOURCE_STATE_COPY_DEST, RESOURCE_STATE_COPY_SOURCE, RESOURCE_STATE_UNORDERED_ACCESS,
};
use crate::pipeline::{BindingKind, ComputePipeline, DescriptorSet};
use crate::resource::StorageBuffer;

/// The ordering a barrier asks for. Direct3D 12 expresses every case as one global UAV
/// barrier, so each variant is recorded the same way. The variants exist so that
/// code written against the Vulkan backend compiles unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Barrier {
    /// Shader writes become visible to later shader reads and writes.
    ComputeToCompute,
    /// Shader writes become visible to a later copy.
    ComputeToTransfer,
    /// Copy writes become visible to later shader reads and writes.
    TransferToCompute,
    /// Copy writes become visible to host reads after the submission fence.
    TransferToHost,
    /// Shader writes become visible to host reads after the submission fence.
    ComputeToHost,
}

/// Creates a command allocator and a list that is closed and ready to reset.
pub(crate) fn create_closed_list(device: &ComPtr) -> Result<(ComPtr, ComPtr)> {
    let mut allocator_raw: Ptr = core::ptr::null_mut();
    // SAFETY: the device is live and the out pointer is valid.
    check("ID3D12Device::CreateCommandAllocator", unsafe {
        let f: unsafe extern "system" fn(Ptr, u32, *const ffi::Guid, *mut Ptr) -> Hresult =
            method(device.as_ptr(), vt::DEVICE_CREATE_COMMAND_ALLOCATOR);
        f(
            device.as_ptr(),
            COMMAND_LIST_TYPE_DIRECT,
            &ffi::IID_ID3D12COMMANDALLOCATOR,
            &mut allocator_raw,
        )
    })?;
    let allocator = ComPtr::from_raw(allocator_raw);

    let mut list_raw: Ptr = core::ptr::null_mut();
    // SAFETY: the device and allocator are live; a null initial pipeline is allowed.
    check("ID3D12Device::CreateCommandList", unsafe {
        let f: unsafe extern "system" fn(
            Ptr,
            u32,
            u32,
            Ptr,
            Ptr,
            *const ffi::Guid,
            *mut Ptr,
        ) -> Hresult = method(device.as_ptr(), vt::DEVICE_CREATE_COMMAND_LIST);
        f(
            device.as_ptr(),
            0,
            COMMAND_LIST_TYPE_DIRECT,
            allocator.as_ptr(),
            core::ptr::null_mut(),
            &ffi::IID_ID3D12GRAPHICSCOMMANDLIST,
            &mut list_raw,
        )
    })?;
    let list = ComPtr::from_raw(list_raw);
    // SAFETY: the list was just created in the recording state and nothing else uses it.
    check("ID3D12GraphicsCommandList::Close", unsafe {
        close_list(list.as_ptr())
    })?;
    Ok((allocator, list))
}

/// # Safety
/// `list` must be a live command list in the recording state.
unsafe fn close_list(list: Ptr) -> Hresult {
    // SAFETY: the caller guarantees `list` is live. Index 9 is ID3D12GraphicsCommandList::Close.
    unsafe {
        let f: unsafe extern "system" fn(Ptr) -> Hresult = method(list, vt::LIST_CLOSE);
        f(list)
    }
}

/// # Safety
/// `list` must be a live command list in the closed state, and `allocator` must not be in use.
unsafe fn reset_list(list: Ptr, allocator: Ptr) -> Hresult {
    // SAFETY: the caller guarantees both pointers are live and idle. Index 10 is Reset.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, Ptr, Ptr) -> Hresult = method(list, vt::LIST_RESET);
        f(list, allocator, core::ptr::null_mut())
    }
}

/// # Safety
/// `list` must be a live, recording command list.
pub(crate) unsafe fn transition(list: Ptr, resource: Ptr, before: u32, after: u32) {
    let barrier = ResourceBarrier {
        barrier_type: RESOURCE_BARRIER_TYPE_TRANSITION,
        flags: RESOURCE_BARRIER_FLAG_NONE,
        resource,
        subresource: 0xFFFF_FFFF,
        state_before: before,
        state_after: after,
    };
    // SAFETY: the caller guarantees `list` is recording. Index 26 is ResourceBarrier.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, u32, *const ResourceBarrier) =
            method(list, vt::LIST_RESOURCE_BARRIER);
        f(list, 1, &barrier);
    }
}

/// # Safety
/// `list` must be a live, recording command list.
unsafe fn uav_barrier(list: Ptr) {
    let barrier = ResourceBarrier {
        barrier_type: RESOURCE_BARRIER_TYPE_UAV,
        flags: RESOURCE_BARRIER_FLAG_NONE,
        resource: core::ptr::null_mut(),
        subresource: 0,
        state_before: 0,
        state_after: 0,
    };
    // SAFETY: the caller guarantees `list` is recording. A null resource covers all UAVs.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, u32, *const ResourceBarrier) =
            method(list, vt::LIST_RESOURCE_BARRIER);
        f(list, 1, &barrier);
    }
}

/// # Safety
/// `list`, `dst` and `src` must be live, and `list` must be recording.
pub(crate) unsafe fn copy_region(
    list: Ptr,
    dst: Ptr,
    dst_offset: u64,
    src: Ptr,
    src_offset: u64,
    bytes: u64,
) {
    // SAFETY: the caller guarantees the pointers are live and the list is recording.
    // Index 15 is CopyBufferRegion.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, Ptr, u64, Ptr, u64, u64) =
            method(list, vt::LIST_COPY_BUFFER_REGION);
        f(list, dst, dst_offset, src, src_offset, bytes);
    }
}

/// A pool of command buffers. Each buffer owns its own allocator.
pub struct CommandPool {
    device: Arc<DeviceInner>,
}

impl CommandPool {
    /// Creates a pool on `device`.
    pub fn new(device: &Device) -> Result<Self> {
        Ok(Self {
            device: device.inner.clone(),
        })
    }

    /// Allocates a command buffer in the closed state.
    pub fn allocate(&self) -> Result<CommandBuffer> {
        let (allocator, list) = create_closed_list(&self.device.device)?;
        Ok(CommandBuffer {
            device: self.device.clone(),
            allocator,
            list,
            keeps: Vec::new(),
            recorded: false,
            last_submit: 0,
        })
    }
}

/// A recorded or recordable list of GPU commands.
pub struct CommandBuffer {
    pub(crate) device: Arc<DeviceInner>,
    allocator: ComPtr,
    pub(crate) list: ComPtr,
    pub(crate) keeps: Vec<Keep>,
    pub(crate) recorded: bool,
    pub(crate) last_submit: u64,
}

impl CommandBuffer {
    /// Records commands with `f`. Re-recording replaces the previous commands.
    ///
    /// Fails with [`Error::InUse`] if the last submission of this buffer has not finished.
    pub fn record<F>(&mut self, f: F) -> Result<()>
    where
        F: FnOnce(&mut Recorder<'_>) -> Result<()>,
    {
        if self.last_submit > self.device.completed_value() {
            return Err(Error::InUse);
        }
        self.recorded = false;
        self.keeps.clear();
        // The allocator must be reset before the list that uses it. Both are idle here,
        // because the last submission has completed (checked above).
        // SAFETY: the allocator is live. Index 8 is ID3D12CommandAllocator::Reset.
        let hr = unsafe {
            let f: unsafe extern "system" fn(Ptr) -> Hresult =
                method(self.allocator.as_ptr(), vt::ALLOCATOR_RESET);
            f(self.allocator.as_ptr())
        };
        check("ID3D12CommandAllocator::Reset", hr)?;
        // SAFETY: the list is closed and its allocator was just reset.
        check("ID3D12GraphicsCommandList::Reset", unsafe {
            reset_list(self.list.as_ptr(), self.allocator.as_ptr())
        })?;

        let mut recorder = Recorder {
            list: self.list.as_ptr(),
            keeps: Vec::new(),
            _device: core::marker::PhantomData,
        };
        let result = f(&mut recorder);
        let keeps = recorder.keeps;
        // SAFETY: the list is open and must be closed whether or not recording succeeded.
        let closed = check("ID3D12GraphicsCommandList::Close", unsafe {
            close_list(self.list.as_ptr())
        });
        result?;
        closed?;
        self.keeps = keeps;
        self.recorded = true;
        Ok(())
    }
}

impl Drop for CommandBuffer {
    fn drop(&mut self) {
        // The allocator must not be released while the GPU may still read the list.
        if self.last_submit > self.device.completed_value() {
            let _ = self.device.wait_value(self.last_submit, None);
        }
    }
}

/// Records commands into an open command list. Only valid inside [`CommandBuffer::record`].
pub struct Recorder<'a> {
    list: Ptr,
    keeps: Vec<Keep>,
    _device: core::marker::PhantomData<&'a DeviceInner>,
}

impl Recorder<'_> {
    /// Sets the pipeline for subsequent dispatches.
    pub fn bind_pipeline(&mut self, pipeline: &ComputePipeline) {
        // SAFETY: the list is recording and the pipeline's objects are live (held by `pipeline`).
        // Indices 25 (SetPipelineState) and 29 (SetComputeRootSignature).
        unsafe {
            let set_pso: unsafe extern "system" fn(Ptr, Ptr) =
                method(self.list, vt::LIST_SET_PIPELINE_STATE);
            set_pso(self.list, pipeline.res.pso.as_ptr());
            let set_root: unsafe extern "system" fn(Ptr, Ptr) =
                method(self.list, vt::LIST_SET_COMPUTE_ROOT_SIGNATURE);
            set_root(self.list, pipeline.res.root_signature.as_ptr());
        }
        self.keeps.push(Keep::Pipeline(pipeline.res.clone()));
    }

    /// Binds the buffers of `set` to the pipeline's root parameters.
    ///
    /// Fails with [`Error::InvalidArgument`] if `set` was built for another pipeline.
    pub fn bind_descriptor_set(
        &mut self,
        pipeline: &ComputePipeline,
        set: &DescriptorSet,
    ) -> Result<()> {
        if !Arc::ptr_eq(&pipeline.res, &set.pipeline) {
            return Err(Error::InvalidArgument(
                "descriptor set belongs to a different pipeline",
            ));
        }
        for (index, entry) in set.entries.iter().enumerate() {
            let index = index as u32;
            match entry.kind {
                BindingKind::StorageBuffer => {
                    // SAFETY: the list is recording; the buffer is kept alive by `self.keeps`
                    // below. Index 41 is SetComputeRootUnorderedAccessView.
                    unsafe {
                        let f: unsafe extern "system" fn(Ptr, u32, u64) =
                            method(self.list, vt::LIST_SET_COMPUTE_ROOT_UAV);
                        f(self.list, index, entry.buffer.gpu_va);
                    }
                }
                BindingKind::UniformBuffer => {
                    // SAFETY: as above. Index 37 is SetComputeRootConstantBufferView.
                    unsafe {
                        let f: unsafe extern "system" fn(Ptr, u32, u64) =
                            method(self.list, vt::LIST_SET_COMPUTE_ROOT_CBV);
                        f(self.list, index, entry.buffer.gpu_va);
                    }
                }
                BindingKind::StorageImage | BindingKind::Sampler => {
                    return Err(Error::Unsupported(
                        "storage images and samplers are not implemented for Direct3D 12 yet",
                    ));
                }
            }
            self.keeps.push(Keep::Buffer(entry.buffer.clone()));
        }
        self.keeps.push(Keep::Pipeline(set.pipeline.clone()));
        Ok(())
    }

    /// Dispatches `x * y * z` thread groups.
    pub fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        // SAFETY: the list is recording. Index 14 is Dispatch.
        unsafe {
            let f: unsafe extern "system" fn(Ptr, u32, u32, u32) =
                method(self.list, vt::LIST_DISPATCH);
            f(self.list, x, y, z);
        }
    }

    /// Copies `size` bytes from the start of `src` to the start of `dst`.
    ///
    /// `size` must be a non-zero multiple of 4, and `src` and `dst` must be different buffers.
    pub fn copy_buffer(
        &mut self,
        src: &StorageBuffer,
        dst: &StorageBuffer,
        size: u64,
    ) -> Result<()> {
        if size == 0 || size > src.size() || size > dst.size() {
            return Err(Error::InvalidArgument(
                "copy size must be non-zero and fit both buffers",
            ));
        }
        if size % 4 != 0 {
            return Err(Error::InvalidArgument(
                "copy size must be a multiple of 4 bytes",
            ));
        }
        if Arc::ptr_eq(&src.res, &dst.res) {
            return Err(Error::InvalidArgument(
                "source and destination must be different buffers",
            ));
        }
        // SAFETY: both resources are live (held by the arguments and recorded in `keeps`),
        // the list is recording, and the buffers are in UNORDERED_ACCESS on entry and exit.
        unsafe {
            transition(
                self.list,
                src.res.resource.as_ptr(),
                RESOURCE_STATE_UNORDERED_ACCESS,
                RESOURCE_STATE_COPY_SOURCE,
            );
            transition(
                self.list,
                dst.res.resource.as_ptr(),
                RESOURCE_STATE_UNORDERED_ACCESS,
                RESOURCE_STATE_COPY_DEST,
            );
            copy_region(
                self.list,
                dst.res.resource.as_ptr(),
                0,
                src.res.resource.as_ptr(),
                0,
                size,
            );
            transition(
                self.list,
                dst.res.resource.as_ptr(),
                RESOURCE_STATE_COPY_DEST,
                RESOURCE_STATE_UNORDERED_ACCESS,
            );
            transition(
                self.list,
                src.res.resource.as_ptr(),
                RESOURCE_STATE_COPY_SOURCE,
                RESOURCE_STATE_UNORDERED_ACCESS,
            );
        }
        self.keeps.push(Keep::Buffer(src.res.clone()));
        self.keeps.push(Keep::Buffer(dst.res.clone()));
        Ok(())
    }

    /// Orders earlier GPU writes before later GPU accesses.
    pub fn barrier(&mut self, _kind: Barrier) {
        // SAFETY: the list is recording.
        unsafe { uav_barrier(self.list) };
    }
}
