// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Advances 1024 particles by one physics step on the GPU and reads them back.
//!
//! Shows a read-write storage buffer pair, a uniform parameter block, and
//! CPU-side readback of simulation state. The same step runs on the CPU, and
//! the two are compared.
//!
//! Run with `cargo run -p tpt-matrix --example particle_step`.

use std::time::Duration;

use tpt_matrix::{
    submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Instance, Resource,
    Result, ShaderModule, StorageBuffer, UniformBuffer,
};

const COUNT: usize = 1024;
const WORKGROUP_SIZE: u32 = 64;
const DT: f32 = 1.0 / 60.0;
const GRAVITY: f32 = 9.8;
const WIDTH: f32 = 100.0;
const HEIGHT: f32 = 100.0;
const DAMPING: f32 = 0.9;

/// The same step as `particle_step.comp`, in the same order of operations.
fn cpu_step(pos: &mut [[f32; 2]], vel: &mut [[f32; 2]]) {
    for (p, v) in pos.iter_mut().zip(vel.iter_mut()) {
        v[1] -= GRAVITY * DT;
        p[0] += v[0] * DT;
        p[1] += v[1] * DT;
        if p[0] < 0.0 {
            p[0] = -p[0];
            v[0] = -v[0] * DAMPING;
        }
        if p[0] > WIDTH {
            p[0] = 2.0 * WIDTH - p[0];
            v[0] = -v[0] * DAMPING;
        }
        if p[1] < 0.0 {
            p[1] = -p[1];
            v[1] = -v[1] * DAMPING;
        }
        if p[1] > HEIGHT {
            p[1] = 2.0 * HEIGHT - p[1];
            v[1] = -v[1] * DAMPING;
        }
    }
}

fn main() -> Result<()> {
    let instance = Instance::new("particle_step example")?;
    let device = instance.create_device(&instance.select_adapter()?)?;

    // Particles on a grid, with a small sideways velocity that varies by index.
    let mut pos0 = Vec::with_capacity(COUNT);
    let mut vel0 = Vec::with_capacity(COUNT);
    for i in 0..COUNT {
        let x = (i % 32) as f32 * 3.0 + 1.0;
        let y = (i / 32) as f32 * 3.0 + 1.0;
        pos0.push([x, y]);
        vel0.push([((i % 7) as f32 - 3.0) * 2.0, 0.0]);
    }

    let flat = |v: &[[f32; 2]]| -> Vec<f32> { v.iter().flatten().copied().collect() };
    let mut positions = StorageBuffer::new(&device, (COUNT * 8) as u64)?;
    let mut velocities = StorageBuffer::new(&device, (COUNT * 8) as u64)?;
    positions.write_f32(&flat(&pos0))?;
    velocities.write_f32(&flat(&vel0))?;

    let mut params = UniformBuffer::new(&device, 16)?;
    params.write_f32(&[DT, GRAVITY, WIDTH, HEIGHT])?;

    let shader = ShaderModule::from_spirv(&device, tpt_matrix::shaders::PARTICLE_STEP_SPIRV)?;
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
            Resource::StorageBuffer(&positions),
            Resource::StorageBuffer(&velocities),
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

    let mut gpu_pos = vec![0.0f32; COUNT * 2];
    let mut gpu_vel = vec![0.0f32; COUNT * 2];
    positions.read_f32(&mut gpu_pos)?;
    velocities.read_f32(&mut gpu_vel)?;

    let mut cpu_pos = pos0.clone();
    let mut cpu_vel = vel0.clone();
    cpu_step(&mut cpu_pos, &mut cpu_vel);

    let mut worst = 0.0f32;
    for i in 0..COUNT {
        for k in 0..2 {
            worst = worst.max((gpu_pos[i * 2 + k] - cpu_pos[i][k]).abs());
            worst = worst.max((gpu_vel[i * 2 + k] - cpu_vel[i][k]).abs());
        }
    }
    if worst <= 1e-4 {
        println!("ok: {COUNT} particles stepped; max deviation from CPU {worst:e}");
        Ok(())
    } else {
        eprintln!("error: GPU and CPU differ by up to {worst}");
        std::process::exit(1);
    }
}
