// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions
//
// c[i] = a[i] + b[i], the same kernel as the Vulkan and DX12 add-arrays tests.
// Compiled at run time from source with newLibraryWithSource (no xcrun step yet).

#include <metal_stdlib>
using namespace metal;

kernel void add_arrays(device const float* a [[buffer(0)]],
                       device const float* b [[buffer(1)]],
                       device float* c [[buffer(2)]],
                       uint i [[thread_position_in_grid]]) {
    c[i] = a[i] + b[i];
}
