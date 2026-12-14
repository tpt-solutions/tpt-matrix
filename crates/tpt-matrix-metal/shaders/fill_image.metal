// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions
//
// Writes x + y * width into an R32Float image, the same kernel as the Vulkan and DX12
// fill_image tests. Compiled at run time from source (no xcrun step yet).

#include <metal_stdlib>
using namespace metal;

kernel void fill_image(texture2d<float, access::write> target [[texture(0)]],
                       uint2 id [[thread_position_in_grid]]) {
    if (id.x >= target.get_width() || id.y >= target.get_height()) {
        return;
    }
    float value = float(id.x + id.y * target.get_width());
    target.write(float4(value, 0.0, 0.0, 1.0), id);
}
