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
- Offline shader build (`tools/shaders/build_shaders.py`) with a CI blob check.
- Runnable examples: `add_arrays` and `scale_uniform`.
- Documentation: shader authoring, unsafe audit, API stability, migration from wgpu.
- Direct3D 12 compute backend (`tpt-matrix-dx12`, Windows, `dx12` feature). Storage and
  uniform buffers, DXIL compute pipelines with root-parameter bindings, copies, barriers,
  fences, and submission. Exposed as `tpt_matrix::dx12`. Hand-written COM declarations
  were checked against the Windows SDK headers.
- DX12 adapter enumeration through DXGI (names and memory); the discrete adapter with
  the most dedicated memory is selected by default. Allocations above the adapter's
  memory budget fail with `AllocationFailed` before the driver is called.
- HLSL to DXIL shader build in `tools/shaders/build_shaders.py`, with a CI check.
- Shared conformance suite (`tpt-matrix-conformance`) with float tolerance rules, run
  on the Vulkan and DX12 backends.
- `shader-authoring`, `unsafe-audit`, `api-stability` and `migration-from-wgpu` docs.

### Not yet

- Metal (macOS) backend.
- DX12 storage images and samplers.
- Sampled images, render pipelines, and asynchronous compute queues.

### Notes

- Pre-1.0. The API may change before a freeze. See `docs/api-stability.md`.
- Tested on an NVIDIA GeForce RTX 3050 (Windows). The Lavapipe CI job is
  configured but has not run yet.
