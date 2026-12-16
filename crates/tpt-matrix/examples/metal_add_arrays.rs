// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Adds two 1024-element arrays on Metal and checks the result on the CPU.
//!
//! The same computation as `add_arrays`, on the `metal` backend. macOS only. The Metal backend
//! has its own API shape: it compiles MSL at run time and dispatches through a command queue.
//! Run with `cargo run -p tpt-matrix --features metal --example metal_add_arrays`.

use tpt_matrix::metal::{Device, Result, ADD_ARRAYS_MSL};

const COUNT: usize = 1024;
const THREADS: usize = 64;

fn floats_to_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

fn main() -> Result<()> {
    let device = Device::system_default()?;
    println!("device: {}", device.name()?);
    let queue = device.new_command_queue()?;
    let library = device.new_library_from_source(ADD_ARRAYS_MSL)?;
    let function = library.function("add_arrays")?;
    let pipeline = device.new_compute_pipeline(&function)?;

    let bytes = COUNT * std::mem::size_of::<f32>();
    let a_data: Vec<f32> = (0..COUNT).map(|i| i as f32).collect();
    let b_data: Vec<f32> = (0..COUNT).map(|i| (2 * i) as f32).collect();
    let mut a = device.new_buffer(bytes)?;
    let mut b = device.new_buffer(bytes)?;
    let c = device.new_buffer(bytes)?;
    a.write(0, &floats_to_bytes(&a_data))?;
    b.write(0, &floats_to_bytes(&b_data))?;

    queue.dispatch(
        &pipeline,
        &[&a, &b, &c],
        [COUNT / THREADS, 1, 1],
        [THREADS, 1, 1],
    )?;

    let mut out = vec![0u8; bytes];
    c.read(0, &mut out)?;
    let wrong = out
        .chunks_exact(4)
        .enumerate()
        .filter(|(i, chunk)| {
            let got = f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            (got - (a_data[*i] + b_data[*i])).abs() > 1e-6
        })
        .count();
    if wrong == 0 {
        println!("ok: {COUNT} elements, c[i] = a[i] + b[i] for every i");
        Ok(())
    } else {
        eprintln!("error: {wrong} elements differ from the CPU result");
        std::process::exit(1);
    }
}
