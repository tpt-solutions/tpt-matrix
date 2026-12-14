// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Synchronous work submission: encode one command buffer, commit, and wait for the GPU.

use tpt_matrix_core::{Error, Result};

use crate::device::{Buffer, CommandQueue};
use crate::objc::{self, Id, Object};
use crate::pipeline::ComputePipeline;
use crate::resource::{Sampler, StorageImage};

/// Most buffers a Metal kernel can bind at once (buffer indices 0 to 30).
pub const MAX_BUFFERS: usize = 31;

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

/// `MTLCommandBufferStatusError`.
const COMMAND_BUFFER_STATUS_ERROR: usize = 5;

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

impl CommandQueue {
    /// Runs `pipeline` once, binding `buffers` at indices 0, 1, 2, and so on, and blocks until
    /// the GPU has finished. See [`CommandQueue::dispatch_with`] for images and samplers.
    ///
    /// # Errors
    ///
    /// The same as [`CommandQueue::dispatch_with`].
    pub fn dispatch(
        &self,
        pipeline: &ComputePipeline,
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
        pipeline: &ComputePipeline,
        bindings: &[Binding<'_>],
        groups: [usize; 3],
        threads_per_group: [usize; 3],
    ) -> Result<()> {
        if groups.contains(&0) || threads_per_group.contains(&0) {
            return Err(Error::InvalidArgument(
                "dispatch dimensions must be non-zero",
            ));
        }
        let buffer_count = bindings
            .iter()
            .filter(|b| matches!(b, Binding::Buffer(_)))
            .count();
        let image_count = bindings
            .iter()
            .filter(|b| matches!(b, Binding::Image(_)))
            .count();
        if buffer_count > MAX_BUFFERS || image_count > MAX_BUFFERS {
            return Err(Error::InvalidArgument(
                "too many buffers or images for one kernel",
            ));
        }
        self.submit(|cmd| {
            // SAFETY: the command buffer is valid. `computeCommandEncoder` returns a borrowed
            // encoder, retained by `own_borrowed` so it outlives the autorelease pool.
            let enc = unsafe {
                objc::own_borrowed(objc::send0(
                    cmd.as_ptr(),
                    objc::sel("computeCommandEncoder"),
                ))
            };
            // SAFETY: the encoder and the pipeline are valid. The method takes one `id` and
            // returns nothing.
            unsafe {
                objc::send1::<Id, ()>(
                    enc.as_ptr(),
                    objc::sel("setComputePipelineState:"),
                    pipeline.as_ptr(),
                );
            }
            let (mut next_buffer, mut next_texture, mut next_sampler) = (0usize, 0usize, 0usize);
            for binding in bindings {
                match *binding {
                    Binding::Buffer(buffer) => {
                        // SAFETY: `buffer` is a valid `MTLBuffer`. `setBuffer:offset:atIndex:`
                        // takes an `id`, an `NSUInteger` offset and an `NSUInteger` index, and
                        // returns nothing.
                        unsafe {
                            objc::send3::<Id, usize, usize, ()>(
                                enc.as_ptr(),
                                objc::sel("setBuffer:offset:atIndex:"),
                                buffer.as_ptr(),
                                0,
                                next_buffer,
                            );
                        }
                        next_buffer += 1;
                    }
                    Binding::Image(image) => {
                        // SAFETY: `image` is a valid `MTLTexture`. `setTexture:atIndex:` takes
                        // an `id` and an `NSUInteger` index, and returns nothing.
                        unsafe {
                            objc::send2::<Id, usize, ()>(
                                enc.as_ptr(),
                                objc::sel("setTexture:atIndex:"),
                                image.as_ptr(),
                                next_texture,
                            );
                        }
                        next_texture += 1;
                    }
                    Binding::Sampler(sampler) => {
                        // SAFETY: `sampler` is a valid `MTLSamplerState`. `setSamplerState:
                        // atIndex:` takes an `id` and an `NSUInteger` index, and returns nothing.
                        unsafe {
                            objc::send2::<Id, usize, ()>(
                                enc.as_ptr(),
                                objc::sel("setSamplerState:atIndex:"),
                                sampler.as_ptr(),
                                next_sampler,
                            );
                        }
                        next_sampler += 1;
                    }
                }
            }
            // SAFETY: `dispatchThreadgroups:threadsPerThreadgroup:` takes two `MTLSize` structs
            // by value and returns nothing. `MtlSize` has the matching layout.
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
        })
    }

    /// Copies `len` bytes from the start of `src` to the start of `dst` on the GPU, and blocks
    /// until the copy has finished.
    ///
    /// # Errors
    ///
    /// `InvalidArgument` if `len` is zero or either buffer is shorter than `len`.
    pub fn copy_buffer(&self, src: &Buffer, dst: &Buffer, len: usize) -> Result<()> {
        if len == 0 {
            return Err(Error::InvalidArgument("copy length must be non-zero"));
        }
        if src.len() < len || dst.len() < len {
            return Err(Error::InvalidArgument(
                "copy extends past the end of a buffer",
            ));
        }
        self.submit(|cmd| {
            // SAFETY: the command buffer is valid. `blitCommandEncoder` returns a borrowed
            // encoder, retained by `own_borrowed` so it outlives the autorelease pool.
            let enc = unsafe {
                objc::own_borrowed(objc::send0(cmd.as_ptr(), objc::sel("blitCommandEncoder")))
            };
            // SAFETY: both buffers are valid, and `len` is in bounds for each (checked above).
            // `copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:` takes two `id`s
            // and three `NSUInteger`s and returns nothing.
            unsafe {
                objc::send5::<Id, usize, Id, usize, usize, ()>(
                    enc.as_ptr(),
                    objc::sel("copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:"),
                    src.as_ptr(),
                    0,
                    dst.as_ptr(),
                    0,
                    len,
                );
            }
            // SAFETY: the encoder is valid and has not been ended.
            unsafe { objc::send0::<()>(enc.as_ptr(), objc::sel("endEncoding")) };
            Ok(())
        })
    }

    /// Makes GPU writes to a managed texture visible to the CPU, and waits for the copy.
    pub(crate) fn synchronize_texture(&self, texture: &Object) -> Result<()> {
        self.submit(|cmd| {
            // SAFETY: the command buffer is valid. `blitCommandEncoder` returns a borrowed
            // encoder, retained by `own_borrowed` so it outlives the autorelease pool.
            let enc = unsafe {
                objc::own_borrowed(objc::send0(cmd.as_ptr(), objc::sel("blitCommandEncoder")))
            };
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
        })
    }

    /// Creates a command buffer, lets `encode` fill it, then commits, waits for the GPU, and
    /// maps a GPU-side error to `Error::Backend`.
    fn submit(&self, encode: impl FnOnce(&Object) -> Result<()>) -> Result<()> {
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
        // SAFETY: the command buffer has been committed, so it can be waited on.
        unsafe { objc::send0::<()>(cmd.as_ptr(), objc::sel("waitUntilCompleted")) };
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
}
