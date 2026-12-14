# Changelog

All notable changes to `tpt-matrix-core` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- `Error` and `Result`, shared by every tpt-matrix crate. Variants: `LibraryUnavailable`,
  `MissingFunction`, `NoSuitableDevice`, `InvalidArgument`, `DeviceLost`,
  `OutOfHostMemory`, `OutOfDeviceMemory`, `AllocationFailed`, `Timeout`, `InUse`,
  `Backend`, `Unsupported`.
- `library::SharedLibrary`: opens the first available library from a list of names and
  looks up symbols. No link-time dependency.
- Vulkan 1.2 FFI generated from `vk.xml` by `tools/ffi-gen/gen_vulkan.py`, with
  `vulkan::API_VERSION_1_2`. The output is deterministic and checked in CI.
- Vulkan loader names: `vulkan-1.dll` (Windows), `libvulkan.so.1` (Linux),
  `libvulkan.1.dylib` or MoltenVK (macOS).
