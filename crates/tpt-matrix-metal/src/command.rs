// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Command recording. Calls on a [`Recorder`] are stored, then encoded into Metal command
//! buffers when [`crate::submit`] runs. Metal tracks hazards between encoders itself, so there
//! are no barriers or layout transitions to record.

use tpt_matrix_core::{Error, Result};

use crate::device::{CommandQueue, Device};
use crate::dispatch::{encode_copy, encode_dispatch, Bound};
use crate::objc::Object;
use crate::pipeline::{ComputePipeline, DescriptorSet};
use crate::resource::StorageBuffer;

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
        dst: Object,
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
                Op::Copy { src, dst, len } => encode_copy(cmd, src.as_ptr(), dst.as_ptr(), *len)?,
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
        let len = usize::try_from(len).map_err(|_| Error::InvalidArgument("copy too large"))?;
        if len as u64 > src.size() || len as u64 > dst.size() {
            return Err(Error::InvalidArgument(
                "copy extends past the end of a buffer",
            ));
        }
        self.ops.push(Op::Copy {
            src: src.object(),
            dst: dst.object(),
            len,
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
pub fn submit(commands: &mut [CommandBuffer], fence: &crate::Fence) -> Result<()> {
    let mut last = None;
    for command in commands.iter() {
        let cmd = command.queue.commit(|cmd| command.encode_into(cmd))?;
        last = Some(cmd);
    }
    if let Some(cmd) = last {
        fence.track(cmd);
    }
    Ok(())
}
