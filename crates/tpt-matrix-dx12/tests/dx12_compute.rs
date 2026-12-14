// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! GPU tests for the Direct3D 12 backend. Each test skips, with a message, when no
//! D3D12 device is available.
#![cfg(windows)]

use std::time::Duration;

use tpt_matrix_core::Error;
use tpt_matrix_dx12::{
    shaders, submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Device, Fence,
    Instance, Resource, ShaderModule, StorageBuffer, UniformBuffer,
};

const TIMEOUT: Duration = Duration::from_secs(10);
const N: usize = 1024;

fn device() -> Option<Device> {
    let instance = Instance::new("dx12 tests").ok()?;
    let adapter = instance.select_adapter().ok()?;
    match instance.create_device(&adapter) {
        Ok(device) => Some(device),
        Err(e) => {
            eprintln!("skipping: no D3D12 device ({e})");
            None
        }
    }
}

fn bytes_of(n: usize) -> u64 {
    (n * 4) as u64
}

#[test]
fn add_arrays_end_to_end() {
    let Some(device) = device() else { return };
    let mut a = StorageBuffer::new(&device, bytes_of(N)).expect("a");
    let mut b = StorageBuffer::new(&device, bytes_of(N)).expect("b");
    let c = StorageBuffer::new(&device, bytes_of(N)).expect("c");
    let a_data: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let b_data: Vec<f32> = (0..N).map(|i| (3 * i) as f32 * 0.5).collect();
    a.write_f32(&a_data).expect("write a");
    b.write_f32(&b_data).expect("write b");

    let shader = ShaderModule::from_dxil(&device, shaders::ADD_ARRAYS_DXIL).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &[BindingKind::StorageBuffer; 3])
        .expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&a),
            Resource::StorageBuffer(&b),
            Resource::StorageBuffer(&c),
        ],
    )
    .expect("set");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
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
    c.read_f32(&mut out).expect("read");
    for i in 0..N {
        assert_eq!(out[i], a_data[i] + b_data[i], "element {i}");
    }
}

#[test]
fn uniform_buffer_scales_an_array() {
    let Some(device) = device() else { return };
    let mut params = UniformBuffer::new(&device, 16).expect("uniform");
    let mut input = StorageBuffer::new(&device, bytes_of(N)).expect("input");
    let output = StorageBuffer::new(&device, bytes_of(N)).expect("output");
    params.write_f32(&[2.5]).expect("write factor");
    let src: Vec<f32> = (0..N).map(|i| i as f32 - 100.0).collect();
    input.write_f32(&src).expect("write input");

    let shader = ShaderModule::from_dxil(&device, shaders::SCALE_UNIFORM_DXIL).expect("shader");
    let bindings = [
        BindingKind::UniformBuffer,
        BindingKind::StorageBuffer,
        BindingKind::StorageBuffer,
    ];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings).expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::UniformBuffer(&params),
            Resource::StorageBuffer(&input),
            Resource::StorageBuffer(&output),
        ],
    )
    .expect("set");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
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
    output.read_f32(&mut out).expect("read");
    for i in 0..N {
        assert_eq!(out[i], src[i] * 2.5, "element {i}");
    }
}

#[test]
fn host_access_is_refused_while_the_gpu_uses_the_buffer() {
    let Some(device) = device() else { return };
    let mut a = StorageBuffer::new(&device, bytes_of(N)).expect("a");
    let b = StorageBuffer::new(&device, bytes_of(N)).expect("b");
    let c = StorageBuffer::new(&device, bytes_of(N)).expect("c");
    a.write_f32(&vec![1.0; N]).expect("write");

    let shader = ShaderModule::from_dxil(&device, shaders::ADD_ARRAYS_DXIL).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &[BindingKind::StorageBuffer; 3])
        .expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&a),
            Resource::StorageBuffer(&b),
            Resource::StorageBuffer(&c),
        ],
    )
    .expect("set");
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        Ok(())
    })
    .expect("record");
    let fence = Fence::new(&device).expect("fence");
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit");

    // The GPU may already be done, so the refusal is only required while it is pending.
    let pending = !fence.is_signaled().expect("query");
    let result = a.write_f32(&[2.0; N]);
    if pending {
        assert!(
            matches!(result, Err(Error::InUse)),
            "expected InUse while pending, got {result:?}"
        );
    }
    fence.wait(TIMEOUT).expect("wait");
    a.write_f32(&[2.0; N])
        .expect("write after the fence signals");
}

#[test]
fn copy_buffer_round_trip() {
    let Some(device) = device() else { return };
    let mut src = StorageBuffer::new(&device, bytes_of(N)).expect("src");
    let dst = StorageBuffer::new(&device, bytes_of(N)).expect("dst");
    let data: Vec<f32> = (0..N).map(|i| (i as f32).sqrt()).collect();
    src.write_f32(&data).expect("write");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    cb.record(|r| r.copy_buffer(&src, &dst, bytes_of(N)))
        .expect("record");
    let fence = Fence::new(&device).expect("fence");
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
    fence.wait(TIMEOUT).expect("wait");

    let mut out = vec![0f32; N];
    dst.read_f32(&mut out).expect("read");
    assert_eq!(out, data);
}

#[test]
fn bindings_are_validated() {
    let Some(device) = device() else { return };
    let buffer = StorageBuffer::new(&device, bytes_of(N)).expect("buffer");
    let uniform = UniformBuffer::new(&device, 16).expect("uniform");
    let shader = ShaderModule::from_dxil(&device, shaders::ADD_ARRAYS_DXIL).expect("shader");

    // Image and sampler bindings are not implemented yet.
    let unsupported = ComputePipeline::new(&device, &shader, "main", &[BindingKind::StorageImage]);
    assert!(
        matches!(unsupported, Err(Error::Unsupported(_))),
        "image binding was not rejected"
    );

    // scale_uniform.dxil takes (uniform, storage, storage). The driver checks that the root
    // signature matches the shader, so the pipeline is built with the same three bindings.
    let scale = ShaderModule::from_dxil(&device, shaders::SCALE_UNIFORM_DXIL).expect("shader");
    let bindings = [
        BindingKind::UniformBuffer,
        BindingKind::StorageBuffer,
        BindingKind::StorageBuffer,
    ];
    let pipeline = ComputePipeline::new(&device, &scale, "main", &bindings).expect("pipeline");
    let count = DescriptorSet::new(&pipeline, &[Resource::UniformBuffer(&uniform)]);
    assert!(
        matches!(count, Err(Error::InvalidArgument(_))),
        "wrong count accepted"
    );
    let kind = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&buffer),
            Resource::StorageBuffer(&buffer),
            Resource::StorageBuffer(&buffer),
        ],
    );
    assert!(
        matches!(kind, Err(Error::InvalidArgument(_))),
        "wrong kind accepted"
    );

    let not_dxil = ShaderModule::from_dxil(&device, &[0u8; 64]);
    assert!(
        matches!(not_dxil, Err(Error::InvalidArgument(_))),
        "garbage accepted as DXIL"
    );
}
