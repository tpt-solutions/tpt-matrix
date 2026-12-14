// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Low-level access to the Vulkan device, for sibling crates.
//!
//! `tpt-matrix-compute` records command buffers and creates pipelines through
//! this module. It is not covered by SemVer guarantees and application code
//! should prefer the safe APIs. Every [`Context`] keeps the device alive.

use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{DeviceCommands, VkDevice, VkFence, VkSubmitInfo};
use tpt_matrix_core::Result;

pub use super::buffer::GpuUse;
use super::device::DeviceInner;

/// A counted reference to a device, with its handle and function table.
#[derive(Clone)]
pub struct Context {
    pub(crate) inner: Arc<DeviceInner>,
}

impl Context {
    /// The `VkDevice` handle.
    pub fn handle(&self) -> VkDevice {
        self.inner.handle
    }

    /// The device-level function table.
    pub fn commands(&self) -> &DeviceCommands {
        &self.inner.cmds
    }

    /// The queue family used for submissions.
    pub fn queue_family_index(&self) -> u32 {
        self.inner.queue_family
    }

    /// Submits work to the compute queue. The queue lock is held for the call.
    ///
    /// # Safety
    /// Every command buffer and semaphore named in `submits` must be valid,
    /// recorded for this device and queue family, and not already pending.
    pub unsafe fn submit(&self, submits: &[VkSubmitInfo], fence: VkFence) -> Result<()> {
        let queue = self
            .inner
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: the caller guarantees the handles and arrays are valid; the
        // queue lock serializes submissions to the single queue.
        let r = unsafe {
            (self.inner.cmds.vkQueueSubmit)(*queue, submits.len() as u32, submits.as_ptr(), fence)
        };
        check("vkQueueSubmit", r)
    }
}
