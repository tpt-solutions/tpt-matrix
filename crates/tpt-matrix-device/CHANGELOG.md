# Changelog

All notable changes to `tpt-matrix-device` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- `Instance` and `Adapter`: adapter enumeration, `select_adapter`, `AdapterKind`.
- `Device` with a compute queue and `wait_idle`.
- `StorageBuffer` and `UniformBuffer`, with typed `f32` and raw byte host transfers.
  Host access is refused with `Error::InUse` while GPU work uses the buffer.
- `StorageImage` and `ImageFormat` (`R32Float`, `Rgba32Float`, `Rgba8Unorm`), with
  `ImageLayout`.
- `Sampler`, `SamplerDesc`, `Filter`, `AddressMode`.
- Best-fit sub-allocator with coalescing, backed by 64 MiB device blocks. Its random
  workload test also runs under Miri.
- `backend::Backend` trait, implemented by `Vulkan`, with `Selected` for the feature set.
- Feature `vulkan` (default). Without it, only the backend-neutral `backend` module is
  built.

### Changed

- `AdapterKind`, `ImageFormat`, `ImageLayout`, `Filter` and `AddressMode` are
  `#[non_exhaustive]`. Matches need a wildcard arm.
