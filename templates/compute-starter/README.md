# compute-starter

A starting point for a tpt-matrix project. It has one kernel, a library function that runs it,
a test, and a binary.

```
shaders/scale.comp   the kernel (GLSL): doubles each element
shaders/scale.spv    the same kernel compiled to SPIR-V, committed so building needs no shader compiler
src/lib.rs           scale_on_gpu(): uploads, dispatches, reads back
src/main.rs          runs it on 4096 elements and checks the result
tests/scale.rs       checks the result, and the empty-input case
```

## Run it

```sh
cargo run      # needs a Vulkan driver; prints "ok: 4096 elements doubled on the GPU"
cargo test
```

Run `cargo run -p tpt-matrix --example doctor` from the repository root first if you are not
sure the machine has a usable Vulkan driver.

## Use it as a starting point

1. Copy this folder out of the repository.
2. Change the dependency in `Cargo.toml` to the git form (the comment shows it).
3. Edit `shaders/scale.comp`, then recompile it. `glslc` ships with the Vulkan SDK:

   ```sh
   glslc --target-env=vulkan1.2 -O shaders/scale.comp -o shaders/scale.spv
   ```

4. Change the bindings in `src/lib.rs` to match your kernel: one `BindingKind` and one
   `Resource` per buffer, in the same order as the `binding = N` numbers in the shader.

## Notes

- The crate is its own Cargo workspace, so it builds on its own.
- `scale_on_gpu` creates an instance and a device on every call. That keeps the example short.
  A real program creates them once.
- The kernel reads `src.length()`, so one kernel handles any input length. The workgroup size
  in the shader (64) must match `WORKGROUP_SIZE` in `src/lib.rs`.
