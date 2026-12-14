// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Runs the shared conformance suite on the Metal backend. macOS only. Returns early when
//! there is no Metal device, unless `TPT_MATRIX_REQUIRE_GPU` is set.
#![cfg(target_os = "macos")]

use tpt_matrix_conformance::{run_suite, Backend, N};
use tpt_matrix_metal::{
    Buffer, CommandQueue, ComputePipeline, Device, ADD_ARRAYS_MSL, SCALE_UNIFORM_MSL,
};

const THREADS: usize = 64;

struct Metal {
    device: Device,
    queue: CommandQueue,
    add: ComputePipeline,
    scale: ComputePipeline,
}

impl Metal {
    fn new(device: Device) -> Result<Self, String> {
        let queue = device.new_command_queue().map_err(|e| e.to_string())?;
        let add = pipeline(&device, ADD_ARRAYS_MSL, "add_arrays")?;
        let scale = pipeline(&device, SCALE_UNIFORM_MSL, "scale_uniform")?;
        Ok(Self {
            device,
            queue,
            add,
            scale,
        })
    }

    /// A shared buffer holding `values`.
    fn buffer(&self, values: &[f32]) -> Result<Buffer, String> {
        let mut buf = self
            .device
            .new_buffer(values.len() * 4)
            .map_err(|e| e.to_string())?;
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        buf.write(0, &bytes).map_err(|e| e.to_string())?;
        Ok(buf)
    }

    /// A zeroed shared buffer of `N` floats.
    fn output(&self) -> Result<Buffer, String> {
        self.device.new_buffer(N * 4).map_err(|e| e.to_string())
    }

    /// Reads `N` floats back from `buf`.
    fn read(buf: &Buffer) -> Result<Vec<f32>, String> {
        let mut bytes = vec![0u8; N * 4];
        buf.read(0, &mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes
            .chunks_exact(4)
            .map(|c| f32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
            .collect())
    }
}

fn pipeline(device: &Device, source: &str, name: &str) -> Result<ComputePipeline, String> {
    let library = device
        .new_library_from_source(source)
        .map_err(|e| e.to_string())?;
    let function = library.function(name).map_err(|e| e.to_string())?;
    device
        .new_compute_pipeline(&function)
        .map_err(|e| e.to_string())
}

impl Backend for Metal {
    fn name(&self) -> &str {
        "metal"
    }

    fn add_arrays(&self, a: &[f32], b: &[f32]) -> Result<Vec<f32>, String> {
        let a = self.buffer(a)?;
        let b = self.buffer(b)?;
        let c = self.output()?;
        self.queue
            .dispatch(
                &self.add,
                &[&a, &b, &c],
                [N / THREADS, 1, 1],
                [THREADS, 1, 1],
            )
            .map_err(|e| e.to_string())?;
        Self::read(&c)
    }

    fn scale(&self, factor: f32, input: &[f32]) -> Result<Vec<f32>, String> {
        let params = self.buffer(&[factor])?;
        let src = self.buffer(input)?;
        let dst = self.output()?;
        self.queue
            .dispatch(
                &self.scale,
                &[&params, &src, &dst],
                [N / THREADS, 1, 1],
                [THREADS, 1, 1],
            )
            .map_err(|e| e.to_string())?;
        Self::read(&dst)
    }

    fn copy(&self, input: &[f32]) -> Result<Vec<f32>, String> {
        let src = self.buffer(input)?;
        let dst = self.output()?;
        self.queue
            .copy_buffer(&src, &dst, N * 4)
            .map_err(|e| e.to_string())?;
        Self::read(&dst)
    }
}

#[test]
fn metal_conforms_to_the_shared_suite() {
    let device = match Device::system_default() {
        Ok(device) => device,
        Err(err) => {
            if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
                panic!("no Metal device, and TPT_MATRIX_REQUIRE_GPU is set: {err}");
            }
            eprintln!("skipping: no Metal device ({err})");
            return;
        }
    };
    let backend = Metal::new(device).expect("pipelines compile");
    let failures = run_suite(&backend);
    assert!(failures.is_empty(), "{failures:#?}");
}
