# Changelog

All notable changes to `tpt-matrix-dx12` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- Direct3D 12 compute backend (Windows only). Hand-written COM declarations, checked
  against the Windows 10 SDK headers. `d3d12.dll` and `dxgi.dll` are loaded at run time.
- DXGI adapter enumeration with names and memory. The discrete adapter with the most
  dedicated memory is selected by default.
- Device, direct queue, command allocator and command lists.
- Storage buffers (default heap, with staged host access) and uniform buffers (upload
  heap, persistently mapped).
- Storage images and samplers, bound through shader-visible descriptor heaps, with image
  upload, download and copies.
- DXIL compute pipelines with a root signature built from the binding kinds. Buffers are
  root parameters: root UAV for storage, root CBV for uniform.
- Resource barriers, buffer copies, fences with keepalives for in-flight resources, and
  semaphores with `submit_with`.
- Allocations above the adapter's dedicated plus shared memory return
  `Error::AllocationFailed` before any driver call.
- `shaders`: `ADD_ARRAYS_DXIL` and `SCALE_UNIFORM_DXIL`, compiled offline with dxc.
- The DXIL container check lives in `container.rs`, which builds on every host, so the fuzz
  target can call it on Linux.
- Tests: end-to-end dispatch, uniform buffers, host access during GPU work, copies, images,
  samplers, semaphores, binding validation, oversized allocations, malformed DXIL input, the
  Phase 2 buffer tests, and the shared conformance suite.

### Not yet

- Explicit fence reset. Fences are timelines that count up, so they can be reused without
  one.
- Descriptor heaps are used only for images and samplers. Buffers stay as root parameters.
