// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkAccessFlags, VkBufferCopy, VkBufferImageCopy, VkCommandBuffer, VkCommandBufferAllocateInfo,
    VkCommandBufferBeginInfo, VkCommandPool, VkCommandPoolCreateInfo, VkImageLayout,
    VkImageMemoryBarrier, VkImageSubresourceLayers, VkImageSubresourceRange, VkMemoryBarrier,
    VkOffset3D, VkPipelineStageFlags, VK_ACCESS_HOST_READ_BIT, VK_ACCESS_SHADER_READ_BIT,
    VK_ACCESS_SHADER_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
    VK_COMMAND_BUFFER_LEVEL_PRIMARY, VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
    VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT, VK_IMAGE_ASPECT_COLOR_BIT,
    VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_IMAGE_LAYOUT_UNDEFINED,
    VK_PIPELINE_BIND_POINT_COMPUTE, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
    VK_PIPELINE_STAGE_HOST_BIT, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
    VK_QUEUE_FAMILY_IGNORED, VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
    VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO, VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
    VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, VK_STRUCTURE_TYPE_MEMORY_BARRIER,
};
use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::vulkan::raw::Context;
use tpt_matrix_device::{Device, ImageLayout, StorageBuffer, StorageImage};

use crate::descriptor::{DescriptorSet, Held};
use crate::fence::{FenceInner, Keep};
use crate::pipeline::ComputePipeline;

/// Owns a `VkCommandPool`. Command buffers allocated from it keep it alive.
#[derive(Clone)]
pub struct CommandPool {
    inner: Arc<PoolInner>,
}

pub(crate) struct PoolInner {
    ctx: Context,
    handle: VkCommandPool,
}

// SAFETY: a pool is used to allocate and to free its buffers, and each buffer is
// used by one thread at a time (`&mut CommandBuffer`). Destruction runs once.
unsafe impl Send for PoolInner {}
// SAFETY: the same invariant as the `Send` impl above.
unsafe impl Sync for PoolInner {}

impl Drop for PoolInner {
    fn drop(&mut self) {
        // SAFETY: destroyed once, after every buffer from it was freed (buffers hold an Arc).
        unsafe {
            (self.ctx.commands().vkDestroyCommandPool)(
                self.ctx.handle(),
                self.handle,
                core::ptr::null(),
            )
        }
    }
}

impl CommandPool {
    /// Creates a pool for the device's compute queue. Buffers can be re-recorded after completion.
    pub fn new(device: &Device) -> Result<Self> {
        let ctx = device.raw();
        let info = VkCommandPoolCreateInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT,
            queueFamilyIndex: ctx.queue_family_index(),
        };
        let mut handle = VkCommandPool(0);
        // SAFETY: `info` is valid for the call.
        check("vkCreateCommandPool", unsafe {
            (ctx.commands().vkCreateCommandPool)(
                ctx.handle(),
                &info,
                core::ptr::null(),
                &mut handle,
            )
        })?;
        Ok(Self {
            inner: Arc::new(PoolInner { ctx, handle }),
        })
    }

    /// Allocates one primary command buffer.
    pub fn allocate(&self) -> Result<CommandBuffer> {
        let info = VkCommandBufferAllocateInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
            pNext: core::ptr::null(),
            commandPool: self.inner.handle,
            level: VK_COMMAND_BUFFER_LEVEL_PRIMARY,
            commandBufferCount: 1,
        };
        let mut handle = VkCommandBuffer(core::ptr::null_mut());
        // SAFETY: `info` is valid and `handle` has room for one buffer.
        check("vkAllocateCommandBuffers", unsafe {
            (self.inner.ctx.commands().vkAllocateCommandBuffers)(
                self.inner.ctx.handle(),
                &info,
                &mut handle,
            )
        })?;
        Ok(CommandBuffer {
            pool: Arc::clone(&self.inner),
            handle,
            keep: Vec::new(),
            recorded: false,
            pending: None,
        })
    }
}

