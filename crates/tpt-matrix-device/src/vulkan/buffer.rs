// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkBuffer, VkBufferCreateInfo, VkBufferUsageFlags, VkMemoryPropertyFlagBits,
    VkMemoryRequirements, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT, VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    VK_BUFFER_USAGE_TRANSFER_SRC_BIT, VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
    VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
    VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
    VK_SHARING_MODE_EXCLUSIVE, VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
};
use tpt_matrix_core::{Error, Result};

use super::device::{Device, DeviceInner};
use super::memory::Allocation;

/// Shared state of a buffer. Lives until the last handle and the last pending GPU use are gone.
pub(crate) struct BufferInner {
    pub(crate) device: Arc<DeviceInner>,
    pub(crate) handle: VkBuffer,
    allocation: Allocation,
    size: u64,
    /// Number of submitted-but-unfinished GPU uses. Host access is refused while non-zero.
    in_use: AtomicUsize,
}

// SAFETY: the mapping behind `allocation` is owned by the device's pools and
// valid until this buffer is freed. Host access is refused while the GPU may
// use the buffer, so the CPU never races the GPU on these bytes.
unsafe impl Send for BufferInner {}
// SAFETY: the same invariant as the `Send` impl above.
unsafe impl Sync for BufferInner {}

impl BufferInner {
    /// Creates a buffer of `size` bytes with `usage`, backed by host-visible memory.
    ///
    /// `preferred` names the memory properties to prefer when several heaps qualify.
    pub(crate) fn create(
        device: &Arc<DeviceInner>,
        size: u64,
        usage: VkBufferUsageFlags,
        preferred: VkMemoryPropertyFlagBits,
    ) -> Result<Self> {
        let cmds = &device.cmds;
        let create = VkBufferCreateInfo {
            sType: VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            size,
            usage: usage | VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            sharingMode: VK_SHARING_MODE_EXCLUSIVE,
            queueFamilyIndexCount: 0,
            pQueueFamilyIndices: core::ptr::null(),
        };
        let mut handle = VkBuffer(0);
        // SAFETY: `create` is fully initialized; no allocator callbacks are used.
        check("vkCreateBuffer", unsafe {
            (cmds.vkCreateBuffer)(device.handle, &create, core::ptr::null(), &mut handle)
        })?;

        let result = (|| {
            // SAFETY: VkMemoryRequirements holds only integers, so all-zero is a valid value.
            let mut req: VkMemoryRequirements = unsafe { core::mem::zeroed() };
            // SAFETY: `handle` was created above and is valid.
            unsafe { (cmds.vkGetBufferMemoryRequirements)(device.handle, handle, &mut req) };
            let memory_type = device
                .find_memory_type(
                    req.memoryTypeBits,
                    VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                    preferred,
                )
                .ok_or(Error::NoSuitableDevice)?;
            let allocation = device.pools().allocate(device, req, memory_type)?;
            // SAFETY: the memory and offset come from a live block and satisfy the buffer's alignment.
            if let Err(e) = check("vkBindBufferMemory", unsafe {
                (cmds.vkBindBufferMemory)(
                    device.handle,
                    handle,
                    allocation.memory,
                    allocation.offset,
                )
            }) {
                device.pools().free(allocation);
                return Err(e);
            }
            Ok(allocation)
        })();

        match result {
            Ok(allocation) => Ok(Self {
                device: Arc::clone(device),
                handle,
                allocation,
                size,
                in_use: AtomicUsize::new(0),
            }),
            Err(e) => {
                // SAFETY: the buffer was created above and never escaped.
                unsafe { (cmds.vkDestroyBuffer)(device.handle, handle, core::ptr::null()) };
                Err(e)
            }
        }
    }

    fn check_host_access(&self, offset: u64, len: u64) -> Result<()> {
        offset
            .checked_add(len)
            .filter(|&end| end <= self.size)
            .ok_or(Error::InvalidArgument("access exceeds buffer size"))?;
        if self.in_use.load(Ordering::Acquire) != 0 {
            return Err(Error::InUse);
        }
        Ok(())
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        self.check_host_access(offset, data.len() as u64)?;
        let base = self.allocation.mapped();
        debug_assert!(!base.is_null(), "storage buffers are always host-visible");
        // SAFETY: the range lies inside this buffer's mapping (checked above), and
        // no GPU use is pending (checked above). Callers hold `&mut` access.
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), base.add(offset as usize), data.len())
        };
        Ok(())
    }

    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        self.check_host_access(offset, out.len() as u64)?;
        let base = self.allocation.mapped();
        debug_assert!(!base.is_null(), "storage buffers are always host-visible");
        // SAFETY: as in `write_at`; the range is inside the mapping and idle on the GPU.
        unsafe {
            core::ptr::copy_nonoverlapping(base.add(offset as usize), out.as_mut_ptr(), out.len())
        };
        Ok(())
    }
}

