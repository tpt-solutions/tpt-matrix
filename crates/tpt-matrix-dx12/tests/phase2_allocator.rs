// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! The Phase 2 buffer tests from `tpt-matrix-device/tests/allocator_gpu.rs`, run on Direct3D 12.
//!
//! Three of the four Vulkan tests have a DX12 counterpart here: buffer lifetime, oversized
//! allocation, and zero-size or out-of-range access. The fourth, block reuse after
//! fragmentation, does not apply: the DX12 backend has no sub-allocator, and each buffer is
//! its own committed resource. Each test skips, with a message, when no D3D12 device is found.
#![cfg(windows)]

use tpt_matrix_core::Error;
use tpt_matrix_dx12::{Device, Instance, StorageBuffer};

/// Skips with a message, or fails when `TPT_MATRIX_REQUIRE_GPU` is set, so CI cannot pass
/// with zero GPU tests run.
fn skip_or_require(reason: &str) {
    if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
        panic!("no GPU, and TPT_MATRIX_REQUIRE_GPU is set: {reason}");
    }
    eprintln!("SKIP: {reason}");
}

fn device() -> Option<Device> {
    let instance = match Instance::new("dx12 phase 2 tests") {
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

#[test]
fn oversized_allocation_fails_with_an_error_instead_of_crashing() {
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
