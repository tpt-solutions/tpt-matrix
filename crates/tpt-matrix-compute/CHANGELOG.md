# Changelog

All notable changes to `tpt-matrix-compute` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- `ShaderModule::from_spirv` with header validation before the driver call.
- `ComputePipeline` with declared `BindingKind`s, and `DescriptorSet` validated against
  them.
- `CommandPool`, `CommandBuffer`, and `Recorder`: `bind_pipeline`, `bind_descriptor_set`,
  `dispatch`, `copy_buffer`, `copy_buffer_to_image`, `copy_image_to_buffer`,
  `transition_image`, `barrier`.
- `Fence`, `Semaphore`, `submit`, and `submit_with`.
- Precompiled SPIR-V in `shaders`: `ADD_ARRAYS_SPIRV`, `SCALE_UNIFORM_SPIRV`,
  `FILL_IMAGE_SPIRV`, `BOX_BLUR_SPIRV`, `PARTICLE_STEP_SPIRV`.
- Tests: end-to-end Vulkan tests and the shared conformance suite.
- Fuzz entry point `fuzz_validate_spirv`, built only under `cargo fuzz` (`--cfg fuzzing`).
  It is `#[doc(hidden)]` and not part of the public API.

### Changed

- `Barrier`, `BindingKind` and `Resource` are `#[non_exhaustive]`. Matches need a wildcard arm.
