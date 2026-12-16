// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Adds two 1024-element arrays on Direct3D 12 and checks the result on the CPU.
//!
//! The same program as `add_arrays`, on the `dx12` backend. Windows only.
//! Run with `cargo run -p tpt-matrix --features dx12 --example dx12_add_arrays`.

use std::time::Duration;

use tpt_matrix::dx12::{
    shaders, submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Instance,
    Resource, Result, ShaderModule, StorageBuffer,
};

const COUNT: usize = 1024;
const WORKGROUP_SIZE: u32 = 64;

fn main() -> Result<()> {
    let instance = Instance::new("dx12_add_arrays example")?;
    let adapter = instance.select_adapter()?;
    println!("adapter: {}", adapter.name());
    let device = instance.create_device(&adapter)?;

    let bytes = (COUNT * std::mem::size_of::<f32>()) as u64;
    let mut a = StorageBuffer::new(&device, bytes)?;
    let mut b = StorageBuffer::new(&device, bytes)?;
    let c = StorageBuffer::new(&device, bytes)?;

    let a_data: Vec<f32> = (0..COUNT).map(|i| i as f32).collect();
    let b_data: Vec<f32> = (0..COUNT).map(|i| (2 * i) as f32).collect();
    a.write_f32(&a_data)?;
    b.write_f32(&b_data)?;

    let shader = ShaderModule::from_dxil(&device, shaders::ADD_ARRAYS_DXIL)?;
    let bindings = [BindingKind::StorageBuffer; 3];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings)?;
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&a),
            Resource::StorageBuffer(&b),
            Resource::StorageBuffer(&c),
        ],
    )?;

    let groups = (COUNT as u32).div_ceil(WORKGROUP_SIZE);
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
    fence.wait(Duration::from_secs(10))?;

    let mut out = vec![0.0f32; COUNT];
    c.read_f32(&mut out)?;
    let wrong = out
        .iter()
        .enumerate()
        .filter(|(i, v)| (**v - (a_data[*i] + b_data[*i])).abs() > 1e-6)
        .count();
    if wrong == 0 {
        println!("ok: {COUNT} elements, c[i] = a[i] + b[i] for every i");
        Ok(())
    } else {
        eprintln!("error: {wrong} elements differ from the CPU result");
        std::process::exit(1);
    }
}
