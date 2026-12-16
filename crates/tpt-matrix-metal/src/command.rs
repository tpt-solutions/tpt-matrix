// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Command recording. Calls on a [`Recorder`] are stored, then encoded into Metal command
//! buffers when [`crate::submit`] runs. Metal tracks hazards between encoders itself, so there
//! are no barriers or layout transitions to record.

use tpt_matrix_core::{Error, Result};

use crate::device::{CommandQueue, Device};
use crate::dispatch::{encode_copy, encode_dispatch, Bound};
use crate::fence::Fence;
use crate::ffi;
use crate::objc::Object;
use crate::pipeline::{ComputePipeline, DescriptorSet};
use crate::resource::StorageBuffer;
use crate::semaphore::Semaphore;

/// One recorded operation.
enum Op {
    Dispatch {
        pipeline: Object,
        threads_per_group: [usize; 3],
        bound: Vec<Bound>,
        groups: [usize; 3],
    },
    Copy {
        src: Object,
        src_offset: usize,
        dst: Object,
        dst_offset: usize,
        len: usize,
    },
    /// A call that was invalid when it was recorded. Reported when the buffer is submitted.
    Invalid(&'static str),
}

/// A command pool. Metal has no allocator to manage, so this only holds the queue.
pub struct CommandPool {
    queue: CommandQueue,
}

/// A recorded list of operations, submitted with [`crate::submit`].
pub struct CommandBuffer {
    queue: CommandQueue,
    ops: Vec<Op>,
}

/// Records operations into a [`CommandBuffer`]. Only valid inside `record`.
pub struct Recorder<'a> {
    ops: &'a mut Vec<Op>,
    pipeline: Option<(Object, [usize; 3])>,
    pipeline_key: Option<usize>,
    bound: Option<Vec<Bound>>,
    needs_set: usize,
}

impl CommandPool {
    /// Creates a pool on the device's default queue.
    pub fn new(device: &Device) -> Result<Self> {
        Ok(Self {
            queue: device.queue().clone(),
        })
    }

    /// Allocates an empty command buffer.
    pub fn allocate(&self) -> Result<CommandBuffer> {
        Ok(CommandBuffer {
            queue: self.queue.clone(),
            ops: Vec::new(),
        })
    }
}

impl CommandBuffer {
    /// Clears the buffer, then runs `f` to record new operations into it.
    pub fn record<F>(&mut self, f: F) -> Result<()>
    where
        F: FnOnce(&mut Recorder<'_>) -> Result<()>,
    {
        self.ops.clear();
        let mut recorder = Recorder {
            ops: &mut self.ops,
            pipeline: None,
            pipeline_key: None,
            bound: None,
            needs_set: 0,
        };
        f(&mut recorder)
    }

    /// Encodes the recorded operations into `cmd`, in order.
    fn encode_into(&self, cmd: &Object) -> Result<()> {
        for op in &self.ops {
            match op {
                Op::Dispatch {
                    pipeline,
                    threads_per_group,
                    bound,
                    groups,
                } => encode_dispatch(cmd, pipeline.as_ptr(), bound, *groups, *threads_per_group)?,
                Op::Copy {
                    src,
                    src_offset,
                    dst,
                    dst_offset,
                    len,
                } => encode_copy(
                    cmd,
                    src.as_ptr(),
                    *src_offset,
                    dst.as_ptr(),
                    *dst_offset,
                    *len,
                )?,
                Op::Invalid(message) => return Err(Error::InvalidArgument(message)),
            }
        }
        Ok(())
    }
}

impl<'a> Recorder<'a> {
    /// Makes `pipeline` the current pipeline for later dispatches. Binding a different
    /// pipeline clears the descriptor set, so it must be bound again.
    pub fn bind_pipeline(&mut self, pipeline: &ComputePipeline) {
        self.pipeline = Some((pipeline.state().raw_object(), pipeline.threads_per_group()));
        if self.pipeline_key != Some(pipeline.key()) {
            self.bound = None;
        }
        self.pipeline_key = Some(pipeline.key());
    }

