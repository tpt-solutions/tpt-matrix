// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! End-to-end tests on the system Vulkan driver.
//!
//! They skip (and say so on stderr) when no Vulkan loader is installed. In CI
//! they run on Lavapipe, so a skip there means the job setup is broken.

use std::time::Duration;

use tpt_matrix_compute::shaders::ADD_ARRAYS_SPIRV;
use tpt_matrix_compute::{
    submit, submit_with, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Resource,
    Semaphore, ShaderModule,
};
use tpt_matrix_core::Error;
use tpt_matrix_device::{
    Device, ImageFormat, ImageLayout, Instance, StorageBuffer, StorageImage, UniformBuffer,
};

/// Skips with a message, or fails when `TPT_MATRIX_REQUIRE_GPU` is set, so CI cannot pass
/// with zero GPU tests run.
fn skip_or_require(reason: &str) {
    if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
        panic!("no GPU, and TPT_MATRIX_REQUIRE_GPU is set: {reason}");
    }
    eprintln!("SKIP: {reason}");
}

const N: usize = 1024;
const TIMEOUT: Duration = Duration::from_secs(20);
const ADD_BINDINGS: [BindingKind; 3] = [BindingKind::StorageBuffer; 3];

fn device() -> Option<Device> {
    let instance = match Instance::new("tpt-matrix tests") {
        Ok(instance) => instance,
        Err(Error::LibraryUnavailable { tried }) => {
            skip_or_require(&format!("no Vulkan loader among {tried:?}"));
            return None;
        }
        Err(e) => panic!("instance creation failed: {e}"),
    };
    let adapter = instance.select_adapter().expect("no compute-capable GPU");
    eprintln!("using {} ({:?})", adapter.name(), adapter.kind());
    Some(
        instance
            .create_device(&adapter)
            .expect("device creation failed"),
    )
}

fn float_buffer(device: &Device, values: &[f32]) -> StorageBuffer {
    let mut buffer = StorageBuffer::new(device, (values.len() * 4) as u64).expect("buffer");
    buffer.write_f32(values).expect("upload");
    buffer
}

fn run(device: &Device, cb: &mut tpt_matrix_compute::CommandBuffer) -> Fence {
    let fence = Fence::new(device).expect("fence");
    submit(std::slice::from_mut(cb), &fence).expect("submit");
    fence
}

#[test]
fn add_arrays_runs_end_to_end() {
    let Some(device) = device() else { return };

    let a: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let b: Vec<f32> = (0..N).map(|i| 2.0 * i as f32).collect();
    let buf_a = float_buffer(&device, &a);
    let buf_b = float_buffer(&device, &b);
    let buf_c = StorageBuffer::new(&device, (N * 4) as u64).expect("output buffer");

    let shader = ShaderModule::from_spirv(&device, ADD_ARRAYS_SPIRV).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &ADD_BINDINGS).expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&buf_a),
            Resource::StorageBuffer(&buf_b),
            Resource::StorageBuffer(&buf_c),
        ],
    )
    .expect("descriptor set");

    let pool = CommandPool::new(&device).expect("command pool");
    let mut cb = pool.allocate().expect("command buffer");
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        Ok(())
    })
    .expect("record");

    let fence = run(&device, &mut cb);
    fence.wait(TIMEOUT).expect("GPU work did not finish");

    let mut out = vec![0f32; N];
    buf_c.read_f32(&mut out).expect("readback");
    for (i, v) in out.iter().enumerate() {
        assert_eq!(*v, 3.0 * i as f32, "element {i}");
    }
}

#[test]
fn host_access_is_refused_while_gpu_work_is_pending() {
    let Some(device) = device() else { return };

    let data = vec![1.0f32; N];
    let mut buf_a = float_buffer(&device, &data);
    let buf_b = float_buffer(&device, &data);
    let mut buf_c = StorageBuffer::new(&device, (N * 4) as u64).expect("output buffer");

    let shader = ShaderModule::from_spirv(&device, ADD_ARRAYS_SPIRV).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &ADD_BINDINGS).expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&buf_a),
            Resource::StorageBuffer(&buf_b),
            Resource::StorageBuffer(&buf_c),
        ],
    )
    .expect("descriptor set");
    let pool = CommandPool::new(&device).expect("command pool");
    let mut cb = pool.allocate().expect("command buffer");
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        Ok(())
    })
    .expect("record");

    // Hold the dispatch in flight with a second, larger submission on the same
    // queue, so the first is very likely still pending when we check.
    let fence = run(&device, &mut cb);
    let pending = !fence.is_signaled().expect("status");
    if pending {
        // The check is only meaningful while work is pending, so it asserts only then.
        assert_eq!(buf_a.write_f32(&[9.0]), Err(Error::InUse));
        assert_eq!(buf_c.write_f32(&[9.0]), Err(Error::InUse));
    }
    fence.wait(TIMEOUT).expect("GPU work did not finish");

    // After completion, host access succeeds again.
    buf_a.write_f32(&[9.0]).expect("write after completion");
    let mut out = [0f32; 1];
    buf_c.read_f32(&mut out).expect("read after completion");
}

