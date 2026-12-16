// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! A starter compute kernel. `scale_on_gpu` doubles each element on the GPU.
//!
//! Replace `shaders/scale.comp` with your own kernel, recompile it with `glslc` (see the
//! comment at the top of that file), and change the bindings below to match.

use std::time::Duration;

use tpt_matrix::{
    submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Instance, Resource,
    Result, ShaderModule, StorageBuffer,
};

/// The compiled kernel. Committed, so building does not need a shader compiler.
pub const SCALE_SPIRV: &[u8] = include_bytes!("../shaders/scale.spv");

const WORKGROUP_SIZE: usize = 64;
const TIMEOUT: Duration = Duration::from_secs(10);

/// Doubles every element of `input` on the GPU and returns the results.
///
/// This creates an instance and a device on each call, which is simple but slow to repeat.
/// A real program creates them once and reuses them.
pub fn scale_on_gpu(input: &[f32]) -> Result<Vec<f32>> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let instance = Instance::new("compute-starter")?;
    let adapter = instance.select_adapter()?;
    let device = instance.create_device(&adapter)?;

    let bytes = std::mem::size_of_val(input) as u64;
    let mut src = StorageBuffer::new(&device, bytes)?;
    let dst = StorageBuffer::new(&device, bytes)?;
    src.write_f32(input)?;

    let shader = ShaderModule::from_spirv(&device, SCALE_SPIRV)?;
    let bindings = [BindingKind::StorageBuffer; 2];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings)?;
    let set = DescriptorSet::new(
        &pipeline,
        &[Resource::StorageBuffer(&src), Resource::StorageBuffer(&dst)],
    )?;

    let groups = input.len().div_ceil(WORKGROUP_SIZE) as u32;
    let pool = CommandPool::new(&device)?;
    let mut cb = pool.allocate()?;
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(groups, 1, 1);
        Ok(())
    })?;

    let fence = Fence::new(&device)?;
    submit(std::slice::from_mut(&mut cb), &fence)?;
    fence.wait(TIMEOUT)?;

    let mut out = vec![0.0f32; input.len()];
    dst.read_f32(&mut out)?;
    Ok(out)
}
