// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! The backend contract.
//!
//! Every backend provides the same public types under the same names and
//! method signatures. The facade crate re-exports whichever backend the
//! features select, so application code compiles unchanged across backends.
//! [`Backend`] names the types a backend supplies. A backend that drops or
//! renames one fails to compile wherever the trait is used.

/// A GPU API implementation. Implemented by a marker type per backend.
pub trait Backend: 'static {
    /// Short name used in diagnostics, for example `"vulkan"`.
    const NAME: &'static str;
    /// Process-level connection to the driver.
    type Instance;
    /// A logical device with a compute queue.
    type Device;
    /// Storage buffer resource.
    type StorageBuffer;
    /// Uniform buffer resource.
    type UniformBuffer;
    /// Storage image resource.
    type StorageImage;
    /// Sampler object.
    type Sampler;
}

#[cfg(feature = "vulkan")]
pub use vulkan_backend::Vulkan;

#[cfg(feature = "vulkan")]
mod vulkan_backend {
    use super::Backend;
    use crate::vulkan::{Device, Instance, Sampler, StorageBuffer, StorageImage, UniformBuffer};

    /// The Vulkan 1.2 backend (Windows and Linux in v1.0).
    pub struct Vulkan;

    impl Backend for Vulkan {
        const NAME: &'static str = "vulkan";
        type Instance = Instance;
        type Device = Device;
        type StorageBuffer = StorageBuffer;
        type UniformBuffer = UniformBuffer;
        type StorageImage = StorageImage;
        type Sampler = Sampler;
    }
}

/// The backend this build of tpt-matrix uses.
#[cfg(feature = "vulkan")]
pub type Selected = Vulkan;
