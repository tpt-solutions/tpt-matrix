// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Metal compute backend for tpt-matrix. Scaffold.
//!
//! The backend is macOS-only. On other platforms this crate is empty, so the workspace
//! still builds everywhere. It links to the Objective-C runtime and the Metal framework
//! at build time; there is no build script and no bindgen step.
//!
//! Implemented so far: Objective-C message-send bindings, the system default `MTLDevice`,
//! command queues, shared-storage buffers, and compute pipelines built from MSL source at run
//! time (`ADD_ARRAYS_MSL`). Dispatch, encoders and the `.metallib` build are still to come
//! (see `todo.md`, Phase 4).
//!
//! Status: this scaffold type-checks for `x86_64-apple-darwin` from any host, but has not
//! been run on macOS hardware. Treat every call as unverified until the macOS CI job runs.

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "macos")]
mod device;
#[cfg(target_os = "macos")]
mod dispatch;
#[cfg(target_os = "macos")]
mod objc;
#[cfg(target_os = "macos")]
mod pipeline;
#[cfg(target_os = "macos")]
mod resource;

#[cfg(target_os = "macos")]
pub use device::{Buffer, CommandQueue, Device, Instance};
#[cfg(target_os = "macos")]
#[cfg(target_os = "macos")]
pub use dispatch::{Binding, MAX_BUFFERS};
#[cfg(target_os = "macos")]
pub use pipeline::{
    ComputePipeline, Function, Library, ADD_ARRAYS_MSL, FILL_IMAGE_MSL, SCALE_UNIFORM_MSL,
};
#[cfg(target_os = "macos")]
pub use resource::{Sampler, StorageBuffer, StorageImage, UniformBuffer};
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
