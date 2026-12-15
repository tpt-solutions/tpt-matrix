// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Direct3D 12 compute backend for tpt-matrix.
//!
//! The backend is Windows-only. On other platforms this crate is empty, so the
//! workspace still builds everywhere. It loads `d3d12.dll` at run time and links to
//! nothing at build time.
//!
//! Implemented: devices, storage and uniform buffers, storage images (2D, R32F, RGBA32F and
//! RGBA8), samplers, DXIL compute pipelines, descriptor sets, command recording with copies,
//! image transitions and barriers, fences, and queue submission.
//!
//! Descriptor layout: storage and uniform buffers are root parameters. Storage images and
//! samplers are one-entry descriptor tables, and each descriptor set owns the shader-visible
//! heaps for them.
//!
//! Limits: a buffer-to-image copy needs rows that are a multiple of 256 bytes. Semaphores
//! are not implemented, and adapter enumeration is available through `Instance::adapters`.
//!
//! Shaders are HLSL compiled offline to DXIL. See `docs/shader-authoring.md`.

#![deny(unsafe_op_in_unsafe_fn)]

/// Compiled DXIL blobs shipped with the crate. Present on every platform.
pub mod shaders {
    /// `c[i] = a[i] + b[i]` for 1024 floats. Three storage buffers, `[numthreads(64,1,1)]`.
    pub const ADD_ARRAYS_DXIL: &[u8] = include_bytes!("../shaders/add_arrays.dxil");
    /// `dst[i] = src[i] * params.factor` for 1024 floats. One uniform, two storage buffers.
    pub const SCALE_UNIFORM_DXIL: &[u8] = include_bytes!("../shaders/scale_uniform.dxil");
    /// Writes `x + y * width` into a 32-bit float image at `u0`. Matches the Vulkan `fill_image`.
    pub const FILL_IMAGE_DXIL: &[u8] = include_bytes!("../shaders/fill_image.dxil");
}

#[cfg(windows)]
mod command;
#[cfg(any(windows, fuzzing))]
mod container;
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
#[cfg(fuzzing)]
#[doc(hidden)]
pub use container::fuzz_check_dxil;
#[cfg(windows)]
pub use device::{Adapter, Device, Instance};
#[cfg(windows)]
pub use fence::{submit, submit_with, Fence, Semaphore};
#[cfg(windows)]
pub use pipeline::{BindingKind, ComputePipeline, DescriptorSet, Resource, ShaderModule};
#[cfg(windows)]
pub use resource::{Sampler, StorageBuffer, StorageImage, UniformBuffer};
#[cfg(windows)]
pub use tpt_matrix_core::{Error, Result};
pub use tpt_matrix_device::{AddressMode, Filter, ImageFormat, ImageLayout, SamplerDesc};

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
