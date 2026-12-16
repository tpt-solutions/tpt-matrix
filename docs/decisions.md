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

## DX12 fence reset (accepted)

DX12 fences are timelines that count up with each submission, so reuse needs no reset call,
and `Fence` has no `reset`. This is accepted, and it does not block the API freeze. Vulkan
keeps `Fence::reset`, because `vkResetFences` is required there.
