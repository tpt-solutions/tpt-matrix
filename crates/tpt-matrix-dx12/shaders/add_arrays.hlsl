// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions
//
// c[i] = a[i] + b[i] for 1024 floats. Binding i is register u{i}, matching the Vulkan
// shader's binding i. Compiled by tools/shaders/build_shaders.py.

RWStructuredBuffer<float> a : register(u0);
RWStructuredBuffer<float> b : register(u1);
RWStructuredBuffer<float> c : register(u2);

static const uint ELEMENT_COUNT = 1024;

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint i = id.x;
    if (i < ELEMENT_COUNT)
    {
        c[i] = a[i] + b[i];
    }
}
