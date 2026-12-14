// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Buffers, images and samplers on the Metal backend. macOS only. Each test returns early
//! when there is no Metal device, unless `TPT_MATRIX_REQUIRE_GPU` is set.
#![cfg(target_os = "macos")]

use tpt_matrix_metal::{
    AddressMode, Device, Error, Filter, ImageFormat, Sampler, SamplerDesc, StorageBuffer,
    StorageImage, UniformBuffer,
};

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
fn storage_buffer_round_trips_floats() {
    let Some(device) = device() else { return };
    let mut buf = StorageBuffer::new(&device, 64).expect("buffer");
    assert_eq!(buf.size(), 64);
    let values: Vec<f32> = (0..16).map(|i| i as f32 * 1.5).collect();
    buf.write_f32(&values).expect("write");
    let mut out = vec![0f32; 16];
    buf.read_f32(&mut out).expect("read");
    assert_eq!(out, values);
}

#[test]
fn uniform_buffer_rejects_out_of_range_writes() {
    let Some(device) = device() else { return };
    let mut buf = UniformBuffer::new(&device, 16).expect("buffer");
    assert!(matches!(
        buf.write_bytes(12, &[0u8; 8]),
        Err(Error::InvalidArgument(_))
    ));
}

#[test]
fn storage_image_round_trips_every_format() {
    let Some(device) = device() else { return };
    for format in [
        ImageFormat::R32Float,
        ImageFormat::Rgba32Float,
        ImageFormat::Rgba8Unorm,
    ] {
        let (w, h) = (64u32, 8u32);
        let mut image = StorageImage::new(&device, w, h, format).expect("image");
        assert_eq!((image.width(), image.height()), (w, h));
        assert_eq!(image.format(), format);
        let len = (w as u64 * h as u64 * format.bytes_per_pixel()) as usize;
        let upload: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        image.write_bytes(&upload).expect("upload");
        let mut download = vec![0u8; len];
        image.read_bytes(&mut download).expect("download");
        assert_eq!(download, upload, "{format:?}");
    }
}

#[test]
fn storage_image_rejects_wrong_sizes() {
    let Some(device) = device() else { return };
    assert!(matches!(
        StorageImage::new(&device, 0, 4, ImageFormat::R32Float),
        Err(Error::InvalidArgument(_))
    ));
    let mut image = StorageImage::new(&device, 4, 4, ImageFormat::R32Float).expect("image");
    assert!(matches!(
        image.write_bytes(&[0u8; 3]),
        Err(Error::InvalidArgument(_))
    ));
    let mut out = [0u8; 3];
    assert!(matches!(
        image.read_bytes(&mut out),
        Err(Error::InvalidArgument(_))
    ));
}

#[test]
fn sampler_keeps_its_description() {
    let Some(device) = device() else { return };
    for filter in [Filter::Nearest, Filter::Linear] {
        for address in [AddressMode::Repeat, AddressMode::ClampToEdge] {
            let desc = SamplerDesc { filter, address };
            let sampler = Sampler::new(&device, desc).expect("sampler");
            assert_eq!(sampler.desc(), desc);
        }
    }
}
