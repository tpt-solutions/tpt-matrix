// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Runs the shared conformance suite on the Direct3D 12 backend.
#![cfg(windows)]

use std::time::Duration;

use tpt_matrix_conformance::{run_suite, Backend, N};
use tpt_matrix_dx12::{
    shaders, submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Device, Fence,
    Instance, Recorder, Resource, Result, ShaderModule, StorageBuffer, UniformBuffer,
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

struct Dx12 {
    device: Device,
}

impl Dx12 {
    fn buffer(&self, values: &[f32]) -> Result<StorageBuffer> {
        let mut b = StorageBuffer::new(&self.device, (values.len() * 4) as u64)?;
        b.write_f32(values)?;
        Ok(b)
    }

    fn execute(&self, record: impl FnOnce(&mut Recorder<'_>) -> Result<()>) -> Result<()> {
        let pool = CommandPool::new(&self.device)?;
        let mut cb = pool.allocate()?;
        cb.record(record)?;
        let fence = Fence::new(&self.device)?;
        submit(std::slice::from_mut(&mut cb), &fence)?;
        fence.wait(TIMEOUT)
    }
}

fn to_s(e: tpt_matrix_dx12::Error) -> String {
    e.to_string()
}

impl Backend for Dx12 {
    fn name(&self) -> &str {
        "d3d12"
    }

    fn add_arrays(&self, a: &[f32], b: &[f32]) -> std::result::Result<Vec<f32>, String> {
        let a = self.buffer(a).map_err(to_s)?;
        let b = self.buffer(b).map_err(to_s)?;
        let c = StorageBuffer::new(&self.device, (N * 4) as u64).map_err(to_s)?;
        let shader =
            ShaderModule::from_dxil(&self.device, shaders::ADD_ARRAYS_DXIL).map_err(to_s)?;
        let pipeline = ComputePipeline::new(
            &self.device,
            &shader,
            "main",
            &[BindingKind::StorageBuffer; 3],
        )
        .map_err(to_s)?;
        let set = DescriptorSet::new(
            &pipeline,
            &[
                Resource::StorageBuffer(&a),
                Resource::StorageBuffer(&b),
                Resource::StorageBuffer(&c),
            ],
        )
        .map_err(to_s)?;
        self.execute(|r| {
            r.bind_pipeline(&pipeline);
            r.bind_descriptor_set(&pipeline, &set)?;
            r.dispatch((N / 64) as u32, 1, 1);
            Ok(())
        })
        .map_err(to_s)?;
        let mut out = vec![0f32; N];
        c.read_f32(&mut out).map_err(to_s)?;
        Ok(out)
    }

    fn scale(&self, factor: f32, input: &[f32]) -> std::result::Result<Vec<f32>, String> {
        let mut params = UniformBuffer::new(&self.device, 16).map_err(to_s)?;
        params.write_f32(&[factor]).map_err(to_s)?;
        let src = self.buffer(input).map_err(to_s)?;
        let dst = StorageBuffer::new(&self.device, (N * 4) as u64).map_err(to_s)?;
        let shader =
            ShaderModule::from_dxil(&self.device, shaders::SCALE_UNIFORM_DXIL).map_err(to_s)?;
        let bindings = [
            BindingKind::UniformBuffer,
            BindingKind::StorageBuffer,
            BindingKind::StorageBuffer,
        ];
        let pipeline =
            ComputePipeline::new(&self.device, &shader, "main", &bindings).map_err(to_s)?;
        let set = DescriptorSet::new(
            &pipeline,
            &[
                Resource::UniformBuffer(&params),
                Resource::StorageBuffer(&src),
                Resource::StorageBuffer(&dst),
            ],
        )
        .map_err(to_s)?;
        self.execute(|r| {
            r.bind_pipeline(&pipeline);
            r.bind_descriptor_set(&pipeline, &set)?;
            r.dispatch((N / 64) as u32, 1, 1);
            Ok(())
        })
        .map_err(to_s)?;
        let mut out = vec![0f32; N];
        dst.read_f32(&mut out).map_err(to_s)?;
        Ok(out)
    }

    fn copy(&self, input: &[f32]) -> std::result::Result<Vec<f32>, String> {
        let src = self.buffer(input).map_err(to_s)?;
        let dst = StorageBuffer::new(&self.device, (N * 4) as u64).map_err(to_s)?;
        self.execute(|r| r.copy_buffer(&src, &dst, (N * 4) as u64))
            .map_err(to_s)?;
        let mut out = vec![0f32; N];
        dst.read_f32(&mut out).map_err(to_s)?;
        Ok(out)
    }
}

#[test]
fn d3d12_conforms_to_the_shared_suite() {
    let instance = Instance::new("conformance").expect("d3d12.dll");
    let adapter = instance.select_adapter().expect("adapter");
    let Ok(device) = instance.create_device(&adapter) else {
        skip_or_require("no D3D12 device");
        return;
    };
    let failures = run_suite(&Dx12 { device });
    assert!(failures.is_empty(), "{failures:#?}");
}