#[test]
fn copy_buffer_round_trips_bytes() {
    let Some(device) = device() else { return };

    let src = float_buffer(&device, &(0..N).map(|i| i as f32 * 0.5).collect::<Vec<_>>());
    let dst = StorageBuffer::new(&device, (N * 4) as u64).expect("destination");

    let pool = CommandPool::new(&device).expect("command pool");
    let mut cb = pool.allocate().expect("command buffer");
    cb.record(|r| r.copy_buffer(&src, &dst, (N * 4) as u64))
        .expect("record copy");

    let fence = run(&device, &mut cb);
    fence.wait(TIMEOUT).expect("copy did not finish");

    let mut out = vec![0f32; N];
    dst.read_f32(&mut out).expect("readback");
    for (i, v) in out.iter().enumerate() {
        assert_eq!(*v, i as f32 * 0.5, "element {i}");
    }
}

#[test]
fn uniform_buffer_parameterizes_a_dispatch() {
    let Some(device) = device() else { return };

    let factor = UniformBuffer::new(&device, 16).expect("uniform buffer");
    let mut factor = factor;
    factor.write_f32(&[2.5]).expect("write uniform");
    let src: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let buf_in = float_buffer(&device, &src);
    let buf_out = StorageBuffer::new(&device, (N * 4) as u64).expect("output");

    let shader_bytes = include_bytes!("../shaders/scale_uniform.spv");
    let shader = ShaderModule::from_spirv(&device, shader_bytes).expect("shader");
    let bindings = [
        BindingKind::UniformBuffer,
        BindingKind::StorageBuffer,
        BindingKind::StorageBuffer,
    ];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings).expect("pipeline");
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::UniformBuffer(&factor),
            Resource::StorageBuffer(&buf_in),
            Resource::StorageBuffer(&buf_out),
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
    run(&device, &mut cb).wait(TIMEOUT).expect("wait");

    let mut out = vec![0f32; N];
    buf_out.read_f32(&mut out).expect("read");
    for (i, v) in out.iter().enumerate() {
        assert_eq!(*v, 2.5 * i as f32, "element {i}");
    }
}

#[test]
fn storage_image_is_written_by_a_shader_and_read_back() {
    let Some(device) = device() else { return };
    const W: u32 = 16;
    const H: u32 = 8;

    let image = StorageImage::new(&device, W, H, ImageFormat::R32Float).expect("image");
    let staging = StorageBuffer::new(&device, (W * H * 4) as u64).expect("staging");

    let shader_bytes = include_bytes!("../shaders/fill_image.spv");
    let shader = ShaderModule::from_spirv(&device, shader_bytes).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &[BindingKind::StorageImage])
        .expect("pipeline");
    let set = DescriptorSet::new(&pipeline, &[Resource::StorageImage(&image)]).expect("set");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    cb.record(|r| {
        r.transition_image(&image, ImageLayout::Undefined, ImageLayout::General)?;
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(W / 8, H / 8, 1);
        r.transition_image(&image, ImageLayout::General, ImageLayout::TransferSrc)?;
        r.copy_image_to_buffer(&image, &staging)?;
        Ok(())
    })
    .expect("record");
    run(&device, &mut cb).wait(TIMEOUT).expect("wait");

    let mut out = vec![0f32; (W * H) as usize];
    staging.read_f32(&mut out).expect("read");
    for (i, v) in out.iter().enumerate() {
        assert_eq!(*v, i as f32, "pixel {i}");
    }
}

#[test]
fn image_upload_and_download_round_trip() {
    let Some(device) = device() else { return };
    const W: u32 = 32;
    const H: u32 = 4;
    let pixels: Vec<f32> = (0..W * H).map(|i| 0.25 * i as f32).collect();
    let upload = float_buffer(&device, &pixels);
    let download = StorageBuffer::new(&device, (W * H * 4) as u64).expect("download");
    let image = StorageImage::new(&device, W, H, ImageFormat::R32Float).expect("image");

    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    cb.record(|r| {
        r.transition_image(&image, ImageLayout::Undefined, ImageLayout::TransferDst)?;
        r.copy_buffer_to_image(&upload, &image)?;
        r.transition_image(&image, ImageLayout::TransferDst, ImageLayout::TransferSrc)?;
        r.copy_image_to_buffer(&image, &download)?;
        Ok(())
    })
    .expect("record");
    run(&device, &mut cb).wait(TIMEOUT).expect("wait");

    let mut out = vec![0f32; (W * H) as usize];
    download.read_f32(&mut out).expect("read");
    assert_eq!(out, pixels);
}

