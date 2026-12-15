# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- Compute-only Vulkan 1.2 backend, selected with the `vulkan` feature (default).
- Runtime loader: `vulkan-1.dll` on Windows, `libvulkan.so.1` on Linux, and
  `libvulkan.1.dylib` or MoltenVK on macOS. No build-time link, no build script.
- Generated Vulkan FFI from `vk.xml`, reproducible with `tools/ffi-gen`.
- Storage buffers, uniform buffers, storage images (`R32Float`, `Rgba32Float`,
  `Rgba8Unorm`), and samplers.
- Pure best-fit sub-allocator with coalescing, backed by 64 MiB device blocks.
- Compute pipelines, descriptor sets validated against binding kinds, command
  recording with explicit barriers, fences, and semaphores.
- Offline shader build (`tools/shaders/build_shaders.py`) with a CI blob check, for
  GLSL (SPIR-V) and HLSL (DXIL).
- Runnable examples: `add_arrays`, `scale_uniform`, `image_convolution`, `particle_step`.
- Direct3D 12 compute backend (`tpt-matrix-dx12`, Windows, `dx12` feature), exposed as
  `tpt_matrix::dx12`. Storage and uniform buffers, storage images and samplers (bound
  through shader-visible descriptor heaps), DXIL compute pipelines, copies, barriers,
  fences, and semaphores. Hand-written COM declarations were checked against the Windows
  SDK headers.
- DX12 adapter enumeration through DXGI (names and memory). Allocations above the
  adapter's memory budget fail with `AllocationFailed` before the driver is called.
- Metal compute backend (`tpt-matrix-metal`, macOS, `metal` feature), exposed as
  `tpt_matrix::metal`. System default device, command queues, shared-storage buffers,
  uniform buffers, storage images, samplers, MSL compiled at run time into compute
  pipelines, descriptor sets, command recording, fences, and semaphores.
- Generated Metal FFI: `tools/ffi-gen/gen_metal.py` writes typed wrappers to
  `tpt-matrix-metal/src/ffi.rs`, and CI checks that the output is current.
- Shared conformance suite (`tpt-matrix-conformance`) with float tolerance rules. It runs on
  the Vulkan, DX12 and Metal backends.
- Phase 2 buffer tests on Direct3D 12, for lifetime, oversized allocation and access checks.
- Fuzz targets for the SPIR-V header check and the DXIL container check, with
  `docs/fuzzing.md`.
- Startup-time, binary-size and dependency-audit benchmarks against wgpu, with results in
  `docs/benchmarks.md`.
- Documentation: shader authoring, unsafe audit, API stability, fuzzing, benchmarks, and
  migration from wgpu.

### Changed

- The `vulkan` feature is always required. The top-level names are Vulkan types, and
  `dx12` and `metal` are optional additions. The facade's `compile_error!` says so.
- The public enums that callers match on are `#[non_exhaustive]`: `Resource`,
  `BindingKind`, `Barrier`, `Binding`, `ImageFormat`, `ImageLayout`, `Filter`,
  `AddressMode` and `AdapterKind`. Matches need a wildcard arm.

### Not yet

- Metal: the offline `.metallib` build (the kernel is compiled at run time), and mapping
  device loss and out-of-memory from Metal command buffer errors. They are reported as
  `Error::Backend` for now.
- DX12: an explicit fence reset call. Fences are reusable without one.
- Sampled images, render pipelines, and asynchronous compute queues.
- Configuration-file loading, which does not exist yet, so it cannot be fuzzed.

### Notes

- Pre-1.0. The API may change before a freeze. See `docs/api-stability.md`.
- Tested on an NVIDIA GeForce RTX 3050 (Windows) for Vulkan and DX12, and on an Intel UHD
  770 for the DX12 unified-memory path. The Lavapipe CI job is configured but has not run
  yet. The Metal tests run in CI on macOS. The latest changes have not been run on a Mac.
