// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! # tpt-matrix
//!
//! A compute-first GPU substrate. It moves arrays into GPU memory, dispatches
//! compute shaders, and reads results back. It does not draw, open windows, or
//! present frames.
//!
//! The public API is the same for every backend. The backend is chosen with a
//! Cargo feature (see [`backend`]).
//!
//! ```no_run
//! use tpt_matrix::{
//!     BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Instance, Resource,
//!     ShaderModule, StorageBuffer, submit,
//! };
//! # fn main() -> tpt_matrix::Result<()> {
//! let instance = Instance::new("example")?;
//! let device = instance.create_device(&instance.select_adapter()?)?;
//!
//! let a = StorageBuffer::new(&device, 4096)?;
//! let b = StorageBuffer::new(&device, 4096)?;
//! let c = StorageBuffer::new(&device, 4096)?;
//!
//! let shader = ShaderModule::from_spirv(&device, tpt_matrix::shaders::ADD_ARRAYS_SPIRV)?;
//! let bindings = [BindingKind::StorageBuffer; 3];
//! let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings)?;
//! let set = DescriptorSet::new(
//!     &pipeline,
//!     &[Resource::StorageBuffer(&a), Resource::StorageBuffer(&b), Resource::StorageBuffer(&c)],
//! )?;
//!
//! let pool = CommandPool::new(&device)?;
//! let mut cb = pool.allocate()?;
//! cb.record(|r| {
//!     r.bind_pipeline(&pipeline);
//!     r.bind_descriptor_set(&pipeline, &set)?;
//!     r.dispatch(16, 1, 1);
//!     Ok(())
//! })?;
//!
//! let fence = Fence::new(&device)?;
//! submit(std::slice::from_mut(&mut cb), &fence)?;
//! fence.wait(std::time::Duration::from_secs(5))?;
//! # Ok(())
//! # }
//! ```

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(not(feature = "vulkan"))]
compile_error!(
    "tpt-matrix requires the `vulkan` feature (the default): the top-level API is Vulkan. \
     `dx12` and `metal` are optional additions on top of it."
);

/// Backend selection and the backend contract.
pub mod backend {
    pub use tpt_matrix_device::backend::*;
}

pub use tpt_matrix_compute::shaders;
pub use tpt_matrix_compute::{
    submit, submit_with, Barrier, BindingKind, CommandBuffer, CommandPool, ComputePipeline,
    DescriptorSet, Fence, Recorder, Resource, Semaphore, ShaderModule,
};
pub use tpt_matrix_core::{Error, Result};
pub use tpt_matrix_device::{
    Adapter, AdapterKind, AddressMode, Device, Filter, GpuUse, ImageFormat, ImageLayout, Instance,
    Sampler, SamplerDesc, StorageBuffer, StorageImage, UniformBuffer,
};

/// Compile-time check that the selected backend supplies exactly the types the
/// facade re-exports. A backend that renames or drops one of them stops the build
/// here, not in user code. Never called.
#[allow(dead_code)]
fn _selected_backend_matches_facade() {
    fn check<
        B: backend::Backend<
            Instance = Instance,
            Device = Device,
            StorageBuffer = StorageBuffer,
            UniformBuffer = UniformBuffer,
            StorageImage = StorageImage,
            Sampler = Sampler,
        >,
    >() {
    }
    check::<backend::Selected>();
}

/// The Direct3D 12 compute backend. Windows only. Enabled by the `dx12` feature.
///
/// It has the same type names as the Vulkan backend, but the top-level names above stay
/// on Vulkan. Select this module explicitly to use D3D12. It supports the same resources as
/// the Vulkan backend, including storage images and samplers.
#[cfg(feature = "dx12")]
pub mod dx12 {
    pub use tpt_matrix_dx12::*;
}

/// The Metal compute backend. macOS only. Enabled by the `metal` feature.
///
/// Like the `dx12` module, it has the same type names as the Vulkan backend. Select this module
/// explicitly to use Metal.
#[cfg(feature = "metal")]
pub mod metal {
    pub use tpt_matrix_metal::*;
}

/// Low-level handles for interop with other Vulkan code. Not covered by SemVer.
#[cfg(feature = "vulkan")]
pub mod raw {
    pub use tpt_matrix_core::vulkan::sys;
    pub use tpt_matrix_device::vulkan::raw::Context;
}
