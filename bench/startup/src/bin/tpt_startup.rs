// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! One cold run of `add_arrays` on tpt-matrix (Vulkan): instance, device, shader, pipeline,
//! dispatch and readback. Prints the elapsed time in microseconds, and exits non-zero if the
//! result is wrong.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use tpt_matrix::{
    BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Instance, Resource,
    ShaderModule, StorageBuffer, submit,
};

const N: usize = 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    let start = Instant::now();

    let instance = Instance::new("startup-compare").expect("instance");
    let adapter = instance.select_adapter().expect("adapter");
    let device = instance.create_device(&adapter).expect("device");

    let a: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let b: Vec<f32> = (0..N).map(|i| 2.0 * i as f32).collect();
    let mut buf_a = StorageBuffer::new(&device, (N * 4) as u64).expect("a");
    let mut buf_b = StorageBuffer::new(&device, (N * 4) as u64).expect("b");
    let buf_c = StorageBuffer::new(&device, (N * 4) as u64).expect("c");
    buf_a.write_f32(&a).expect("write a");
    buf_b.write_f32(&b).expect("write b");

    let shader = ShaderModule::from_spirv(&device, tpt_matrix::shaders::ADD_ARRAYS_SPIRV)
        .expect("shader");
    let bindings = [BindingKind::StorageBuffer; 3];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings).expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&buf_a),
            Resource::StorageBuffer(&buf_b),
            Resource::StorageBuffer(&buf_c),
        ],
    )
    .expect("set");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("command buffer");
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        Ok(())
    })
    .expect("record");
    let fence = Fence::new(&device).expect("fence");
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
    fence.wait(TIMEOUT).expect("wait");

    let mut out = vec![0f32; N];
    buf_c.read_f32(&mut out).expect("read");
    let elapsed = start.elapsed();

    for i in 0..N {
        if out[i] != a[i] + b[i] {
            eprintln!("wrong result at {i}: {} != {}", out[i], a[i] + b[i]);
            return ExitCode::FAILURE;
        }
    }
    println!("{}", elapsed.as_micros());
    eprintln!("adapter: {}", adapter.name());
    ExitCode::SUCCESS
}
