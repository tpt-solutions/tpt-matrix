# tpt-matrix

A compute-first GPU substrate. It moves arrays into GPU memory, runs compute
shaders, and reads the results back. It does not draw triangles, open windows,
or present frames.

This is the facade crate. Most users depend on it and nothing else. It
re-exports the selected backend so application code does not name the layer
crates.

- **Vulkan 1.2** on Windows and Linux (default `vulkan` feature, always required).
- **Direct3D 12** on Windows (`dx12` feature). Exposed as `tpt_matrix::dx12`.
- **Metal** on macOS (`metal` feature). Exposed as `tpt_matrix::metal`.
- **No build script, no runtime shader compiler.** Shaders are compiled offline
  and embedded with `include_bytes!`, except Metal's MSL, which is compiled at run time by
  decision (see `docs/decisions.md`). Vulkan and DX12 libraries are loaded at
  run time, so the build does not link against them.
- **Pure MIT OR Apache-2.0 dependency chain**, checked by `cargo deny`. The
  facade has no third-party dependencies.

Status: pre-1.0 and not published. The API may still change. See
[`docs/api-stability.md`](../../docs/api-stability.md).

## Quick start

Add the crate with a path or git dependency (it is not on crates.io):

```toml
[dependencies]
tpt-matrix = { git = "https://github.com/TPT-Solutions/tpt-matrix" }
```

Add two arrays on the GPU:

```rust,ignore
use std::time::Duration;
use tpt_matrix::{
    submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Instance,
    Resource, Result, ShaderModule, StorageBuffer,
};

fn main() -> Result<()> {
    let instance = Instance::new("my app")?;
    let adapter = instance.select_adapter()?;
    let device = instance.create_device(&adapter)?;

    let bytes = 1024 * 4;
    let mut a = StorageBuffer::new(&device, bytes)?;
    let mut b = StorageBuffer::new(&device, bytes)?;
    let c = StorageBuffer::new(&device, bytes)?;
    a.write_f32(&vec![1.0; 1024])?;
    b.write_f32(&vec![2.0; 1024])?;

    let shader = ShaderModule::from_spirv(&device, tpt_matrix::shaders::ADD_ARRAYS_SPIRV)?;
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
        r.dispatch(1024 / 64, 1, 1);
        Ok(())
    })?;

    let fence = Fence::new(&device)?;
    submit(std::slice::from_mut(&mut cb), &fence)?;
    fence.wait(Duration::from_secs(10))?;

    let mut out = vec![0.0f32; 1024];
    c.read_f32(&mut out)?;
    assert!(out.iter().all(|&v| v == 3.0));
    Ok(())
}
```

Runnable versions are in [`examples/`](examples/):

| Example | Shows |
|---------|-------|
| `add_arrays` | Storage buffers, one dispatch, fence wait, CPU check |
| `scale_uniform` | A uniform buffer that parameterizes a dispatch |
| `image_convolution` | Storage images and a box blur |
| `particle_step` | A particle update step with CPU-side readback |

Run one with `cargo run -p tpt-matrix --example add_arrays`.

## Selecting a backend

```toml
[dependencies]
# Vulkan only (default).
tpt-matrix = { ... }

# Vulkan and Direct3D 12 (Windows).
tpt-matrix = { ..., features = ["dx12"] }

# Vulkan and Metal (macOS).
tpt-matrix = { ..., features = ["metal"] }
```

- `vulkan` is always required. The top-level names (`Instance`, `StorageBuffer`,
  `ComputePipeline`, ...) are the Vulkan types, and the facade does not build without them.
- With `dx12`, the Direct3D 12 types live under `tpt_matrix::dx12`. With `metal`, the Metal
  types live under `tpt_matrix::metal`. Both have the same shape as the Vulkan types:
  `Instance`, `Device`, `StorageBuffer`, `UniformBuffer`, `StorageImage`, `Sampler`,
  `ComputePipeline`, `DescriptorSet`, `CommandPool`, `Fence`, `Semaphore`, `submit`.
- `tpt_matrix::backend::Selected` names the backend chosen by the feature set.
  Code that is generic over backends can implement or use the
  `tpt_matrix::backend::Backend` trait.

## What is exported