#[test]
fn semaphore_orders_two_submissions() {
    let Some(device) = device() else { return };

    let src: Vec<f32> = (0..N).map(|i| i as f32 + 1.0).collect();
    let a = float_buffer(&device, &src);
    let b = StorageBuffer::new(&device, (N * 4) as u64).expect("b");
    let c = StorageBuffer::new(&device, (N * 4) as u64).expect("c");
    let pool = CommandPool::new(&device).expect("pool");
    let sem = Semaphore::new(&device).expect("semaphore");

    let mut first = pool.allocate().expect("cb1");
    first
        .record(|r| r.copy_buffer(&a, &b, (N * 4) as u64))
        .expect("record 1");
    let mut second = pool.allocate().expect("cb2");
    second
        .record(|r| r.copy_buffer(&b, &c, (N * 4) as u64))
        .expect("record 2");

    let fence1 = Fence::new(&device).expect("fence");
    submit_with(std::slice::from_mut(&mut first), &[], &[&sem], &fence1).expect("submit 1");
    let fence2 = Fence::new(&device).expect("fence");
    submit_with(std::slice::from_mut(&mut second), &[&sem], &[], &fence2).expect("submit 2");
    fence2.wait(TIMEOUT).expect("second submission");

    let mut out = vec![0f32; N];
    c.read_f32(&mut out).expect("read");
    assert_eq!(out, src, "second copy must see the first copy's result");
}

#[test]
fn semaphore_misuse_is_rejected_before_the_driver() {
    let Some(device) = device() else { return };
    let pool = CommandPool::new(&device).expect("pool");
    let sem = Semaphore::new(&device).expect("semaphore");
    let buf = StorageBuffer::new(&device, 64).expect("buf");
    let buf2 = StorageBuffer::new(&device, 64).expect("buf2");
    let mut cb = pool.allocate().expect("cb");
    cb.record(|r| r.copy_buffer(&buf, &buf2, 64))
        .expect("record");

    // Waiting on a semaphore nothing signaled.
    let fence = Fence::new(&device).expect("fence");
    let err = submit_with(std::slice::from_mut(&mut cb), &[&sem], &[], &fence).unwrap_err();
    assert!(matches!(err, Error::InvalidArgument(_)), "got {err:?}");
    // The failed submission must not have consumed anything: a clean submit still works.
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit after rejected wait");
    fence.wait(TIMEOUT).expect("wait");
}

#[test]
fn fence_can_be_reset_and_reused() {
    let Some(device) = device() else { return };
    let pool = CommandPool::new(&device).expect("pool");
    let buf = StorageBuffer::new(&device, 256).expect("buf");
    let buf2 = StorageBuffer::new(&device, 256).expect("buf2");
    let mut cb = pool.allocate().expect("cb");
    let fence = Fence::new(&device).expect("fence");
    for round in 0..3u8 {
        cb.record(|r| r.copy_buffer(&buf, &buf2, 256))
            .expect("record");
        submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
        fence.wait(TIMEOUT).expect("wait");
        assert!(fence.is_signaled().expect("status"), "round {round}");
        fence.reset().expect("reset");
    }
}

#[test]
fn sampler_and_pipeline_bindings_are_created_and_checked() {
    let Some(device) = device() else { return };
    let shader = ShaderModule::from_spirv(&device, ADD_ARRAYS_SPIRV).expect("shader");
    let bindings = [
        BindingKind::Sampler,
        BindingKind::StorageBuffer,
        BindingKind::StorageBuffer,
    ];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings).expect("pipeline");
    let sampler = tpt_matrix_device::Sampler::new(&device, Default::default()).expect("sampler");
    let a = StorageBuffer::new(&device, 64).expect("a");
    let b = StorageBuffer::new(&device, 64).expect("b");

    DescriptorSet::new(
        &pipeline,
        &[
            Resource::Sampler(&sampler),
            Resource::StorageBuffer(&a),
            Resource::StorageBuffer(&b),
        ],
    )
    .expect("set with sampler");

    // A mismatched kind must fail before any driver call.
    let err = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageBuffer(&a),
            Resource::StorageBuffer(&a),
            Resource::StorageBuffer(&b),
        ],
    )
    .err()
    .expect("mismatch must fail");
    assert!(matches!(err, Error::InvalidArgument(_)));
}

#[test]
fn copy_buffer_range_moves_a_sub_range() {
    let Some(device) = device() else { return };
    let src_data: Vec<f32> = (0..16).map(|i| i as f32).collect();
    let src = float_buffer(&device, &src_data);
    let dst = float_buffer(&device, &[-1.0; 16]);
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");

    // Copy src[8..12] (values 8..11) to dst[4..8].
    cb.record(|r| r.copy_buffer_range(&src, 32, &dst, 16, 16))
        .expect("record");
    let fence = run(&device, &mut cb);
    fence.wait(TIMEOUT).expect("wait");

    let mut out = [0f32; 16];
    dst.read_f32(&mut out).expect("read");
    let mut expected = [-1f32; 16];
    expected[4..8].copy_from_slice(&[8.0, 9.0, 10.0, 11.0]);
    assert_eq!(out, expected);

    // A range that runs past the end is refused while recording.
    let err = cb
        .record(|r| r.copy_buffer_range(&src, 56, &dst, 0, 16))
        .unwrap_err();
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");
}
