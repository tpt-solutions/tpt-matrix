// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Command pools, command buffers and the recorder.
//!
//! Resting state: every storage buffer is in `UNORDERED_ACCESS`. A copy moves a
//! buffer to a copy state and back, so commands never leave a buffer in a state
//! another command does not expect.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::ImageLayout;

use crate::device::{Device, DeviceInner, Keep};
use crate::ffi::{
    self, check, method, vt, ComPtr, Hresult, PlacedFootprint, Ptr, ResourceBarrier,
    TextureCopyLocation, COMMAND_LIST_TYPE_DIRECT, RESOURCE_BARRIER_FLAG_NONE,
    RESOURCE_BARRIER_TYPE_TRANSITION, RESOURCE_BARRIER_TYPE_UAV, RESOURCE_STATE_COPY_DEST,
    RESOURCE_STATE_COPY_SOURCE, RESOURCE_STATE_UNORDERED_ACCESS,
    TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
    TEXTURE_DATA_PITCH_ALIGNMENT,
};
use crate::pipeline::{BindingKind, ComputePipeline, DescriptorSet, EntryView};
use crate::resource::{dxgi_format, layout_state, StorageBuffer, StorageImage};

/// The ordering a barrier asks for. Direct3D 12 expresses every case as one global UAV
/// barrier, so each variant is recorded the same way. The variants exist so that
/// code written against the Vulkan backend compiles unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
            hazards: Hazards::default(),
            _device: core::marker::PhantomData,
        };
        let recorded = f(&mut recorder);
        let result = recorded.and(match recorder.hazards.deferred {
            Some(message) => Err(Error::InvalidArgument(message)),
            None => Ok(()),
        });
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

/// Buffer hazards seen so far in one recording, by buffer identity (the address of its shared
/// state). The rules match the Vulkan recorder; see `docs/decisions.md`.
#[derive(Default)]
struct Hazards {
    /// Buffers bound by the most recent descriptor set.
    bound: Vec<usize>,
    /// Buffers a dispatch may have written, and no ComputeToTransfer barrier has ordered yet.
    shader_writes: Vec<usize>,
    /// Buffers a copy wrote, and no TransferToCompute barrier has ordered yet.
    copy_writes: Vec<usize>,
    /// The first hazard a dispatch found. `record` returns it as an error.
    deferred: Option<&'static str>,
}

fn mark(list: &mut Vec<usize>, id: usize) {
    if !list.contains(&id) {
        list.push(id);
    }
}

