# Changelog

All notable changes to `tpt-matrix-metal` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- Scaffold for the Metal backend (macOS only). Hand-written Objective-C runtime bindings
  (`objc_msgSend` casts, selectors, retain and release) and the system default `MTLDevice`.
- Command queues (`newCommandQueue`) and shared-storage buffers (`newBufferWithLength:options:`)
  with bounds-checked host reads and writes.
- MSL source compiled at run time into a library, function and compute pipeline. The
  `add_arrays` kernel ships as `shaders/add_arrays.metal`.
- Not yet run on macOS hardware.
