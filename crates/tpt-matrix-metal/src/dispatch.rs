// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Work submission: encode compute and copy work into a command buffer, commit it, and wait
//! for the GPU or poll for it.

use std::thread;
use std::time::{Duration, Instant};

use tpt_matrix_core::{Error, Result};

use crate::device::{Buffer, CommandQueue};
use crate::objc::{self, Id, Object};
use crate::pipeline::PipelineState;
use crate::resource::{Sampler, StorageImage};

/// Most buffers a Metal kernel can bind at once (buffer indices 0 to 30).
pub const MAX_BUFFERS: usize = 31;

/// `MTLCommandBufferStatusCompleted`.
const COMMAND_BUFFER_STATUS_COMPLETED: usize = 4;
/// `MTLCommandBufferStatusError`.
const COMMAND_BUFFER_STATUS_ERROR: usize = 5;

/// One argument to a kernel. Buffers, textures and samplers each have their own index space,
/// numbered in the order they appear in the binding list.
#[derive(Clone, Copy)]
pub enum Binding<'a> {
    /// A buffer, bound with `[[buffer(n)]]` in the shader.
    Buffer(&'a Buffer),
    /// A storage image, bound with `[[texture(n)]]` in the shader.
    Image(&'a StorageImage),
    /// A sampler, bound with `[[sampler(n)]]` in the shader.
    Sampler(&'a Sampler),
}

/// A bound argument that holds a retained reference to its Metal object, so recorded work
/// keeps it alive until the command buffer has run.
#[derive(Clone)]
pub(crate) enum Bound {
    Buffer(Object),
    Image(Object),
    Sampler(Object),
}

impl Binding<'_> {
    pub(crate) fn retain(&self) -> Bound {
        match self {
            Binding::Buffer(b) => Bound::Buffer(b.object()),
            Binding::Image(i) => Bound::Image(i.object()),
            Binding::Sampler(s) => Bound::Sampler(s.object()),
        }
    }
}

/// `MTLSize`, passed by value to `dispatchThreadgroups:threadsPerThreadgroup:`. Its layout
/// is three `NSUInteger`s, and the C ABI for a struct argument is the same on both Metal
/// architectures, so passing it through a typed `objc_msgSend` cast is sound.
#[repr(C)]
#[derive(Clone, Copy)]
struct MtlSize {
    width: usize,
    height: usize,
    depth: usize,
}

impl From<[usize; 3]> for MtlSize {
    fn from(v: [usize; 3]) -> Self {
        Self {
            width: v[0],
            height: v[1],
            depth: v[2],
        }
    }
}

/// Starts a new encoder of the kind named by `selector` on `cmd`, and retains it.
fn encoder(cmd: &Object, selector: &str) -> Result<Object> {
    // SAFETY: `cmd` is a valid command buffer. The selector takes no arguments and returns a
    // borrowed encoder, which `own_borrowed` retains before we use it.
    let ptr: Id = unsafe { objc::send0(cmd.as_ptr(), objc::sel(selector)) };
    if ptr.is_null() {
        return Err(Error::Unsupported("command buffer returned a nil encoder"));
    }
    // SAFETY: `ptr` is valid and non-null, as checked above.
    Ok(unsafe { objc::own_borrowed(ptr) })
}

/// Encodes one compute dispatch on `cmd`, in its own encoder, and ends that encoder.
pub(crate) fn encode_dispatch(
    cmd: &Object,
    pipeline: Id,
    bound: &[Bound],
    groups: [usize; 3],
    threads_per_group: [usize; 3],
) -> Result<()> {
    if groups.contains(&0) || threads_per_group.contains(&0) {
        return Err(Error::InvalidArgument(
            "dispatch dimensions must be non-zero",
        ));
    }
    let buffers = bound
        .iter()
        .filter(|b| matches!(b, Bound::Buffer(_)))
        .count();
    let images = bound
        .iter()
        .filter(|b| matches!(b, Bound::Image(_)))
        .count();
    if buffers > MAX_BUFFERS || images > MAX_BUFFERS {
        return Err(Error::InvalidArgument(
            "too many buffers or images for one kernel",
        ));
    }
    let enc = encoder(cmd, "computeCommandEncoder")?;
    // SAFETY: the encoder and the pipeline are valid. The method takes one `id` and returns
    // nothing.
    unsafe {
        objc::send1::<Id, ()>(
            enc.as_ptr(),
            objc::sel("setComputePipelineState:"),
            pipeline,
        );
    }
    let (mut next_buffer, mut next_texture, mut next_sampler) = (0usize, 0usize, 0usize);
    for item in bound {
        match item {
            Bound::Buffer(object) => {
                // SAFETY: `object` is a valid `MTLBuffer`. `setBuffer:offset:atIndex:` takes an
                // `id`, an `NSUInteger` offset and an `NSUInteger` index, and returns nothing.
                unsafe {
                    objc::send3::<Id, usize, usize, ()>(
                        enc.as_ptr(),
                        objc::sel("setBuffer:offset:atIndex:"),
                        object.as_ptr(),
                        0,
                        next_buffer,
                    );
                }
                next_buffer += 1;
            }
            Bound::Image(object) => {
                // SAFETY: `object` is a valid `MTLTexture`. `setTexture:atIndex:` takes an `id`
                // and an `NSUInteger` index, and returns nothing.
                unsafe {
                    objc::send2::<Id, usize, ()>(
                        enc.as_ptr(),
                        objc::sel("setTexture:atIndex:"),
                        object.as_ptr(),
                        next_texture,
                    );
                }
                next_texture += 1;
            }
            Bound::Sampler(object) => {
                // SAFETY: `object` is a valid `MTLSamplerState`. `setSamplerState:atIndex:` takes
                // an `id` and an `NSUInteger` index, and returns nothing.
                unsafe {
                    objc::send2::<Id, usize, ()>(
                        enc.as_ptr(),
                        objc::sel("setSamplerState:atIndex:"),
                        object.as_ptr(),
                        next_sampler,
                    );
                }
                next_sampler += 1;
            }
        }
    }
    // SAFETY: `dispatchThreadgroups:threadsPerThreadgroup:` takes two `MTLSize` structs by
    // value and returns nothing. `MtlSize` has the matching layout.
    unsafe {
        objc::send2::<MtlSize, MtlSize, ()>(
            enc.as_ptr(),
            objc::sel("dispatchThreadgroups:threadsPerThreadgroup:"),
            groups.into(),
            threads_per_group.into(),
        );
    }
    // SAFETY: the encoder is valid and has not been ended.
    unsafe { objc::send0::<()>(enc.as_ptr(), objc::sel("endEncoding")) };
    Ok(())
}

/// Encodes a buffer-to-buffer copy on `cmd`, in its own blit encoder, and ends that encoder.
pub(crate) fn encode_copy(cmd: &Object, src: Id, dst: Id, len: usize) -> Result<()> {
    if len == 0 {
        return Err(Error::InvalidArgument("copy length must be non-zero"));
    }
    let enc = encoder(cmd, "blitCommandEncoder")?;
    // SAFETY: both buffers are valid and `len` is in bounds for each (checked by the caller).
    // `copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:` takes two `id`s and three
    // `NSUInteger`s and returns nothing.
    unsafe {
        objc::send5::<Id, usize, Id, usize, usize, ()>(
            enc.as_ptr(),
            objc::sel("copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:"),
            src,
            0,
            dst,
            0,
            len,
        );
    }
    // SAFETY: the encoder is valid and has not been ended.
    unsafe { objc::send0::<()>(enc.as_ptr(), objc::sel("endEncoding")) };
    Ok(())
}

/// Waits until `cmd` finishes. With `timeout`, polls and returns `Timeout` if it has not
/// finished in time. A GPU error becomes `Backend`.
pub(crate) fn wait_completed(cmd: &Object, timeout: Option<Duration>) -> Result<()> {
    match timeout {
        None => {
            // SAFETY: `cmd` is a committed command buffer, so waiting on it is allowed.
            unsafe { objc::send0::<()>(cmd.as_ptr(), objc::sel("waitUntilCompleted")) };
        }
        Some(limit) => {
            let start = Instant::now();
            loop {
                // SAFETY: `status` returns an `MTLCommandBufferStatus` (`NSUInteger`).
                let status: usize = unsafe { objc::send0(cmd.as_ptr(), objc::sel("status")) };
                if status == COMMAND_BUFFER_STATUS_COMPLETED
                    || status == COMMAND_BUFFER_STATUS_ERROR
                {
                    break;
                }
                if start.elapsed() >= limit {
                    return Err(Error::Timeout);
                }
                thread::sleep(Duration::from_micros(50));
            }
        }
    }
    // SAFETY: `status` returns an `MTLCommandBufferStatus` (`NSUInteger`).
    let status: usize = unsafe { objc::send0(cmd.as_ptr(), objc::sel("status")) };
    if status == COMMAND_BUFFER_STATUS_ERROR {
        return Err(Error::Backend {
            api: "MTLCommandBuffer",
            code: status as i32,
        });
    }
    Ok(())
}

impl CommandQueue {
    /// Runs `pipeline` once, binding `buffers` at indices 0, 1, 2, and so on, and blocks until
    /// the GPU has finished. See [`CommandQueue::dispatch_with`] for images and samplers.
    ///
    /// # Errors
    ///
    /// The same as [`CommandQueue::dispatch_with`].
    pub fn dispatch(
        &self,
        pipeline: &PipelineState,
        buffers: &[&Buffer],
        groups: [usize; 3],
        threads_per_group: [usize; 3],
    ) -> Result<()> {
        let bindings: Vec<Binding<'_>> = buffers.iter().map(|b| Binding::Buffer(b)).collect();
        self.dispatch_with(pipeline, &bindings, groups, threads_per_group)
    }

    /// Runs `pipeline` once with the given bindings and blocks until the GPU has finished.
    ///
    /// `groups` is the number of threadgroups in each dimension, and `threads_per_group` is
    /// the threadgroup size. Each kind of binding is numbered in the order it appears: the
    /// first buffer is `buffer(0)`, the first image is `texture(0)`, and so on. The kernel
    /// must bound-check its own indices, because Metal does not clip them.
    ///
    /// # Errors
    ///
    /// - `InvalidArgument` for a zero dimension, too many buffers or images, or a zero-sized group.
    /// - `Backend { api: "MTLCommandBuffer", .. }` if the GPU reports an error for the work.
    pub fn dispatch_with(
        &self,
        pipeline: &PipelineState,
        bindings: &[Binding<'_>],
        groups: [usize; 3],
        threads_per_group: [usize; 3],
    ) -> Result<()> {
        let bound: Vec<Bound> = bindings.iter().map(Binding::retain).collect();
        let cmd = self.commit(|cmd| {
            encode_dispatch(cmd, pipeline.as_ptr(), &bound, groups, threads_per_group)
        })?;
        wait_completed(&cmd, None)
    }

    /// Copies `len` bytes from the start of `src` to the start of `dst` on the GPU, and blocks
    /// until the copy has finished.
    ///
    /// # Errors
    ///
    /// `InvalidArgument` if `len` is zero or either buffer is shorter than `len`.
    pub fn copy_buffer(&self, src: &Buffer, dst: &Buffer, len: usize) -> Result<()> {
        if src.len() < len || dst.len() < len {
            return Err(Error::InvalidArgument(
                "copy extends past the end of a buffer",
            ));
        }
        let (src, dst) = (src.object(), dst.object());
        let cmd = self.commit(|cmd| encode_copy(cmd, src.as_ptr(), dst.as_ptr(), len))?;
        wait_completed(&cmd, None)
    }

    /// Makes GPU writes to a managed texture visible to the CPU, and waits for the copy.
    pub(crate) fn synchronize_texture(&self, texture: &Object) -> Result<()> {
        let cmd = self.commit(|cmd| {
            let enc = encoder(cmd, "blitCommandEncoder")?;
            // SAFETY: `texture` is a valid managed `MTLTexture`. `synchronizeTexture:slice:level:`
            // takes an `id` and two `NSUInteger`s and returns nothing.
            unsafe {
                objc::send3::<Id, usize, usize, ()>(
                    enc.as_ptr(),
                    objc::sel("synchronizeTexture:slice:level:"),
                    texture.as_ptr(),
                    0,
                    0,
                );
            }
            // SAFETY: the encoder is valid and has not been ended.
            unsafe { objc::send0::<()>(enc.as_ptr(), objc::sel("endEncoding")) };
            Ok(())
        })?;
        wait_completed(&cmd, None)
    }

    /// Creates a command buffer on this queue, lets `encode` fill it, and commits it without
    /// waiting. Returns the committed buffer so the caller can wait on it.
    pub(crate) fn commit(&self, encode: impl FnOnce(&Object) -> Result<()>) -> Result<Object> {
        // SAFETY: the queue is a valid `MTLCommandQueue`. `commandBuffer` returns a borrowed
        // object, which `own_borrowed` retains before we use it.
        let cmd_ptr: Id = unsafe { objc::send0(self.as_ptr(), objc::sel("commandBuffer")) };
        if cmd_ptr.is_null() {
            return Err(Error::Unsupported(
                "MTLCommandQueue commandBuffer returned nil",
            ));
        }
        // SAFETY: `cmd_ptr` is valid and non-null, as checked above.
        let cmd = unsafe { objc::own_borrowed(cmd_ptr) };
        encode(&cmd)?;
        // SAFETY: the command buffer is valid and every encoder in it has been ended.
        unsafe { objc::send0::<()>(cmd.as_ptr(), objc::sel("commit")) };
        Ok(cmd)
    }
}
