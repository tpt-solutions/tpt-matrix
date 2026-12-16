// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Fences, semaphores and queue submission.
//!
//! A [`Fence`] is the CPU-visible point the queue reaches when a submission finishes. A
//! [`Semaphore`] orders one submission after another on the queue. It is backed by its own
//! timeline fence, and it works like a Vulkan binary semaphore: a submission signals it,
//! a later submission waits on it, and only then can it be signaled again.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tpt_matrix_core::{Error, Result};

use crate::command::CommandBuffer;
use crate::device::{Device, DeviceInner, Keep, QueueSync};
use crate::ffi::{ComPtr, Ptr};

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
    ///
    /// Fails with `InvalidArgument` if nothing was ever submitted with this fence.
    pub fn wait(&self, timeout: Duration) -> Result<()> {
        let target = self.target.load(Ordering::Acquire);
        if target == 0 {
            return Err(Error::InvalidArgument("fence has never been submitted"));
        }
        self.device.wait_value(target, Some(timeout))
    }

    /// Reports whether the GPU has finished the work this fence was submitted with.
    pub fn is_signaled(&self) -> Result<bool> {
        Ok(self.device.completed_value() >= self.target.load(Ordering::Acquire))
    }
}

/// The GPU side of a semaphore: its timeline fence and its signal state.
pub(crate) struct SemaphoreRes {
    pub(crate) fence: ComPtr,
    pub(crate) device: Arc<DeviceInner>,
    state: Mutex<SemState>,
}

#[derive(Default)]
struct SemState {
    /// True from the submission that signals it until a later submission waits on it.
    signaled: bool,
    /// The fence value of the latest signal. Signals count up, so the value is monotonic.
    last: u64,
}

/// A binary semaphore that orders one submission after another on the queue.
///
/// Misuse (waiting on an unsignaled semaphore, or signaling one that is still signaled) fails
/// with [`Error::InvalidArgument`] before any work is submitted.
#[derive(Clone)]
pub struct Semaphore {
    pub(crate) res: Arc<SemaphoreRes>,
}

impl Semaphore {
    /// Creates an unsignaled semaphore on `device`.
    pub fn new(device: &Device) -> Result<Self> {
        let fence = device.inner.create_timeline_fence()?;
        Ok(Self {
            res: Arc::new(SemaphoreRes {
                fence,
                device: device.inner.clone(),
                state: Mutex::new(SemState::default()),
            }),
        })
    }
}

impl SemaphoreRes {
    fn lock(&self) -> MutexGuard<'_, SemState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Serializes semaphore claims. A claim checks and changes several semaphores at once, and
/// the change must not interleave with another submission's claim.
static SEMAPHORE_CLAIM: Mutex<()> = Mutex::new(());

/// What a submission needs, checked and ready to hand to the queue.
struct Prepared {
    device: Arc<DeviceInner>,
    lists: Vec<Ptr>,
    keeps: Vec<Keep>,
}

/// Checks the command buffers against `fence`, and collects the lists and their keepalives.
fn prepare(commands: &[CommandBuffer], fence: &Fence) -> Result<Prepared> {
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
    for command in commands {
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
    Ok(Prepared {
        device,
        lists,
        keeps,
    })
}

/// Records the submission's value on the command buffers and the fence.
fn finish(commands: &mut [CommandBuffer], fence: &Fence, value: u64) {
    for command in commands.iter_mut() {
        command.last_submit = value;
    }
    fence.target.store(value, Ordering::Release);
}

/// Submits recorded command buffers to the device's queue. `fence` signals when they finish.
///
/// All buffers must have been recorded successfully, belong to the same device as `fence`,
/// and not be in flight.
pub fn submit(commands: &mut [CommandBuffer], fence: &Fence) -> Result<()> {
    let prepared = prepare(commands, fence)?;
    let value = prepared
        .device
        .execute(&prepared.lists, prepared.keeps, &QueueSync::default())?;
    finish(commands, fence, value);
    Ok(())
}

/// Like [`submit`], but first waits on `waits` and signals `signals` when the buffers finish.
///
/// A semaphore in `waits` must be signaled, and a semaphore in `signals` must not be. No
/// semaphore may appear in both lists, or twice in one list.
pub fn submit_with(
    commands: &mut [CommandBuffer],
    waits: &[&Semaphore],
    signals: &[&Semaphore],
    fence: &Fence,
) -> Result<()> {
    let prepared = prepare(commands, fence)?;
    for s in waits.iter().chain(signals) {
        if !Arc::ptr_eq(&s.res.device, &prepared.device) {
            return Err(Error::InvalidArgument(
                "semaphore belongs to a different device",
            ));
        }
    }
    for (i, a) in signals.iter().enumerate() {
        let twice = signals[i + 1..].iter().any(|b| Arc::ptr_eq(&a.res, &b.res));
        let waited = waits.iter().any(|w| Arc::ptr_eq(&a.res, &w.res));
        if twice || waited {
            return Err(Error::InvalidArgument(
                "a semaphore may be signaled once, and not waited on in the same submission",
            ));
        }
    }

    let _claim = SEMAPHORE_CLAIM.lock().unwrap_or_else(|e| e.into_inner());
    let mut wait_states = Vec::with_capacity(waits.len());
    for w in waits {
        let state = w.res.lock();
        if !state.signaled {
            return Err(Error::InvalidArgument(
                "a waited semaphore has not been signaled",
            ));
        }
        wait_states.push(state.last);
    }
    for s in signals {
        if s.res.lock().signaled {
            return Err(Error::InvalidArgument(
                "a signaled semaphore must be waited on before it is signaled again",
            ));
        }
    }

    // Claim: waits consume their signal, and each signal takes the next value.
    let sync = QueueSync {
        waits: waits
            .iter()
            .zip(&wait_states)
            .map(|(w, value)| (w.res.fence.as_ptr(), *value))
            .collect(),
        signals: signals
            .iter()
            .map(|s| {
                let mut state = s.res.lock();
                state.last += 1;
                state.signaled = true;
                (s.res.fence.as_ptr(), state.last)
            })
            .collect(),
    };
    for w in waits {
        w.res.lock().signaled = false;
    }
    let mut keeps = prepared.keeps;
    keeps.extend(waits.iter().map(|s| Keep::Semaphore(s.res.clone())));
    keeps.extend(signals.iter().map(|s| Keep::Semaphore(s.res.clone())));

    match prepared.device.execute(&prepared.lists, keeps, &sync) {
        Ok(value) => {
            finish(commands, fence, value);
            Ok(())
        }
        Err(e) => {
            // Roll the claim back so the semaphores are as they were before the call.
            for w in waits {
                w.res.lock().signaled = true;
            }
            for s in signals {
                let mut state = s.res.lock();
                state.signaled = false;
                state.last -= 1;
            }
            Err(e)
        }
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
