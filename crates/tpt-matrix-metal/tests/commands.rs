// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! The DX12-shaped command API on Metal: pipelines, descriptor sets, recording, submit and
//! fences. macOS only. Returns early when there is no Metal device, unless
//! `TPT_MATRIX_REQUIRE_GPU` is set.
#![cfg(target_os = "macos")]

use std::time::Duration;

use tpt_matrix_metal::{
    submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Device, Error, Fence,
    Resource, ShaderModule, StorageBuffer, UniformBuffer, ADD_ARRAYS_MSL, SCALE_UNIFORM_MSL,
};

const N: usize = 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

fn device() -> Option<Device> {
    match Device::system_default() {
        Ok(device) => Some(device),
        Err(err) => {
            if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
                panic!("no Metal device, and TPT_MATRIX_REQUIRE_GPU is set: {err}");
            }
            eprintln!("skipping: no Metal device ({err})");
            None
        }
    }
}

fn buffer(device: &Device, values: &[f32]) -> StorageBuffer {
    let mut b = StorageBuffer::new(device, (values.len() * 4) as u64).expect("buffer");
    b.write_f32(values).expect("write");
    b
}

#[test]
fn add_arrays_through_the_command_api() {
    let Some(device) = device() else { return };
    let a: Vec<f32> = (0..N).map(|i| i as f32 * 0.25).collect();
    let b: Vec<f32> = (0..N).map(|i| 100.0 - i as f32).collect();
    let (ba, bb) = (buffer(&device, &a), buffer(&device, &b));
    let bc = StorageBuffer::new(&device, (N * 4) as u64).expect("output");

    let shader = ShaderModule::from_msl(&device, ADD_ARRAYS_MSL).expect("shader");
    let kinds = [BindingKind::StorageBuffer; 3];
    let pipeline = ComputePipeline::new(&device, &shader, "add_arrays", &kinds).expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&ba),
            Resource::StorageBuffer(&bb),
            Resource::StorageBuffer(&bc),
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
    bc.read_f32(&mut out).expect("read");
    for i in 0..N {
        assert_eq!(out[i], a[i] + b[i], "index {i}");
    }
}

#[test]
fn scale_with_a_uniform_and_a_copy_in_one_buffer() {
    let Some(device) = device() else { return };
    let input: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let mut params = UniformBuffer::new(&device, 16).expect("uniform");
    params.write_f32(&[3.0]).expect("write factor");
    let src = buffer(&device, &input);
    let dst = StorageBuffer::new(&device, (N * 4) as u64).expect("dst");
    let copy_dst = StorageBuffer::new(&device, (N * 4) as u64).expect("copy dst");

    let shader = ShaderModule::from_msl(&device, SCALE_UNIFORM_MSL).expect("shader");
    let kinds = [
        BindingKind::UniformBuffer,
        BindingKind::StorageBuffer,
        BindingKind::StorageBuffer,
    ];
    let pipeline =
        ComputePipeline::new(&device, &shader, "scale_uniform", &kinds).expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::UniformBuffer(&params),
            Resource::StorageBuffer(&src),
            Resource::StorageBuffer(&dst),
        ],
    )
    .expect("set");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("command buffer");
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        // Same command buffer: the copy runs after the kernel, in recording order.
        r.copy_buffer(&dst, &copy_dst, (N * 4) as u64)?;
        Ok(())
    })
    .expect("record");

    let fence = Fence::new(&device).expect("fence");
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
    fence.wait(TIMEOUT).expect("wait");

    let mut out = vec![0f32; N];
    copy_dst.read_f32(&mut out).expect("read");
    for i in 0..N {
        assert_eq!(out[i], input[i] * 3.0, "index {i}");
    }
}

#[test]
fn descriptor_sets_are_checked_against_their_pipeline() {
    let Some(device) = device() else { return };
    let shader = ShaderModule::from_msl(&device, ADD_ARRAYS_MSL).expect("shader");
    let kinds = [BindingKind::StorageBuffer; 3];
    let p1 = ComputePipeline::new(&device, &shader, "add_arrays", &kinds).expect("p1");
    let p2 = ComputePipeline::new(&device, &shader, "add_arrays", &kinds).expect("p2");
    let b = StorageBuffer::new(&device, (N * 4) as u64).expect("buffer");
    let set = DescriptorSet::new(
        &p1,
        &[
            Resource::StorageBuffer(&b),
            Resource::StorageBuffer(&b),
            Resource::StorageBuffer(&b),
        ],
    )
    .expect("set");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("command buffer");
    let result = cb.record(|r| {
        r.bind_pipeline(&p2);
        r.bind_descriptor_set(&p2, &set)
    });
    assert!(matches!(result, Err(Error::InvalidArgument(_))));
}

#[test]
fn wrong_resource_kinds_are_rejected() {
    let Some(device) = device() else { return };
    let shader = ShaderModule::from_msl(&device, ADD_ARRAYS_MSL).expect("shader");
    let kinds = [BindingKind::StorageBuffer; 3];
    let pipeline = ComputePipeline::new(&device, &shader, "add_arrays", &kinds).expect("pipeline");
    let uniform = UniformBuffer::new(&device, 16).expect("uniform");
    let b = StorageBuffer::new(&device, (N * 4) as u64).expect("buffer");
    let err = DescriptorSet::new(
        &pipeline,
        &[
            Resource::UniformBuffer(&uniform),
            Resource::StorageBuffer(&b),
            Resource::StorageBuffer(&b),
        ],
    )
    .err()
    .expect("kind mismatch");
    assert!(matches!(err, Error::InvalidArgument(_)));
}

#[test]
fn dispatch_without_a_pipeline_fails_at_submit() {
    let Some(device) = device() else { return };
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("command buffer");
    cb.record(|r| {
        r.dispatch(1, 1, 1);
        Ok(())
    })
    .expect("record");
    let fence = Fence::new(&device).expect("fence");
    let err = submit(std::slice::from_mut(&mut cb), &fence).expect_err("no pipeline");
    assert!(matches!(err, Error::InvalidArgument(_)));
}

#[test]
fn waiting_on_a_never_submitted_fence_is_an_error() {
    let Some(device) = device() else { return };
    let fence = Fence::new(&device).expect("fence");
    let err = fence
        .wait(Duration::from_millis(1))
        .expect_err("nothing submitted");
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");
    assert!(
        fence.is_signaled().expect("status"),
        "an unsubmitted fence reads as signaled"
    );
}

#[test]
fn copy_past_the_end_is_rejected_while_recording() {
    let Some(device) = device() else { return };
    let small = StorageBuffer::new(&device, 16).expect("small");
    let big = StorageBuffer::new(&device, 64).expect("big");
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("command buffer");
    let result = cb.record(|r| r.copy_buffer(&big, &small, 32));
    assert!(matches!(result, Err(Error::InvalidArgument(_))));
}
