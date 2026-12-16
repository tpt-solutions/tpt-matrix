# Changelog

All notable changes to `tpt-matrix-metal` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- Metal compute backend (macOS only), exposed as `tpt_matrix::metal` by the `metal`
  feature.
- System default device, with its name and a default command queue.
- Shared-storage buffers (`StorageBuffer`) and uniform buffers (`UniformBuffer`), with
  bounds-checked host reads and writes.
- Storage images (`StorageImage`) in `R32Float`, `Rgba32Float` and `Rgba8Unorm`, with
  managed storage and CPU readback through a synchronize step.
- Samplers (`Sampler`) built from `SamplerDesc`.
- MSL source compiled at run time into a library, function and compute pipeline. Shipped
  kernels: `ADD_ARRAYS_MSL`, `FILL_IMAGE_MSL` and `SCALE_UNIFORM_MSL`.
- `ComputePipeline` with declared binding kinds, and `DescriptorSet` validated against them.
- `CommandPool`, `CommandBuffer` and `Recorder`, with `bind_pipeline`,
  `bind_descriptor_set`, `dispatch` and `copy_buffer`.
- `submit` and `submit_with`, `Fence` with `wait`, and `Semaphore` backed by a shared event.
- `Metal` type implementing the shared `Backend` contract, and a conformance test.
- Generated FFI: `src/ffi.rs` is produced by `tools/ffi-gen/gen_metal.py` from a method table,
  and CI checks that it is current. The Objective-C runtime helpers (`objc_msgSend` casts,
  selectors, retain and release) are in `src/objc.rs`.
- Tests for buffer lifetime and allocation failure, images, samplers, command recording,
  semaphores, and the shared conformance suite. They run in the `test-metal-macos` CI job.

### Changed

- Public enums the caller matches on are `#[non_exhaustive]`: `BindingKind`, `Resource`,
  and `Binding`. Matches need a wildcard arm.
- Call sites use the generated wrappers instead of hand-written selector calls. The
  selectors and signatures are the same. Not yet re-run on macOS.

### Not yet

- The offline `.metallib` build is not planned. The MSL is compiled at run time (see
  `docs/decisions.md`).
- Device-loss and out-of-memory mapping. Failed command buffers return `Error::Backend`.
- Explicit barriers and image copies in the recorder. Metal tracks hazards between encoders.
- Not yet run on Mac hardware since the latest changes. The `test-metal-macos` CI job is
  the check.
