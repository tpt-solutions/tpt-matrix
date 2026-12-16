# API stability

Written for: maintainers and downstream crates that depend on tpt-matrix.

## Status

Pre-1.0. No SemVer promise yet. Freezing the public API is a Phase 8 decision
that is still open (`todo.md`, "Final API review before freeze").

## Public surface

These are covered by SemVer once frozen:

- `tpt_matrix::{Instance, Adapter, AdapterKind, Device}`
- `tpt_matrix::{StorageBuffer, UniformBuffer, StorageImage, Sampler, SamplerDesc}`
- `tpt_matrix::{ImageFormat, ImageLayout, Filter, AddressMode, GpuUse}`
- `tpt_matrix::{ShaderModule, ComputePipeline, BindingKind, DescriptorSet, Resource}`
- `tpt_matrix::{CommandPool, CommandBuffer, Recorder, Barrier}`
- `tpt_matrix::{Fence, Semaphore, submit, submit_with}`
- `tpt_matrix::{Error, Result}`
- `tpt_matrix::shaders` (the embedded blob constants)
- `tpt_matrix::backend::Backend` (the trait; see below)

Direct3D 12 (Windows, `dx12` feature): `tpt_matrix::dx12`. It is not yet part of the
frozen surface. Its `Fence` has no explicit `reset` call (fences are reusable without one).
That gap is accepted by decision (`docs/decisions.md`), so it does not block the Direct3D 12
types from joining the covered surface.

Not covered:

- `tpt_matrix::raw` (Vulkan handles and generated FFI). Versions may change with
  the Vulkan header.
- Anything in `tpt-matrix-core`, `tpt-matrix-device`, or `tpt-matrix-compute`
  that the facade does not re-export. Those crates are implementation detail.
- Generated FFI in `tpt_matrix_core::vulkan::sys`.

## Error type

`Error` is `#[non_exhaustive]`. New variants may be added in a minor release, so
callers must keep a wildcard arm. This is deliberate and is the reason `match`
on `Error` needs a `_` arm.

## Backends

Each backend supplies the types listed in `Backend`. The facade re-exports the
types of the selected backend, and a compile-time check in
`crates/tpt-matrix/src/lib.rs` fails the build if the selected backend does not
supply them. The `Backend` check covers types only, so each backend's `Fence` also
carries a compile-time check of its method signatures (`_FENCE_SURFACE`). It covers
`wait` and `is_signaled`, which all three backends provide. `reset` exists only on
Vulkan, as recorded in `docs/decisions.md`.

Backend features are additive: enabling `metal` or `dx12` must not remove anything from
`vulkan`. `vulkan` is always required, because the top-level names are Vulkan. The
`compile_error!` in the facade enforces this, so `--no-default-features` alone fails.

## Known open items before a freeze

- Whether `Recorder` should expose `bind_buffer` directly. Buffers are currently
  bound only through descriptor sets, because Vulkan 1.2 push descriptors are
  not used.
- Sampled images. Only storage images and samplers are bound today.
- Done: the public enums that callers match on are `#[non_exhaustive]`:
  `Resource`, `BindingKind`, `Barrier`, `Binding`, `ImageFormat`, `ImageLayout`,
  `Filter`, `AddressMode` and `AdapterKind`. Adding a variant is therefore not a
  breaking change. Inside the workspace, the backends match these enums with an
  `unreachable!` arm, so a variant added to `tpt-matrix-device` without a backend
  update fails at its first use, not at compile time.
