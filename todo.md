# tpt-matrix TODO

Source of truth: `spec.txt`. Where this file differs from the spec, this file wins (see Decisions).

## Decisions (override spec.txt)

- [x] License: dual **MIT OR Apache-2.0** (spec's MIT-only rule and Apache ban superseded)
- [x] Copyright holder: **TPT Solutions**
- [x] Dependency policy: permissive allowlist (MIT; Apache-2.0 only when dual-licensed with MIT; BSD-2/3, ISC, Zlib, Unicode-3.0). Reject Apache-only, GPL/AGPL/LGPL, and any crate needing a C compiler via `build.rs`
- [x] Backends for v1.0: **Vulkan, Metal, DX12**
- [x] Platforms for v1.0: Windows (Vulkan + DX12), Linux (Vulkan), macOS (Metal). iOS and Android are post-1.0
- [x] FFI: generated locally by an in-repo generator (not published), committed as pure `.rs`, libraries loaded at runtime (dlopen / LoadLibrary / Objective-C runtime). No `build.rs` anywhere
- [x] Shaders: GLSL to SPIR-V and HLSL to DXIL (dxc), all offline. Sources and compiled blobs both committed. Embedded via `include_bytes!`
  - **Amended:** MSL is compiled at run time (`newLibraryWithSource`), and the offline `.metallib` build is not planned. See `docs/decisions.md`.
- [x] API: compile-time backend selection (cargo features) behind a `Backend` trait; concrete Device / Buffer / Pipeline types
- [x] Resources in v1.0: StorageBuffer, UniformBuffer, storage images, samplers (compute use only)
- [x] Release: GitHub only (TPT Solutions), git dependencies. No crates.io until after 1.0
- [x] Versioning: 0.x until Phase 4 benchmarks pass, then 1.0
- [x] Workspace crates: `tpt-matrix-core`, `tpt-matrix-device`, `tpt-matrix-compute`, plus facade `tpt-matrix`
- [x] CI: build, clippy, fmt, cargo-deny on all OSes; Vulkan tests on Lavapipe; Metal tests on macOS runner; DX12 tests on Windows runner; GPU benchmarks run locally

---

## Phase 0: Project setup and governance

- [x] Create GitHub repo under TPT Solutions (exists at `tpt-solutions/tpt-matrix`; checked 2026-12-17 with a public API request)
- [x] Set up Cargo workspace with the crates listed above
- [x] Add `LICENSE-MIT` and `LICENSE-APACHE` with TPT Solutions copyright
- [x] Add license headers and SPDX identifiers to source files
- [x] Write `deny.toml` with the permissive allowlist and explicit bans (Apache-only, GPL, AGPL, LGPL)
- [x] Add CI job: `cargo deny check`
- [x] Add CI guard that fails if any `build.rs` or `bindgen` appears in the tree
- [x] Add CI jobs: `cargo build`, `cargo clippy -D warnings`, `cargo fmt --check` on Windows, Linux, macOS
- [x] Set MSRV and enforce it in CI
- [x] Write README (purpose, non-goals, platform matrix)
- [x] Write CONTRIBUTING (license terms for contributions, dual-license grant)
- [x] Write SECURITY policy
- [x] Set up Lavapipe (software Vulkan) in CI
- [x] Decide on error type and logging approach

**Phase exit:** empty workspace builds and passes all CI checks on three OSes; license and dependency gates are enforced.

---

## Phase 1: Vulkan compute proof of concept

- [x] Build the local FFI generator (in `tools/`, excluded from published crates) that reads the Vulkan XML registry
- [x] Generate Vulkan 1.2 compute-only FFI bindings and commit them as `.rs`
- [x] Write runtime loader: dlopen (Linux), LoadLibrary (Windows), `vkGetInstanceProcAddr` bootstrap
- [x] Implement Instance creation and teardown
- [x] Implement physical device selection (compute queue family)
- [x] Implement logical Device and compute Queue creation
- [x] Implement a basic StorageBuffer (host-visible, device-local)
- [x] Write a hardcoded GLSL compute shader that adds two arrays; compile to SPIR-V offline; commit source and `.spv`
- [x] Embed the SPIR-V with `include_bytes!`
- [x] Create a ComputePipeline and pipeline layout
- [x] Record and submit one dispatch; read results back
- [ ] Add integration test that runs on Lavapipe in CI (the job now runs it with `TPT_MATRIX_REQUIRE_GPU`; not yet run on GitHub)

**Phase exit:** the add-arrays shader runs end to end on Vulkan and the result is verified in CI. Zero build scripts confirmed.

---

## Phase 2: Memory and command abstraction

- [x] Write pure-Rust VRAM sub-allocator (no `gpu-allocator`)
- [x] Support zero-copy host mapping where the OS and driver allow it (Vulkan done; DX12 UMA path verified on a UMA adapter, Intel UHD 770, see `docs/zero-copy.md`)
- [x] Implement UniformBuffer
- [x] Implement storage images (compute read/write, no render targets)
- [x] Implement samplers
- [x] Implement descriptor sets / bindings for buffers, images, and samplers
- [x] Implement safe command buffer API: `bind_pipeline`, `bind_buffer`, `dispatch(x, y, z)`, `copy_buffer`
- [x] Add image-aware barriers needed by the command API (only what compute requires)
- [x] Implement Fences for CPU/GPU sync
- [x] Implement Semaphores for queue sync
- [x] Define error handling for allocation, device lost, and out-of-memory
- [x] Add tests for allocator fragmentation, buffer lifetime, and fence ordering

**Phase exit:** a safe Rust API can allocate, upload, dispatch, copy, and synchronize on Vulkan with tests passing on Lavapipe.

---

## Phase 3: Backend trait and API unification

- [x] Design `Backend` trait covering device, buffer, image, sampler, pipeline, command, and sync types
- [x] Put the Vulkan implementation behind the trait
- [x] Add cargo features: `vulkan`, `metal`, `dx12`
- [x] Define shader-blob loading convention (one blob per backend per shader)
- [x] Build the facade crate `tpt-matrix` that re-exports the selected backend
- [x] Verify the public API is identical across backends (compile-time check). The types and the fence `wait`/`is_signaled` signatures are checked. The `reset` gap is accepted in `docs/decisions.md`
- [x] Write API stability review and document the public surface

**Phase exit:** the facade compiles with `vulkan` alone and with each optional feature (`dx12`, `metal`) added to it, and exposes one consistent API. `vulkan` is always required (see `docs/api-stability.md`).

---

## Phase 4: Metal backend (macOS)

- [x] Generate Objective-C runtime FFI (`objc_msgSend` wrappers, class lookup) with no build step
- [x] Generate Metal compute FFI: MTLDevice, MTLCommandQueue, MTLComputeCommandEncoder, MTLBuffer, MTLTexture, MTLSamplerState, MTLFence/MTLEvent
- [x] Write MSL compute shaders for the add-arrays test. Revised: committed as source and compiled at run time, not as an offline `.metallib` (see Decisions)
- [x] Port Phase 1 to Metal (`add_arrays_matches_the_host` in `crates/tpt-matrix-metal/tests/metal_compute.rs`; runs in the macOS CI job)
- [ ] Port Phase 2 allocator and command logic to Metal (command logic is ported. Metal has no sub-allocator, the same as DX12, so the allocator is not ported)
- [x] Implement the Metal side of the `Backend` trait (the contract is type-checked for macOS; not run on a Mac)
- [x] Add macOS CI runner with Metal tests (`test-metal-macos`, run 49363601787 passed)
- [ ] Verify all Phase 2 tests pass on Metal

**Phase exit:** same test suite passes on Vulkan and Metal from one API.

---

## Phase 5: DX12 backend (Windows)

- [x] Generate DX12 COM and FFI bindings (D3D12, DXGI, D3DCompiler-free path)
- [x] Implement device, command queue, command allocator, and command list
- [x] Implement root signature and descriptor heap layout for buffers, images, samplers (buffers as root UAV/CBV, images and samplers as descriptor tables in shader-visible heaps)
- [x] Implement fences and resource barriers for compute
- [x] Write HLSL compute shaders for the add-arrays test; compile to DXIL with dxc offline; commit source and blob
- [x] Implement the DX12 side of the `Backend` trait (images, samplers, and semaphores included)
- [x] Add Windows CI runner with DX12 tests (WARP or hardware)
- [x] Verify all Phase 2 tests pass on DX12 (run on an NVIDIA GeForce RTX 3050) (buffer lifetime, oversized allocation, and access checks pass on hardware in `crates/tpt-matrix-dx12/tests/phase2_allocator.rs`; block reuse after fragmentation does not apply, because DX12 has no sub-allocator)

**Phase exit:** same test suite passes on Vulkan, Metal, and DX12.

---

## Phase 6: Shader toolchain and conformance

- [x] Write offline shader build script under `tools/` (not `build.rs`) that regenerates blobs from sources
- [x] Add CI check that committed blobs match a fresh rebuild from sources
- [x] Build a shared conformance test suite that runs on every backend
- [x] Add golden-output tests for numeric results (float tolerance rules defined)
- [x] Document the shader authoring rules (GLSL, MSL, HLSL bindings and layout)

**Phase exit:** shaders are reproducible, and the conformance suite passes on all three backends in CI.

---

## Phase 7: Ecosystem integration and benchmarks

- [ ] Create test branch of `tpt-cv` that replaces wgpu with tpt-matrix
- [ ] Verify zero-copy path from `tpt-math` image tensors into StorageBuffers
- [ ] Run convolution and edge-detection shaders in `tpt-cv` through tpt-matrix
- [ ] Integrate with `tpt-physics` for particle or rigid-body dispatch and CPU-side readback
- [x] Benchmark startup time against wgpu
- [x] Benchmark release binary size against wgpu
- [x] Audit dependency count and licenses against wgpu (`cargo tree`, `cargo deny`)
- [x] Publish benchmark results in the repo (`docs/benchmarks.md`)
- [ ] Confirm Phase 4 success criteria from the spec; record outcome (recorded in `docs/benchmarks.md`: benchmarks done, `tpt-cv` replacement not done)

**Phase exit:** benchmarks confirm the supply-chain and performance wins claimed in the spec. Versioning moves past 0.x only when this passes.

---

## Phase 8: Hardening and documentation

- [x] Audit all `unsafe` blocks; document safety invariants at each site
- [x] Run Miri on the pure-Rust parts where possible
- [ ] Add fuzzing for parsers and loaders (blob loading, config): blob loaders fuzzed in `fuzz/` (see `docs/fuzzing.md`); no config loader exists yet *Config loader part: not applicable, no config loader exists.*
- [ ] Test device-lost and out-of-memory paths on each backend (the 1 TiB allocation tests now assert the error variant on Vulkan, DX12 and Metal. Device loss cannot be triggered deterministically, and Metal does not yet map command buffer errors to `DeviceLost`)
- [x] Write rustdoc for every public item
- [x] Write examples: add-arrays, image convolution, particle step
- [x] Write migration guide from wgpu compute
- [x] Final API review before freeze (written in `docs/api-review.md`; the freeze waits for the checklist there)

**Phase exit:** no undocumented `unsafe`, public API documented, examples build and run in CI.

---

## Phase 9: 1.0 release

- [ ] Freeze SemVer public API *Held: see the checklist in `docs/api-review.md`.*
- [x] Write CHANGELOG
- [ ] Verify license files and deny.toml in the release tag *Held: see the checklist in `docs/api-review.md`.*
- [ ] Tag v1.0.0 on GitHub *Held: see the checklist in `docs/api-review.md`.*
- [ ] Announce to TPT ecosystem projects *Held: see the checklist in `docs/api-review.md`.*

**Phase exit:** v1.0.0 tagged, all phases above complete.

---

## Review findings (2026-12-16)

Status after the second pass. "Verified" means run on the local RTX 3050 (Vulkan and DX12), type-checked for macOS, or run under Miri. CI changes are not verified until GitHub runs them.

### Bugs and correctness

- [x] GPU tests honour `TPT_MATRIX_REQUIRE_GPU` on Vulkan and DX12, and CI sets it on the Lavapipe, DX12 and Metal jobs. Verified with the variable unset. The failing path (variable set, no device) is not exercised, because this machine has a GPU.
- [x] DX12 test helpers report instance and adapter errors instead of swallowing them with `.ok()?`.
- [x] `Recorder::copy_buffer` rejects `src == dst`. Two existing tests copied a buffer onto itself, so they were relying on undefined behaviour. They now use two buffers.
- [x] Vulkan and DX12 recorders check buffer hazards: a shader reading a buffer a copy wrote, or a copy touching a buffer a shader wrote, with no barrier between them, fails `record`. Covered by `tests/hazards.rs` and a DX12 test. Not covered: images, copy-to-copy ordering, dispatch-to-dispatch ordering.
- [x] `Fence::wait` on a never-submitted fence returns `InvalidArgument` on Vulkan, DX12 and Metal.

### Docs and checkboxes that contradicted the code

- [x] Phase 3 API check: each backend's `Fence` now has a compile-time check of its `wait` and `is_signaled` signatures. Metal gained `is_signaled`. The `reset` gap (DX12 and Metal) stays, as accepted in `docs/decisions.md`.
- [x] Facade `dx12` doc no longer says storage images and samplers are missing.
- [x] `docs/api-stability.md` describes what is checked.
- [ ] The Lavapipe job now runs the tests with `TPT_MATRIX_REQUIRE_GPU` and runs the examples, but it has not been run on GitHub. Phase 1 is unticked until it is green.
- [ ] Phase 8 "examples run in CI": the Lavapipe, DX12 and Metal jobs now run them. Unverified until GitHub runs them.

### CI gaps

- [x] Facade builds with `--features dx12` (Windows) and `--features metal` (macOS), with the examples.
- [x] Miri job on the allocator and the core crate. Verified locally. The shader tests are not in the job: their random-input loops are too slow under Miri.
- [x] Clippy `undocumented_unsafe_blocks` is enabled across the workspace. The generated Vulkan FFI module is exempt. The script stays in place.
- [ ] `cargo semver-checks` job. Deferred: the facade is `publish = false`, and there is no published baseline to compare against. Add it before the 1.0 freeze.

### Missing features

These need API decisions before the freeze, so none is started.

- [ ] Device-only memory with a staging upload helper. Deferred to post-1.0 (see `docs/api-review.md`).
- [ ] Push constants. Deferred to post-1.0 (see `docs/api-review.md`).
- [ ] GPU timestamp queries. Deferred to post-1.0: Metal counter sampling does not match the Vulkan and DX12 timestamps (see `docs/api-review.md`).
- [x] Buffer offsets: `Recorder::copy_buffer_range` on all three backends (Vulkan and DX12 verified on the RTX 3050; Metal type-checked for macOS).
- [ ] `Recorder::bind_buffer` and indirect dispatch. Deferred to post-1.0 (see `docs/api-review.md`).

### Usability and automation

- [x] `cargo xtask check` runs the local gate: format, clippy, tests, the facade feature builds for the current OS, the CI guard scripts, and `cargo deny`. Verified end to end.
- [x] `cargo xtask examples` runs the examples that work on the current machine.
- [x] Hazard checker for DX12. Same rules as Vulkan, covered by a DX12 test (verified on the RTX 3050). Metal needs none: its runtime tracks hazards between encoders (see `docs/decisions.md`).

### Ideas

- [x] `doctor` example: platform, Vulkan adapters, and whether `glslc` and `dxc` run. It does not report memory heaps, because the public API does not expose them.
- [x] Decision: the conformance `Reference` backend is documented as suite-only, not as a GPU-less fallback. It computes three fixed operations, so calling it a fallback would mislead.
- [ ] Cross-backend diff tool. Deferred to post-1.0 (see `docs/api-review.md`).
- [ ] Dev-mode shader hot reload behind a feature flag. Deferred to post-1.0 (see `docs/api-review.md`).

### Adoption: examples and templates

- [x] README quick start: `doctor` and `add_arrays`, plus the DX12 and Metal commands.
- [x] `templates/compute-starter`: a copyable starter with a kernel, committed SPIR-V, a library function, a test and a binary. Verified: it runs and its tests pass. It is a plain folder, not a `cargo generate` template.
- [x] `dx12_add_arrays` and `metal_add_arrays` examples. Verified: DX12 on the RTX 3050. Metal type-checked for macOS only.
- [x] Side-by-side wgpu comparison. The migration guide links two complete programs: the wgpu 31 add-arrays in the bench harness (compiled and run on the RTX 3050) and the tpt-matrix `add_arrays` example.
- [ ] Worked tpt-cv or tpt-physics integration example. Depends on the Phase 7 items in the sibling repos, which are not changed without approval.
- [ ] Tag-pinned git dependency. The template has the git form, with a comment. Pin a tag once the repository has one (an outward action, see Phase 9).

### Not done in this pass, and why

- Phase 4 (Metal Phase 2 tests, Metal allocator): needs a Mac, and the allocator decision is open.
- Phase 7 (tpt-cv branch, tpt-math zero-copy, tpt-physics dispatch): work in sibling repositories, which needs approval first.
- Phase 8 (final API review, device-loss tests, config-loader fuzzing): the review is a decision for the maintainer. Device loss cannot be triggered deterministically. There is no config loader to fuzz.
- Phase 9 (freeze, license check in the release tag, tag, announce, crates.io): irreversible or outward. Needs approval.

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
- [ ] Push constants (decision in `docs/api-review.md`: size limit and per-backend mapping)
- [ ] GPU timestamp queries (Metal counter sampling differs from Vulkan and DX12 timestamps)
- [ ] `Recorder::bind_buffer` and indirect dispatch
- [ ] Device-only memory with a staging upload helper
- [ ] Hazard checks for images, copy-to-copy ordering, and dispatch-to-dispatch ordering
- [ ] Cross-backend diff tool
- [ ] Dev-mode shader hot reload behind a feature flag
