// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Semaphores ordering two submissions on the Metal queue. macOS only. Returns early when there
//! is no Metal device, unless `TPT_MATRIX_REQUIRE_GPU` is set.
#![cfg(target_os = "macos")]

use std::time::Duration;

use tpt_matrix_metal::{
    submit, submit_with, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Device, Error,
    Fence, Resource, Semaphore, ShaderModule, StorageBuffer, UniformBuffer, ADD_ARRAYS_MSL,
    SCALE_UNIFORM_MSL,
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

#[test]
fn a_semaphore_orders_two_submissions() {
    let Some(device) = device() else { return };
    let a: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let mut ba = StorageBuffer::new(&device, (N * 4) as u64).expect("a");
    ba.write_f32(&a).expect("write a");
    let mut bb = StorageBuffer::new(&device, (N * 4) as u64).expect("b");
    bb.write_f32(&vec![1.0; N]).expect("write b");
    let bc = StorageBuffer::new(&device, (N * 4) as u64).expect("c");
    let bd = StorageBuffer::new(&device, (N * 4) as u64).expect("d");

    // First submission: c = a + b, signal the semaphore.
    let add = ShaderModule::from_msl(&device, ADD_ARRAYS_MSL).expect("add shader");
    let add_kinds = [BindingKind::StorageBuffer; 3];
    let add_pipe = ComputePipeline::new(&device, &add, "add_arrays", &add_kinds).expect("pipe");
    let add_set = DescriptorSet::new(
        &add_pipe,
        &[
            Resource::StorageBuffer(&ba),
            Resource::StorageBuffer(&bb),
            Resource::StorageBuffer(&bc),
        ],
    )
    .expect("add set");

    // Second submission: d = c * 2, waits for the semaphore first.
    let scale = ShaderModule::from_msl(&device, SCALE_UNIFORM_MSL).expect("scale shader");
    let scale_kinds = [
        BindingKind::UniformBuffer,
        BindingKind::StorageBuffer,
        BindingKind::StorageBuffer,
    ];
    let scale_pipe =
        ComputePipeline::new(&device, &scale, "scale_uniform", &scale_kinds).expect("pipe");
    let mut params = UniformBuffer::new(&device, 16).expect("params");
    params.write_f32(&[2.0]).expect("factor");
    let scale_set = DescriptorSet::new(
        &scale_pipe,
        &[
            Resource::UniformBuffer(&params),
            Resource::StorageBuffer(&bc),
            Resource::StorageBuffer(&bd),
        ],
    )
    .expect("scale set");

    let pool = CommandPool::new(&device).expect("pool");
    let mut first = pool.allocate().expect("first");
    first
        .record(|r| {
            r.bind_pipeline(&add_pipe);
            r.bind_descriptor_set(&add_pipe, &add_set)?;
            r.dispatch((N / 64) as u32, 1, 1);
            Ok(())
        })
        .expect("record first");
    let mut second = pool.allocate().expect("second");
    second
        .record(|r| {
            r.bind_pipeline(&scale_pipe);
            r.bind_descriptor_set(&scale_pipe, &scale_set)?;
            r.dispatch((N / 64) as u32, 1, 1);
            Ok(())
        })
        .expect("record second");

    let sem = Semaphore::new(&device).expect("semaphore");
    let fence = Fence::new(&device).expect("fence");
    submit_with(std::slice::from_mut(&mut first), &[], &[&sem], &fence).expect("first submit");
    submit_with(std::slice::from_mut(&mut second), &[&sem], &[], &fence).expect("second submit");
    fence.wait(TIMEOUT).expect("wait");

    let mut out = vec![0f32; N];
    bd.read_f32(&mut out).expect("read");
    for i in 0..N {
        assert_eq!(out[i], (a[i] + 1.0) * 2.0, "index {i}");
    }
}

#[test]
fn semaphore_misuse_is_rejected_before_submission() {
    let Some(device) = device() else { return };
    let pool = CommandPool::new(&device).expect("pool");
    let fence = Fence::new(&device).expect("fence");
    let sem = Semaphore::new(&device).expect("semaphore");

    // Waiting on a semaphore that nothing signaled.
    let mut cb = pool.allocate().expect("cb");
    cb.record(|_| Ok(())).expect("record");
    let err = submit_with(std::slice::from_mut(&mut cb), &[&sem], &[], &fence)
        .expect_err("unsignaled wait");
    assert!(matches!(err, Error::InvalidArgument(_)));

    // Signaling twice without a wait in between.
    submit_with(std::slice::from_mut(&mut cb), &[], &[&sem], &fence).expect("first signal");
    let err = submit_with(std::slice::from_mut(&mut cb), &[], &[&sem], &fence)
        .expect_err("second signal");
    assert!(matches!(err, Error::InvalidArgument(_)));

    // A semaphore in both lists.
    let err = submit_with(std::slice::from_mut(&mut cb), &[&sem], &[&sem], &fence)
        .expect_err("wait and signal");
    assert!(matches!(err, Error::InvalidArgument(_)));
}

#[test]
fn no_command_buffers_is_an_error() {
    let Some(device) = device() else { return };
    let fence = Fence::new(&device).expect("fence");
    let err = submit(&mut [], &fence).expect_err("empty submission");
    assert!(matches!(err, Error::InvalidArgument(_)));
}
