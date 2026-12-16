# 1.0 API review

Written for: maintainers deciding the 1.0 freeze. Date: 2026-12-17.

This review covers the public surface listed in [api-stability.md](api-stability.md). It records
what changed, the decisions taken, and what still blocks the freeze.

## What changed in this review

- `copy_buffer_range` on all three backends: copies a byte range, with offsets. `copy_buffer`
  is now a zero-offset wrapper, so existing code is unchanged. Vulkan and DX12 tests cover it.
  Metal is type-checked for macOS only.
- Fence rules are the same on all three backends: `wait` on a never-submitted fence is
  `InvalidArgument`, and `is_signaled` exists on all three.
- The Vulkan and DX12 recorders reject buffer hazards that lack a barrier
  (see [decisions.md](decisions.md)).
- `copy_buffer` rejects a copy from a buffer onto itself. `copy_buffer_range` does the same,
  because overlapping regions in one buffer are invalid on Vulkan.

## Decisions

These follow the recommendations recorded in the review.

1. **Feature additions for 1.0: copy offsets only.** Offsets map directly onto every backend.
   The others need a design that all three can share, so they wait for after 1.0:
   - push constants (size limit and per-backend mapping need a decision),
   - GPU timestamp queries (Metal counter sampling does not match the other two),
   - `Recorder::bind_buffer`,
   - indirect dispatch,
   - device-only memory with a staging helper.
2. **DX12 and Metal have no `Fence::reset`.** This stays accepted, as in
   [decisions.md](decisions.md). Vulkan keeps it.
3. **Hazard checks stop at buffers.** Images, copy-to-copy ordering and dispatch-to-dispatch
   ordering stay the caller's responsibility, and [decisions.md](decisions.md) says so.
4. **The `Reference` backend stays test support.** It computes three fixed operations, so it is
   not a fallback for user kernels.
5. **Post-1.0, not in scope:** the cross-backend diff tool and dev-mode shader hot reload.

## What blocks the freeze

- **Metal has not run on hardware.** The Phase 2 suite has not run on Metal, and the Metal
  backend is untested at run time. This is the main blocker.
- **Lavapipe is not green on GitHub.** The job now runs the tests and examples, but no run has
  passed yet.
- **No published baseline.** `cargo semver-checks` has nothing to compare against until the first
  tag. Add the job then.
- **Outward steps are not taken:** no tag, no release, no crates.io publish.

## Freeze checklist

- [ ] Metal: Phase 2 suite passes on a Mac, and the examples run.
- [ ] Lavapipe CI job green on GitHub.
- [ ] DX12 and Metal examples run on their CI runners.
- [ ] `cargo semver-checks` job added, with a baseline tag.
- [ ] Phase 9 license check run against the release tag.
