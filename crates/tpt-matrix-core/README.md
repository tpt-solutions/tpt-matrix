# tpt-matrix-core

Shared foundations for the tpt-matrix crates: the error type, runtime loading of
system GPU libraries, and the generated Vulkan 1.2 FFI.

This crate is an internal layer. Application code should depend on the
[`tpt-matrix`](../tpt-matrix/) facade instead. The types here are public because
the other tpt-matrix crates use them. They are not a stable API on their own.

## What it provides

- **`Error` and `Result`.** One error type for the whole workspace:

  | Variant | Meaning |
  |---------|---------|
  | `LibraryUnavailable { tried }` | No driver library could be opened. `tried` lists the names searched. |
  | `MissingFunction { name }` | The library opened but lacks a required entry point. |
  | `NoSuitableDevice` | No adapter meets the requirements. |
  | `InvalidArgument(&'static str)` | The caller passed a bad value. |
  | `DeviceLost` | The GPU was removed or reset. |
  | `OutOfHostMemory`, `OutOfDeviceMemory` | Allocation failed on the host or the device. |
  | `AllocationFailed { size }` | A requested size cannot be backed. |
  | `Timeout` | A wait expired. |
  | `InUse` | A host access conflicted with GPU work still using the resource. |
  | `Backend { api, code }` | The driver returned an error code. |
  | `Unsupported(&'static str)` | The feature is not implemented on this backend. |

- **`library::SharedLibrary`.** Opens the first library in a list of candidate
  names and looks up symbols by name. Used for `vulkan-1.dll` (Windows),
  `libvulkan.so.1` (Linux), `libvulkan.1.dylib` or MoltenVK (macOS), and for
  `d3d12.dll` and `dxgi.dll` in the DX12 backend. Nothing is linked at build
  time.

- **`vulkan::sys`.** Vulkan 1.2 types, constants, and function pointer types,
  generated from the Khronos `vk.xml` registry by
  [`tools/ffi-gen/gen_vulkan.py`](../../tools/ffi-gen/gen_vulkan.py). The output is
  deterministic, and CI fails if it differs from a fresh generation.
  `vulkan::API_VERSION_1_2` is the version the backends request.

## Using it directly

```rust
use tpt_matrix_core::library::SharedLibrary;
use tpt_matrix_core::Error;

fn open_vulkan() -> tpt_matrix_core::Result<SharedLibrary> {
    SharedLibrary::open(&["vulkan-1.dll"]) // use the platform's name
}
```

Only use this when you are writing a backend. Otherwise use the facade.

## Safety

Symbol lookup and calls through function pointers are `unsafe`. Each site has a
`SAFETY:` comment, and the count is recorded in
[`docs/unsafe-audit.md`](../../docs/unsafe-audit.md). The generated `sys.rs` is
excluded from the safety-comment check because it is generated output.

## Requirements

- Rust 1.75 or newer.
- No dependencies. No build script.

## License

Dual-licensed under MIT or Apache-2.0. Copyright (c) 2026 TPT Solutions.
