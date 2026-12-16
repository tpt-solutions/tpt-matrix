// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use compute_starter::scale_on_gpu;

#[test]
fn doubles_every_element() {
    let input: Vec<f32> = (0..1000).map(|i| i as f32).collect();
    let output = scale_on_gpu(&input).expect("GPU work");
    for (i, (x, y)) in input.iter().zip(&output).enumerate() {
        assert_eq!(*y, 2.0 * x, "element {i}");
    }
}

#[test]
fn empty_input_gives_empty_output() {
    assert!(scale_on_gpu(&[]).expect("no GPU needed").is_empty());
}
