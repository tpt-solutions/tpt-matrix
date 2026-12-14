// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions
//
// Writes x + y * width into a 32-bit float image. Binding 0 is the image (u0). Matches the
// Vulkan shader fill_image.comp. Compiled by tools/shaders/build_shaders.py.

RWTexture2D<float> target : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint width;
    uint height;
    target.GetDimensions(width, height);
    if (id.x < width && id.y < height)
    {
        target[id.xy] = float(id.x + id.y * width);
    }
}
