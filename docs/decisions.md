# Engineering decisions

Decisions that are not already fixed by `todo.md` (which overrides `spec.txt`).

## Errors and logging (Phase 0)

- One error type, `tpt_matrix_core::Error`, returned as `Result<T, Error>`.
  It is `#[non_exhaustive]` so new variants are not breaking.
- Crates never log. There is no `log` or `tracing` dependency. Callers decide
  how to report errors. This keeps the dependency tree at zero for the core.
- Driver result codes map to typed variants where callers can act on them
  (`OutOfDeviceMemory`, `DeviceLost`, `Timeout`). Everything else becomes
  `Backend { api, code }`, so the raw code is never lost.

## FFI generation (Phase 1)

- Vulkan bindings come from `vk.xml` through `tools/ffi-gen/gen_vulkan.py`.
  The generator is Python standard library only and emits only the closure of
  the commands the compute path uses.
- Output is committed and formatted with rustfmt. CI regenerates it and fails on diff.
- Metal bindings come from the `METHODS` table in `tools/ffi-gen/gen_metal.py`. There is no registry file, because the Metal headers ship only with the macOS SDK. The output is `crates/tpt-matrix-metal/src/ffi.rs`, and CI runs `--check`.
- Libraries are opened at runtime: `LoadLibraryA` on Windows, `dlopen` elsewhere.

## Dependency policy

See `deny.toml` and `CONTRIBUTING.md`. Summary: MIT, or dual-licensed with MIT,
plus BSD-2/3, ISC, Zlib and Unicode-3.0. Apache-only, copyleft, and build-script
crates are rejected.

## Minimum supported Rust version

`rust-version = "1.75"` in the workspace manifest. CI builds with 1.75.0.

## Shaders

Shaders are compiled offline (GLSL to SPIR-V with `glslc`; HLSL to DXIL with
`dxc`). Both sources and blobs are committed and embedded with `include_bytes!`. See
`docs/shader-authoring.md`.

**Metal is the exception (amended).** The Metal backend compiles its MSL kernels at run time
with `newLibraryWithSource`. The offline `xcrun metal` build to `.metallib` is not planned,
which amends the MSL rule in `todo.md`'s Decisions. Reasons: an offline build needs the macOS
toolchain, so this repo could not check its output on Windows or Linux; and the run-time path
is the one CI tests on macOS. The trade-off: MSL errors surface when a pipeline is created,
not at build time.

## Buffer hazards on Vulkan (review finding)

The Vulkan recorder tracks buffers within one recording. A shader that reads a buffer a copy
wrote needs a `TransferToCompute` barrier first. A copy that touches a buffer a shader wrote
needs `ComputeToTransfer` first. Otherwise `record` fails with `InvalidArgument`. The barrier
kinds clear only the hazards they order.

The DX12 recorder applies the same rules, with buffers identified by their shared state.

Not covered on either backend: images, copy-to-copy ordering (no barrier kind expresses it), and
dispatch-to-dispatch ordering (a dispatch cannot return an error). Metal needs no checker here:
its runtime tracks hazards between encoders on tracked resources, as the Metal README says.

## Fences that were never submitted (review finding)

`Fence::wait` on a fence that was never submitted fails with `InvalidArgument` on all three
backends. Before, it returned `Ok` at once, which hid a missing submit. `is_signaled` on such a
fence still returns true, as on Vulkan.

## DX12 fence reset (accepted)

DX12 fences are timelines that count up with each submission, so reuse needs no reset call,
and `Fence` has no `reset`. This is accepted, and it does not block the API freeze. Vulkan
keeps `Fence::reset`, because `vkResetFences` is required there.
