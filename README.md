# tpt-matrix

A compute-first GPU substrate for the TPT ecosystem. It moves raw arrays into
GPU memory, dispatches compute shaders, and reads results back. It does not
draw triangles, open windows, or present frames.

- **Pure MIT OR Apache-2.0 chain.** Dependency policy is enforced by `cargo deny`.
- **Zero build scripts.** No `build.rs` anywhere. FFI bindings are generated
  offline and committed as plain Rust.
- **No runtime shader compiler.** Shaders are compiled offline and embedded
  with `include_bytes!`.

## Status

Pre-1.0 (`0.x`). Versioning moves to 1.0 only after the Phase 4 benchmarks
pass. See [todo.md](todo.md) for the phased plan and [spec.txt](spec.txt) for
the design.

## Platform matrix (v1.0 target)

| Platform | Backend | Status |
|----------|---------|--------|
| Windows  | Vulkan  | Implemented, tested on NVIDIA hardware |
| Windows  | DX12    | Compute subset implemented (buffers, DXIL pipelines, fences); tested on NVIDIA hardware. Images and samplers not yet |
| Linux    | Vulkan  | Implemented; runs on a real GPU (tested locally on NVIDIA). Lavapipe CI job configured, not yet run |
| macOS    | Metal   | Planned (Phase 4) |

iOS and Android are post-1.0.

## Non-goals

- Rasterization, render passes, depth or blend state, multisampling.
- Windowing, surfaces, swapchains. Use `tpt-window` or an OS crate.
- WGSL or any runtime shader compilation. Use offline GLSL, MSL or HLSL.
- Validation layers. Use the native driver's debugging tools during development.

## Crates

| Crate | Role |
|-------|------|
| `tpt-matrix-core` | Error type, runtime library loading, generated Vulkan FFI |
| `tpt-matrix-device` | Device, queues, VRAM sub-allocator, buffers, images, samplers |
| `tpt-matrix-compute` | Pipelines, descriptor sets, command recording, fences, semaphores |
| `tpt-matrix` | Facade that re-exports the selected backend |

## Building

```sh
cargo build --workspace
cargo test --workspace
```

Running the GPU tests needs a Vulkan 1.2 driver. On Linux without a GPU, install
Lavapipe (`mesa-vulkan-drivers`) and set `VK_ICD_FILENAMES` to its ICD file.

## Regenerating the Vulkan bindings

```sh
python tools/ffi-gen/gen_vulkan.py <path/to/vk.xml> crates/tpt-matrix-core/src/vulkan/sys.rs
```

The output is deterministic. CI regenerates it from the upstream registry and
fails on any diff.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your
option. Copyright (c) 2026 TPT Solutions.
