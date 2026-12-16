// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkCommandBuffer, VkFence, VkFenceCreateInfo, VkPipelineStageFlags, VkSemaphore, VkSubmitInfo,
    VK_NOT_READY, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
    VK_STRUCTURE_TYPE_SUBMIT_INFO, VK_SUCCESS, VK_TIMEOUT,
};
use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::vulkan::raw::{Context, GpuUse};
use tpt_matrix_device::Device;

use crate::command::CommandBuffer;
use crate::semaphore::Semaphore;

/// Something a pending submission must keep alive until it completes.
///
/// The payloads are never read. They exist so that `Drop` runs at completion.
#[allow(dead_code)]
pub(crate) enum Keep {
    /// A buffer marked in use by the GPU.
    Gpu(GpuUse),
    /// Any other object (pipelines, sets, images, semaphores) the work references.
    Object(Arc<dyn Any + Send + Sync>),
}

/// Tracks completion of one submission. Waiting releases the resources it kept alive.
///
/// Fences are reusable: call [`Fence::reset`] after a successful wait.
#[derive(Clone)]
pub struct Fence {
    pub(crate) inner: Arc<FenceInner>,
}

pub(crate) struct FenceInner {
    ctx: Context,
    handle: VkFence,
    /// True from submission until the fence is observed signaled.
    submitted: AtomicBool,
    /// True once any submission succeeded with this fence.
    ever_submitted: AtomicBool,
    keep: Mutex<Vec<Keep>>,
}

// SAFETY: the fence handle is used with thread-safe Vulkan calls. `keep` is
// guarded by a mutex, and `submitted` is atomic.
unsafe impl Send for FenceInner {}
// SAFETY: the same invariant as the `Send` impl above.
unsafe impl Sync for FenceInner {}

impl Fence {
    /// Creates an unsignaled fence.
    pub fn new(device: &Device) -> Result<Self> {
        let ctx = device.raw();
        let info = VkFenceCreateInfo {
            sType: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
        };
        let mut handle = VkFence(0);
        // SAFETY: `info` is valid for the call.
        check("vkCreateFence", unsafe {
            (ctx.commands().vkCreateFence)(ctx.handle(), &info, core::ptr::null(), &mut handle)
        })?;
        Ok(Self {
            inner: Arc::new(FenceInner {
                ctx,
                handle,
                submitted: AtomicBool::new(false),
                ever_submitted: AtomicBool::new(false),
                keep: Mutex::new(Vec::new()),
            }),
        })
    }

    /// Blocks until the submission completes or `timeout` elapses.
    ///
    /// Fails with `InvalidArgument` if nothing was ever submitted with this fence, because that
    /// wait could never end in a completed submission.
    pub fn wait(&self, timeout: Duration) -> Result<()> {
        if !self.inner.ever_submitted.load(Ordering::Acquire) {
            return Err(Error::InvalidArgument("fence has never been submitted"));
        }
        let nanos = u64::try_from(timeout.as_nanos()).unwrap_or(u64::MAX);
        self.inner.wait_nanos(nanos)
    }

    /// Returns `true` if the submission has completed. Never blocks.
    pub fn is_signaled(&self) -> Result<bool> {
        self.inner.poll()
    }

    /// Clears the signaled state so the fence can be used for another submission.
    ///
    /// Fails with [`Error::InUse`] while a submission is still pending.
    pub fn reset(&self) -> Result<()> {
        if self.inner.submitted.load(Ordering::Acquire) {
            return Err(Error::InUse);
        }
        // SAFETY: the fence is not pending, so resetting it is valid.
        check("vkResetFences", unsafe {
            (self.inner.ctx.commands().vkResetFences)(
                self.inner.ctx.handle(),
                1,
                &self.inner.handle,
            )
        })
    }
}

impl FenceInner {
    fn wait_nanos(&self, nanos: u64) -> Result<()> {
        if !self.submitted.load(Ordering::Acquire) {
            return Ok(());
        }
        // SAFETY: the fence handle is valid for the lifetime of `self`.
        let r = unsafe {
            (self.ctx.commands().vkWaitForFences)(self.ctx.handle(), 1, &self.handle, 1, nanos)
        };
        if r == VK_TIMEOUT {
            return Err(Error::Timeout);
        }
        check("vkWaitForFences", r)?;
        self.complete();
        Ok(())
    }

    /// Blocks without a timeout. Used only where the work must finish before a free.
    pub(crate) fn wait_forever(&self) -> Result<()> {
        self.wait_nanos(u64::MAX)
    }

    /// Returns whether the submission is complete, without blocking.
    pub(crate) fn poll(&self) -> Result<bool> {
        if !self.submitted.load(Ordering::Acquire) {
            return Ok(true);
        }
        // SAFETY: the fence handle is valid for the lifetime of `self`.
        let r = unsafe { (self.ctx.commands().vkGetFenceStatus)(self.ctx.handle(), self.handle) };
        match r {
            VK_SUCCESS => {
                self.complete();
                Ok(true)
            }
            VK_NOT_READY => Ok(false),
            other => check("vkGetFenceStatus", other).map(|_| false),
        }
    }

    /// Marks the submission finished and releases what it kept alive.
    fn complete(&self) {
        if self.submitted.swap(false, Ordering::AcqRel) {
            let mut keep = self.keep.lock().unwrap_or_else(|p| p.into_inner());
            keep.clear();
        }
    }
}

impl Drop for FenceInner {
    fn drop(&mut self) {
        // A submitted fence may still be in use by the GPU, so wait before destroying it.
        let _ = self.wait_forever();
        // SAFETY: destroyed once, after the GPU finished with it.
        unsafe {
            (self.ctx.commands().vkDestroyFence)(self.ctx.handle(), self.handle, core::ptr::null())
        }
    }
}

