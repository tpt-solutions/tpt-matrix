// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Fences and queue submission.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tpt_matrix_core::{Error, Result};

use crate::command::CommandBuffer;
use crate::device::{Device, DeviceInner};

/// The point the GPU reaches when the most recent submission finishes.
pub struct Fence {
    device: Arc<DeviceInner>,
    /// The fence value the latest submission signals. 0 means nothing was submitted.
    target: AtomicU64,
}

impl Fence {
    /// Creates a fence that is already signaled.
    pub fn new(device: &Device) -> Result<Self> {
        Ok(Self {
            device: device.inner.clone(),
            target: AtomicU64::new(0),
        })
    }

    /// Blocks until the GPU finishes the work this fence was submitted with.
    ///
    /// Fails with [`Error::Timeout`] if that takes longer than `timeout`.
    pub fn wait(&self, timeout: Duration) -> Result<()> {
        let target = self.target.load(Ordering::Acquire);
        if target == 0 {
            return Ok(());
        }
        self.device.wait_value(target, Some(timeout))
    }

    /// Reports whether the GPU has finished the work this fence was submitted with.
    pub fn is_signaled(&self) -> Result<bool> {
        Ok(self.device.completed_value() >= self.target.load(Ordering::Acquire))
    }
}

/// Submits recorded command buffers to the device's queue. `fence` signals when they finish.
///
/// All buffers must have been recorded successfully, belong to the same device as `fence`,
/// and not be in flight.
pub fn submit(commands: &mut [CommandBuffer], fence: &Fence) -> Result<()> {
    let first = commands.first().ok_or(Error::InvalidArgument(
        "submit needs at least one command buffer",
    ))?;
    let device = first.device.clone();
    if !Arc::ptr_eq(&device, &fence.device) {
        return Err(Error::InvalidArgument(
            "the fence belongs to a different device",
        ));
    }
    let completed = device.completed_value();
    let mut lists = Vec::with_capacity(commands.len());
    let mut keeps = Vec::new();
    for command in commands.iter() {
        if !Arc::ptr_eq(&command.device, &device) {
            return Err(Error::InvalidArgument(
                "command buffers belong to different devices",
            ));
        }
        if !command.recorded {
            return Err(Error::InvalidArgument(
                "command buffer has no valid recording; record it again",
            ));
        }
        if command.last_submit > completed {
            return Err(Error::InUse);
        }
        lists.push(command.list.as_ptr());
        keeps.extend(command.keeps.iter().cloned());
    }
    let value = device.execute(&lists, keeps)?;
    for command in commands.iter_mut() {
        command.last_submit = value;
    }
    fence.target.store(value, Ordering::Release);
    Ok(())
}