| Path | Contents |
|------|----------|
| `dx12`, `metal` | The same types for the optional backends, when their features are on |
| `Instance`, `Adapter`, `Device` | Loading the driver, choosing a GPU, creating a device |
| `StorageBuffer`, `UniformBuffer`, `StorageImage`, `Sampler` | GPU resources |
| `ImageFormat`, `ImageLayout`, `Filter`, `AddressMode`, `SamplerDesc` | Resource descriptions |
| `ShaderModule`, `ComputePipeline`, `BindingKind` | Shaders and pipelines |
| `DescriptorSet`, `Resource` | Binding resources to a pipeline |
| `CommandPool`, `CommandBuffer`, `Recorder`, `Barrier` | Recording work |
| `Fence`, `Semaphore`, `submit`, `submit_with` | Submission and synchronization |
| `shaders` | Compiled SPIR-V blobs shipped with the library |
| `Error`, `Result` | Errors (see below) |
| `raw` | Escape hatch: the generated Vulkan FFI and raw context |

## Errors

Every fallible call returns `tpt_matrix::Result<T>`. The `Error` variants are
`LibraryUnavailable`, `MissingFunction`, `NoSuitableDevice`, `InvalidArgument`,
`DeviceLost`, `OutOfHostMemory`, `OutOfDeviceMemory`, `AllocationFailed`,
`Timeout`, `InUse`, `Backend`, and `Unsupported`. Nothing is logged; errors are
returned.

`InUse` means the CPU tried to touch a buffer while submitted GPU work still
uses it. Wait on the fence first.

Metal reports a failed command buffer as `Backend`. It does not yet map device loss or
out-of-memory to their own variants.

## Platform support

| Platform | Backend | Status |
|----------|---------|--------|
| Windows | Vulkan | Implemented, tested on NVIDIA hardware |
| Windows | DX12 | Compute implemented: buffers, images, samplers, DXIL pipelines, fences, semaphores. Fences are reusable without an explicit reset call. Tested on NVIDIA and Intel hardware |
| Linux | Vulkan | Implemented. Lavapipe CI job configured, not yet run |
| macOS | Metal | Implemented. Tests run in the `test-metal-macos` CI job; not yet run on Mac hardware since the latest changes |

## Requirements

- Rust 1.75 or newer.
- Vulkan 1.2 driver, or a Vulkan loader with Lavapipe for software rendering.
- For DX12: Windows 10 or newer with a D3D12 driver (`d3d12.dll`, `dxgi.dll`).
- For Metal: macOS with a Metal-capable GPU. The backend uses the system default device.
- To rebuild shaders: `glslc` for GLSL, `dxc` for HLSL. Not needed to use the
  library. See [`docs/shader-authoring.md`](../../docs/shader-authoring.md).

## Non-goals

Rasterization, render passes, windowing, swapchains, WGSL, and runtime shader
compilation are out of scope. The Metal backend's run-time MSL compile is the one exception
(see `docs/decisions.md`). For windows and presentation, use another crate
alongside this one.

## Crates in this workspace

| Crate | Role |
|-------|------|
| [`tpt-matrix-core`](../tpt-matrix-core/) | Errors, runtime library loading, generated Vulkan FFI |
| [`tpt-matrix-device`](../tpt-matrix-device/) | Instances, devices, memory, buffers, images, samplers |
| [`tpt-matrix-compute`](../tpt-matrix-compute/) | Shaders, pipelines, descriptors, command recording, fences |
| [`tpt-matrix-dx12`](../tpt-matrix-dx12/) | Direct3D 12 compute backend (Windows) |
| [`tpt-matrix-metal`](../tpt-matrix-metal/) | Metal compute backend (macOS) |
| [`tpt-matrix-conformance`](../tpt-matrix-conformance/) | Shared conformance suite, run by every backend (test support) |
| `tpt-matrix` | This crate |

Project-wide documentation: [design spec](../../spec.txt), [phased plan](../../todo.md),
[decisions](../../docs/decisions.md), [unsafe audit](../../docs/unsafe-audit.md),
[migration from wgpu](../../docs/migration-from-wgpu.md).

## License

Dual-licensed under MIT or Apache-2.0, at your option. Copyright (c) 2026 TPT Solutions.
