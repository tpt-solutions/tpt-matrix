// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Fences. A fence tracks the last command buffer submitted with it.

use std::cell::RefCell;
use std::time::Duration;

use tpt_matrix_core::Result;

use crate::device::Device;
use crate::dispatch::wait_completed;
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

    /// Waits until the last submission tracked by this fence has finished. Returns at once if
    /// nothing has been submitted with it.
    ///
    /// # Errors
    ///
    /// `Timeout` if the work has not finished within `timeout`, and `Backend` if the GPU
    /// reported an error for it.
    pub fn wait(&self, timeout: Duration) -> Result<()> {
        let last = self.last.borrow().clone();
        match last {
            None => Ok(()),
            Some(cmd) => wait_completed(&cmd, Some(timeout)),
        }
    }

    pub(crate) fn track(&self, cmd: Object) {
        *self.last.borrow_mut() = Some(cmd);
    }
}
