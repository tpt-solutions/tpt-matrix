// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkSemaphore, VkSemaphoreCreateInfo, VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO,
};
use tpt_matrix_core::Result;
use tpt_matrix_device::vulkan::raw::Context;
use tpt_matrix_device::Device;

/// A binary semaphore that orders one submission after another on the queue.
///
/// Its state is tracked: a semaphore may be signaled by one submission and
/// must be waited on before it can be signaled again. Misuse fails with
/// `InvalidArgument` before reaching the driver.
#[derive(Clone)]
pub struct Semaphore {
    pub(crate) inner: Arc<SemaphoreInner>,
}

pub(crate) struct SemaphoreInner {
    ctx: Context,
    pub(crate) handle: VkSemaphore,
    /// True from signal (in a submission) until a later submission waits on it.
    pub(crate) signaled: AtomicBool,
}

// SAFETY: the handle is immutable after creation. Vulkan semaphores may be used
// from any thread. `signaled` is atomic.
unsafe impl Send for SemaphoreInner {}
// SAFETY: the same invariant as the `Send` impl above.
unsafe impl Sync for SemaphoreInner {}

impl Semaphore {
    /// Creates an unsignaled binary semaphore.
    pub fn new(device: &Device) -> Result<Self> {
        let ctx = device.raw();
        let info = VkSemaphoreCreateInfo {
            sType: VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
        };
        let mut handle = VkSemaphore(0);
        // SAFETY: `info` is valid for the call.
        check("vkCreateSemaphore", unsafe {
            (ctx.commands().vkCreateSemaphore)(ctx.handle(), &info, core::ptr::null(), &mut handle)
        })?;
        Ok(Self {
            inner: Arc::new(SemaphoreInner {
                ctx,
                handle,
                signaled: AtomicBool::new(false),
            }),
        })
    }
}

impl Drop for SemaphoreInner {
    fn drop(&mut self) {
        // SAFETY: last reference. Submissions keep a clone until they complete,
        // so the semaphore is not pending when it is destroyed.
        unsafe {
            (self.ctx.commands().vkDestroySemaphore)(
                self.ctx.handle(),
                self.handle,
                core::ptr::null(),
            )
        }
    }
}
