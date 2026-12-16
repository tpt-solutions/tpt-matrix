// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Runs the shared conformance suite on the Vulkan backend. Skips when no Vulkan loader
//! is installed.

use std::time::Duration;

use tpt_matrix_compute::shaders::{ADD_ARRAYS_SPIRV, SCALE_UNIFORM_SPIRV};
use tpt_matrix_compute::{
    submit, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, Recorder, Resource,
    ShaderModule,
};
use tpt_matrix_conformance::{run_suite, Backend, N};
use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::{Device, Instance, StorageBuffer, UniformBuffer};

/// Skips with a message, or fails when `TPT_MATRIX_REQUIRE_GPU` is set, so CI cannot pass
/// with zero GPU tests run.
fn skip_or_require(reason: &str) {
    if std::env::var_os("TPT_MATRIX_REQUIRE_GPU").is_some() {
        panic!("no GPU, and TPT_MATRIX_REQUIRE_GPU is set: {reason}");
    }
    eprintln!("SKIP: {reason}");
}

const TIMEOUT: Duration = Duration::from_secs(20);

struct Vulkan {
    device: Device,
}

impl Vulkan {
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

fn to_s(e: Error) -> String {
    e.to_string()
}

impl Backend for Vulkan {
    fn name(&self) -> &str {
        "vulkan"
    }

    fn add_arrays(&self, a: &[f32], b: &[f32]) -> std::result::Result<Vec<f32>, String> {
        let a = self.buffer(a).map_err(to_s)?;
        let b = self.buffer(b).map_err(to_s)?;
        let c = StorageBuffer::new(&self.device, (N * 4) as u64).map_err(to_s)?;
        let shader = ShaderModule::from_spirv(&self.device, ADD_ARRAYS_SPIRV).map_err(to_s)?;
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
        let shader = ShaderModule::from_spirv(&self.device, SCALE_UNIFORM_SPIRV).map_err(to_s)?;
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
fn vulkan_conforms_to_the_shared_suite() {
    let instance = match Instance::new("conformance") {
        Ok(instance) => instance,
        Err(Error::LibraryUnavailable { tried }) => {
            skip_or_require(&format!("no Vulkan loader among {tried:?}"));
            return;
        }
        Err(e) => panic!("instance creation failed: {e}"),
    };
    let adapter = instance.select_adapter().expect("adapter");
    let device = instance.create_device(&adapter).expect("device");
    let failures = run_suite(&Vulkan { device });
    assert!(failures.is_empty(), "{failures:#?}");
}
