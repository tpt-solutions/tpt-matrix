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

    // The GPU may finish at any moment, so the write may legitimately race with completion.
    // The invariant is: the only error allowed is InUse, and a write that succeeds must
    // have happened after the GPU finished (completion never goes backwards).
    match a.write_f32(&[2.0; N]) {
        Err(Error::InUse) => {}
        Ok(()) => assert!(
            fence.is_signaled().expect("query"),
            "a write succeeded while the GPU was still using the buffer"
        ),
        Err(other) => panic!("unexpected error while the GPU uses the buffer: {other:?}"),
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

#[test]
fn oversized_allocation_fails_with_an_error() {
    let Some(device) = device() else { return };
    // 1 TiB is far beyond device memory. The driver must refuse it with an error, not crash.
    let result = StorageBuffer::new(&device, 1 << 40);
    assert!(result.is_err(), "a 1 TiB buffer was created");
}

#[test]
fn random_bytes_never_panic_the_dxil_check() {
    let Some(device) = device() else { return };
    // Deterministic pseudo-random inputs. Each one must produce a result, never a panic.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for round in 0..2000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let len = (state % 96) as usize;
        let mut bytes: Vec<u8> = (0..len).map(|i| (state >> ((i % 8) * 8)) as u8).collect();
        if round % 2 == 0 && bytes.len() >= 4 {
            bytes[..4].copy_from_slice(b"DXBC");
        }
        let _ = ShaderModule::from_dxil(&device, &bytes);
    }
}

#[test]
fn allocation_size_is_checked_before_the_driver_sees_it() {
    let Some(device) = device() else { return };
    // Small sizes must be accepted. A size the runtime cannot hold must be refused up front,
    // without a driver call that could remove the device.
    assert!(StorageBuffer::new(&device, 4096).is_ok());
    assert!(matches!(
        StorageBuffer::new(&device, 1 << 40),
        Err(Error::AllocationFailed { .. })
    ));
    // The device must still be usable afterwards.
    assert!(StorageBuffer::new(&device, 4096).is_ok());
}