    /// Makes `set` the current resources for later dispatches. The set must have been built for
    /// `pipeline`.
    pub fn bind_descriptor_set(
        &mut self,
        pipeline: &ComputePipeline,
        set: &DescriptorSet,
    ) -> Result<()> {
        if set.pipeline_key != pipeline.key() {
            return Err(Error::InvalidArgument(
                "descriptor set was not built for this pipeline",
            ));
        }
        self.bound = Some(set.bound.clone());
        self.needs_set = pipeline.binding_kinds().len();
        Ok(())
    }

    /// Records a dispatch of `x * y * z` threadgroups with the current pipeline and set.
    ///
    /// Invalid use (no pipeline, or a missing set) is reported when the buffer is submitted,
    /// because this call returns nothing, like the DX12 method.
    pub fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        let Some((pipeline, threads_per_group)) = self.pipeline.as_ref() else {
            self.ops
                .push(Op::Invalid("dispatch without a bound pipeline"));
            return;
        };
        let bound = match &self.bound {
            Some(bound) => bound.clone(),
            None if self.needs_set == 0 => Vec::new(),
            None => {
                self.ops
                    .push(Op::Invalid("dispatch without a bound descriptor set"));
                return;
            }
        };
        self.ops.push(Op::Dispatch {
            pipeline: pipeline.clone(),
            threads_per_group: *threads_per_group,
            bound,
            groups: [x as usize, y as usize, z as usize],
        });
    }

    /// Records a copy of `len` bytes from the start of `src` to the start of `dst`.
    pub fn copy_buffer(
        &mut self,
        src: &StorageBuffer,
        dst: &StorageBuffer,
        len: u64,
    ) -> Result<()> {
        self.copy_buffer_range(src, 0, dst, 0, len)
    }

    /// Records a copy of `len` bytes starting at `src_offset` in `src` to `dst` at `dst_offset`.
    pub fn copy_buffer_range(
        &mut self,
        src: &StorageBuffer,
        src_offset: u64,
        dst: &StorageBuffer,
        dst_offset: u64,
        len: u64,
    ) -> Result<()> {
        let fits = |offset: u64, len: u64, total: u64| {
            offset.checked_add(len).is_some_and(|end| end <= total)
        };
        if !fits(src_offset, len, src.size()) || !fits(dst_offset, len, dst.size()) {
            return Err(Error::InvalidArgument(
                "copy extends past the end of a buffer",
            ));
        }
        let to_usize =
            |v: u64| usize::try_from(v).map_err(|_| Error::InvalidArgument("copy too large"));
        self.ops.push(Op::Copy {
            src: src.object(),
            src_offset: to_usize(src_offset)?,
            dst: dst.object(),
            dst_offset: to_usize(dst_offset)?,
            len: to_usize(len)?,
        });
        Ok(())
    }
}

/// Encodes every command buffer in `commands` on its queue, in order, and makes `fence` track
/// the last one. Command buffers on one queue run in the order they were committed, so waiting
/// on `fence` also covers the earlier ones.
///
/// If encoding one buffer fails, the earlier ones are already committed. Metal cannot cancel
/// committed work, so a failed `submit` does not roll anything back.
pub fn submit(commands: &mut [CommandBuffer], fence: &Fence) -> Result<()> {
    submit_with(commands, &[], &[], fence)
}

