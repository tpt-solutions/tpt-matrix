// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Compute pipelines, descriptor sets, command recording and synchronization.
//!
//! Work is described by recording a [`CommandBuffer`] and submitting it with
//! [`submit`] (or [`submit_with`] to add semaphores). Submission returns a
//! [`Fence`] that tracks completion. Buffers used by submitted work cannot be
//! written from the CPU until that fence signals.
//!
//! Bindings use descriptor sets. Core Vulkan 1.2 has no push descriptors, so
//! [`Recorder::bind_descriptor_set`] is how a command buffer binds resources.

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(not(feature = "vulkan"))]
compile_error!("tpt-matrix-compute requires a backend feature; enable `vulkan`");

mod command;
mod descriptor;
mod fence;
mod pipeline;
mod semaphore;
mod shader;

pub use command::{Barrier, CommandBuffer, CommandPool, Recorder};
pub use descriptor::{DescriptorSet, Resource};
pub use fence::{submit, submit_with, Fence};
pub use pipeline::{BindingKind, ComputePipeline};
pub use semaphore::Semaphore;
#[cfg(fuzzing)]
#[doc(hidden)]
pub use shader::fuzz_validate_spirv;
pub use shader::ShaderModule;

/// Precompiled SPIR-V blobs shipped with the crate, embedded at build time.
pub mod shaders {
    /// `c[i] = a[i] + b[i]` for 1024 floats, with local size 64. Three storage buffers.
    pub const ADD_ARRAYS_SPIRV: &[u8] = include_bytes!("../shaders/add_arrays.spv");
    /// Writes `x + y * width` into an `r32f` storage image. Local size 8x8.
    pub const FILL_IMAGE_SPIRV: &[u8] = include_bytes!("../shaders/fill_image.spv");
    /// `dst[i] = src[i] * params.factor` for 1024 floats, with local size 64. One uniform, two storage buffers.
    pub const SCALE_UNIFORM_SPIRV: &[u8] = include_bytes!("../shaders/scale_uniform.spv");
    /// 3x3 box blur over an `r32f` image, clamp-to-edge. Local size 8x8. Two storage images.
    pub const BOX_BLUR_SPIRV: &[u8] = include_bytes!("../shaders/box_blur.spv");
    /// One Euler step for 1024 particles with wall bounces. Local size 64. One uniform, two storage buffers.
    pub const PARTICLE_STEP_SPIRV: &[u8] = include_bytes!("../shaders/particle_step.spv");
}
