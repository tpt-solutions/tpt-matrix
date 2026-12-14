// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Direct3D 12 compute backend for tpt-matrix.
//!
//! The backend is Windows-only. On other platforms this crate is empty, so the
//! workspace still builds everywhere. It loads `d3d12.dll` at run time and links to
//! nothing at build time.
//!
//! Implemented: devices, storage and uniform buffers, DXIL compute pipelines, descriptor
//! sets (as root parameters), command recording with copies and barriers, fences, and
//! queue submission.
//!
//! Not implemented yet: storage images, samplers, semaphores, and adapter enumeration
//! beyond the primary adapter. Those types exist so the backend contract compiles, but
//! they cannot be created.
//!
//! Shaders are HLSL compiled offline to DXIL. See `docs/shader-authoring.md`.

#![deny(unsafe_op_in_unsafe_fn)]

/// Compiled DXIL blobs shipped with the crate. Present on every platform.
pub mod shaders {
    /// `c[i] = a[i] + b[i]` for 1024 floats. Three storage buffers, `[numthreads(64,1,1)]`.
    pub const ADD_ARRAYS_DXIL: &[u8] = include_bytes!("../shaders/add_arrays.dxil");
    /// `dst[i] = src[i] * params.factor` for 1024 floats. One uniform, two storage buffers.
    pub const SCALE_UNIFORM_DXIL: &[u8] = include_bytes!("../shaders/scale_uniform.dxil");
}

#[cfg(windows)]
mod command;
#[cfg(windows)]
mod device;
#[cfg(windows)]
mod fence;
#[cfg(windows)]
mod ffi;
#[cfg(windows)]
mod pipeline;
#[cfg(windows)]
mod resource;

#[cfg(windows)]
pub use command::{Barrier, CommandBuffer, CommandPool, Recorder};
#[cfg(windows)]
pub use device::{Adapter, Device, Instance};
#[cfg(windows)]
pub use fence::{submit, Fence};
#[cfg(windows)]
pub use pipeline::{BindingKind, ComputePipeline, DescriptorSet, Resource, ShaderModule};
#[cfg(windows)]
pub use resource::{Sampler, StorageBuffer, StorageImage, UniformBuffer};
#[cfg(windows)]
pub use tpt_matrix_core::{Error, Result};

/// The Direct3D 12 backend, for the shared [`tpt_matrix_device::Backend`] contract.
/// Compiling this impl checks that the types above match the contract.
#[cfg(windows)]
pub struct Dx12;

#[cfg(windows)]
impl tpt_matrix_device::Backend for Dx12 {
    const NAME: &'static str = "d3d12";
    type Instance = Instance;
    type Device = Device;
    type StorageBuffer = StorageBuffer;
    type UniformBuffer = UniformBuffer;
    type StorageImage = StorageImage;
    type Sampler = Sampler;
}
