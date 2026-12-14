# Zero-copy host access

Phase 2 asks for zero-copy host mapping "where the OS and driver allow it". This note
records what each backend does, what changed, and what is still unverified.

## Goal

The CPU reads and writes a storage buffer without a staging copy and a GPU round trip
whenever the hardware can share the memory. Everywhere else, the library falls back to
staging copies. The public API does not change. Only performance and the memory type differ.

## Vulkan (done)

`BufferInner::create` asks for a memory type that is host-visible and host-coherent,
and prefers one that is also device-local (`find_memory_type` scores the preferred
flags). On hardware with resizable BAR or unified memory this is one memory type, so
CPU writes go straight to what the GPU reads. On discrete GPUs without resizable BAR,
the chosen type is ordinary host-visible memory, which the GPU reads over PCIe. Either way
the CPU writes in place. Host access is refused while GPU work is pending (`in_use`).

## DX12

Before this change, every `StorageBuffer` was in the default heap. Each host write
went through an upload buffer, a GPU copy, and a blocking helper submission.

Now `DeviceInner::new` asks `ID3D12Device::CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE)`
whether the adapter is unified (UMA) and cache-coherent. Only if both are true does
`StorageBuffer::new` use a custom heap: write-back CPU pages in the L0 (system) pool.
The buffer is mapped for its lifetime, and `write_bytes` / `read_bytes` copy directly
after the usual `check_host_access` (the GPU must be idle).

Cache coherence is required. Without it, a CPU write to a write-back page may not be
visible to the GPU, so those adapters keep the staging path.

Not implemented: the discrete-GPU equivalent (resizable BAR via a custom L1 device-local
pool). That needs a driver-capability check we cannot verify here, so discrete adapters
keep the staging path.

## Verification status

- **Verified on this machine:** the adapter here reports `uma=0`, so it takes the staging
  path. The full DX12 suite passes on that path.
- **Not verified:** the in-place path. It needs a UMA adapter, or a test that forces the
  path. Until one of those exists, treat the in-place path as unproven. The round-trip
  tests (`copy_buffer_round_trip`, `add_arrays_end_to_end`, and the host-access tests)
  are written to cover it if it runs.

## Open follow-ups

1. Run the DX12 suite on a UMA adapter, or on WARP if WARP reports UMA, and confirm the
   in-place path passes.
2. Decide whether the discrete ReBAR path is worth the extra driver-dependent code.
3. Vulkan: add a test that reports whether a storage buffer landed in a device-local
   host-visible type, so the ReBAR behaviour is visible in CI logs.
