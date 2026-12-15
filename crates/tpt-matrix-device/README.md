# tpt-matrix-device

The device layer of tpt-matrix. It loads the driver, chooses a GPU, creates a
device, and owns GPU memory: buffers, images, samplers, and a sub-allocator for
device memory.

Most code should use the [`tpt-matrix`](../tpt-matrix/) facade, which re-exports
these types. Depend on this crate directly only if you are writing a new backend
or need the `Backend` trait without the facade.

## Features

- `vulkan` (default): the Vulkan 1.2 backend. Enables the `vulkan` module and
  `Selected = Vulkan`.
- Without `vulkan`, only the backend-neutral `backend` module is built, which is
  how the DX12 crate depends on this one.

## What it provides

- **`Instance` and `Adapter`.** `Instance::new(name)` loads the driver and
  creates an instance. `adapters()` lists the physical GPUs, and
  `select_adapter()` picks a discrete GPU when one exists. `AdapterKind` says
  whether an adapter is discrete, integrated, or virtual.
- **Non-exhaustive enums.** `AdapterKind`, `ImageFormat`, `ImageLayout`, `Filter`
  and `AddressMode` are `#[non_exhaustive]`. Match them with a wildcard arm, so that new
  variants are not breaking changes.
- **`Device`.** `create_device(&adapter)` creates a logical device with a compute
  queue. `wait_idle()` blocks until submitted work is done.
- **`StorageBuffer` and `UniformBuffer`.** Device-local buffers. `StorageBuffer`
  has `write_f32` and `read_f32` for host transfers, plus raw byte versions.
  Host access is refused with `Error::InUse` while submitted GPU work uses the
  buffer.
- **`StorageImage` and `ImageFormat`.** 2D images in `R32Float`, `Rgba32Float`,
  and `Rgba8Unorm`, with `ImageLayout` for explicit transitions.
- **`Sampler`, `SamplerDesc`, `Filter`, `AddressMode`.** Samplers for shaders
  that read images.
- **Sub-allocator.** A best-fit allocator with coalescing, backed by 64 MiB
  device memory blocks. It is pure Rust and runs under Miri for its unit tests.
- **`backend::Backend`.** A trait with associated types for each backend's
  instance, device, buffers, images, and samplers. `Vulkan` implements it.
  Generic code and the conformance suite use this trait.
- **`raw`.** Access to the Vulkan context for code that needs the handles.

## Example

```rust
use tpt_matrix_device::{Instance, StorageBuffer};

fn main() -> tpt_matrix_core::Result<()> {
    let instance = Instance::new("example")?;
    let adapter = instance.select_adapter()?;
    println!("using {}", adapter.name());
    let device = instance.create_device(&adapter)?;
    let mut buffer = StorageBuffer::new(&device, 4096)?;
    buffer.write_f32(&[0.0; 1024])?;
    Ok(())
}
```

## Errors

Out-of-memory and oversized requests return `Error::OutOfDeviceMemory` or
`Error::AllocationFailed`. Lost devices return `Error::DeviceLost`. Driver
failures are returned as `Error::Backend` with the API name and code. Tests cover
oversized allocations on Vulkan and DX12.

## Requirements

- Rust 1.75 or newer.
- A Vulkan 1.2 driver for the default feature. Lavapipe works for testing.
- Depends only on `tpt-matrix-core`.

## Tests

The sub-allocator has unit tests, including a random workload that also runs
under Miri (`cargo +nightly miri test -p tpt-matrix-device`). Integration tests
in `tests/` need a driver; they skip with a message on stderr if none is found.

## License

Dual-licensed under MIT or Apache-2.0. Copyright (c) 2026 TPT Solutions.
