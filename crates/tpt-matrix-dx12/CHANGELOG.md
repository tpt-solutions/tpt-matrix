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
- DXIL compute pipelines with a root signature built from the binding kinds. Bindings are
  root parameters: root UAV for storage, root CBV for uniform.
- Resource barriers, buffer copies, fences with keepalives for in-flight resources.
- Allocations above the adapter's dedicated plus shared memory return
  `Error::AllocationFailed` before any driver call.
- `shaders`: `ADD_ARRAYS_DXIL` and `SCALE_UNIFORM_DXIL`, compiled offline with dxc.
- Tests: end-to-end dispatch, uniform buffers, host access during GPU work, copies,
  binding validation, oversized allocations, malformed DXIL input, and the shared
  conformance suite.

### Not yet

- Storage images and samplers (requests return `Error::Unsupported`).
- Semaphores and fence reset.
- Descriptor heaps; the backend uses root parameters only.
