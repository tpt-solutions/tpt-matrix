// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::sync::{Arc, Mutex, MutexGuard};

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    DeviceCommands, VkDevice, VkDeviceCreateInfo, VkDeviceQueueCreateInfo, VkPhysicalDevice,
    VkPhysicalDeviceMemoryProperties, VkQueue, VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
    VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
};
use tpt_matrix_core::{Error, Result};

use super::instance::{Adapter, InstanceInner};
use super::memory::MemoryPools;

/// Everything a device needs to stay alive. Shared by every resource it creates.
pub(crate) struct DeviceInner {
    /// Keeps the instance (and its loader) alive while the device exists.
    pub(crate) _instance: Arc<InstanceInner>,
    pub(crate) physical: VkPhysicalDevice,
    pub(crate) handle: VkDevice,
    pub(crate) cmds: DeviceCommands,
    pub(crate) memory: VkPhysicalDeviceMemoryProperties,
    pub(crate) queue_family: u32,
    /// Vulkan queues are externally synchronized, so submissions take this lock.
    pub(crate) queue: Mutex<VkQueue>,
    /// VRAM blocks and sub-allocation state. Locked for every allocate and free.
    pools: Mutex<MemoryPools>,
    pub(crate) name: String,
}

// SAFETY: the device handle and function table are immutable after creation.
// Queue use is serialized by `queue` and pool use by `pools`. Creating and
// destroying child objects is thread-safe under the Vulkan spec. `Drop` runs
// once, when no clone remains.
unsafe impl Send for DeviceInner {}
// SAFETY: see the Send impl above; shared access follows the same rules.
unsafe impl Sync for DeviceInner {}

impl DeviceInner {
    /// Chooses a memory type index.
    ///
    /// `type_bits` is the `memoryTypeBits` mask from the resource. Among the
    /// types that have all `required` flags, prefer the one with the most
    /// `preferred` flags, breaking ties by lowest index.
    pub(crate) fn find_memory_type(
        &self,
        type_bits: u32,
        required: u32,
        preferred: u32,
    ) -> Option<u32> {
        let mem = &self.memory;
        let mut best: Option<(u32, u32)> = None; // (score, index)
        for i in 0..mem.memoryTypeCount {
            if type_bits & (1 << i) == 0 {
                continue;
            }
            let flags = mem.memoryTypes[i as usize].propertyFlags;
            if flags & required != required {
                continue;
            }
            let score = (flags & preferred).count_ones();
            match best {
                Some((s, _)) if s >= score => {}
                _ => best = Some((score, i)),
            }
        }
        best.map(|(_, i)| i)
    }

    /// Locks the memory pools, recovering from a poisoned lock.
    pub(crate) fn pools(&self) -> MutexGuard<'_, MemoryPools> {
        self.pools.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Drop for DeviceInner {
    fn drop(&mut self) {
        // SAFETY: no clone remains, so no other thread can use the device, and
        // every buffer and image (which hold clones) is already gone. The wait
        // is best effort; the frees and the destroy must still run in this order.
        unsafe {
            (self.cmds.vkDeviceWaitIdle)(self.handle);
            let mut pools =
                core::mem::take(self.pools.get_mut().unwrap_or_else(|p| p.into_inner()));
            pools.destroy(self);
            (self.cmds.vkDestroyDevice)(self.handle, core::ptr::null());
        }
    }
}

/// A logical device with one compute queue. Cheap to clone.
#[derive(Clone)]
pub struct Device {
    pub(crate) inner: Arc<DeviceInner>,
}

impl Device {
    pub(crate) fn create(instance: Arc<InstanceInner>, adapter: &Adapter) -> Result<Self> {
        let priority = 1.0f32;
        let queue_info = VkDeviceQueueCreateInfo {
            sType: VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            queueFamilyIndex: adapter.queue_family,
            queueCount: 1,
            pQueuePriorities: &priority,
        };
        let create = VkDeviceCreateInfo {
            sType: VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            queueCreateInfoCount: 1,
            pQueueCreateInfos: &queue_info,
            enabledLayerCount: 0,
            ppEnabledLayerNames: core::ptr::null(),
            enabledExtensionCount: 0,
            ppEnabledExtensionNames: core::ptr::null(),
            pEnabledFeatures: core::ptr::null(),
        };

        let mut handle = VkDevice(core::ptr::null_mut());
        // SAFETY: `create` and the queue info it points to are valid for the call.
        let result = unsafe {
            (instance.cmds.vkCreateDevice)(adapter.handle, &create, core::ptr::null(), &mut handle)
        };
        check("vkCreateDevice", result)?;

        // SAFETY: the device was created from this instance; its proc loader is valid.
        let cmds = unsafe { DeviceCommands::load(instance.cmds.vkGetDeviceProcAddr, handle) }
            .map_err(|name| Error::MissingFunction { name })?;

        let mut queue = VkQueue(core::ptr::null_mut());
        // SAFETY: family and index were requested in `create`.
        unsafe { (cmds.vkGetDeviceQueue)(handle, adapter.queue_family, 0, &mut queue) };

        Ok(Self {
            inner: Arc::new(DeviceInner {
                _instance: instance,
                physical: adapter.handle,
                handle,
                cmds,
                memory: adapter.memory,
                queue_family: adapter.queue_family,
                queue: Mutex::new(queue),
                pools: Mutex::new(MemoryPools::default()),
                name: adapter.name.clone(),
            }),
        })
    }

    /// The driver-reported name of the underlying GPU.
    pub fn name(&self) -> &str {
        &self.inner.name
    }

    /// Blocks until all work submitted to the device has finished.
    pub fn wait_idle(&self) -> Result<()> {
        // SAFETY: the device handle is valid while `self` exists.
        let r = unsafe { (self.inner.cmds.vkDeviceWaitIdle)(self.inner.handle) };
        check("vkDeviceWaitIdle", r)
    }

    /// Number of `VkDeviceMemory` blocks the sub-allocator has created. Diagnostic only.
    pub fn memory_block_count(&self) -> usize {
        self.inner.pools().block_count()
    }

    /// Low-level access for sibling crates. See [`crate::vulkan::raw`].
    pub fn raw(&self) -> crate::vulkan::raw::Context {
        crate::vulkan::raw::Context {
            inner: Arc::clone(&self.inner),
        }
    }
}
