// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Buffer lifetime and allocation failure on Metal. These mirror the Phase 2 allocator tests
//! for the Vulkan backend. macOS only. Returns early when there is no Metal device, unless
//! `TPT_MATRIX_REQUIRE_GPU` is set.
#![cfg(target_os = "macos")]

use tpt_matrix_metal::{Device, Error, StorageBuffer};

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
fn oversized_allocation_fails_with_an_error_instead_of_crashing() {
    let Some(device) = device() else { return };
    let size = 1u64 << 50;
    match StorageBuffer::new(&device, size) {
        Err(Error::AllocationFailed { size: reported }) => assert_eq!(reported, size),
        Err(other) => panic!("expected AllocationFailed, got {other:?}"),
        Ok(_) => panic!("a 1 PiB buffer should not be creatable"),
    }
}

#[test]
fn many_buffers_can_be_created_and_dropped() {
    let Some(device) = device() else { return };
    // 40 buffers of 4 MiB: enough to exercise the allocator, and small enough for a runner.
    let buffers: Vec<StorageBuffer> = (0..40)
        .map(|_| StorageBuffer::new(&device, 4 << 20).expect("4 MiB buffer"))
        .collect();
    assert!(buffers.iter().all(|b| b.size() == 4 << 20));
    drop(buffers);
    // Freed memory can be reused.
    let again = StorageBuffer::new(&device, 4 << 20).expect("reuse");
    assert_eq!(again.size(), 4 << 20);
}

#[test]
fn buffers_keep_working_after_the_device_handle_is_dropped() {
    let Some(device) = device() else { return };
    let mut buf = StorageBuffer::new(&device, 64).expect("buffer");
    drop(device);
    buf.write_f32(&[1.0, 2.0, 3.0, 4.0]).expect("write");
    let mut out = [0f32; 4];
    buf.read_f32(&mut out).expect("read");
    assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
}
