// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! VRAM sub-allocation on top of `VkDeviceMemory` blocks.
//!
//! Each memory type gets blocks of at least [`DEFAULT_BLOCK_SIZE`]. Requests
//! are carved out of existing blocks by [`RegionAllocator`]. Host-visible blocks
//! are mapped once, when created, and stay mapped for their lifetime.

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkDeviceMemory, VkMemoryAllocateInfo, VkMemoryRequirements,
    VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT, VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, VK_WHOLE_SIZE,
};
use tpt_matrix_core::{Error, Result};

use crate::memory::RegionAllocator;

use super::device::DeviceInner;

/// Smallest `VkDeviceMemory` block the allocator creates.
pub(crate) const DEFAULT_BLOCK_SIZE: u64 = 64 << 20;

/// A range inside a block. Freed explicitly with [`MemoryPools::free`].
#[derive(Clone, Copy)]
pub(crate) struct Allocation {
    block: usize,
    pub(crate) memory: VkDeviceMemory,
    pub(crate) offset: u64,
    size: u64,
    /// Start of the block's host mapping, or null if the memory is not host-visible.
    base: *mut u8,
}

// SAFETY: `base` is an address into a mapping that is owned by the pool and
// stays valid until the pool is destroyed. Callers keep the device alive.
unsafe impl Send for Allocation {}
// SAFETY: the same invariant as the `Send` impl above; the mapping is shared, never mutated here.
unsafe impl Sync for Allocation {}

impl Allocation {
    /// Host address of the first byte of this allocation, or null when not mapped.
    pub(crate) fn mapped(&self) -> *mut u8 {
        if self.base.is_null() {
            core::ptr::null_mut()
        } else {
            // SAFETY: `offset` lies inside the block's mapping by construction.
            unsafe { self.base.add(self.offset as usize) }
        }
    }
}

struct Block {
    memory_type: u32,
    memory: VkDeviceMemory,
    base: *mut u8,
    region: RegionAllocator,
}

/// All `VkDeviceMemory` blocks of one device.
#[derive(Default)]
pub(crate) struct MemoryPools {
    blocks: Vec<Block>,
}

// SAFETY: block handles and mapping addresses are only touched under the
// device's pool mutex, and the mappings stay valid until `destroy`.
unsafe impl Send for MemoryPools {}

impl MemoryPools {
    /// Reserves `req.size` bytes of memory type `memory_type`, aligned to `req.alignment`.
    pub(crate) fn allocate(
        &mut self,
        dev: &DeviceInner,
        req: VkMemoryRequirements,
        memory_type: u32,
    ) -> Result<Allocation> {
        let align = req.alignment.max(1);
        for (index, block) in self.blocks.iter_mut().enumerate() {
            if block.memory_type != memory_type {
                continue;
            }
            if let Some(offset) = block.region.alloc(req.size, align) {
                return Ok(Allocation {
                    block: index,
                    memory: block.memory,
                    offset,
                    size: req.size,
                    base: block.base,
                });
            }
        }

        let block_size = DEFAULT_BLOCK_SIZE.max(req.size);
        let info = VkMemoryAllocateInfo {
            sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            pNext: core::ptr::null(),
            allocationSize: block_size,
            memoryTypeIndex: memory_type,
        };
        let mut memory = VkDeviceMemory(0);
        // SAFETY: `info` is valid; the memory type index came from this device's table.
        check("vkAllocateMemory", unsafe {
            (dev.cmds.vkAllocateMemory)(dev.handle, &info, core::ptr::null(), &mut memory)
        })?;

        let host_visible = dev.memory.memoryTypes[memory_type as usize].propertyFlags
            & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
            != 0;
        let base = if host_visible {
            let mut mapped: *mut core::ffi::c_void = core::ptr::null_mut();
            // SAFETY: the memory is host-visible (checked above) and freshly allocated.
            let mapped_result = check("vkMapMemory", unsafe {
                (dev.cmds.vkMapMemory)(dev.handle, memory, 0, VK_WHOLE_SIZE, 0, &mut mapped)
            });
            if let Err(e) = mapped_result {
                // SAFETY: nothing references the block yet; free it before returning.
                unsafe { (dev.cmds.vkFreeMemory)(dev.handle, memory, core::ptr::null()) };
                return Err(e);
            }
            mapped as *mut u8
        } else {
            core::ptr::null_mut()
        };

        let mut region = RegionAllocator::new(block_size);
        let offset = match region.alloc(req.size, align) {
            Some(offset) => offset,
            None => return Err(Error::AllocationFailed { size: req.size }),
        };
        let index = self.blocks.len();
        self.blocks.push(Block {
            memory_type,
            memory,
            base,
            region,
        });
        Ok(Allocation {
            block: index,
            memory,
            offset,
            size: req.size,
            base,
        })
    }

    /// Returns an allocation to its block. Ignores allocations that are not live.
    pub(crate) fn free(&mut self, allocation: Allocation) {
        let ok = self.blocks[allocation.block]
            .region
            .free(allocation.offset, allocation.size);
        debug_assert!(ok, "freed an allocation that is not live");
    }

    /// Unmaps and frees every block. Call before destroying the device.
    ///
    /// # Safety
    /// No buffer, image, or other object may still be bound to these blocks.
    pub(crate) unsafe fn destroy(&mut self, dev: &DeviceInner) {
        for block in self.blocks.drain(..) {
            // SAFETY: the caller guarantees no bound object remains. The mapping,
            // if any, is removed before the memory is freed.
            unsafe {
                if !block.base.is_null() {
                    (dev.cmds.vkUnmapMemory)(dev.handle, block.memory);
                }
                (dev.cmds.vkFreeMemory)(dev.handle, block.memory, core::ptr::null());
            }
        }
    }

    /// Number of blocks currently allocated (for tests and diagnostics).
    pub(crate) fn block_count(&self) -> usize {
        self.blocks.len()
    }
}
