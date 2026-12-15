// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Metal compute backend for tpt-matrix.
//!
//! The backend is macOS-only. On other platforms this crate is empty, so the workspace
//! still builds everywhere. It links to the Objective-C runtime and the Metal framework at
//! build time; there is no build script and no bindgen step.
//!
//! Implemented: the system default device, command queues, shared-storage buffers, storage
//! images, samplers, MSL compiled at run time into compute pipelines, descriptor sets, command
//! recording (`CommandPool`, `CommandBuffer`, `Recorder`), fences, `submit`, and `submit_with`. Not yet
//! implemented: the offline `.metallib` build and semaphores. See `todo.md`, Phase 4.
//!
//! Barriers and image layout transitions do not exist here. Metal tracks hazards between
//! encoders itself.
//!
//! Status: this crate type-checks for `x86_64-apple-darwin` from any host and runs in the
//! `test-metal-macos` CI job. Nothing has been run on a Mac outside CI.

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "macos")]
mod command;
#[cfg(target_os = "macos")]
mod device;
#[cfg(target_os = "macos")]
mod dispatch;
#[cfg(target_os = "macos")]
mod fence;
#[cfg(target_os = "macos")]
mod ffi;
#[cfg(target_os = "macos")]
mod objc;
#[cfg(target_os = "macos")]
mod pipeline;
#[cfg(target_os = "macos")]
mod resource;
#[cfg(target_os = "macos")]
mod semaphore;

#[cfg(target_os = "macos")]
pub use command::{submit, submit_with, CommandBuffer, CommandPool, Recorder};
#[cfg(target_os = "macos")]
pub use device::{Buffer, CommandQueue, Device, Instance};
#[cfg(target_os = "macos")]
pub use dispatch::{Binding, MAX_BUFFERS};
#[cfg(target_os = "macos")]
pub use fence::Fence;
#[cfg(target_os = "macos")]
pub use pipeline::{
    BindingKind, ComputePipeline, DescriptorSet, Function, Library, PipelineState, Resource,
    ShaderModule, ADD_ARRAYS_MSL, FILL_IMAGE_MSL, SCALE_UNIFORM_MSL,
};
#[cfg(target_os = "macos")]
pub use resource::{Sampler, StorageBuffer, StorageImage, UniformBuffer};
#[cfg(target_os = "macos")]
pub use semaphore::Semaphore;
#[cfg(target_os = "macos")]
pub use tpt_matrix_core::{Error, Result};
pub use tpt_matrix_device::{AddressMode, Filter, ImageFormat, ImageLayout, SamplerDesc};

/// The Metal backend, for the shared [`tpt_matrix_device::Backend`] contract. Compiling this
/// impl checks that the types above match the contract.
#[cfg(target_os = "macos")]
pub struct Metal;

#[cfg(target_os = "macos")]
impl tpt_matrix_device::Backend for Metal {
    const NAME: &'static str = "metal";
    type Instance = Instance;
    type Device = Device;
    type StorageBuffer = StorageBuffer;
    type UniformBuffer = UniformBuffer;
    type StorageImage = StorageImage;
    type Sampler = Sampler;
}
