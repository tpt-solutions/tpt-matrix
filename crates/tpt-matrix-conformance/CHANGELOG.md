# Changelog

All notable changes to `tpt-matrix-conformance` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- `Backend` trait with `add_arrays`, `scale` and `copy`, and `run_suite`, which returns the
  failure messages.
- Tolerance rules: relative `1e-6` when the expected magnitude exceeds 1, absolute
  otherwise. NaN always fails. `check_exact` for copies.
- `Reference` backend on the CPU and deterministic `inputs()`, with `N = 1024`.
- Run on the Vulkan and DX12 backends, and on Metal (macOS, in the `test-metal-macos` CI job).