/// Records commands into an open command list. Only valid inside [`CommandBuffer::record`].
pub struct Recorder<'a> {
    list: Ptr,
    keeps: Vec<Keep>,
    hazards: Hazards,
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

    /// Binds the resources of `set` to the pipeline's root parameters and descriptor tables.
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
        self.hazards.bound = set
            .entries
            .iter()
            .filter_map(|entry| match entry {
                EntryView::Buffer { buffer, .. } => Some(Arc::as_ptr(buffer) as usize),
                EntryView::Image { .. } | EntryView::Sampler { .. } => None,
            })
            .collect();
        // Tables refer to the set's heaps, so the heaps must be current before any entry is bound.
        if !set.heaps.is_empty() {
            let raw: Vec<Ptr> = set.heaps.iter().map(|h| h.heap.as_ptr()).collect();
            // SAFETY: the list is recording; the heaps are kept alive by `keeps` below. Index 28
            // is SetDescriptorHeaps.
            unsafe {
                let f: unsafe extern "system" fn(Ptr, u32, *const Ptr) =
                    method(self.list, vt::LIST_SET_DESCRIPTOR_HEAPS);
                f(self.list, raw.len() as u32, raw.as_ptr());
            }
            for heap in &set.heaps {
                self.keeps.push(Keep::Heap(heap.clone()));
            }
        }
        for (index, entry) in set.entries.iter().enumerate() {
            let index = index as u32;
            match entry {
                EntryView::Buffer { kind, buffer } => {
                    match kind {
                        BindingKind::UniformBuffer => {
                            // SAFETY: the list is recording; the buffer is kept alive below. Index 37
                            // is SetComputeRootConstantBufferView.
                            unsafe {
                                let f: unsafe extern "system" fn(Ptr, u32, u64) =
                                    method(self.list, vt::LIST_SET_COMPUTE_ROOT_CBV);
                                f(self.list, index, buffer.gpu_va);
                            }
                        }
                        // Only storage buffers and uniform buffers reach this arm.
                        _ => {
                            // SAFETY: as above. Index 41 is SetComputeRootUnorderedAccessView.
                            unsafe {
                                let f: unsafe extern "system" fn(Ptr, u32, u64) =
                                    method(self.list, vt::LIST_SET_COMPUTE_ROOT_UAV);
                                f(self.list, index, buffer.gpu_va);
                            }
                        }
                    }
                    self.keeps.push(Keep::Buffer(buffer.clone()));
                }
                EntryView::Image { gpu_handle, image } => {
                    set_table(self.list, index, *gpu_handle);
                    self.keeps.push(Keep::Image(image.clone()));
                }
                EntryView::Sampler { gpu_handle } => {
                    set_table(self.list, index, *gpu_handle);
                }
            }
        }
        self.keeps.push(Keep::Pipeline(set.pipeline.clone()));
        Ok(())
    }

    /// Dispatches `x * y * z` thread groups.
    ///
    /// If a buffer this dispatch uses was written by a copy with no TransferToCompute barrier
    /// between them, [`CommandBuffer::record`] returns `InvalidArgument`.
    pub fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        let bound = self.hazards.bound.clone();
        for id in bound {
            if self.hazards.copy_writes.contains(&id) && self.hazards.deferred.is_none() {
                self.hazards.deferred = Some(
                    "dispatch reads a buffer that a copy wrote, with no TransferToCompute barrier between them",
                );
            }
            mark(&mut self.hazards.shader_writes, id);
        }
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
        self.copy_buffer_range(src, 0, dst, 0, size)
    }

    /// Copies `size` bytes starting at `src_offset` in `src` to `dst` starting at `dst_offset`.
    ///
    /// Offsets and size must be multiples of 4 bytes. Both ranges must lie inside their buffers.
    pub fn copy_buffer_range(
        &mut self,
        src: &StorageBuffer,
        src_offset: u64,
        dst: &StorageBuffer,
        dst_offset: u64,
        size: u64,
    ) -> Result<()> {
        let in_bounds = |offset: u64, len: u64, total: u64| {
            len != 0 && offset.checked_add(len).is_some_and(|end| end <= total)
        };
        if !in_bounds(src_offset, size, src.size()) || !in_bounds(dst_offset, size, dst.size()) {
            return Err(Error::InvalidArgument(
                "copy range must be non-empty and inside both buffers",
            ));
        }
        if size % 4 != 0 || src_offset % 4 != 0 || dst_offset % 4 != 0 {
            return Err(Error::InvalidArgument(
                "copy offsets and size must be multiples of 4 bytes",
            ));
        }
        if Arc::ptr_eq(&src.res, &dst.res) {
            return Err(Error::InvalidArgument(
                "source and destination must be different buffers",
            ));
        }
        let (src_id, dst_id) = (
            Arc::as_ptr(&src.res) as usize,
            Arc::as_ptr(&dst.res) as usize,
        );
        if self.hazards.shader_writes.contains(&src_id)
            || self.hazards.shader_writes.contains(&dst_id)
        {
            return Err(Error::InvalidArgument(
                "copy uses a buffer that a dispatch wrote, with no ComputeToTransfer barrier between them",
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
                dst_offset,
                src.res.resource.as_ptr(),
                src_offset,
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
        mark(&mut self.hazards.copy_writes, dst_id);
        Ok(())
    }

    /// Moves `image` from layout `from` to layout `to`.
    ///
    /// Pass the layout the image is in. [`ImageLayout::Undefined`] as the source means "keep
    /// the state the last recorded transition left", which is correct for a fresh image.
    pub fn transition_image(
        &mut self,
        image: &StorageImage,
        from: ImageLayout,
        to: ImageLayout,
    ) -> Result<()> {
        let after = layout_state(to).ok_or(Error::InvalidArgument(
            "an image cannot be transitioned to Undefined",
        ))?;
        let before = match layout_state(from) {
            Some(state) => state,
            None => image.res.state.load(Ordering::Acquire),
        };
        // SAFETY: the list is recording and the image's resource is kept alive below.
        unsafe { transition(self.list, image.res.resource.as_ptr(), before, after) };
        image.res.state.store(after, Ordering::Release);
        self.keeps.push(Keep::Image(image.res.clone()));
        Ok(())
    }

    /// Copies the top-left pixels of `src` into the image `dst`, one row per buffer row.
    ///
    /// `dst` must be in [`ImageLayout::TransferDst`]. The buffer holds the image's pixels
    /// packed row after row. Each row must be a multiple of 256 bytes (width x bytes per
    /// pixel), because Direct3D 12 copies require that alignment.
    pub fn copy_buffer_to_image(&mut self, src: &StorageBuffer, dst: &StorageImage) -> Result<()> {
        let (row_pitch, bytes) = image_copy_layout(dst)?;
        if bytes > src.size() {
            return Err(Error::InvalidArgument("buffer is too small for the image"));
        }
        require_image_state(
            dst,
            RESOURCE_STATE_COPY_DEST,
            "image must be in TransferDst before the copy",
        )?;
        let image_location = TextureCopyLocation {
            resource: dst.res.resource.as_ptr(),
            location_type: TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            placed: zeroed_footprint(),
        };
        let buffer_location = TextureCopyLocation {
            resource: src.res.resource.as_ptr(),
            location_type: TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            placed: footprint(dst, row_pitch),
        };
        // SAFETY: both resources are live and kept below. The buffer moves to COPY_SOURCE and
        // back, as in `copy_buffer`. The image is already in COPY_DEST (checked above).
        unsafe {
            transition(
                self.list,
                src.res.resource.as_ptr(),
                RESOURCE_STATE_UNORDERED_ACCESS,
                RESOURCE_STATE_COPY_SOURCE,
            );
            copy_texture(self.list, &image_location, &buffer_location);
            transition(
                self.list,
                src.res.resource.as_ptr(),
                RESOURCE_STATE_COPY_SOURCE,
                RESOURCE_STATE_UNORDERED_ACCESS,
            );
        }
        self.keeps.push(Keep::Buffer(src.res.clone()));
        self.keeps.push(Keep::Image(dst.res.clone()));
        Ok(())
    }

    /// Copies the image `src` into the start of `dst`, one row per buffer row.
    ///
    /// `src` must be in [`ImageLayout::TransferSrc`]. The row and alignment rules are the same
    /// as for [`Recorder::copy_buffer_to_image`].
    pub fn copy_image_to_buffer(&mut self, src: &StorageImage, dst: &StorageBuffer) -> Result<()> {
        let (row_pitch, bytes) = image_copy_layout(src)?;
        if bytes > dst.size() {
            return Err(Error::InvalidArgument("buffer is too small for the image"));
        }
        require_image_state(
            src,
            RESOURCE_STATE_COPY_SOURCE,
            "image must be in TransferSrc before the copy",
        )?;
        let image_location = TextureCopyLocation {
            resource: src.res.resource.as_ptr(),
            location_type: TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            placed: zeroed_footprint(),
        };
        let buffer_location = TextureCopyLocation {
            resource: dst.res.resource.as_ptr(),
            location_type: TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            placed: footprint(src, row_pitch),
        };
        // SAFETY: as in `copy_buffer_to_image`, with the buffer moving to COPY_DEST.
        unsafe {
            transition(
                self.list,
                dst.res.resource.as_ptr(),
                RESOURCE_STATE_UNORDERED_ACCESS,
                RESOURCE_STATE_COPY_DEST,
            );
            copy_texture(self.list, &buffer_location, &image_location);
            transition(
                self.list,
                dst.res.resource.as_ptr(),
                RESOURCE_STATE_COPY_DEST,
                RESOURCE_STATE_UNORDERED_ACCESS,
            );
        }
        self.keeps.push(Keep::Buffer(dst.res.clone()));
        self.keeps.push(Keep::Image(src.res.clone()));
        Ok(())
    }

    /// Orders earlier GPU writes before later GPU accesses.
    ///
    /// As on Vulkan, the barrier clears the hazards it orders: `ComputeToTransfer` clears shader
    /// writes, and `TransferToCompute` clears copy writes.
    pub fn barrier(&mut self, kind: Barrier) {
        match kind {
            Barrier::ComputeToTransfer => self.hazards.shader_writes.clear(),
            Barrier::TransferToCompute => self.hazards.copy_writes.clear(),
            Barrier::ComputeToCompute | Barrier::TransferToHost | Barrier::ComputeToHost => {}
        }
        // SAFETY: the list is recording.
        unsafe { uav_barrier(self.list) };
    }
}

/// Points descriptor table `root_index` at `gpu_handle`. Index 31 is
/// SetComputeRootDescriptorTable. The handle is passed by value, as the driver expects.
fn set_table(list: Ptr, root_index: u32, gpu_handle: u64) {
    // SAFETY: the list is recording. The caller keeps the heap that holds the handle alive.
    unsafe {
        let f: unsafe extern "system" fn(Ptr, u32, u64) =
            method(list, vt::LIST_SET_COMPUTE_ROOT_DESCRIPTOR_TABLE);
        f(list, root_index, gpu_handle);
    }
}

/// Row pitch (bytes) and total bytes of an image copy. Fails when a row is not a multiple of
/// the copy alignment.
fn image_copy_layout(image: &StorageImage) -> Result<(u32, u64)> {
    let row = image.width() as u64 * image.format().bytes_per_pixel();
    if row % TEXTURE_DATA_PITCH_ALIGNMENT as u64 != 0 {
        return Err(Error::Unsupported(
            "Direct3D 12 image copies need rows that are a multiple of 256 bytes (width x bytes per pixel)",
        ));
    }
    Ok((row as u32, row * image.height() as u64))
}

/// Fails with `message` unless `image` is in `state`. The state is the one the last recorded
/// transition left.
fn require_image_state(image: &StorageImage, state: u32, message: &'static str) -> Result<()> {
    if image.res.state.load(Ordering::Acquire) == state {
        Ok(())
    } else {
        Err(Error::InvalidArgument(message))
    }
}

fn zeroed_footprint() -> PlacedFootprint {
    PlacedFootprint {
        offset: 0,
        format: 0,
        width: 0,
        height: 0,
        depth: 0,
        row_pitch: 0,
    }
}

/// The placed footprint of a packed image: full size, with `row_pitch` bytes per row.
fn footprint(image: &StorageImage, row_pitch: u32) -> PlacedFootprint {
    PlacedFootprint {
        offset: 0,
        format: dxgi_format(image.format()),
        width: image.width(),
        height: image.height(),
        depth: 1,
        row_pitch,
    }
}

/// Copies the whole of `src` into `dst` with `CopyTextureRegion`.
///
/// # Safety
/// The list must be recording, and both locations must name live resources in the right states.
unsafe fn copy_texture(list: Ptr, dst: &TextureCopyLocation, src: &TextureCopyLocation) {
    // SAFETY: the caller guarantees the list and resources. Index 16 is CopyTextureRegion.
    unsafe {
        let f: unsafe extern "system" fn(
            Ptr,
            *const TextureCopyLocation,
            u32,
            u32,
            u32,
            *const TextureCopyLocation,
            *const std::ffi::c_void,
        ) = method(list, vt::LIST_COPY_TEXTURE_REGION);
        f(list, dst, 0, 0, 0, src, core::ptr::null());
    }
}
