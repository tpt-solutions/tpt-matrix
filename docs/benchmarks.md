# Benchmarks: tpt-matrix against wgpu

Written for: engineers deciding whether tpt-matrix is worth switching to from wgpu.

This page records the Phase 7 numbers for startup time, release binary size and the
supply-chain audit. The raw results are in `bench/results/startup.json` and
`bench/results/supply_chain.json`. The harness is `tools/bench/startup.py` and
`tools/bench/supply_chain.py`.

## Setup

- Machine: Windows 11 (10.0.26300), NVIDIA GeForce RTX 3050, Vulkan driver.
- Startup runs: 30 cold processes per binary, after one discarded warm-up. Each
  process does instance, device, shader load, pipeline creation, one dispatch and a
  readback of `add_arrays`.
- "In-process" is timed inside the binary. "Wall" adds process start-up and loading
  the executable.
- wgpu is compared in two feature sets: `minimal` (Vulkan and WGSL only) and
  `default` (all of wgpu's defaults). `minimal` is the like-for-like comparison.

## Startup and binary size

Measured 2026-12-14.

| Build | In-process median (p90) | Wall median (p90) | Release binary |
|---|---|---|---|
| tpt-matrix (Vulkan) | 186.2 ms (201.9) | 265.7 ms (283.1) | 251,392 B |
| wgpu 31, minimal features | 203.1 ms (214.0) | 274.9 ms (287.6) | 5,415,424 B |
| wgpu 31, default features | 418.7 ms (441.7) | 591.5 ms (640.4) | 6,983,168 B |

Against the like-for-like wgpu build:

- The binary is about 95% smaller (251 KB against 5.4 MB).
- In-process startup is about 8% faster (186 ms against 203 ms). The gap is small
  compared with the run-to-run spread on this machine, so treat it as a modest win.

Against the default wgpu build, startup is about 55% faster, but the feature sets
differ, so that comparison overstates the gain.

Most of the in-process time is driver and loader start-up, which both builds pay.
The numbers say little about shader or dispatch throughput. The throughput benchmarks
belong to the `tpt-cv` branch, which is not done yet.

## Supply chain

Generated 2026-12-16 with `tools/bench/supply_chain.py`. The counts match the stored
results.

| Build | Third-party crates | Build scripts | Apache-2.0-only crates |
|---|---|---|---|
| tpt-matrix (vulkan feature, default) | 0 | 0 | 0 |
| wgpu 31 (vulkan, wgsl) | 86 | 17 | 2 |
| wgpu 31 (default features) | 122 | 26 | 3 |

tpt-matrix has no third-party crates in its default build, so `cargo deny` and the
build-script guard have nothing to check. The wgpu counts come from `cargo metadata`
over normal dependencies, with the lockfile resolved.

## Phase 4 success criteria: outcome

The spec sets two criteria for this phase: replace wgpu in a test branch of `tpt-cv`,
and benchmark startup time and binary size against wgpu.

- **Benchmark against wgpu:** done. The results are above. The binary-size and
  supply-chain advantages are clear. The startup advantage is small on this machine.
- **Replace wgpu in `tpt-cv`:** not done. The branch lives in the `tpt-cv` repository.
  Until it runs the convolution and edge-detection shaders, the performance claims
  in the spec are unverified beyond startup.

## Limits

- One machine, one GPU, one driver. Other hardware and drivers have not been measured.
- The startup numbers were measured on 2026-12-14. The code has changed since then, and
  the numbers have not been re-run against the current tree.
- Metal and DX12 are not in the startup comparison. The Metal numbers need a Mac.
