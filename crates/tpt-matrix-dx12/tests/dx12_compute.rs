// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! GPU tests for the Direct3D 12 backend. Each test skips, with a message, when no
//! D3D12 device is available.
#![cfg(windows)]

use std::time::Duration;

use tpt_matrix_core::Error;
use tpt_matrix_dx12::{
    shaders, submit, submit_with, AddressMode, BindingKind, CommandPool, ComputePipeline,
    DescriptorSet, Device, Fence, Filter, ImageFormat, ImageLayout, Instance, Resource, Sampler,
    SamplerDesc, Semaphore, ShaderModule, StorageBuffer, StorageImage, UniformBuffer,
};

/// Skips with a message, or fails when `TPT_MATRIX_REQUIRE_GPU` is set, so CI cannot pass
/// with zero GPU tests run.
fn skip_or_require(reason: &str) {
    if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
        panic!("no GPU, and TPT_MATRIX_REQUIRE_GPU is set: {reason}");
    }
    eprintln!("SKIP: {reason}");
}

const TIMEOUT: Duration = Duration::from_secs(10);
const N: usize = 1024;

fn device() -> Option<Device> {
    let instance = match Instance::new("dx12 tests") {
        Ok(instance) => instance,
        Err(e) => {
            skip_or_require(&format!("no D3D12 runtime ({e})"));
            return None;
        }
    };
    let adapter = match instance.select_adapter() {
        Ok(adapter) => adapter,
        Err(e) => {
            skip_or_require(&format!("no D3D12 adapter ({e})"));
            return None;
        }
    };
    match instance.create_device(&adapter) {
        Ok(device) => Some(device),
        Err(e) => {
            skip_or_require(&format!("no D3D12 device ({e})"));
            None
        }
    }
}

fn bytes_of(n: usize) -> u64 {
    (n * 4) as u64
}

/// Finds an adapter whose storage buffers are written in place (unified and cache-coherent).
/// A hardware adapter without UMA is skipped. WARP is tried too, because it reports UMA.
/// The adapters seen, and the path each one takes, go to stderr for the CI log.
fn in_place_device() -> Option<Device> {
    let instance = Instance::new("dx12 tests").ok()?;
    for adapter in instance.adapters().ok()? {
        let Ok(device) = instance.create_device(&adapter) else {
            continue;
        };
        eprintln!(
            "adapter {:?} (software: {}): in-place storage = {}",
            adapter.name(),
            adapter.is_software(),
            device.uses_in_place_storage()
        );
        if device.uses_in_place_storage() {
            return Some(device);
        }
    }
    eprintln!("skipping: no adapter is unified and cache-coherent");
    None
}

#[test]
fn in_place_storage_round_trips_on_a_uma_adapter() {
    let Some(device) = in_place_device() else {
        return;
    };
    let mut buf = StorageBuffer::new(&device, bytes_of(N)).expect("buffer");
    let values: Vec<f32> = (0..N).map(|i| i as f32 * 0.25 - 7.0).collect();
    buf.write_f32(&values).expect("in-place write");
    let mut out = vec![0f32; N];
    buf.read_f32(&mut out).expect("read");
    assert_eq!(out, values);
    add_arrays_on(&device);
}

#[test]
fn add_arrays_end_to_end() {
    let Some(device) = device() else { return };
    add_arrays_on(&device);
}

fn add_arrays_on(device: &Device) {
    let mut a = StorageBuffer::new(device, bytes_of(N)).expect("a");
    let mut b = StorageBuffer::new(device, bytes_of(N)).expect("b");
    let c = StorageBuffer::new(device, bytes_of(N)).expect("c");
    let a_data: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let b_data: Vec<f32> = (0..N).map(|i| (3 * i) as f32 * 0.5).collect();
    a.write_f32(&a_data).expect("write a");
    b.write_f32(&b_data).expect("write b");

    let shader = ShaderModule::from_dxil(device, shaders::ADD_ARRAYS_DXIL).expect("shader");
    let pipeline = ComputePipeline::new(device, &shader, "main", &[BindingKind::StorageBuffer; 3])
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

    let pool = CommandPool::new(device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch((N / 64) as u32, 1, 1);
        Ok(())
    })
    .expect("record");
    let fence = Fence::new(device).expect("fence");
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

    // An image binding builds a pipeline: the table is written in the root signature. The
    // fill shader is the one that takes a single image.
    let fill = ShaderModule::from_dxil(&device, shaders::FILL_IMAGE_DXIL).expect("shader");
    ComputePipeline::new(&device, &fill, "main", &[BindingKind::StorageImage])
        .expect("image binding pipeline");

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
    match result {
        Err(Error::AllocationFailed { .. } | Error::OutOfDeviceMemory | Error::OutOfHostMemory) => {
        }
        Err(other) => panic!("expected an allocation error, got {other:?}"),
        Ok(_) => panic!("a 1 TiB buffer was created"),
    }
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

