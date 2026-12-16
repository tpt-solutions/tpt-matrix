// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Reports what this machine can run tpt-matrix on, so setup problems show up before any code.
//!
//! It prints the platform, the Vulkan adapters the loader finds, and whether the offline shader
//! compilers are on `PATH`. It does not report memory heaps, which the public API does not expose.
//! Run with `cargo run -p tpt-matrix --example doctor`.

use std::process::Command;

use tpt_matrix::{Instance, Result};

fn tool_runs(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn report_vulkan() -> Result<()> {
    let instance = Instance::new("tpt-matrix doctor")?;
    let adapters = instance.adapters()?;
    if adapters.is_empty() {
        println!("vulkan: the loader was found, but it lists no adapters");
    }
    for adapter in adapters {
        println!(
            "vulkan adapter: {} ({:?}), compute queue family {}",
            adapter.name(),
            adapter.kind(),
            adapter.compute_queue_family()
        );
    }
    Ok(())
}

fn main() {
    println!("tpt-matrix doctor, version {}", env!("CARGO_PKG_VERSION"));
    println!(
        "platform: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    if let Err(e) = report_vulkan() {
        println!("vulkan: unavailable: {e}");
    }
    for (tool, purpose) in [
        ("glslc", "GLSL to SPIR-V, for Vulkan shaders"),
        ("dxc", "HLSL to DXIL, for DX12 shaders"),
    ] {
        let state = if tool_runs(tool) {
            "found"
        } else {
            "not found"
        };
        println!("{tool}: {state} ({purpose})");
    }
    println!(
        "backends compiled in: vulkan, dx12={}, metal={}",
        cfg!(feature = "dx12"),
        cfg!(feature = "metal")
    );
}
