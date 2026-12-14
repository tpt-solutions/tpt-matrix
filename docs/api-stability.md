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
frozen surface. Its `Fence` has no `reset`, it has no semaphores, and it cannot create
storage images or samplers. Those gaps must close before the Direct3D 12 types join
the covered surface.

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
supply them. With only the Vulkan backend, that check guards against drift. When
Metal and DX12 are added, the same check must pass for each one.

Backend features are additive: enabling `metal` must not remove anything from
`vulkan`. The one exception is the `compile_error!` that requires at least one
backend.

## Known open items before a freeze

- Whether `Recorder` should expose `bind_buffer` directly. Buffers are currently
  bound only through descriptor sets, because Vulkan 1.2 push descriptors are
  not used.
- Sampled images. Only storage images and samplers are bound today.
- The `Resource` and `BindingKind` enums may need a non-exhaustive marker before
  a freeze, so that new binding kinds do not break callers.
- `ImageFormat` lists three formats. Adding formats is a minor change only if
  the enum is non-exhaustive.