/// A primary command buffer. Record with [`CommandBuffer::record`], then submit with [`crate::submit`].
pub struct CommandBuffer {
    pub(crate) pool: Arc<PoolInner>,
    pub(crate) handle: VkCommandBuffer,
    /// Resources the recorded work needs alive, and buffers marked in use.
    pub(crate) keep: Vec<Keep>,
    pub(crate) recorded: bool,
    /// The fence of the last submission, while the GPU may still execute this buffer.
    pub(crate) pending: Option<Arc<FenceInner>>,
}

// SAFETY: a command buffer is mutated only through `&mut self`, so one thread at
// a time records into it. Vulkan allows moving a buffer between threads.
unsafe impl Send for CommandBuffer {}

impl CommandBuffer {
    /// Records commands by calling `f` with a [`Recorder`].
    ///
    /// Recording replaces any previous contents. It fails with [`Error::InUse`]
    /// while a previous submission of this buffer has not completed.
    pub fn record<F>(&mut self, f: F) -> Result<()>
    where
        F: FnOnce(&mut Recorder<'_>) -> Result<()>,
    {
        if let Some(fence) = &self.pending {
            if !fence.poll()? {
                return Err(Error::InUse);
            }
            self.pending = None;
        }
        self.keep.clear();
        self.recorded = false;

        let cmds = self.pool.ctx.commands();
        let begin = VkCommandBufferBeginInfo {
            sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            pNext: core::ptr::null(),
            flags: VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
            pInheritanceInfo: core::ptr::null(),
        };
        // SAFETY: the buffer is allocated from this pool and not pending (checked above).
        check("vkBeginCommandBuffer", unsafe {
            (cmds.vkBeginCommandBuffer)(self.handle, &begin)
        })?;

        let mut rec = Recorder {
            ctx: &self.pool.ctx,
            cmd: self.handle,
            keep: &mut self.keep,
            hazards: Hazards::default(),
        };
        let recorded = f(&mut rec);
        let outcome = recorded.and(match rec.hazards.deferred {
            Some(message) => Err(Error::InvalidArgument(message)),
            None => Ok(()),
        });
        // SAFETY: the buffer is in the recording state begun above.
        let ended = check("vkEndCommandBuffer", unsafe {
            (cmds.vkEndCommandBuffer)(self.handle)
        });
        if let Err(e) = outcome.and(ended) {
            self.keep.clear();
            return Err(e);
        }
        self.recorded = true;
        Ok(())
    }
}

impl Drop for CommandBuffer {
    fn drop(&mut self) {
        // The buffer must not be freed while the GPU may still run it.
        if let Some(fence) = self.pending.take() {
            let _ = fence.wait_forever();
        }
        // SAFETY: allocated from `pool` and freed exactly once. The pool outlives it via the Arc.
        unsafe {
            (self.pool.ctx.commands().vkFreeCommandBuffers)(
                self.pool.ctx.handle(),
                self.pool.handle,
                1,
                &self.handle,
            )
        }
    }
}

/// Buffer hazards seen so far in one recording, by raw buffer handle.
///
/// Only buffers are tracked. Images are not. Dispatch-to-dispatch ordering is not tracked either,
/// because a dispatch cannot return an error. See [`Recorder::barrier`].
#[derive(Default)]
struct Hazards {
    /// Buffers bound by the most recent descriptor set, which the next dispatch uses.
    bound: Vec<u64>,
    /// Buffers a dispatch may have written, and no compute-to-transfer barrier has ordered yet.
    shader_writes: Vec<u64>,
    /// Buffers a copy wrote, and no transfer-to-compute barrier has ordered yet.
    copy_writes: Vec<u64>,
    /// The first hazard a dispatch found. `record` returns it as an error.
    deferred: Option<&'static str>,
}

fn mark(list: &mut Vec<u64>, id: u64) {
    if !list.contains(&id) {
        list.push(id);
    }
}

/// Records commands into a [`CommandBuffer`]. Only valid inside [`CommandBuffer::record`].
pub struct Recorder<'a> {
    ctx: &'a Context,
    cmd: VkCommandBuffer,
    keep: &'a mut Vec<Keep>,
    hazards: Hazards,
}

