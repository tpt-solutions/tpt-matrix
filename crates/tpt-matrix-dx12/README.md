# tpt-matrix-dx12

The Direct3D 12 compute backend for tpt-matrix. Windows only. On other platforms
the crate builds as an empty library.

Use it through the facade with the `dx12` feature. The types appear as
`tpt_matrix::dx12`:

```toml
[dependencies]
tpt-matrix = { git = "https://github.com/TPT-Solutions/tpt-matrix", features = ["dx12"] }
```

```rust,ignore
use tpt_matrix::dx12::{Instance, StorageBuffer};
```

## Status

| Area | State |
|------|-------|
| Adapters | Enumerated through DXGI with names and memory. The discrete adapter with the most dedicated memory is selected by default. |
| Devices and queues | One direct queue per device, with its command allocator and command lists. |
| Storage buffers | Default heap, with copies through a staging path for host access. |
| Uniform buffers | Upload heap, persistently mapped, 256-byte aligned. |
| Compute pipelines | DXIL shaders with a root signature built from the binding kinds. |
| Barriers and copies | UAV barriers and buffer copies. |
| Fences | Signal and wait, with a keepalive for resources in flight. |
| Storage images, samplers | Not implemented. Requests return `Error::Unsupported`. |
| Semaphores, fence reset | Not implemented. |
| Descriptor heaps | Not used. Bindings are root parameters (root UAV for storage, root CBV for uniform). |

## How it works

- The COM interfaces are declared by hand. Method indices were checked against
  the Windows 10 SDK headers. Calls go through vtable dispatch.
- `d3d12.dll` and `dxgi.dll` are loaded at run time, so the crate has no link-time
  dependency on them.
- Shaders are HLSL compiled offline to DXIL with `dxc`, then embedded with
  `include_bytes!`. A normal build never runs the compiler. Source and blob rules
  are in [`docs/shader-authoring.md`](../../docs/shader-authoring.md).
- The `ShaderModule::from_dxil` check verifies the DXBC container header and
  size before the driver sees the bytes.
- Allocations larger than the adapter's dedicated plus shared memory return
  `Error::AllocationFailed` before any driver call. The runtime also reports
  impossible sizes through `GetResourceAllocationInfo`, which is checked too.

## Shader rules

- Entry point must be `main`.
- Each `u{i}` register is a storage buffer, and `b0` is a uniform buffer, in the
  order the pipeline's binding kinds are declared.
- Workgroup size comes from `[numthreads(x, y, z)]`, placed directly above the
  entry function.
- Compile with `-T cs_6_0 -E main`. `tools/shaders/build_shaders.py` uses these flags.

## Requirements

- Windows 10 or newer with a D3D12 driver, or the Windows software adapter (WARP).
- Rust 1.75 or newer.
- To rebuild shaders: a Windows SDK `dxc.exe` with its `dxil.dll`.

## Tests

`tests/dx12_compute.rs` covers end-to-end dispatch, uniform buffers, host access
during GPU work, copy round trips, binding validation, oversized allocations, and
malformed DXIL. `tests/conformance.rs` runs the shared conformance suite. Tests
skip with a message when no D3D12 device is available.

## Limits and notes

- The crate depends on `tpt-matrix-device` without its default `vulkan` feature,
  for the shared `Backend` trait only.
- Images and samplers are the main gap before this backend matches Vulkan.

## License

Dual-licensed under MIT or Apache-2.0. Copyright (c) 2026 TPT Solutions.