impl Drop for BufferInner {
    fn drop(&mut self) {
        // SAFETY: this is the last reference, so no GPU use or host access can
        // still refer to the buffer. It is destroyed before its memory is freed.
        unsafe {
            (self.device.cmds.vkDestroyBuffer)(self.device.handle, self.handle, core::ptr::null())
        };
        self.device.pools().free(self.allocation);
    }
}

/// Proof that submitted GPU work may still read or write a buffer.
///
/// Fences hold these until the work completes. While any exists, host access
/// to the buffer returns [`Error::InUse`].
pub struct GpuUse {
    buffer: Arc<BufferInner>,
}

impl Drop for GpuUse {
    fn drop(&mut self) {
        self.buffer.in_use.fetch_sub(1, Ordering::AcqRel);
    }
}

macro_rules! device_buffer {
    ($(#[$meta:meta])* $name:ident, $usage:expr) => {
        $(#[$meta])*
        ///
        /// Memory is host-visible and host-coherent, preferring device-local heaps
        /// where available. Cloning is cheap and shares the same buffer. Host
        /// writes are refused while submitted work may use the buffer.
        #[derive(Clone)]
        pub struct $name {
            pub(crate) inner: Arc<BufferInner>,
        }

        impl $name {
            /// Creates a buffer of `size` bytes on `device`.
            pub fn new(device: &Device, size: u64) -> Result<Self> {
                Self::with_preferred(device, size, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT)
            }

            /// Creates a buffer of `size` bytes whose memory is host-cached, for reading
            /// results back to the CPU.
            ///
            /// Reading a device-local buffer on the CPU is very slow on discrete GPUs, because
            /// that memory is write-combined. Write the result with a copy from a
            /// [`StorageBuffer`] (see `Recorder::copy_buffer`), wait for the submission, then
            /// read this buffer.
            pub fn new_readback(device: &Device, size: u64) -> Result<Self> {
                Self::with_preferred(device, size, VK_MEMORY_PROPERTY_HOST_CACHED_BIT)
            }

            fn with_preferred(
                device: &Device,
                size: u64,
                preferred: VkMemoryPropertyFlagBits,
            ) -> Result<Self> {
                if size == 0 {
                    return Err(Error::InvalidArgument("buffer size must be non-zero"));
                }
                Ok(Self {
                    inner: Arc::new(BufferInner::create(
                        &device.inner,
                        size,
                        $usage,
                        preferred,
                    )?),
                })
            }

            /// Size in bytes.
            pub fn size(&self) -> u64 {
                self.inner.size
            }

            /// Copies `data` into the buffer at `offset`.
            pub fn write_bytes(&mut self, offset: u64, data: &[u8]) -> Result<()> {
                self.inner.write_at(offset, data)
            }

            /// Copies bytes out of the buffer at `offset` into `out`.
            pub fn read_bytes(&self, offset: u64, out: &mut [u8]) -> Result<()> {
                self.inner.read_at(offset, out)
            }

            /// Writes `values` as consecutive `f32`s starting at byte 0.
            pub fn write_f32(&mut self, values: &[f32]) -> Result<()> {
                // SAFETY: each f32 is four initialized bytes; the length is exact.
                let bytes = unsafe {
                    core::slice::from_raw_parts(values.as_ptr() as *const u8, values.len() * 4)
                };
                self.inner.write_at(0, bytes)
            }

            /// Reads consecutive `f32`s from byte 0 into `out`.
            pub fn read_f32(&self, out: &mut [f32]) -> Result<()> {
                // SAFETY: every bit pattern is a valid f32; the length is exact.
                let bytes = unsafe {
                    core::slice::from_raw_parts_mut(out.as_mut_ptr() as *mut u8, out.len() * 4)
                };
                self.inner.read_at(0, bytes)
            }

            /// Registers a pending GPU use. Called by the command recorder when work
            /// that references this buffer is submitted.
            pub fn gpu_use(&self) -> GpuUse {
                self.inner.in_use.fetch_add(1, Ordering::AcqRel);
                GpuUse {
                    buffer: Arc::clone(&self.inner),
                }
            }

            /// The underlying `VkBuffer`, for sibling crates that record commands.
            pub fn raw_handle(&self) -> VkBuffer {
                self.inner.handle
            }
        }
    };
}

device_buffer!(
    /// A storage buffer that compute shaders read and write (`buffer` blocks in GLSL).
    StorageBuffer,
    VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
);

device_buffer!(
    /// A uniform buffer for small, read-only shader parameters (`uniform` blocks in GLSL).
    UniformBuffer,
    VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT
);
