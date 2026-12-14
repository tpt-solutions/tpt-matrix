// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Device, queue, memory and buffer management for tpt-matrix.
//!
//! The first backend is Vulkan (see [`vulkan`]). Objects are reference counted:
//! a buffer keeps its device alive, so resources can be dropped in any order.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod backend;
mod memory;
#[cfg(feature = "vulkan")]
pub mod vulkan;

pub use backend::Backend;
pub use tpt_matrix_core::{Error, Result};
#[cfg(feature = "vulkan")]
pub use vulkan::{
    Adapter, AdapterKind, AddressMode, Device, Filter, GpuUse, ImageFormat, ImageLayout, Instance,
    Sampler, SamplerDesc, StorageBuffer, StorageImage, UniformBuffer,
};
