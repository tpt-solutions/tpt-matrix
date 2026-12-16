// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use compute_starter::scale_on_gpu;

fn main() -> tpt_matrix::Result<()> {
    let input: Vec<f32> = (0..4096).map(|i| i as f32 * 0.5).collect();
    let output = scale_on_gpu(&input)?;
    let wrong = input
        .iter()
        .zip(&output)
        .filter(|(x, y)| (**x * 2.0 - **y).abs() > 1e-6)
        .count();
    if wrong == 0 {
        println!("ok: {} elements doubled on the GPU", output.len());
        Ok(())
    } else {
        eprintln!("error: {wrong} elements differ from the CPU result");
        std::process::exit(1);
    }
}
