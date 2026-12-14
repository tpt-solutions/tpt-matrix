# tpt-matrix-metal

The Metal compute backend for tpt-matrix. macOS only. On other platforms the crate builds
as an empty library.

**Status: scaffold.** The crate links the Objective-C runtime and the Metal framework, and
it can get the system default device and its name, create command queues and shared-storage
buffers, and compile MSL source into a compute pipeline. Dispatch, encoders and the offline
`.metallib` build are not implemented yet. The
facade does not expose this crate yet; the `metal` feature is still to come (Phase 3).

Nothing here has been run on macOS hardware. The scaffold type-checks for
`x86_64-apple-darwin` from any host with `cargo check --target x86_64-apple-darwin`.
