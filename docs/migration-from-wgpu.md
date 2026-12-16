# Migrating compute code from wgpu

Written for: engineers who use wgpu for compute-only work and want to move to
tpt-matrix. Graphics code (render pipelines, surfaces, textures for drawing) is
out of scope. tpt-matrix does not draw.

The names below are tpt-matrix's. Check them against the version you use, since
this API is pre-1.0.

## The main differences

| Topic | wgpu | tpt-matrix |
|---|---|---|
| Layout | Auto-derived from the shader unless you give one | Always explicit: `&[BindingKind]` in the pipeline constructor |
| Bind groups | `create_bind_group` with a layout | `DescriptorSet::new(&pipeline, &[Resource::...])`, checked against the binding kinds |
| Barriers | Inserted automatically between passes | Explicit: `Recorder::barrier(Barrier::...)` and `transition_image` |
| Host access | `map_async` plus `poll` | `read_f32` / `write_f32` after the fence signals. Returns `Error::InUse` while the GPU still uses the buffer |
| Submission | `queue.submit` | `submit(&mut [cb], &fence)`, then `fence.wait(timeout)` |
| Errors | Validation callback, panics on some errors | Every fallible call returns `tpt_matrix::Result` |

Two behaviors to plan for:

- **Explicit barriers.** wgpu orders a dispatch after the one before it and
  inserts the needed barriers. tpt-matrix does not. If one dispatch writes a
  buffer that the next dispatch reads, record `Barrier::ComputeToCompute`
  between them. Copies need `ComputeToTransfer` or `TransferToCompute`. Host
  reads after GPU work use `ComputeToHost` plus the fence.
- **No automatic host mapping.** Buffers are accessed by copying bytes in and
  out. There is no mapped-range lifetime to manage. Wait on the fence first.

## Step by step

### Instance and device

```rust
// wgpu
let instance = wgpu::Instance::default();
let adapter = instance.request_adapter(&Default::default()).await?;
let (device, queue) = adapter.request_device(&Default::default(), None).await?;
```

```rust
// tpt-matrix
let instance = tpt_matrix::Instance::new("my-app")?;
let adapter = instance.select_adapter()?;   // prefers a discrete GPU
let device = instance.create_device(&adapter)?;
```

`select_adapter` is synchronous and has no power-preference option. It prefers
discrete over integrated GPUs. Use `instance.adapters()` to choose a specific
one.

### Buffers

```rust
// wgpu: usage flags, then write through the queue
let buf = device.create_buffer(&wgpu::BufferDescriptor {
    size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, ..
});
queue.write_buffer(&buf, 0, bytemuck::cast_slice(&data));
```

```rust
// tpt-matrix: one type per use, no usage flags
let mut buf = tpt_matrix::StorageBuffer::new(&device, size_in_bytes)?;
buf.write_f32(&data)?;
```

Use `UniformBuffer` for small read-only parameter blocks. Use `StorageBuffer`
for arrays the shader reads or writes. Use `write_bytes` for other layouts.

### Shaders and pipelines

```rust
// wgpu: SPIR-V through a descriptor, layout inferred
let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
    source: wgpu::ShaderSource::SpirV(spirv.into()), ..
});
let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
    module: &module, entry_point: "main", layout: None, ..
});
```

```rust
// tpt-matrix: the bindings are declared here, and they must match the shader
let shader = tpt_matrix::ShaderModule::from_spirv(&device, spirv_bytes)?;
let bindings = [BindingKind::StorageBuffer, BindingKind::StorageBuffer];
let pipeline = tpt_matrix::ComputePipeline::new(&device, &shader, "main", &bindings)?;
```

Blobs must be committed SPIR-V, built with the flags in
`docs/shader-authoring.md`. `from_spirv` checks the header; the driver checks the
instructions. A blob with a bad body fails when the module is created.

### Bind groups

```rust
// wgpu
let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
    layout: &pipeline.get_bind_group_layout(0),
    entries: &[ /* binding: 0, resource: buf.as_entire_binding() ... */ ],
});
```

```rust
// tpt-matrix: resources are passed in binding order
let set = tpt_matrix::DescriptorSet::new(
    &pipeline,
    &[Resource::StorageBuffer(&a), Resource::StorageBuffer(&b)],
)?;
```

A set belongs to one pipeline. The kinds are checked when the set is made, so a
mismatch is an error there, not a crash on the GPU.

### Dispatch and readback

```rust
// wgpu
let mut enc = device.create_command_encoder(&Default::default());
{
    let mut pass = enc.begin_compute_pass(&Default::default());
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &bg, &[]);
    pass.dispatch_workgroups(groups, 1, 1);
}
queue.submit([enc.finish()]);
// then map_async, poll, read the mapped range
```

```rust
// tpt-matrix
let pool = tpt_matrix::CommandPool::new(&device)?;
let mut cb = pool.allocate()?;
cb.record(|r| {
    r.bind_pipeline(&pipeline);
    r.bind_descriptor_set(&pipeline, &set)?;
    r.dispatch(groups, 1, 1);
    r.barrier(tpt_matrix::Barrier::ComputeToHost);
    Ok(())
})?;
let fence = tpt_matrix::Fence::new(&device)?;
tpt_matrix::submit(std::slice::from_mut(&mut cb), &fence)?;
fence.wait(std::time::Duration::from_secs(5))?;
let mut out = vec![0.0f32; n];
buf.read_f32(&mut out)?;
```

`submit` takes a slice, so one call can submit several recorded command buffers.
Semaphores (`submit_with`) order submissions on the queue when you need that.

## The same program, both ways

The snippets above are excerpts. Two complete programs compute `c[i] = a[i] + b[i]` on the same
1024 elements, and both check the result on the CPU:

| | Program | Run with |
|---|---|---|
| wgpu 31 (Vulkan, WGSL) | [bench/startup/src/bin/wgpu_startup.rs](../bench/startup/src/bin/wgpu_startup.rs) | `cargo run --bin wgpu_startup` in `bench/startup` |
| tpt-matrix (Vulkan, GLSL SPIR-V) | [crates/tpt-matrix/examples/add_arrays.rs](../crates/tpt-matrix/examples/add_arrays.rs) | `cargo run -p tpt-matrix --example add_arrays` |

The wgpu program is part of the benchmark harness, which is outside the shipped workspace.
See [benchmarks.md](benchmarks.md) for the startup numbers.

## What is not covered yet

- Sampled images and textures. Only storage images are bound, so you cannot use
  wgpu's sampler path for filtering.
- Render pipelines, surfaces, and anything that draws.
- Asynchronous adapter and device requests. Creation is blocking.
- Async compute queues and subgroup operations (listed as post-1.0 in `todo.md`).
