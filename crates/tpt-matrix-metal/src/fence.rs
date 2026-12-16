// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Fences. A fence tracks the last command buffer submitted with it.

use std::cell::RefCell;
use std::time::Duration;

use tpt_matrix_core::{Error, Result};

use crate::device::Device;
use crate::dispatch::{command_buffer_finished, wait_completed};
use crate::objc::Object;

/// Tracks the most recent submission, so the host can wait for the GPU.
///
/// A fence is used by one thread at a time (it is `!Sync`), matching how the other backends
/// are used in practice.
pub struct Fence {
    last: RefCell<Option<Object>>,
}

impl Fence {
    /// Creates a fence that has not been submitted with yet.
    pub fn new(_device: &Device) -> Result<Self> {
        Ok(Self {
            last: RefCell::new(None),
        })
    }

    /// Waits until the last submission tracked by this fence has finished.
    ///
    /// # Errors
    ///
    /// `InvalidArgument` if nothing was ever submitted with this fence. `Timeout` if the work has
    /// not finished within `timeout`, and `Backend` if the GPU reported an error for it.
    pub fn wait(&self, timeout: Duration) -> Result<()> {
        let last = self.last.borrow().clone();
        match last {
            None => Err(Error::InvalidArgument("fence has never been submitted")),
            Some(cmd) => wait_completed(&cmd, Some(timeout)),
        }
    }

    /// Reports whether the last submission tracked by this fence has finished, without blocking.
    /// A fence that was never submitted reports `true`, as on the Vulkan backend.
    pub fn is_signaled(&self) -> Result<bool> {
        Ok(match &*self.last.borrow() {
            None => true,
            Some(cmd) => command_buffer_finished(cmd),
        })
    }

    pub(crate) fn track(&self, cmd: Object) {
        *self.last.borrow_mut() = Some(cmd);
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
