# tpt-matrix TODO

Source of truth: `spec.txt`. Where this file differs from the spec, this file wins (see Decisions).

## Decisions (override spec.txt)

- [x] License: dual **MIT OR Apache-2.0** (spec's MIT-only rule and Apache ban superseded)
- [x] Copyright holder: **TPT Solutions**
- [x] Dependency policy: permissive allowlist (MIT; Apache-2.0 only when dual-licensed with MIT; BSD-2/3, ISC, Zlib, Unicode-3.0). Reject Apache-only, GPL/AGPL/LGPL, and any crate needing a C compiler via `build.rs`
- [x] Backends for v1.0: **Vulkan, Metal, DX12**
- [x] Platforms for v1.0: Windows (Vulkan + DX12), Linux (Vulkan), macOS (Metal). iOS and Android are post-1.0
- [x] FFI: generated locally by an in-repo generator (not published), committed as pure `.rs`, libraries loaded at runtime (dlopen / LoadLibrary / Objective-C runtime). No `build.rs` anywhere
- [x] Shaders: GLSL to SPIR-V, MSL to metallib, HLSL to DXIL (dxc), all offline. Sources and compiled blobs both committed. Embedded via `include_bytes!`
- [x] API: compile-time backend selection (cargo features) behind a `Backend` trait; concrete Device / Buffer / Pipeline types
- [x] Resources in v1.0: StorageBuffer, UniformBuffer, storage images, samplers (compute use only)
- [x] Release: GitHub only (TPT Solutions), git dependencies. No crates.io until after 1.0
- [x] Versioning: 0.x until Phase 4 benchmarks pass, then 1.0
- [x] Workspace crates: `tpt-matrix-core`, `tpt-matrix-device`, `tpt-matrix-compute`, plus facade `tpt-matrix`
- [x] CI: build, clippy, fmt, cargo-deny on all OSes; Vulkan tests on Lavapipe; Metal tests on macOS runner; DX12 tests on Windows runner; GPU benchmarks run locally

---

## Phase 0: Project setup and governance

- [ ] Create GitHub repo under TPT Solutions
- [ ] Set up Cargo workspace with the crates listed above
- [ ] Add `LICENSE-MIT` and `LICENSE-APACHE` with TPT Solutions copyright
- [ ] Add license headers and SPDX identifiers to source files
- [ ] Write `deny.toml` with the permissive allowlist and explicit bans (Apache-only, GPL, AGPL, LGPL)
- [ ] Add CI job: `cargo deny check`
- [ ] Add CI guard that fails if any `build.rs` or `bindgen` appears in the tree
- [ ] Add CI jobs: `cargo build`, `cargo clippy -D warnings`, `cargo fmt --check` on Windows, Linux, macOS
- [ ] Set MSRV and enforce it in CI
- [ ] Write README (purpose, non-goals, platform matrix)
- [ ] Write CONTRIBUTING (license terms for contributions, dual-license grant)
- [ ] Write SECURITY policy
- [ ] Set up Lavapipe (software Vulkan) in CI
- [ ] Decide on error type and logging approach

**Phase exit:** empty workspace builds and passes all CI checks on three OSes; license and dependency gates are enforced.

---

## Phase 1: Vulkan compute proof of concept

- [ ] Build the local FFI generator (in `tools/`, excluded from published crates) that reads the Vulkan XML registry
- [ ] Generate Vulkan 1.2 compute-only FFI bindings and commit them as `.rs`
- [ ] Write runtime loader: dlopen (Linux), LoadLibrary (Windows), `vkGetInstanceProcAddr` bootstrap
- [ ] Implement Instance creation and teardown
- [ ] Implement physical device selection (compute queue family)
- [ ] Implement logical Device and compute Queue creation
- [ ] Implement a basic StorageBuffer (host-visible, device-local)
- [ ] Write a hardcoded GLSL compute shader that adds two arrays; compile to SPIR-V offline; commit source and `.spv`
- [ ] Embed the SPIR-V with `include_bytes!`
- [ ] Create a ComputePipeline and pipeline layout
- [ ] Record and submit one dispatch; read results back
- [ ] Add integration test that runs on Lavapipe in CI

**Phase exit:** the add-arrays shader runs end to end on Vulkan and the result is verified in CI. Zero build scripts confirmed.

---

## Phase 2: Memory and command abstraction

- [ ] Write pure-Rust VRAM sub-allocator (no `gpu-allocator`)
- [ ] Support zero-copy host mapping where the OS and driver allow it
- [ ] Implement UniformBuffer
- [ ] Implement storage images (compute read/write, no render targets)
- [ ] Implement samplers
- [ ] Implement descriptor sets / bindings for buffers, images, and samplers
- [ ] Implement safe command buffer API: `bind_pipeline`, `bind_buffer`, `dispatch(x, y, z)`, `copy_buffer`
- [ ] Add image-aware barriers needed by the command API (only what compute requires)
- [ ] Implement Fences for CPU/GPU sync
- [ ] Implement Semaphores for queue sync
- [ ] Define error handling for allocation, device lost, and out-of-memory
- [ ] Add tests for allocator fragmentation, buffer lifetime, and fence ordering

**Phase exit:** a safe Rust API can allocate, upload, dispatch, copy, and synchronize on Vulkan with tests passing on Lavapipe.

---

## Phase 3: Backend trait and API unification

- [ ] Design `Backend` trait covering device, buffer, image, sampler, pipeline, command, and sync types
- [ ] Put the Vulkan implementation behind the trait
- [ ] Add cargo features: `vulkan`, `metal`, `dx12`
- [ ] Define shader-blob loading convention (one blob per backend per shader)
- [ ] Build the facade crate `tpt-matrix` that re-exports the selected backend
- [ ] Verify the public API is identical across backends (compile-time check)
- [ ] Write API stability review and document the public surface

**Phase exit:** the facade compiles with each feature flag and exposes one consistent API.

---

## Phase 4: Metal backend (macOS)

- [ ] Generate Objective-C runtime FFI (`objc_msgSend` wrappers, class lookup) with no build step
- [ ] Generate Metal compute FFI: MTLDevice, MTLCommandQueue, MTLComputeCommandEncoder, MTLBuffer, MTLTexture, MTLSamplerState, MTLFence/MTLEvent
- [ ] Write MSL compute shaders for the add-arrays test; compile to `.metallib` offline; commit source and blob
- [ ] Port Phase 1 to Metal
- [ ] Port Phase 2 allocator and command logic to Metal
- [ ] Implement the Metal side of the `Backend` trait
- [ ] Add macOS CI runner with Metal tests
- [ ] Verify all Phase 2 tests pass on Metal

**Phase exit:** same test suite passes on Vulkan and Metal from one API.

---

## Phase 5: DX12 backend (Windows)

- [ ] Generate DX12 COM and FFI bindings (D3D12, DXGI, D3DCompiler-free path)
- [ ] Implement device, command queue, command allocator, and command list
- [ ] Implement root signature and descriptor heap layout for buffers, images, samplers
- [ ] Implement fences and resource barriers for compute
- [ ] Write HLSL compute shaders for the add-arrays test; compile to DXIL with dxc offline; commit source and blob
- [ ] Implement the DX12 side of the `Backend` trait
- [ ] Add Windows CI runner with DX12 tests (WARP or hardware)
- [ ] Verify all Phase 2 tests pass on DX12

**Phase exit:** same test suite passes on Vulkan, Metal, and DX12.

---

## Phase 6: Shader toolchain and conformance

- [ ] Write offline shader build script under `tools/` (not `build.rs`) that regenerates blobs from sources
- [ ] Add CI check that committed blobs match a fresh rebuild from sources
- [ ] Build a shared conformance test suite that runs on every backend
- [ ] Add golden-output tests for numeric results (float tolerance rules defined)
- [ ] Document the shader authoring rules (GLSL, MSL, HLSL bindings and layout)

**Phase exit:** shaders are reproducible, and the conformance suite passes on all three backends in CI.

---

## Phase 7: Ecosystem integration and benchmarks

- [ ] Create test branch of `tpt-cv` that replaces wgpu with tpt-matrix
- [ ] Verify zero-copy path from `tpt-math` image tensors into StorageBuffers
- [ ] Run convolution and edge-detection shaders in `tpt-cv` through tpt-matrix
- [ ] Integrate with `tpt-physics` for particle or rigid-body dispatch and CPU-side readback
- [ ] Benchmark startup time against wgpu
- [ ] Benchmark release binary size against wgpu
- [ ] Audit dependency count and licenses against wgpu (`cargo tree`, `cargo deny`)
- [ ] Publish benchmark results in the repo
- [ ] Confirm Phase 4 success criteria from the spec; record outcome

**Phase exit:** benchmarks confirm the supply-chain and performance wins claimed in the spec. Versioning moves past 0.x only when this passes.

---

## Phase 8: Hardening and documentation

- [ ] Audit all `unsafe` blocks; document safety invariants at each site
- [ ] Run Miri on the pure-Rust parts where possible
- [ ] Add fuzzing for parsers and loaders (blob loading, config)
- [ ] Test device-lost and out-of-memory paths on each backend
- [ ] Write rustdoc for every public item
- [ ] Write examples: add-arrays, image convolution, particle step
- [ ] Write migration guide from wgpu compute
- [ ] Final API review before freeze

**Phase exit:** no undocumented `unsafe`, public API documented, examples build and run in CI.

---

## Phase 9: 1.0 release

- [ ] Freeze SemVer public API
- [ ] Write CHANGELOG
- [ ] Verify license files and deny.toml in the release tag
- [ ] Tag v1.0.0 on GitHub
- [ ] Announce to TPT ecosystem projects

**Phase exit:** v1.0.0 tagged, all phases above complete.

---

## Post-1.0 backlog

- [ ] Decide on crates.io publishing
- [ ] iOS (Metal)
- [ ] Android (Vulkan)
- [ ] Integrate with `tpt-nova-render` (replace wgpu compute path)
- [ ] Gaussian splat kernels
- [ ] Neural material kernels
- [ ] Subgroup operations
- [ ] Async compute queues
