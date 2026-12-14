// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions
//
// dst[i] = src[i] * factor for 1024 floats. Binding 0 is the constant buffer (b0);
// bindings 1 and 2 are storage buffers (u1, u2). Matches the Vulkan shader's layout.
// Compiled by tools/shaders/build_shaders.py.

cbuffer Params : register(b0)
{
    float factor;
};

RWStructuredBuffer<float> src : register(u1);
RWStructuredBuffer<float> dst : register(u2);

static const uint ELEMENT_COUNT = 1024;

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint i = id.x;
    if (i < ELEMENT_COUNT)
    {
        dst[i] = src[i] * factor;
    }
}