/// Records `record` into a new command buffer, submits it, and waits for it.
fn run(
    device: &Device,
    record: impl FnOnce(&mut tpt_matrix_dx12::Recorder<'_>) -> tpt_matrix_core::Result<()>,
) {
    let pool = CommandPool::new(device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    cb.record(record).expect("record");
    let fence = Fence::new(device).expect("fence");
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
    fence.wait(TIMEOUT).expect("wait");
}

/// Packed float pixels: a 64-pixel row is 256 bytes, which satisfies the copy alignment.
const IMG_W: u32 = 64;
const IMG_H: u32 = 8;

#[test]
fn storage_image_is_written_by_a_shader_and_read_back() {
    let Some(device) = device() else { return };
    let image = StorageImage::new(&device, IMG_W, IMG_H, ImageFormat::R32Float).expect("image");
    let staging = StorageBuffer::new(&device, bytes_of((IMG_W * IMG_H) as usize)).expect("staging");
    let shader = ShaderModule::from_dxil(&device, shaders::FILL_IMAGE_DXIL).expect("shader");
    let pipeline = ComputePipeline::new(&device, &shader, "main", &[BindingKind::StorageImage])
        .expect("pipeline");
    let set = DescriptorSet::new(&pipeline, &[Resource::StorageImage(&image)]).expect("set");

    run(&device, |r| {
        r.transition_image(&image, ImageLayout::Undefined, ImageLayout::General)?;
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(IMG_W / 8, IMG_H / 8, 1);
        r.transition_image(&image, ImageLayout::General, ImageLayout::TransferSrc)?;
        r.copy_image_to_buffer(&image, &staging)?;
        Ok(())
    });

    let mut out = vec![0f32; (IMG_W * IMG_H) as usize];
    staging.read_f32(&mut out).expect("read");
    for (i, v) in out.iter().enumerate() {
        assert_eq!(*v, i as f32, "pixel {i}");
    }
}

#[test]
fn image_upload_and_download_round_trip() {
    let Some(device) = device() else { return };
    let pixels: Vec<f32> = (0..IMG_W * IMG_H).map(|i| 0.25 * i as f32).collect();
    let mut upload = StorageBuffer::new(&device, bytes_of(pixels.len())).expect("upload");
    upload.write_f32(&pixels).expect("write");
    let download = StorageBuffer::new(&device, bytes_of(pixels.len())).expect("download");
    let image = StorageImage::new(&device, IMG_W, IMG_H, ImageFormat::R32Float).expect("image");

    run(&device, |r| {
        r.transition_image(&image, ImageLayout::Undefined, ImageLayout::TransferDst)?;
        r.copy_buffer_to_image(&upload, &image)?;
        r.transition_image(&image, ImageLayout::TransferDst, ImageLayout::TransferSrc)?;
        r.copy_image_to_buffer(&image, &download)?;
        Ok(())
    });

    let mut out = vec![0f32; pixels.len()];
    download.read_f32(&mut out).expect("read");
    assert_eq!(out, pixels);
}

#[test]
fn image_copies_reject_rows_that_are_not_256_byte_aligned() {
    let Some(device) = device() else { return };
    // 32 floats is a 128-byte row, which the copy engine refuses.
    let image = StorageImage::new(&device, 32, 4, ImageFormat::R32Float).expect("image");
    let buffer = StorageBuffer::new(&device, bytes_of(128)).expect("buffer");
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    let err = cb
        .record(|r| {
            r.transition_image(&image, ImageLayout::Undefined, ImageLayout::TransferDst)?;
            r.copy_buffer_to_image(&buffer, &image)
        })
        .expect_err("unaligned copy must fail");
    assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
}

#[test]
fn image_size_and_state_are_checked() {
    let Some(device) = device() else { return };
    let err = StorageImage::new(&device, 0, 4, ImageFormat::R32Float)
        .err()
        .expect("zero width must fail");
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");

    // A copy into an image that is not in TransferDst fails before any command is recorded.
    let image = StorageImage::new(&device, IMG_W, IMG_H, ImageFormat::R32Float).expect("image");
    let buffer = StorageBuffer::new(&device, bytes_of((IMG_W * IMG_H) as usize)).expect("buffer");
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");
    let err = cb
        .record(|r| r.copy_buffer_to_image(&buffer, &image))
        .expect_err("copy from the Undefined state must fail");
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");
}

#[test]
fn rgba_images_are_created_with_their_sizes() {
    let Some(device) = device() else { return };
    for format in [ImageFormat::Rgba32Float, ImageFormat::Rgba8Unorm] {
        let image = StorageImage::new(&device, 16, 8, format).expect("image");
        assert_eq!(
            (image.width(), image.height(), image.format()),
            (16, 8, format)
        );
    }
}

#[test]
fn sampler_and_pipeline_bindings_are_created_and_checked() {
    let Some(device) = device() else { return };
    // The fill shader reads only u0, so the sampler at s1 is unused by the shader.
    let shader = ShaderModule::from_dxil(&device, shaders::FILL_IMAGE_DXIL).expect("shader");
    let bindings = [BindingKind::StorageImage, BindingKind::Sampler];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings).expect("pipeline");
    let image = StorageImage::new(&device, 4, 4, ImageFormat::R32Float).expect("image");
    let sampler = Sampler::new(
        &device,
        SamplerDesc {
            filter: Filter::Nearest,
            address: AddressMode::Repeat,
        },
    )
    .expect("sampler");
    assert_eq!(sampler.desc().filter, Filter::Nearest);
    // The image and the sampler live in two heaps of the same set.
    DescriptorSet::new(
        &pipeline,
        &[Resource::StorageImage(&image), Resource::Sampler(&sampler)],
    )
    .expect("set with image and sampler");

    // A mismatched kind must fail before any driver call.
    let err = DescriptorSet::new(
        &pipeline,
        &[Resource::Sampler(&sampler), Resource::StorageImage(&image)],
    )
    .err()
    .expect("mismatch must fail");
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");
}

/// Phase 2 test: a semaphore orders the second submission after the first, so the second
/// copy sees the first copy's result (same as the Vulkan test).
#[test]
fn semaphore_orders_two_submissions() {
    let Some(device) = device() else { return };
    let src: Vec<f32> = (0..N).map(|i| i as f32 + 1.0).collect();
    let mut a = StorageBuffer::new(&device, bytes_of(N)).expect("a");
    a.write_f32(&src).expect("write a");
    let b = StorageBuffer::new(&device, bytes_of(N)).expect("b");
    let c = StorageBuffer::new(&device, bytes_of(N)).expect("c");
    let pool = CommandPool::new(&device).expect("pool");
    let sem = Semaphore::new(&device).expect("semaphore");

    let mut first = pool.allocate().expect("cb1");
    first
        .record(|r| r.copy_buffer(&a, &b, bytes_of(N)))
        .expect("record 1");
    let mut second = pool.allocate().expect("cb2");
    second
        .record(|r| r.copy_buffer(&b, &c, bytes_of(N)))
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

/// Phase 2 test: semaphore misuse fails before any work is submitted.
#[test]
fn semaphore_misuse_is_rejected() {
    let Some(device) = device() else { return };
    let src = StorageBuffer::new(&device, bytes_of(N)).expect("src");
    let dst = StorageBuffer::new(&device, bytes_of(N)).expect("dst");
    let pool = CommandPool::new(&device).expect("pool");
    let sem = Semaphore::new(&device).expect("semaphore");
    let mut cb = pool.allocate().expect("cb");
    cb.record(|r| r.copy_buffer(&src, &dst, bytes_of(N)))
        .expect("record");

    // Waiting on a semaphore that nothing signaled.
    let fence = Fence::new(&device).expect("fence");
    let err = submit_with(std::slice::from_mut(&mut cb), &[&sem], &[], &fence)
        .expect_err("unsignaled wait must fail");
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");

    // Signaling the same semaphore twice in one submission.
    let err = submit_with(std::slice::from_mut(&mut cb), &[], &[&sem, &sem], &fence)
        .expect_err("double signal must fail");
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");
}

/// Phase 2 test: a buffer keeps its device alive after the device handle is dropped.
#[test]
fn buffers_keep_the_device_alive_after_the_device_handle_is_dropped() {
    let Some(device) = device() else { return };
    let mut buf = StorageBuffer::new(&device, 1024).expect("buffer");
    drop(device);
    buf.write_f32(&[1.0, 2.0, 3.0])
        .expect("write after device handle dropped");
    let mut out = [0f32; 3];
    buf.read_f32(&mut out).expect("read");
    assert_eq!(out, [1.0, 2.0, 3.0]);
}

/// Phase 2 test: one fence serves several submissions in turn (the Vulkan test resets and
/// reuses a fence the same way).
#[test]
fn fence_can_be_reused_for_later_submissions() {
    let Some(device) = device() else { return };
    let mut buf = StorageBuffer::new(&device, bytes_of(N)).expect("buffer");
    let fence = Fence::new(&device).expect("fence");
    let pool = CommandPool::new(&device).expect("pool");
    for round in 0..3u32 {
        let data = vec![round as f32; N];
        buf.write_f32(&data).expect("write");
        let mut cb = pool.allocate().expect("cb");
        let other = StorageBuffer::new(&device, bytes_of(N)).expect("other");
        cb.record(|r| r.copy_buffer(&buf, &other, bytes_of(N)))
            .expect("record");
        submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
        fence.wait(TIMEOUT).expect("wait");
        assert!(fence.is_signaled().expect("query"));
        let mut out = vec![0f32; N];
        other.read_f32(&mut out).expect("read");
        assert_eq!(out, data, "round {round}");
    }
}

/// Phase 2 test: buffers that are created, dropped and created again reuse their memory
/// without running out. The Vulkan test does this with its sub-allocator; Direct3D 12 makes a
/// committed resource per buffer, so this checks that dropping them releases the memory.
#[test]
fn many_buffers_can_be_created_and_dropped() {
    let Some(device) = device() else { return };
    const SIZE: usize = 4 << 20; // 4 MiB each, 40 of them, several times over.
    for round in 0..3 {
        let buffers: Vec<StorageBuffer> = (0..40)
            .map(|i| {
                StorageBuffer::new(&device, SIZE as u64)
                    .unwrap_or_else(|e| panic!("round {round} buffer {i}: {e}"))
            })
            .collect();
        assert_eq!(buffers.len(), 40);
        drop(buffers);
    }
}

/// Deterministic generator for the mutation tests (xorshift64*).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Applies one random edit to `bytes`: a bit flip, a byte overwrite, an aligned word
/// overwrite (which reaches header fields), a truncation, an insertion, or a copy of one
/// range over another.
fn mutate(bytes: &mut Vec<u8>, rng: &mut Rng) {
    if bytes.len() < 4 {
        bytes.push(rng.next() as u8);
        return;
    }
    match rng.below(6) {
        0 => {
            let i = rng.below(bytes.len());
            bytes[i] ^= 1 << rng.below(8);
        }
        1 => {
            let i = rng.below(bytes.len());
            bytes[i] = rng.next() as u8;
        }
        2 => {
            let word = rng.below(bytes.len() / 4) * 4;
            bytes[word..word + 4].copy_from_slice(&(rng.next() as u32).to_le_bytes());
        }
        3 => {
            let n = rng.below(bytes.len());
            bytes.truncate(n);
        }
        4 => {
            let at = rng.below(bytes.len() + 1);
            let extra: Vec<u8> = (0..1 + rng.below(16)).map(|_| rng.next() as u8).collect();
            bytes.splice(at..at, extra);
        }
        _ => {
            let len = 1 + rng.below(bytes.len().min(32));
            let from = rng.below(bytes.len() - len + 1);
            let to = rng.below(bytes.len() - len + 1);
            let chunk = bytes[from..from + len].to_vec();
            bytes[to..to + len].copy_from_slice(&chunk);
        }
    }
}

/// Mutation fuzzing of the DXIL container check from a real blob. Every input must give a
/// result, and an accepted input must have a container size that matches its length.
#[test]
fn mutated_real_dxil_never_panics_the_container_check() {
    let Some(device) = device() else { return };
    let base: &[u8] = shaders::FILL_IMAGE_DXIL;
    ShaderModule::from_dxil(&device, base).expect("the shipped blob passes the check");
    let mut rng = Rng::new(0x5EED_0002);
    let mut accepted = 0usize;
    for _ in 0..20_000 {
        let mut bytes = base.to_vec();
        for _ in 0..1 + rng.below(4) {
            mutate(&mut bytes, &mut rng);
        }
        if ShaderModule::from_dxil(&device, &bytes).is_ok() {
            accepted += 1;
            let total = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
            assert_eq!(total as usize, bytes.len());
        }
    }
    assert!(accepted > 0);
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

#[test]
fn copy_and_dispatch_hazards_are_checked_like_vulkan() {
    let Some(device) = device() else { return };
    let mut a = StorageBuffer::new(&device, bytes_of(N)).expect("a");
    let mut b = StorageBuffer::new(&device, bytes_of(N)).expect("b");
    let c = StorageBuffer::new(&device, bytes_of(N)).expect("c");
    let d = StorageBuffer::new(&device, bytes_of(N)).expect("d");
    let a_data: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let b_data: Vec<f32> = (0..N).map(|i| 2.0 * i as f32).collect();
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
    let groups = (N / 64) as u32;

    // The shader writes c, then a copy reads c with no barrier between them.
    let result = cb.record(|r| {
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(groups, 1, 1);
        r.copy_buffer(&c, &d, bytes_of(N))
    });
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );

    // A copy writes c, then the shader reads c with no barrier between them.
    let result = cb.record(|r| {
        r.copy_buffer(&a, &c, bytes_of(N))?;
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(groups, 1, 1);
        Ok(())
    });
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );

    // Ordered by a barrier, the same recording succeeds and computes a + b.
    cb.record(|r| {
        r.copy_buffer(&a, &c, bytes_of(N))?;
        r.barrier(tpt_matrix_dx12::Barrier::TransferToCompute);
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(groups, 1, 1);
        Ok(())
    })
    .expect("ordered recording");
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
fn copy_buffer_range_moves_a_sub_range() {
    let Some(device) = device() else { return };
    let mut src = StorageBuffer::new(&device, 64).expect("src");
    let mut dst = StorageBuffer::new(&device, 64).expect("dst");
    let src_data: Vec<f32> = (0..16).map(|i| i as f32).collect();
    src.write_f32(&src_data).expect("write src");
    dst.write_f32(&[-1.0; 16]).expect("write dst");
    let pool = CommandPool::new(&device).expect("pool");
    let mut cb = pool.allocate().expect("cb");

    // Copy src[8..12] (values 8..11) to dst[4..8].
    cb.record(|r| r.copy_buffer_range(&src, 32, &dst, 16, 16))
        .expect("record");
    let fence = Fence::new(&device).expect("fence");
    submit(std::slice::from_mut(&mut cb), &fence).expect("submit");
    fence.wait(TIMEOUT).expect("wait");

    let mut out = [0f32; 16];
    dst.read_f32(&mut out).expect("read");
    let mut expected = [-1f32; 16];
    expected[4..8].copy_from_slice(&[8.0, 9.0, 10.0, 11.0]);
    assert_eq!(out, expected);

    let err = cb
        .record(|r| r.copy_buffer_range(&src, 56, &dst, 0, 16))
        .unwrap_err();
    assert!(matches!(err, Error::InvalidArgument(_)), "{err:?}");
}
