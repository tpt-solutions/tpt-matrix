// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Sub-allocator and buffer lifetime tests on the system Vulkan driver.
//! They skip, with a message, when no Vulkan loader is installed.

use tpt_matrix_core::Error;
use tpt_matrix_device::{Device, Instance, StorageBuffer};

/// The tests in this file allocate GPU memory, and `many_buffers_span_blocks...` allocates
/// about 160 MiB. Run in parallel, one test's allocation can exhaust the memory another needs,
/// which shows up as `OutOfDeviceMemory`. The tests take this lock so they run one at a time.
/// Skips with a message, or fails when `TPT_MATRIX_REQUIRE_GPU` is set, so CI cannot pass
/// with zero GPU tests run.
fn skip_or_require(reason: &str) {
    if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
        panic!("no GPU, and TPT_MATRIX_REQUIRE_GPU is set: {reason}");
    }
    eprintln!("SKIP: {reason}");
}

static GPU_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    GPU_SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn device() -> Option<Device> {
    let instance = match Instance::new("tpt-matrix allocator tests") {
        Ok(instance) => instance,
        Err(Error::LibraryUnavailable { tried }) => {
            skip_or_require(&format!("no Vulkan loader among {tried:?}"));
            return None;
        }
        Err(e) => panic!("instance creation failed: {e}"),
    };
    let adapter = instance.select_adapter().expect("no compute-capable GPU");
    Some(
        instance
            .create_device(&adapter)
            .expect("device creation failed"),
    )
}

#[test]
fn many_buffers_span_blocks_and_their_memory_is_reused() {
    let _serial = serial();
    let Some(device) = device() else { return };
    const SIZE: u64 = 4 << 20; // 4 MiB each; 40 of them need more than one 64 MiB block
    const COUNT: usize = 40;

    let mut buffers: Vec<StorageBuffer> = (0..COUNT)
        .map(|_| StorageBuffer::new(&device, SIZE).expect("buffer"))
        .collect();
    assert!(
        device.memory_block_count() >= 2,
        "{} MiB of buffers cannot fit one 64 MiB block",
        COUNT * 4
    );
    for (i, buf) in buffers.iter_mut().enumerate() {
        buf.write_bytes(0, &(i as u64).to_le_bytes())
            .expect("write");
        buf.write_bytes(SIZE - 8, &(i as u64 + 1).to_le_bytes())
            .expect("write tail");
    }
    for (i, buf) in buffers.iter().enumerate() {
        let mut head = [0u8; 8];
        let mut tail = [0u8; 8];
        buf.read_bytes(0, &mut head).expect("read");
        buf.read_bytes(SIZE - 8, &mut tail).expect("read tail");
        assert_eq!(u64::from_le_bytes(head), i as u64, "buffer {i} head");
        assert_eq!(u64::from_le_bytes(tail), i as u64 + 1, "buffer {i} tail");
    }

    let blocks_before = device.memory_block_count();
    buffers.truncate(COUNT / 2);
    for _ in 0..(COUNT / 2) {
        buffers.push(StorageBuffer::new(&device, SIZE).expect("reallocated buffer"));
    }
    assert_eq!(
        device.memory_block_count(),
        blocks_before,
        "freed space must be reused rather than allocating new blocks"
    );
}

#[test]
fn buffers_keep_the_device_alive_after_the_device_handle_is_dropped() {
    let _serial = serial();
    let Some(device) = device() else { return };
    let mut buf = StorageBuffer::new(&device, 1024).expect("buffer");
    drop(device);
    buf.write_f32(&[1.0, 2.0, 3.0])
        .expect("write after device handle dropped");
    let mut out = [0f32; 3];
    buf.read_f32(&mut out).expect("read");
    assert_eq!(out, [1.0, 2.0, 3.0]);
}

#[test]
fn oversized_allocation_fails_with_an_error_instead_of_crashing() {
    let _serial = serial();
    let Some(device) = device() else { return };
    // 1 TiB will not fit any real GPU. The driver should refuse, and we must map that to an error.
    let result = StorageBuffer::new(&device, 1u64 << 40);
    match result {
        Err(Error::AllocationFailed { .. } | Error::OutOfDeviceMemory | Error::OutOfHostMemory) => {
        }
        Err(other) => panic!("expected an allocation error, got {other:?}"),
        Ok(_) => panic!("a 1 TiB buffer must not be created"),
    }
    // The device must still work after a failed allocation.
    StorageBuffer::new(&device, 256).expect("small buffer after a failed large one");
}

#[test]
fn zero_sized_and_mismatched_accesses_are_rejected() {
    let _serial = serial();
    let Some(device) = device() else { return };
    assert!(matches!(
        StorageBuffer::new(&device, 0),
        Err(Error::InvalidArgument(_))
    ));
    let mut buf = StorageBuffer::new(&device, 16).expect("buffer");
    assert!(matches!(
        buf.write_bytes(12, &[0u8; 8]),
        Err(Error::InvalidArgument(_))
    ));
    let mut out = [0u8; 4];
    assert!(matches!(
        buf.read_bytes(u64::MAX - 1, &mut out),
        Err(Error::InvalidArgument(_))
    ));
}
