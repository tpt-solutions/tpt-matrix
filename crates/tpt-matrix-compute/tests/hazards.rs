// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Recording-time hazard checks on the Vulkan backend, and the fence rule for
//! never-submitted fences. Each test skips without a Vulkan loader, or fails when
//! `TPT_MATRIX_REQUIRE_GPU` is set.

use std::time::Duration;

use tpt_matrix_compute::shaders::ADD_ARRAYS_SPIRV;
use tpt_matrix_compute::{
    submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Resource, ShaderModule,
};
use tpt_matrix_core::Error;
use tpt_matrix_device::{Device, Instance, StorageBuffer};

const N: usize = 1024;
const TIMEOUT: Duration = Duration::from_secs(20);
const ADD_BINDINGS: [BindingKind; 3] = [BindingKind::StorageBuffer; 3];

fn skip_or_require(reason: &str) {
    if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
        panic!("no GPU, and TPT_MATRIX_REQUIRE_GPU is set: {reason}");
    }
    eprintln!("SKIP: {reason}");
}

fn device() -> Option<Device> {
    let instance = match Instance::new("tpt-matrix hazard tests") {
        Ok(instance) => instance,
        Err(Error::LibraryUnavailable { tried }) => {
            skip_or_require(&format!("no Vulkan loader among {tried:?}"));
            return None;
        }
        Err(e) => panic!("instance creation failed: {e}"),
    };
    let adapter = instance.select_adapter().expect("no compute-capable GPU");
    Some(instance.create_device(&adapter).expect("device"))
}

fn buffer(device: &Device, values: &[f32]) -> StorageBuffer {
    let mut b = StorageBuffer::new(device, (values.len() * 4) as u64).expect("buffer");
    b.write_f32(values).expect("upload");
    b
}

fn zeros(device: &Device) -> StorageBuffer {
    buffer(device, &vec![0.0; N])
}

#[test]
fn copy_after_dispatch_without_barrier_is_refused() {
    let Some(device) = device() else { return };
    let a = buffer(&device, &vec![1.0; N]);
    let b = buffer(&device, &vec![2.0; N]);
    let c = zeros(&device);
    let d = zeros(&device);

    let shader = ShaderModule::from_spirv(&device, ADD_ARRAYS_SPIRV).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &ADD_BINDINGS).expect("pipeline");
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

    // The shader writes `c`, then a copy reads `c` with no barrier between them.
    let result = cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        r.copy_buffer(&c, &d, (N * 4) as u64)
    });
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "expected a hazard error, got {result:?}"
    );

    // The same recording succeeds once a ComputeToTransfer barrier orders the two.
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        r.barrier(tpt_matrix_compute::Barrier::ComputeToTransfer);
        r.copy_buffer(&c, &d, (N * 4) as u64)
    })
    .expect("ordered recording");

    let fence = Fence::new(&device).expect("fence");
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
    fence.wait(TIMEOUT).expect("GPU work did not finish");
    let mut out = vec![0f32; N];
    d.read_f32(&mut out).expect("readback");
    assert!(
        out.iter().all(|&v| v == 3.0),
        "copy must see the shader result"
    );
}

#[test]
fn dispatch_after_copy_without_barrier_is_refused() {
    let Some(device) = device() else { return };
    let a = buffer(&device, &vec![1.0; N]);
    let b = zeros(&device);
    let c = zeros(&device);

    let shader = ShaderModule::from_spirv(&device, ADD_ARRAYS_SPIRV).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &ADD_BINDINGS).expect("pipeline");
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

    // A copy writes `b`, which the shader then reads, with no TransferToCompute barrier.
    let result = cb.record(|r| {
        r.copy_buffer(&a, &b, (N * 4) as u64)?;
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        Ok(())
    });
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "expected a hazard error, got {result:?}"
    );

    cb.record(|r| {
        r.copy_buffer(&a, &b, (N * 4) as u64)?;
        r.barrier(tpt_matrix_compute::Barrier::TransferToCompute);
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        Ok(())
    })
    .expect("ordered recording");
}

#[test]
fn copy_to_the_same_buffer_is_refused() {
    let Some(device) = device() else { return };
    let a = zeros(&device);
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    let result = cb.record(|r| r.copy_buffer(&a, &a, (N * 4) as u64));
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "expected InvalidArgument, got {result:?}"
    );
}

#[test]
fn waiting_on_a_never_submitted_fence_is_an_error() {
    let Some(device) = device() else { return };
    let fence = Fence::new(&device).expect("fence");
    assert!(
        matches!(fence.wait(TIMEOUT), Err(Error::InvalidArgument(_))),
        "a fence that was never submitted must not wait"
    );
}
