// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! One cold run of `add_arrays` on wgpu (Vulkan): instance, adapter, device, shader (WGSL,
//! compiled at run time by naga), pipeline, dispatch and readback. Prints the elapsed time in
//! microseconds, and exits non-zero if the result is wrong.

use std::process::ExitCode;
use std::time::Instant;

use wgpu::util::DeviceExt;

const N: usize = 1024;

const ADD_ARRAYS_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read> a: array<f32>;
@group(0) @binding(1) var<storage, read> b: array<f32>;
@group(0) @binding(2) var<storage, read_write> c: array<f32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    c[id.x] = a[id.x] + b[id.x];
}
"#;

fn main() -> ExitCode {
    let start = Instant::now();
    let a: Vec<f32> = (0..N).map(|i| i as f32).collect();
    let b: Vec<f32> = (0..N).map(|i| 2.0 * i as f32).collect();

    let mut adapter_name = String::new();
    // The clock stops inside the block, after readback and before the device is dropped. That
    // matches the tpt-matrix binary, which also stops before its objects are dropped.
    let (out, elapsed) = pollster::block_on(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })
            .await
            .expect("adapter");
        adapter_name = adapter.get_info().name.clone();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .expect("device");

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("add_arrays"),
            source: wgpu::ShaderSource::Wgsl(ADD_ARRAYS_WGSL.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("add_arrays"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
        let buf_a = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("a"),
            contents: bytemuck_floats(&a),
            usage,
        });
        let buf_b = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("b"),
            contents: bytemuck_floats(&b),
            usage,
        });
        let buf_c = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("c"),
            size: (N * 4) as u64,
            usage,
            mapped_at_creation: false,
        });
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("staging"),
            size: (N * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let layout = pipeline.get_bind_group_layout(0);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("add_arrays"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buf_a.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: buf_b.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: buf_c.as_entire_binding() },
            ],
        });

        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass =
                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups((N / 64) as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&buf_c, 0, &staging, 0, (N * 4) as u64);
        queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        rx.recv().expect("map callback").expect("map");
        let data = slice.get_mapped_range().expect("mapped range");
        let out: Vec<f32> = data
            .chunks_exact(4)
            .map(|c| f32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        drop(data);
        staging.unmap();
        let elapsed = start.elapsed();
        (out, elapsed)
    });

    for i in 0..N {
        if out[i] != a[i] + b[i] {
            eprintln!("wrong result at {i}: {} != {}", out[i], a[i] + b[i]);
            return ExitCode::FAILURE;
        }
    }
    println!("{}", elapsed.as_micros());
    eprintln!("adapter: {adapter_name}");
    ExitCode::SUCCESS
}

/// The floats as native-endian bytes, for buffer upload.
fn bytemuck_floats(values: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding and any bit pattern is a valid byte sequence; the slice covers
    // exactly the bytes of `values`.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), values.len() * 4) }
}
