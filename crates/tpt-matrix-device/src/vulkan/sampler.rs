// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkSampler, VkSamplerAddressMode, VkSamplerCreateInfo, VK_BORDER_COLOR_FLOAT_OPAQUE_BLACK,
    VK_COMPARE_OP_ALWAYS, VK_FILTER_LINEAR, VK_FILTER_NEAREST,
    VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE, VK_SAMPLER_ADDRESS_MODE_REPEAT,
    VK_SAMPLER_MIPMAP_MODE_NEAREST, VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
};
use tpt_matrix_core::Result;

use super::device::{Device, DeviceInner};

/// Texel filtering for a sampler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Pick the nearest texel.
    Nearest,
    /// Blend the four nearest texels.
    Linear,
}

/// Behaviour for coordinates outside `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressMode {
    /// Repeat the texture.
    Repeat,
    /// Clamp to the edge texel.
    ClampToEdge,
}

/// Sampler configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SamplerDesc {
    /// Filter used for both magnification and minification.
    pub filter: Filter,
    /// Address mode applied to all three axes.
    pub address: AddressMode,
}

impl Default for SamplerDesc {
    fn default() -> Self {
        Self {
            filter: Filter::Linear,
            address: AddressMode::ClampToEdge,
        }
    }
}

pub(crate) struct SamplerInner {
    device: Arc<DeviceInner>,
    pub(crate) handle: VkSampler,
}

// SAFETY: the sampler handle is immutable after creation and used only through
// recorded or bound commands, which keep this object alive.
unsafe impl Send for SamplerInner {}
unsafe impl Sync for SamplerInner {}

impl Drop for SamplerInner {
    fn drop(&mut self) {
        // SAFETY: last reference; no command or descriptor can still use it.
        unsafe {
            (self.device.cmds.vkDestroySampler)(self.device.handle, self.handle, core::ptr::null())
        }
    }
}

/// A sampler object, for shaders that sample textures in compute stages.
#[derive(Clone)]
pub struct Sampler {
    pub(crate) inner: Arc<SamplerInner>,
}

impl Sampler {
    /// The underlying `VkSampler`, for sibling crates that bind it.
    pub fn raw_handle(&self) -> VkSampler {
        self.inner.handle
    }

    /// Creates a sampler with the given configuration.
    pub fn new(device: &Device, desc: SamplerDesc) -> Result<Self> {
        let dev = Arc::clone(&device.inner);
        let to_filter = |f: Filter| match f {
            Filter::Nearest => VK_FILTER_NEAREST,
            Filter::Linear => VK_FILTER_LINEAR,
        };
        let to_address = |a: AddressMode| -> VkSamplerAddressMode {
            match a {
                AddressMode::Repeat => VK_SAMPLER_ADDRESS_MODE_REPEAT,
                AddressMode::ClampToEdge => VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            }
        };
        let info = VkSamplerCreateInfo {
            sType: VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            magFilter: to_filter(desc.filter),
            minFilter: to_filter(desc.filter),
            mipmapMode: VK_SAMPLER_MIPMAP_MODE_NEAREST,
            addressModeU: to_address(desc.address),
            addressModeV: to_address(desc.address),
            addressModeW: to_address(desc.address),
            mipLodBias: 0.0,
            anisotropyEnable: 0,
            maxAnisotropy: 1.0,
            compareEnable: 0,
            compareOp: VK_COMPARE_OP_ALWAYS,
            minLod: 0.0,
            maxLod: 0.0,
            borderColor: VK_BORDER_COLOR_FLOAT_OPAQUE_BLACK,
            unnormalizedCoordinates: 0,
        };
        let mut handle = VkSampler(0);
        // SAFETY: `info` is valid for the call; no allocator callbacks are used.
        check("vkCreateSampler", unsafe {
            (dev.cmds.vkCreateSampler)(dev.handle, &info, core::ptr::null(), &mut handle)
        })?;
        Ok(Self {
            inner: Arc::new(SamplerInner {
                device: dev,
                handle,
            }),
        })
    }
}
