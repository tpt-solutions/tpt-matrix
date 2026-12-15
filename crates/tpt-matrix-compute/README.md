# tpt-matrix-compute

The compute layer of tpt-matrix. It turns SPIR-V shaders into pipelines, binds
buffers and images to them, records dispatches and copies, and submits the work
with fences and semaphores.

Most code should use the [`tpt-matrix`](../tpt-matrix/) facade. This crate is
the Vulkan compute layer that the facade exposes.

## What it provides

- **`ShaderModule::from_spirv`.** Checks the SPIR-V header (magic number, word
  alignment, minimum length) before the driver sees it, then creates the module.
  Malformed input returns an error; it does not reach the driver.
- **`shaders`.** Precompiled SPIR-V for the examples and tests:
  `ADD_ARRAYS_SPIRV`, `SCALE_UNIFORM_SPIRV`, `FILL_IMAGE_SPIRV`,
  `BOX_BLUR_SPIRV`, `PARTICLE_STEP_SPIRV`. Sources are in
  [`shaders/`](shaders/) and rebuilt by `tools/shaders/build_shaders.py`.
- **`ComputePipeline::new(&device, &shader, entry, &[BindingKind])`.** The
  binding kinds are declared once, in slot order. `BindingKind` covers storage
  buffers, uniform buffers, storage images, and samplers. It is `#[non_exhaustive]`,
  so match it with a wildcard arm.
- **`DescriptorSet::new(&pipeline, &[Resource])`.** Binds concrete resources to
  the pipeline's slots. A resource whose kind does not match the declared binding
  returns an error.
- **`CommandPool`, `CommandBuffer`, `Recorder`.** Record work with
  `cb.record(|r| { ... })`. The recorder has `bind_pipeline`,
  `bind_descriptor_set`, `dispatch`, `copy_buffer`, `copy_buffer_to_image`,
  `copy_image_to_buffer`, `transition_image`, and `barrier`.
- **`Barrier`.** Explicit memory and image barriers between dispatches. There is
  no automatic hazard tracking.
- **`Fence`, `Semaphore`, `submit`, `submit_with`.** `submit` runs command buffers
  and signals a fence. `submit_with` adds wait and signal semaphores.
  `Fence::wait(timeout)` returns `Error::Timeout` if the GPU is slow.

## Example

```rust
use std::time::Duration;
use tpt_matrix_compute::{
    shaders::ADD_ARRAYS_SPIRV, submit, BindingKind, CommandPool, ComputePipeline,
    DescriptorSet, Fence, Resource, ShaderModule,
};
use tpt_matrix_device::{Instance, StorageBuffer};

fn run(instance: &Instance) -> tpt_matrix_core::Result<()> {
    let adapter = instance.select_adapter()?;
    let device = instance.create_device(&adapter)?;
    let a = StorageBuffer::new(&device, 4096)?;
    let b = StorageBuffer::new(&device, 4096)?;
    let c = StorageBuffer::new(&device, 4096)?;
    let shader = ShaderModule::from_spirv(&device, ADD_ARRAYS_SPIRV)?;
    let pipeline = ComputePipeline::new(&device, &shader, "main", &[BindingKind::StorageBuffer; 3])?;
    let set = DescriptorSet::new(
        &pipeline,
        &[Resource::StorageBuffer(&a), Resource::StorageBuffer(&b), Resource::StorageBuffer(&c)],
    )?;
    let pool = CommandPool::new(&device)?;
    let mut cb = pool.allocate()?;
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(16, 1, 1); // 16 groups of 64 threads cover 1024 elements
        Ok(())
    })?;
    let fence = Fence::new(&device)?;
    submit(std::slice::from_mut(&mut cb), &fence)?;
    fence.wait(Duration::from_secs(10))
}
```

See [`examples/`](../tpt-matrix/examples/) for complete, runnable programs. The
`scale_uniform` example shows the uniform-buffer binding that
`SCALE_UNIFORM_SPIRV` expects.

## Safety and host access

A buffer used by submitted work cannot be read or written from the CPU until the
work finishes. The attempt returns `Error::InUse`. Keep the `Fence` and wait on
it before touching the data.

## Requirements

- Rust 1.75 or newer.
- A Vulkan 1.2 driver, or Lavapipe for software execution.
- Depends on `tpt-matrix-core` and `tpt-matrix-device`.

## Tests

- `tests/vulkan_compute.rs`: end-to-end tests on the system driver. They skip
  with a message when no loader is installed.
- `tests/conformance.rs`: runs the shared [`tpt-matrix-conformance`](../tpt-matrix-conformance/)
  suite on Vulkan.

## License

Dual-licensed under MIT or Apache-2.0. Copyright (c) 2026 TPT Solutions.