/// Submits recorded command buffers to the compute queue, signaling `fence` on completion.
///
/// Equivalent to [`submit_with`] with no semaphores.
pub fn submit(commands: &mut [CommandBuffer], fence: &Fence) -> Result<()> {
    submit_with(commands, &[], &[], fence)
}

/// Submits command buffers with optional semaphores, signaling `fence` on completion.
///
/// Each semaphore in `waits` is waited on before the work starts, at the compute
/// stage. Each in `signals` is signaled when it finishes. A wait must name a
/// semaphore that an earlier submission signaled, and a signal must name one
/// that is not already pending. Otherwise the call fails with `InvalidArgument`
/// and nothing is submitted.
///
/// Every buffer must be recorded and not pending. The fence must be unsubmitted,
/// or completed and reset. On success the submission keeps its resources alive,
/// and their buffers in use, until `fence` signals.
pub fn submit_with(
    commands: &mut [CommandBuffer],
    waits: &[&Semaphore],
    signals: &[&Semaphore],
    fence: &Fence,
) -> Result<()> {
    if commands.is_empty() {
        return Err(Error::InvalidArgument(
            "submit needs at least one command buffer",
        ));
    }
    if fence.inner.submitted.load(Ordering::Acquire) {
        return Err(Error::InUse);
    }
    for cb in commands.iter_mut() {
        if !cb.recorded {
            return Err(Error::InvalidArgument(
                "command buffer has not been recorded",
            ));
        }
        if let Some(pending) = &cb.pending {
            if !pending.poll()? {
                return Err(Error::InUse);
            }
            cb.pending = None;
        }
    }

    claim_semaphores(waits, signals)?;
    let wait_handles: Vec<VkSemaphore> = waits.iter().map(|s| s.inner.handle).collect();
    let signal_handles: Vec<VkSemaphore> = signals.iter().map(|s| s.inner.handle).collect();

    let handles: Vec<VkCommandBuffer> = commands.iter().map(|c| c.handle).collect();
    let wait_stages: Vec<VkPipelineStageFlags> =
        vec![VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT; wait_handles.len()];
    let info = VkSubmitInfo {
        sType: VK_STRUCTURE_TYPE_SUBMIT_INFO,
        pNext: core::ptr::null(),
        waitSemaphoreCount: wait_handles.len() as u32,
        pWaitSemaphores: wait_handles.as_ptr(),
        pWaitDstStageMask: wait_stages.as_ptr(),
        commandBufferCount: handles.len() as u32,
        pCommandBuffers: handles.as_ptr(),
        signalSemaphoreCount: signal_handles.len() as u32,
        pSignalSemaphores: signal_handles.as_ptr(),
    };

    fence.inner.submitted.store(true, Ordering::Release);
    // SAFETY: the handles were recorded for this device's compute queue family and are not
    // pending; the semaphores are live and in the state checked above; `info` and its arrays
    // live for the call; the fence is unsubmitted.
    let result = unsafe { fence.inner.ctx.submit(&[info], fence.inner.handle) };
    if let Err(e) = result {
        fence.inner.submitted.store(false, Ordering::Release);
        restore_semaphores(waits, signals);
        return Err(e);
    }

    fence.inner.ever_submitted.store(true, Ordering::Release);
    let mut keep = fence.inner.keep.lock().unwrap_or_else(|p| p.into_inner());
    for sem in waits.iter().chain(signals.iter()) {
        keep.push(Keep::Object(Arc::new((*sem).clone())));
    }
    for cb in commands.iter_mut() {
        keep.append(&mut cb.keep);
        cb.recorded = false;
        cb.pending = Some(Arc::clone(&fence.inner));
    }
    Ok(())
}

/// Checks and updates semaphore state for a submission, all or nothing.
///
/// A wait consumes the semaphore's pending signal. A signal marks it pending.
fn claim_semaphores(waits: &[&Semaphore], signals: &[&Semaphore]) -> Result<()> {
    for (i, sem) in waits.iter().enumerate() {
        if !sem.inner.signaled.swap(false, Ordering::AcqRel) {
            for done in &waits[..i] {
                done.inner.signaled.store(true, Ordering::Release);
            }
            return Err(Error::InvalidArgument(
                "waiting on a semaphore that was not signaled",
            ));
        }
    }
    for (i, sem) in signals.iter().enumerate() {
        if sem.inner.signaled.swap(true, Ordering::AcqRel) {
            for done in &signals[..i] {
                done.inner.signaled.store(false, Ordering::Release);
            }
            restore_semaphores(waits, &[]);
            return Err(Error::InvalidArgument(
                "signaling a semaphore that is already pending",
            ));
        }
    }
    Ok(())
}

/// Undoes [`claim_semaphores`] after a failed submission.
fn restore_semaphores(waits: &[&Semaphore], signals: &[&Semaphore]) {
    for sem in waits {
        sem.inner.signaled.store(true, Ordering::Release);
    }
    for sem in signals {
        sem.inner.signaled.store(false, Ordering::Release);
    }
}

/// Compile-time check that the shared fence methods keep their signatures. Never called.
/// Each backend's fence carries the same check, so drift fails the build of that backend.
#[allow(dead_code)]
type FenceWait = fn(&Fence, Duration) -> Result<()>;
#[allow(dead_code)]
type FenceSignaled = fn(&Fence) -> Result<bool>;
#[allow(dead_code)]
const _FENCE_SURFACE: (FenceWait, FenceSignaled) = (Fence::wait, Fence::is_signaled);
