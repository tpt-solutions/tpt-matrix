// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Binary semaphores, built on `MTLSharedEvent`. Each signal takes the next event value, and
//! each wait consumes the last one. The rules match the DX12 backend.

use std::cell::RefCell;

use tpt_matrix_core::Result;

use crate::device::Device;
use crate::objc::{self, Id, Object};

#[derive(Default)]
pub(crate) struct SemState {
    /// True from the submission that signals it until a later submission waits on it.
    pub(crate) signaled: bool,
    /// The event value of the latest signal. Signals count up, so the value is monotonic.
    pub(crate) last: u64,
}

/// A binary semaphore that orders one submission after another on the queue.
///
/// Misuse (waiting on an unsignaled semaphore, or signaling one that is still signaled) fails
/// with `InvalidArgument` before any work is submitted.
pub struct Semaphore {
    pub(crate) event: Object,
    pub(crate) device_key: usize,
    pub(crate) state: RefCell<SemState>,
}

impl Semaphore {
    /// Creates a semaphore that has not been signaled (`-[MTLDevice newSharedEvent]`).
    pub fn new(device: &Device) -> Result<Self> {
        // SAFETY: the device is a valid `MTLDevice`. `newSharedEvent` takes no arguments and
        // returns a new `id<MTLSharedEvent>` that the caller owns (the `new` rule).
        let ptr: Id = unsafe { objc::send0(device.raw().as_ptr(), objc::sel("newSharedEvent")) };
        if ptr.is_null() {
            return Err(tpt_matrix_core::Error::Unsupported(
                "MTLDevice newSharedEvent returned nil",
            ));
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule above.
        let event = unsafe { Object::from_owned(ptr) };
        Ok(Self {
            event,
            device_key: device.key(),
            state: RefCell::new(SemState::default()),
        })
    }
}
