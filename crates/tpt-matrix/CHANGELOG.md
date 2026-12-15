# Changelog

All notable changes to `tpt-matrix` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- Facade over the Vulkan 1.2 compute backend, enabled by the default `vulkan` feature.
- `dx12` feature: Direct3D 12 compute backend, exposed as `tpt_matrix::dx12`
  (Windows only).
- `metal` feature: Metal compute backend, exposed as `tpt_matrix::metal` (macOS only).
- `backend::Backend` trait and `backend::Selected`, which names the backend chosen by
  the feature set.
- Runnable examples: `add_arrays`, `scale_uniform`, `image_convolution`, `particle_step`.
- Compile-time check that the selected backend satisfies the `Backend` contract.
- `raw` module for the generated Vulkan FFI and the Vulkan context.

### Changed

- `vulkan` is always required. The top-level names are Vulkan types, so `dx12` and
  `metal` are additions on top of it. The `compile_error!` and the feature comment say so.
- Public enums the caller matches on are `#[non_exhaustive]`: `ImageFormat`,
  `ImageLayout`, `Filter`, `AddressMode`, `AdapterKind`, `Barrier`, `Resource`,
  `BindingKind`, and the `Binding` of the Metal backend. Matches need a wildcard arm.

### Not yet

- Metal: the offline `.metallib` build, and device-loss mapping from command buffer errors.
- DX12: an explicit fence reset call. Fences are reusable without one.
- Sampled images, render pipelines, and asynchronous compute queues.
