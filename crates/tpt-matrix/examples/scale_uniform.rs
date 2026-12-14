// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Multiplies an array by a factor passed through a uniform buffer.
//!
//! Shows the uniform binding kind next to a storage buffer pair. Run with
//! `cargo run -p tpt-matrix --example scale_uniform`.

use std::time::Duration;

use tpt_matrix::{
    submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Instance, Resource,
    Result, ShaderModule, StorageBuffer, UniformBuffer,
};

const COUNT: usize = 1024;
const WORKGROUP_SIZE: u32 = 64;
const FACTOR: f32 = 2.5;

fn main() -> Result<()> {
    let instance = Instance::new("scale_uniform example")?;
    let device = instance.create_device(&instance.select_adapter()?)?;

    let bytes = (COUNT * std::mem::size_of::<f32>()) as u64;
    let mut params = UniformBuffer::new(&device, 16)?;
    let mut input = StorageBuffer::new(&device, bytes)?;
    let output = StorageBuffer::new(&device, bytes)?;

    params.write_f32(&[FACTOR])?;
    let src: Vec<f32> = (0..COUNT).map(|i| i as f32 - 512.0).collect();
    input.write_f32(&src)?;

    let shader = ShaderModule::from_spirv(&device, tpt_matrix::shaders::SCALE_UNIFORM_SPIRV)?;
    let bindings = [
        BindingKind::UniformBuffer,
        BindingKind::StorageBuffer,
        BindingKind::StorageBuffer,
    ];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings)?;
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::UniformBuffer(&params),
            Resource::StorageBuffer(&input),
            Resource::StorageBuffer(&output),
        ],
    )?;

    let pool = CommandPool::new(&device)?;
    let mut cb = pool.allocate()?;
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((COUNT as u32).div_ceil(WORKGROUP_SIZE), 1, 1);
        Ok(())
    })?;

    let fence = Fence::new(&device)?;
    submit(std::slice::from_mut(&mut cb), &fence)?;
    fence.wait(Duration::from_secs(10))?;

    let mut out = vec![0.0f32; COUNT];
    output.read_f32(&mut out)?;
    let wrong = out
        .iter()
        .zip(&src)
        .filter(|(o, s)| (**o - **s * FACTOR).abs() > 1e-4)
        .count();
    if wrong == 0 {
        println!("ok: {COUNT} elements scaled by {FACTOR}");
        Ok(())
    } else {
        eprintln!("error: {wrong} elements differ from the CPU result");
        std::process::exit(1);
    }
}
