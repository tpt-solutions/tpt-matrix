# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- `cargo xtask check` and `cargo xtask examples`: the local gate and example runner.
- Examples `dx12_add_arrays` (feature `dx12`), `metal_add_arrays` (feature `metal`), and
  `doctor`, which reports platform, adapters, and shader compilers.
- `templates/compute-starter`: a starter crate with a kernel, a library function, a test, and a binary.
- Metal `Fence::is_signaled`, matching the Vulkan and DX12 fences.
- CI: Miri on the allocator and core crate, the template build, examples run on Lavapipe,
  DX12 and Metal, and facade builds with the `dx12` and `metal` features.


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

- GPU tests honour `TPT_MATRIX_REQUIRE_GPU` on every backend. Set it in CI and a missing
  loader or device fails the test, instead of passing with nothing run.
- `Fence::wait` on a fence that was never submitted returns `InvalidArgument` on all three
  backends. It used to return `Ok` at once.
- The Vulkan and DX12 recorders check buffer hazards: a shader reading a buffer that a copy wrote, or a
  copy touching a buffer a shader wrote, with no barrier between them, fails `record`.
- `Recorder::copy_buffer` rejects copying a buffer onto itself.
- `Recorder::copy_buffer_range` copies byte ranges with offsets on all three backends.
- The facade's `dx12` documentation no longer says storage images and samplers are missing.
- Enabled the `clippy::undocumented_unsafe_blocks` lint across the workspace, and fixed the sites
  it found. The generated Vulkan FFI module is exempt.
- The `vulkan` feature is always required. The top-level names are Vulkan types, and
  `dx12` and `metal` are optional additions. The facade's `compile_error!` says so.
- The public enums that callers match on are `#[non_exhaustive]`: `Resource`,
  `BindingKind`, `Barrier`, `Binding`, `ImageFormat`, `ImageLayout`, `Filter`,
  `AddressMode` and `AdapterKind`. Matches need a wildcard arm.

### Not yet

- Metal: mapping
  device loss and out-of-memory from Metal command buffer errors. They are reported as
  `Error::Backend` for now.
- DX12: no explicit fence reset call, by decision. Fences are reusable without one (see
  `docs/decisions.md`).
- Sampled images, render pipelines, and asynchronous compute queues.
- Configuration-file loading, which does not exist yet, so it cannot be fuzzed.

### Notes

- Pre-1.0. The API may change before a freeze. See `docs/api-stability.md`.
- Tested on an NVIDIA GeForce RTX 3050 (Windows) for Vulkan and DX12, and on an Intel UHD
  770 for the DX12 unified-memory path. The Lavapipe CI job is configured but has not run
  yet. The Metal tests run in CI on macOS. The latest changes have not been run on a Mac.
