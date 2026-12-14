// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Metal compute tests. They run on macOS only. Each test returns early when the machine has
//! no Metal device, so a headless machine still passes. Set `TPT_MATRIX_REQUIRE_GPU=1` to make
//! a missing device a failure instead; CI does this, so a skipped run cannot look green.
#![cfg(target_os = "macos")]

use tpt_matrix_metal::{Device, Error, ADD_ARRAYS_MSL};

const N: usize = 1024;
const THREADS: usize = 64;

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

fn floats_to_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

fn bytes_to_floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

#[test]
fn device_has_a_name() {
    let Some(device) = device() else { return };
    let name = device.name().expect("name");
    assert!(!name.is_empty());
}

#[test]
fn add_arrays_matches_the_host() {
    let Some(device) = device() else { return };
    let queue = device.new_command_queue().expect("queue");
    let library = device
        .new_library_from_source(ADD_ARRAYS_MSL)
        .expect("MSL compiles");
    let function = library.function("add_arrays").expect("function");
    let pipeline = device.new_compute_pipeline(&function).expect("pipeline");

    let a: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let b: Vec<f32> = (0..N).map(|i| (2 * i) as f32 * 0.5).collect();
    let mut buf_a = device.new_buffer(N * 4).expect("a");
    let mut buf_b = device.new_buffer(N * 4).expect("b");
    let buf_c = device.new_buffer(N * 4).expect("c");
    buf_a.write(0, &floats_to_bytes(&a)).expect("write a");
    buf_b.write(0, &floats_to_bytes(&b)).expect("write b");

    queue
        .dispatch(
            &pipeline,
            &[&buf_a, &buf_b, &buf_c],
            [N / THREADS, 1, 1],
            [THREADS, 1, 1],
        )
        .expect("dispatch");

    let mut out = vec![0u8; N * 4];
    buf_c.read(0, &mut out).expect("read");
    let c = bytes_to_floats(&out);
    for i in 0..N {
        assert_eq!(c[i], a[i] + b[i], "index {i}");
    }
}

#[test]
fn buffer_writes_outside_the_allocation_are_rejected() {
    let Some(device) = device() else { return };
    let mut buf = device.new_buffer(16).expect("buffer");
    let err = buf.write(12, &[0u8; 8]).expect_err("out of bounds");
    assert!(matches!(err, Error::InvalidArgument(_)));
    let mut out = [0u8; 4];
    assert!(matches!(
        buf.read(usize::MAX, &mut out),
        Err(Error::InvalidArgument(_))
    ));
}

#[test]
fn zero_length_buffers_are_rejected() {
    let Some(device) = device() else { return };
    assert!(matches!(
        device.new_buffer(0),
        Err(Error::InvalidArgument(_))
    ));
}

#[test]
fn invalid_source_is_rejected() {
    let Some(device) = device() else { return };
    let err = device
        .new_library_from_source("kernel void broken( { this is not MSL")
        .err()
        .expect("compile should fail");
    assert!(matches!(err, Error::InvalidArgument(_)));
}

#[test]
fn zero_dispatch_dimensions_are_rejected() {
    let Some(device) = device() else { return };
    let queue = device.new_command_queue().expect("queue");
    let library = device
        .new_library_from_source(ADD_ARRAYS_MSL)
        .expect("compile");
    let function = library.function("add_arrays").expect("function");
    let pipeline = device.new_compute_pipeline(&function).expect("pipeline");
    let buf = device.new_buffer(N * 4).expect("buffer");
    let err = queue
        .dispatch(&pipeline, &[&buf, &buf, &buf], [0, 1, 1], [THREADS, 1, 1])
        .expect_err("zero groups");
    assert!(matches!(err, Error::InvalidArgument(_)));
}