/// Like [`submit`], but first waits on `waits` and signals `signals` when the buffers finish.
///
/// Waits are encoded at the start of the first command buffer, and signals at the end of the
/// last. A semaphore in `waits` must be signaled, and a semaphore in `signals` must not be. No
/// semaphore may appear in both lists, or twice in one list. Every semaphore must belong to the
/// device of the command buffers.
///
/// The checks run before anything is committed. If encoding fails after a commit, the
/// semaphore states are rolled back, but committed work cannot be cancelled.
pub fn submit_with(
    commands: &mut [CommandBuffer],
    waits: &[&Semaphore],
    signals: &[&Semaphore],
    fence: &Fence,
) -> Result<()> {
    if commands.is_empty() {
        return Err(Error::InvalidArgument("no command buffers to submit"));
    }
    let device_key = commands[0].queue.device_key();
    if commands.iter().any(|c| c.queue.device_key() != device_key)
        || waits
            .iter()
            .chain(signals)
            .any(|s| s.device_key != device_key)
    {
        return Err(Error::InvalidArgument(
            "command buffers and semaphores must belong to one device",
        ));
    }
    for (i, w) in waits.iter().enumerate() {
        if waits[i + 1..].iter().any(|b| std::ptr::eq(*w, *b)) {
            return Err(Error::InvalidArgument(
                "a semaphore may be waited on once per submission",
            ));
        }
    }
    for (i, a) in signals.iter().enumerate() {
        let twice = signals[i + 1..].iter().any(|b| std::ptr::eq(*a, *b));
        let waited = waits.iter().any(|w| std::ptr::eq(*a, *w));
        if twice || waited {
            return Err(Error::InvalidArgument(
                "a semaphore may be signaled once, and not waited on in the same submission",
            ));
        }
    }
    let mut wait_values = Vec::with_capacity(waits.len());
    for w in waits {
        let state = w.state.borrow();
        if !state.signaled {
            return Err(Error::InvalidArgument(
                "a waited semaphore has not been signaled",
            ));
        }
        wait_values.push(state.last);
    }
    for s in signals {
        if s.state.borrow().signaled {
            return Err(Error::InvalidArgument(
                "a signaled semaphore must be waited on before it is signaled again",
            ));
        }
    }

    // Claim: waits consume their signal, and each signal takes the next value. Keep the old
    // states so a failed encode can put them back.
    let mut saved: Vec<(&Semaphore, bool, u64)> = Vec::with_capacity(waits.len() + signals.len());
    for w in waits {
        let mut state = w.state.borrow_mut();
        saved.push((w, state.signaled, state.last));
        state.signaled = false;
    }
    let mut signal_values = Vec::with_capacity(signals.len());
    for s in signals {
        let mut state = s.state.borrow_mut();
        saved.push((s, state.signaled, state.last));
        state.last += 1;
        state.signaled = true;
        signal_values.push(state.last);
    }

    let last_index = commands.len() - 1;
    let encoded: Result<Option<Object>> = (|| {
        let mut last = None;
        for (index, command) in commands.iter().enumerate() {
            let cmd = command.queue.commit(|cmd| {
                if index == 0 {
                    for (w, value) in waits.iter().zip(&wait_values) {
                        // SAFETY: `cmd` is an open command buffer and `w.event` is a valid
                        // `MTLSharedEvent`. `encodeWaitForEvent:value:` takes an `id` and a
                        // `uint64_t` and returns nothing.
                        unsafe {
                            ffi::command_buffer::encode_wait_for_event_value(
                                cmd.as_ptr(),
                                w.event.as_ptr(),
                                *value,
                            );
                        }
                    }
                }
                command.encode_into(cmd)?;
                if index == last_index {
                    for (s, value) in signals.iter().zip(&signal_values) {
                        // SAFETY: `cmd` is an open command buffer and `s.event` is a valid
                        // `MTLSharedEvent`. `encodeSignalEvent:value:` takes an `id` and a
                        // `uint64_t` and returns nothing.
                        unsafe {
                            ffi::command_buffer::encode_signal_event_value(
                                cmd.as_ptr(),
                                s.event.as_ptr(),
                                *value,
                            );
                        }
                    }
                }
                Ok(())
            })?;
            last = Some(cmd);
        }
        Ok(last)
    })();

    match encoded {
        Ok(Some(cmd)) => {
            fence.track(cmd);
            Ok(())
        }
        Ok(None) => Ok(()),
        Err(err) => {
            for (sem, signaled, last) in saved {
                let mut state = sem.state.borrow_mut();
                state.signaled = signaled;
                state.last = last;
            }
            Err(err)
        }
    }
}
