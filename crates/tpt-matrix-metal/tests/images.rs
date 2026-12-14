// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! A kernel that writes a storage image, then a readback of the result. macOS only. Returns
//! early when there is no Metal device, unless `TPT_MATRIX_REQUIRE_GPU` is set.
#![cfg(target_os = "macos")]

use tpt_matrix_metal::{Binding, Device, ImageFormat, StorageImage, FILL_IMAGE_MSL};

const W: u32 = 64;
const H: u32 = 8;

#[test]
fn fill_image_writes_coordinates_into_an_r32_image() {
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
    let queue = device.new_command_queue().expect("queue");
    let library = device
        .new_library_from_source(FILL_IMAGE_MSL)
        .expect("MSL compiles");
    let function = library.function("fill_image").expect("function");
    let pipeline = device.new_compute_pipeline(&function).expect("pipeline");
    let image = StorageImage::new(&device, W, H, ImageFormat::R32Float).expect("image");

    queue
        .dispatch_with(
            &pipeline,
            &[Binding::Image(&image)],
            [(W / 8) as usize, (H / 8) as usize, 1],
            [8, 8, 1],
        )
        .expect("dispatch");

    let mut bytes = vec![0u8; (W * H * 4) as usize];
    image.read_bytes(&mut bytes).expect("read");
    for y in 0..H {
        for x in 0..W {
            let i = ((y * W + x) * 4) as usize;
            let value = f32::from_ne_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
            assert_eq!(value, (x + y * W) as f32, "texel ({x}, {y})");
        }
    }
}