impl Recorder<'_> {
    /// Binds `pipeline` for subsequent dispatches. The command buffer keeps it alive.
    pub fn bind_pipeline(&mut self, pipeline: &ComputePipeline) {
        // SAFETY: `cmd` is recording and the pipeline handle is valid.
        unsafe {
            (self.ctx.commands().vkCmdBindPipeline)(
                self.cmd,
                VK_PIPELINE_BIND_POINT_COMPUTE,
                pipeline.inner.pipeline,
            )
        };
        self.keep.push(Keep::Object(pipeline.inner.clone()));
    }

    /// Binds a descriptor set compatible with `pipeline`.
    ///
    /// The command buffer keeps the set and its resources alive, and marks its
    /// buffers as in use until the submission completes.
    pub fn bind_descriptor_set(
        &mut self,
        pipeline: &ComputePipeline,
        set: &DescriptorSet,
    ) -> Result<()> {
        if set.inner.layout != pipeline.inner.set_layout {
            return Err(Error::InvalidArgument(
                "descriptor set was not allocated for this pipeline",
            ));
        }
        self.hazards.bound = set
            .inner
            .held
            .iter()
            .filter_map(|held| match held {
                Held::Storage(b) => Some(b.raw_handle().0),
                Held::Uniform(b) => Some(b.raw_handle().0),
                Held::Image(_) | Held::Sampler(_) => None,
            })
            .collect();
        let handle = set.inner.set;
        // SAFETY: `handle` and the pipeline layout are valid; one set at index 0.
        unsafe {
            (self.ctx.commands().vkCmdBindDescriptorSets)(
                self.cmd,
                VK_PIPELINE_BIND_POINT_COMPUTE,
                pipeline.inner.layout,
                0,
                1,
                &handle,
                0,
                core::ptr::null(),
            )
        };
        self.keep.push(Keep::Object(set.inner.clone()));
        for held in &set.inner.held {
            match held {
                Held::Storage(b) => self.keep.push(Keep::Gpu(b.gpu_use())),
                Held::Uniform(b) => self.keep.push(Keep::Gpu(b.gpu_use())),
                Held::Image(i) => self.keep.push(Keep::Object(Arc::new(i.clone()))),
                Held::Sampler(s) => self.keep.push(Keep::Object(Arc::new(s.clone()))),
            }
        }
        Ok(())
    }

    /// Launches `x * y * z` workgroups of the bound pipeline.
    ///
    /// If a buffer this dispatch uses was written by a copy with no transfer-to-compute barrier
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
        // SAFETY: `cmd` is recording. Validity of the bound state is the caller's responsibility, as in Vulkan.
        unsafe { (self.ctx.commands().vkCmdDispatch)(self.cmd, x, y, z) };
    }

    /// Copies `size` bytes from the start of `src` to the start of `dst`.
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
    /// Both ranges must lie inside their buffers. The two buffers must differ, as in
    /// [`Recorder::copy_buffer`].
    pub fn copy_buffer_range(
        &mut self,
        src: &StorageBuffer,
        src_offset: u64,
        dst: &StorageBuffer,
        dst_offset: u64,
        size: u64,
    ) -> Result<()> {
        let in_bounds = |offset: u64, len: u64, total: u64| {
            size != 0 && offset.checked_add(len).is_some_and(|end| end <= total)
        };
        if !in_bounds(src_offset, size, src.size()) || !in_bounds(dst_offset, size, dst.size()) {
            return Err(Error::InvalidArgument(
                "copy range must be non-empty and inside both buffers",
            ));
        }
        let (src_id, dst_id) = (src.raw_handle().0, dst.raw_handle().0);
        if src_id == dst_id {
            return Err(Error::InvalidArgument(
                "copy_buffer needs two different buffers; Vulkan forbids overlapping regions in one buffer",
            ));
        }
        if self.hazards.shader_writes.contains(&src_id)
            || self.hazards.shader_writes.contains(&dst_id)
        {
            return Err(Error::InvalidArgument(
                "copy uses a buffer that a dispatch wrote, with no ComputeToTransfer barrier between them",
            ));
        }
        let region = VkBufferCopy {
            srcOffset: src_offset,
            dstOffset: dst_offset,
            size,
        };
        // SAFETY: both buffers are valid, and the region lies inside both.
        unsafe {
            (self.ctx.commands().vkCmdCopyBuffer)(
                self.cmd,
                src.raw_handle(),
                dst.raw_handle(),
                1,
                &region,
            )
        };
        self.keep.push(Keep::Gpu(src.gpu_use()));
        self.keep.push(Keep::Gpu(dst.gpu_use()));
        mark(&mut self.hazards.copy_writes, dst_id);
        Ok(())
    }

    /// Moves `image` from layout `from` to layout `to`.
    ///
    /// The caller names both layouts. Pass the layout the image is actually in,
    /// or the GPU result is undefined.
    pub fn transition_image(
        &mut self,
        image: &StorageImage,
        from: ImageLayout,
        to: ImageLayout,
    ) -> Result<()> {
        let (src_stage, src_access) = layout_access(from, true);
        let (dst_stage, dst_access) = layout_access(to, false);
        let barrier = VkImageMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
            pNext: core::ptr::null(),
            srcAccessMask: src_access,
            dstAccessMask: dst_access,
            oldLayout: vk_layout(from),
            newLayout: vk_layout(to),
            srcQueueFamilyIndex: VK_QUEUE_FAMILY_IGNORED,
            dstQueueFamilyIndex: VK_QUEUE_FAMILY_IGNORED,
            image: image.raw_handle(),
            subresourceRange: color_range(),
        };
        // SAFETY: one image barrier for a valid image; masks match the layouts.
        unsafe {
            (self.ctx.commands().vkCmdPipelineBarrier)(
                self.cmd,
                src_stage,
                dst_stage,
                0,
                0,
                core::ptr::null(),
                0,
                core::ptr::null(),
                1,
                &barrier,
            )
        };
        self.keep.push(Keep::Object(Arc::new(image.clone())));
        Ok(())
    }

    /// Copies the top-left `width` x `height` pixels of `src` into the image `dst`.
    ///
    /// `dst` must be in [`ImageLayout::TransferDst`]. `src` must hold at least `width * height` pixels.
    pub fn copy_buffer_to_image(&mut self, src: &StorageBuffer, dst: &StorageImage) -> Result<()> {
        let bytes = dst.width() as u64 * dst.height() as u64 * dst.format().bytes_per_pixel();
        if bytes > src.size() {
            return Err(Error::InvalidArgument("buffer is too small for the image"));
        }
        let region = image_region(dst);
        // SAFETY: the buffer and image are valid; the copy region lies inside both.
        unsafe {
            (self.ctx.commands().vkCmdCopyBufferToImage)(
                self.cmd,
                src.raw_handle(),
                dst.raw_handle(),
                VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                1,
                &region,
            )
        };
        self.keep.push(Keep::Gpu(src.gpu_use()));
        self.keep.push(Keep::Object(Arc::new(dst.clone())));
        Ok(())
    }

    /// Copies the image `src` into `dst`, filling its first `width * height` pixels.
    ///
    /// `src` must be in [`ImageLayout::TransferSrc`].
    pub fn copy_image_to_buffer(&mut self, src: &StorageImage, dst: &StorageBuffer) -> Result<()> {
        let bytes = src.width() as u64 * src.height() as u64 * src.format().bytes_per_pixel();
        if bytes > dst.size() {
            return Err(Error::InvalidArgument("buffer is too small for the image"));
        }
        let region = image_region(src);
        // SAFETY: the buffer and image are valid; the copy region lies inside both.
        unsafe {
            (self.ctx.commands().vkCmdCopyImageToBuffer)(
                self.cmd,
                src.raw_handle(),
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                dst.raw_handle(),
                1,
                &region,
            )
        };
        self.keep.push(Keep::Gpu(dst.gpu_use()));
        self.keep.push(Keep::Object(Arc::new(src.clone())));
        Ok(())
    }

    /// Records a global memory barrier for the given ordering.
    ///
    /// The barrier also clears the hazards it orders: `ComputeToTransfer` clears the shader writes
    /// that copies may now read, and `TransferToCompute` clears the copy writes that shaders may
    /// now read. `ComputeToCompute` does not clear shader writes, because a later copy still needs
    /// `ComputeToTransfer`.
    pub fn barrier(&mut self, kind: Barrier) {
        match kind {
            Barrier::ComputeToTransfer => self.hazards.shader_writes.clear(),
            Barrier::TransferToCompute => self.hazards.copy_writes.clear(),
            Barrier::ComputeToCompute | Barrier::TransferToHost | Barrier::ComputeToHost => {}
        }
        let (src_stage, src_access, dst_stage, dst_access) = kind.masks();
        let barrier = VkMemoryBarrier {
            sType: VK_STRUCTURE_TYPE_MEMORY_BARRIER,
            pNext: core::ptr::null(),
            srcAccessMask: src_access,
            dstAccessMask: dst_access,
        };
        // SAFETY: one global memory barrier with masks valid for these stages.
        unsafe {
            (self.ctx.commands().vkCmdPipelineBarrier)(
                self.cmd,
                src_stage,
                dst_stage,
                0,
                1,
                &barrier,
                0,
                core::ptr::null(),
                0,
                core::ptr::null(),
            )
        };
    }
}

