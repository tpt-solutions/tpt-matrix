// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions
//
// dst[i] = src[i] * params.factor, the same kernel as the Vulkan and DX12 scale tests.
// Compiled at run time from source with newLibraryWithSource (no xcrun step yet).

#include <metal_stdlib>
using namespace metal;

struct Params {
    float factor;
};

kernel void scale_uniform(constant Params& params [[buffer(0)]],
                          device const float* src [[buffer(1)]],
                          device float* dst [[buffer(2)]],
                          uint i [[thread_position_in_grid]]) {
    dst[i] = src[i] * params.factor;
}
