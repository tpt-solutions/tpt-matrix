# Unsafe audit

Written for: maintainers reviewing soundness of tpt-matrix.

Status at the time of writing: 117 hand-written `unsafe` sites across the
workspace, excluding the generated FFI (`crates/tpt-matrix-core/src/vulkan/sys.rs`).
Each one has a SAFETY comment or a `# Safety` doc section. CI enforces this with
`tools/ci/check_safety_comments.py`.

## Where the unsafe code lives

| Crate                    | Sites | What it does                                              |
|--------------------------|-------|-----------------------------------------------------------|
| `tpt-matrix-core`        | 21    | dlopen / LoadLibrary bindings, Send/Sync for the loader   |
| `tpt-matrix-device`      | 53    | Vulkan calls for instance, device, memory, buffers, images, samplers |
| `tpt-matrix-compute`     | 43    | Vulkan calls for pipelines, descriptors, commands, fences, semaphores |

The pure parts, `RegionAllocator` in `device/src/memory.rs` and the error and
API-version helpers, contain no `unsafe`.

## Invariants

These hold across every site. A change that breaks one needs a new audit.

1. **Handles are owned by one Rust type.** Each Vulkan handle is destroyed by
   exactly one `Drop` impl. The `Drop` runs after all child objects that refer
   to the handle have been dropped, because child objects hold an `Arc` to their
   parent. Consequence: no use-after-destroy from safe code.
2. **Function pointers come from the loader and are never called before load.**
   `Loader` fills the command table once at creation. Missing functions fail
   with `Error::MissingFunction`, not with a null call.
3. **Two-call enumeration.** Counts are queried first and buffers are sized from
   the count. Results are truncated to the count the driver returned.
4. **Queue access is serialized.** Submission goes through `Context::submit`,
   which holds the queue mutex. Command pools and descriptor pools are guarded by
   their own locks.
5. **GPU use blocks host access.** A buffer holds a `GpuUse` counter. Host reads
   and writes return `Error::InUse` while the counter is nonzero. Fences hold
   keepalive clones of every resource a submission uses until the GPU signals,
   so a resource cannot be destroyed while a submission still reads it.
6. **Plain-data structs are zeroed, then filled.** `mem::zeroed` is used only for
   Vulkan structs made of integers and pointers, where all-zero is valid.
7. **`Send` and `Sync` impls are justified in place.** The loader handle, instance,
   and device impls rely on the Vulkan spec's rules: the driver allows
   concurrent use when calls to the same queue or object are externally
   synchronized. Those rules are enforced by the locks in invariant 4.

## Known gaps

- Device-lost and out-of-memory paths are not exercised on real hardware. The
  code returns the errors; the Vulkan driver is not forced to produce them.
- Miri runs only on the pure allocator tests. Vulkan calls cannot run under Miri.
- The generated FFI is not audited by hand. It is reproducible from `vk.xml`,
  and CI checks that regeneration produces no diff.

## Re-running the checks

```
python tools/ci/check_safety_comments.py    # every unsafe site has a SAFETY comment
cargo +nightly miri test -p tpt-matrix-device --lib memory   # pure allocator tests
```