fn vk_layout(layout: ImageLayout) -> VkImageLayout {
    match layout {
        ImageLayout::Undefined => VK_IMAGE_LAYOUT_UNDEFINED,
        ImageLayout::General => VK_IMAGE_LAYOUT_GENERAL,
        ImageLayout::TransferSrc => VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        ImageLayout::TransferDst => VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
        _ => unreachable!(
            "unhandled image layout variant: this backend predates the tpt-matrix-device enum"
        ),
    }
}

/// The stage and access masks for an image layout, on the source or destination side of a barrier.
fn layout_access(layout: ImageLayout, source: bool) -> (VkPipelineStageFlags, VkAccessFlags) {
    match (layout, source) {
        (ImageLayout::Undefined, _) => (VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, 0),
        (ImageLayout::General, true) => (
            VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
            VK_ACCESS_SHADER_WRITE_BIT,
        ),
        (ImageLayout::General, false) => (
            VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
            VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT,
        ),
        (ImageLayout::TransferSrc, _) => {
            (VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_READ_BIT)
        }
        (ImageLayout::TransferDst, _) => {
            (VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_WRITE_BIT)
        }
        _ => unreachable!(
            "unhandled image layout variant: this backend predates the tpt-matrix-device enum"
        ),
    }
}

fn color_range() -> VkImageSubresourceRange {
    VkImageSubresourceRange {
        aspectMask: VK_IMAGE_ASPECT_COLOR_BIT,
        baseMipLevel: 0,
        levelCount: 1,
        baseArrayLayer: 0,
        layerCount: 1,
    }
}

