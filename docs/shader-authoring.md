# Shader authoring

Written for: engineers writing compute shaders for tpt-matrix.

This page covers how to write a compute shader, how its bindings line up with
the Rust API, and how the compiled blob is produced and checked. Two paths are implemented:
Vulkan (GLSL to SPIR-V with glslc) and Direct3D 12 (HLSL to DXIL with dxc). The
Metal (MSL) rules are reserved for Phase 4.

## Layout

```
crates/tpt-matrix-compute/shaders/
    name.comp    source, committed
    name.spv     compiled blob, committed, embedded with include_bytes!
tools/shaders/build_shaders.py    rebuilds the blobs, and checks them in CI
```

Every shader is one `.comp` file with one `.spv` next to it. Keep the source
and the blob in the same commit. CI runs `build_shaders.py --check`, which
recompiles each source and fails if the committed blob differs.

## Compiling

```
python tools/shaders/build_shaders.py            # rewrite all .spv files
python tools/shaders/build_shaders.py --check    # fail if any blob is stale
```

The script looks for `glslc` in this order: `--glslc PATH`, the `GLSLC`
environment variable, then `PATH`. It always passes
`--target-env=vulkan1.2 -O`. Do not compile by hand with other flags. The
blob must come from the same command CI uses, or the check will fail.

The check compares bytes, so it depends on the compiler version. If CI and a
local build use different `glslc` releases, the check can fail even when the
source is unchanged. Use the same `glslc` release everywhere, or rebuild in CI.

## Bindings

Binding positions come from the `&[BindingKind]` slice passed to
`ComputePipeline::new`. Binding `i` in the slice is `layout(set = 0, binding = i)`
in the shader. Every binding the shader uses must be declared, with the matching
kind:

| `BindingKind`    | GLSL declaration                                    | Layout  |
|------------------|-----------------------------------------------------|---------|
| `StorageBuffer`  | `buffer Name { T field[]; };`                       | std430  |
| `UniformBuffer`  | `uniform Name { T field; };`                        | std140  |
| `StorageImage`   | `uniform image2D name;` with a format qualifier     | n/a     |
| `Sampler`        | `uniform sampler name;`                             | n/a     |

Rules:

- Use `set = 0` only. Descriptor sets beyond 0 are not supported.
- Read-only inputs get `readonly`, outputs get `writeonly`. This lets the
  driver skip work and matches what the Rust side expects.
- A storage image's format qualifier must match its `ImageFormat`. The
  supported formats are `r32f` (`ImageFormat::R32Float`), `rgba32f`
  (`Rgba32Float`) and `rgba8` (`Rgba8Unorm`). `DescriptorSet::new` checks that the
  resource kind matches the binding kind. It does not check the image format
  against the shader, so a mismatch shows up as wrong output, not an error.
- At most 32 bindings per pipeline.
- Use `local_size_x/y/z` for the workgroup size. Dispatch is in workgroups, so
  a shader that handles a fixed element count must check its global invocation
  ID against that count, as `add_arrays.comp` does.

`Sampler` bindings can be declared and bound, but no sampled-image binding
exists yet. A sampler alone cannot read a texture, so do not depend on samplers
until sampled images are added.

## Example

```glsl
#version 450
layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

layout(std430, set = 0, binding = 0) readonly buffer BufferA { float a[]; };
layout(std430, set = 0, binding = 1) readonly buffer BufferB { float b[]; };
layout(std430, set = 0, binding = 2) writeonly buffer BufferC { float c[]; };

const uint ELEMENT_COUNT = 1024u;

void main() {
    uint i = gl_GlobalInvocationID.x;
    if (i < ELEMENT_COUNT) {
        c[i] = a[i] + b[i];
    }
}
```

The matching Rust side:

```rust
let bindings = [BindingKind::StorageBuffer; 3];
let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings)?;
```

## Numeric results

Float results are not bit-exact across drivers. Golden-output tests compare with
an absolute and relative tolerance, not with `==`. Use `1e-6` relative for
element-wise arithmetic on `f32`. Loosen it only for reductions or transcendental
functions, and document why in the test.

## Direct3D 12 (HLSL to DXIL)

Sources live in `crates/tpt-matrix-dx12/shaders/*.hlsl` and compile with dxc:

```
dxc -T cs_6_0 -E main -Fo name.dxil name.hlsl     (the build script runs this)
```

The build script prefers the Windows SDK copy of dxc, because it ships with the
`dxil.dll` signer. Unsigned DXIL is rejected when the pipeline is created.

Binding rules (the same slot numbers as the Vulkan side):

| `BindingKind`   | HLSL declaration                                   | Root parameter |
|-----------------|----------------------------------------------------|----------------|
| `StorageBuffer` | `RWStructuredBuffer<float> x : register(u{i});`     | root UAV       |
| `UniformBuffer` | `cbuffer P : register(b{i}) { ... };`               | root CBV       |

- `i` is the binding position. Each binding is its own root parameter, so no
  descriptor heap is used. Up to 32 bindings fit in the 64-DWORD root signature limit.
- The entry point must be `main`. Compile with `-E main`.
- `[numthreads(x, y, z)]` sets the workgroup size, as the GLSL `local_size` does.
- Storage images and samplers are one-entry descriptor tables, each set owning its own
  shader-visible heaps. Their register numbers follow the same slot rule as the buffers.

The DXIL blobs are deterministic for a given dxc version. The build writes
`shaders/build-info.json` with the dxc version and a hash of each source. When the
dxc in use matches that version, `--check` compares bytes. When it does not (CI's
Windows SDK can be newer than the one used locally), `--check` verifies that each
source compiles and still matches its recorded hash, and reports the difference.
Rebuild the blobs and `build-info.json` with one dxc and commit them together.

## Metal (MSL, compiled at run time)

- **MSL**: the kernels are `.metal` sources in `crates/tpt-matrix-metal/shaders/`, embedded
  with `include_str!` and compiled at run time with `newLibraryWithSource`. Buffer and texture
  indices match binding positions.
- **Not planned**: the offline `xcrun metal` build to `.metallib`. Run-time compilation is
  the decision; see `docs/decisions.md`.

Each backend owns its own shader sources, so a backend change never edits another
backend's shaders. The shared conformance
suite (Phase 6) will check that all backends agree on the same inputs.
