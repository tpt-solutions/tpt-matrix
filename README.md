# tpt-matrix

A compute-first GPU substrate for the TPT ecosystem. It moves raw arrays into
GPU memory, dispatches compute shaders, and reads results back. It does not
draw triangles, open windows, or present frames.

- **Pure MIT OR Apache-2.0 chain.** Dependency policy is enforced by `cargo deny`.
- **Zero build scripts.** No `build.rs` anywhere. FFI bindings are generated
  offline and committed as plain Rust.
- **No runtime shader compiler.** Shaders are compiled offline and embedded
  with `include_bytes!`. (Exception: the Metal backend compiles its MSL kernels
  at run time, by decision; see `docs/decisions.md`.)

## Quick start

Check what the machine can run, then run the first GPU program:

```sh
cargo run -p tpt-matrix --example doctor        # platform, adapters, shader compilers
cargo run -p tpt-matrix --example add_arrays    # a compute kernel, checked on the CPU
```

The same program on the other backends:

```sh
cargo run -p tpt-matrix --features dx12 --example dx12_add_arrays    # Windows
cargo run -p tpt-matrix --features metal --example metal_add_arrays  # macOS
```

To start a project of your own, copy [templates/compute-starter](templates/compute-starter/):
one kernel, its committed SPIR-V, a library function, a test, and a binary.

The examples are in [crates/tpt-matrix/examples](crates/tpt-matrix/examples/).

## Status

Pre-1.0 (`0.x`). Versioning moves to 1.0 only after the Phase 4 benchmarks
pass, and the benchmark results so far are in [docs/benchmarks.md](docs/benchmarks.md).
See [todo.md](todo.md) for the phased plan and [spec.txt](spec.txt) for
the design.

## Platform matrix (v1.0 target)

| Platform | Backend | Status |
|----------|---------|--------|
| Windows  | Vulkan  | Implemented, tested on NVIDIA hardware |
| Windows  | DX12    | Compute implemented: buffers, images, samplers, DXIL pipelines, fences, semaphores. Fences are reusable timelines, with no explicit reset call. Tested on NVIDIA and Intel hardware |
| Linux    | Vulkan  | Implemented; runs on a real GPU (tested locally on NVIDIA). Lavapipe CI job configured, not yet run |
| macOS    | Metal   | Implemented: buffers, images, samplers, pipelines, command recording, fences, semaphores. Tests run in the `test-metal-macos` CI job; no Mac has been used for this work yet |

iOS and Android are post-1.0.

## Non-goals

- Rasterization, render passes, depth or blend state, multisampling.
- Windowing, surfaces, swapchains. Use `tpt-window` or an OS crate.
- WGSL or any runtime shader compilation. Use offline GLSL or HLSL. Metal's MSL is the
  exception (see `docs/decisions.md`).
- Validation layers. Use the native driver's debugging tools during development.

## Crates

| Crate | Role |
|-------|------|
| `tpt-matrix-core` | Error type, runtime library loading, generated Vulkan FFI |
| `tpt-matrix-device` | Device, queues, VRAM sub-allocator, buffers, images, samplers |
| `tpt-matrix-compute` | Vulkan pipelines, descriptor sets, command recording, fences, semaphores |
| `tpt-matrix-dx12` | Direct3D 12 compute backend (Windows) |
| `tpt-matrix-metal` | Metal compute backend (macOS) |
| `tpt-matrix-conformance` | Shared conformance suite that every backend runs (test support) |
| `tpt-matrix` | Facade that re-exports the selected backend |

## Building

```sh
cargo build --workspace
cargo test --workspace
cargo xtask check    # the full local gate: format, clippy, tests, feature builds, guards, deny
```

`cargo xtask` is an alias for the developer commands in [xtask/](xtask/). Run
`cargo xtask examples` to run every example that works on this machine.

Running the GPU tests needs a Vulkan 1.2 driver. On Linux without a GPU, install
Lavapipe (`mesa-vulkan-drivers`) and set `VK_ICD_FILENAMES` to its ICD file.
The DX12 tests need Windows; the Metal tests need macOS. Each skips with a message
when no device is found, unless `TPT_MATRIX_REQUIRE_GPU` is set.

## Regenerating the bindings

```sh
python tools/ffi-gen/gen_vulkan.py <path/to/vk.xml> crates/tpt-matrix-core/src/vulkan/sys.rs
python tools/ffi-gen/gen_metal.py          # writes crates/tpt-matrix-metal/src/ffi.rs
```

The Vulkan output is deterministic and CI regenerates it from the upstream registry.
The Metal bindings come from the method table in `tools/ffi-gen/gen_metal.py`, because
the Metal headers ship only with the macOS SDK. CI checks both outputs for drift.

## Testing and checks

- Fuzzing: the SPIR-V and DXIL loaders have libFuzzer targets in `fuzz/`. See
  [docs/fuzzing.md](docs/fuzzing.md) for how to run them, which needs Linux.
- Benchmarks against wgpu (startup time, binary size, dependency audit): see
  [docs/benchmarks.md](docs/benchmarks.md).

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your
option. Copyright (c) 2026 TPT Solutions.