fn image_region(image: &StorageImage) -> VkBufferImageCopy {
    VkBufferImageCopy {
        bufferOffset: 0,
        bufferRowLength: 0,
        bufferImageHeight: 0,
        imageSubresource: VkImageSubresourceLayers {
            aspectMask: VK_IMAGE_ASPECT_COLOR_BIT,
            mipLevel: 0,
            baseArrayLayer: 0,
            layerCount: 1,
        },
        imageOffset: VkOffset3D { x: 0, y: 0, z: 0 },
        imageExtent: tpt_matrix_core::vulkan::sys::VkExtent3D {
            width: image.width(),
            height: image.height(),
            depth: 1,
        },
    }
}

/// The ordering a [`Recorder::barrier`] enforces, for buffer data.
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

impl Barrier {
    fn masks(
        self,
    ) -> (
        VkPipelineStageFlags,
        VkAccessFlags,
        VkPipelineStageFlags,
        VkAccessFlags,
    ) {
        use Barrier::*;
        match self {
            ComputeToCompute => (
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                VK_ACCESS_SHADER_WRITE_BIT,
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT,
            ),
            ComputeToTransfer => (
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                VK_ACCESS_SHADER_WRITE_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_ACCESS_TRANSFER_READ_BIT,
            ),
            TransferToCompute => (
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_ACCESS_TRANSFER_WRITE_BIT,
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT,
            ),
            TransferToHost => (
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_ACCESS_TRANSFER_WRITE_BIT,
                VK_PIPELINE_STAGE_HOST_BIT,
                VK_ACCESS_HOST_READ_BIT,
            ),
            ComputeToHost => (
                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                VK_ACCESS_SHADER_WRITE_BIT,
                VK_PIPELINE_STAGE_HOST_BIT,
                VK_ACCESS_HOST_READ_BIT,
            ),
        }
    }
}
