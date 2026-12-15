# Fuzzing the blob loaders

Written for: engineers changing shader loading, and anyone reviewing its safety.

Two loaders take bytes from outside the crate: the SPIR-V header check in
`tpt-matrix-compute` and the DXIL container check in `tpt-matrix-dx12`. The fuzz targets in
`fuzz/` feed them arbitrary input with libFuzzer and assert what an accepted input must look
like.

| Target | Entry point | Accepted input must |
|---|---|---|
| `spirv_header` | `tpt_matrix_compute::fuzz_validate_spirv` | be a whole number of words, at least a five-word header, with the SPIR-V magic number |
| `dxil_container` | `tpt_matrix_dx12::fuzz_check_dxil` | start with `DXBC`, be at least 32 bytes, and have a size field equal to its length |

The entry points exist only under `--cfg fuzzing`, which `cargo fuzz` sets. They are
`#[doc(hidden)]` and do not change the public API.

## Running

Needs Linux (or WSL), nightly Rust, and `cargo-fuzz`. libFuzzer does not link on Windows
MSVC with the toolchain used here, so run the targets from a Linux environment:

```
cargo +nightly install cargo-fuzz --locked
cd fuzz
cargo +nightly fuzz run spirv_header -- -max_total_time=600
cargo +nightly fuzz run dxil_container -- -max_total_time=600
```

Crashes are written to `fuzz/artifacts/`. Fix the loader, add the crashing input as a unit
test, then delete the artifact.

## Results

Run on 2026-12-16 in Ubuntu 26.04 (WSL2, x86_64), with AddressSanitizer:

| Target | Time | Executions | Result |
|---|---|---|---|
| `spirv_header` | 120 s | 72,472,348 | no crash, no assertion failure |
| `spirv_header` | 600 s | 351,608,539 | no crash, no assertion failure |
| `dxil_container` | 120 s | 71,080,422 | no crash, no assertion failure |
| `dxil_container` | 600 s | 364,450,636 | no crash, no assertion failure |

The harness was checked against a known bug: removing the DXIL size check made
`dxil_container` fail within 90 seconds with the assertion "accepted a size that does not
match the header". The check was then restored.

## Limits

- The SPIR-V check reads the header only. The driver validates the instructions, so
  fuzzing does not reach them.
- The DXIL check reads the container header, not the shader body. The driver compiles the
  body, and that path is not fuzzed.
- There is no configuration-file loader yet, so the Phase 8 item covers blob loading only.
