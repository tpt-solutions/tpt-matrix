// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! The Vulkan backend: instance, adapters, devices, memory, and resources.

mod buffer;
mod device;
mod image;
mod instance;
mod memory;
mod sampler;

pub mod raw;

pub use buffer::{GpuUse, StorageBuffer, UniformBuffer};
pub use device::Device;
pub use image::{ImageFormat, ImageLayout, StorageImage};
pub use instance::{Adapter, AdapterKind, Instance};
pub use sampler::{AddressMode, Filter, Sampler, SamplerDesc};
