// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Blurs a 64x48 `r32f` image with a 3x3 box filter on the GPU.
//!
//! Shows the image path: upload through a staging buffer, two storage images
//! in one pipeline, explicit layout transitions and barriers, and readback.
//! The result is checked against the same filter on the CPU.
//!
//! Run with `cargo run -p tpt-matrix --example image_convolution`.

use std::time::Duration;

use tpt_matrix::{
    submit, Barrier, BindingKind, CommandPool, ComputePipeline, DescriptorSet, Fence, ImageFormat,
    ImageLayout, Instance, Resource, Result, ShaderModule, StorageBuffer, StorageImage,
};

const W: u32 = 64;
const H: u32 = 48;

fn main() -> Result<()> {
    let instance = Instance::new("image_convolution example")?;
    let device = instance.create_device(&instance.select_adapter()?)?;

    // A pattern with sharp edges, so the blur is visible.
    let src: Vec<f32> = (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            if (x / 8 + y / 8) % 2 == 0 {
                1.0
            } else {
                0.0
            }
        })
        .collect();

    let bytes = (W * H) as u64 * 4;
    let mut staging_in = StorageBuffer::new(&device, bytes)?;
    let staging_out = StorageBuffer::new(&device, bytes)?;
    staging_in.write_f32(&src)?;

    let input = StorageImage::new(&device, W, H, ImageFormat::R32Float)?;
    let output = StorageImage::new(&device, W, H, ImageFormat::R32Float)?;

    let shader = ShaderModule::from_spirv(&device, tpt_matrix::shaders::BOX_BLUR_SPIRV)?;
    let bindings = [BindingKind::StorageImage, BindingKind::StorageImage];
    let pipeline = ComputePipeline::new(&device, &shader, "main", &bindings)?;
    let set = DescriptorSet::new(
        &pipeline,
        &[
            Resource::StorageImage(&input),
            Resource::StorageImage(&output),
        ],
    )?;

    let pool = CommandPool::new(&device)?;
    let mut cb = pool.allocate()?;
    cb.record(|r| {
        r.transition_image(&input, ImageLayout::Undefined, ImageLayout::TransferDst)?;
        r.copy_buffer_to_image(&staging_in, &input)?;
        r.transition_image(&input, ImageLayout::TransferDst, ImageLayout::General)?;
        r.transition_image(&output, ImageLayout::Undefined, ImageLayout::General)?;
        r.barrier(Barrier::TransferToCompute);
        r.bind_pipeline(&pipeline);
        r.bind_descriptor_set(&pipeline, &set)?;
        r.dispatch(W / 8, H / 8, 1);
        r.barrier(Barrier::ComputeToTransfer);
        r.transition_image(&output, ImageLayout::General, ImageLayout::TransferSrc)?;
        r.copy_image_to_buffer(&output, &staging_out)?;
        r.barrier(Barrier::ComputeToHost);
        Ok(())
    })?;

    let fence = Fence::new(&device)?;
    submit(std::slice::from_mut(&mut cb), &fence)?;
    fence.wait(Duration::from_secs(10))?;

    let mut gpu = vec![0.0f32; (W * H) as usize];
    staging_out.read_f32(&mut gpu)?;

    let mut wrong = 0;
    for y in 0..H as i32 {
        for x in 0..W as i32 {
            let mut sum = 0.0f32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let qx = (x + dx).clamp(0, W as i32 - 1);
                    let qy = (y + dy).clamp(0, H as i32 - 1);
                    sum += src[(qy as u32 * W + qx as u32) as usize];
                }
            }
            let expected = sum / 9.0;
            let got = gpu[(y as u32 * W + x as u32) as usize];
            if (got - expected).abs() > 1e-5 {
                wrong += 1;
            }
        }
    }
    if wrong == 0 {
        println!("ok: {W}x{H} image blurred; every pixel matches the CPU filter");
        Ok(())
    } else {
        eprintln!("error: {wrong} pixels differ from the CPU result");
        std::process::exit(1);
    }
}
