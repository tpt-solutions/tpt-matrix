// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkShaderModule, VkShaderModuleCreateInfo, VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
};
use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::vulkan::raw::Context;
use tpt_matrix_device::Device;

const SPIRV_MAGIC: u32 = 0x0723_0203;

/// A compiled SPIR-V module on a device.
pub struct ShaderModule {
    ctx: Context,
    pub(crate) handle: VkShaderModule,
}

impl ShaderModule {
    /// Creates a module from SPIR-V bytes (little-endian words, as produced by `glslc`).
    ///
    /// The bytes are copied, so they need no particular alignment.
    pub fn from_spirv(device: &Device, spirv: &[u8]) -> Result<Self> {
        if spirv.is_empty() || spirv.len() % 4 != 0 {
            return Err(Error::InvalidArgument(
                "SPIR-V length must be a non-zero multiple of 4",
            ));
        }
        let words: Vec<u32> = spirv
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        if words[0] != SPIRV_MAGIC {
            return Err(Error::InvalidArgument("not SPIR-V (bad magic number)"));
        }

        let ctx = device.raw();
        let info = VkShaderModuleCreateInfo {
            sType: VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            codeSize: spirv.len(),
            pCode: words.as_ptr(),
        };
        let mut handle = VkShaderModule(0);
        // SAFETY: `info` points at `words`, which lives for the call; the device handle is valid.
        check("vkCreateShaderModule", unsafe {
            (ctx.commands().vkCreateShaderModule)(
                ctx.handle(),
                &info,
                core::ptr::null(),
                &mut handle,
            )
        })?;
        Ok(Self { ctx, handle })
    }
}

impl Drop for ShaderModule {
    fn drop(&mut self) {
        // SAFETY: the module is not referenced by any live pipeline (pipelines
        // do not borrow it after creation), and the device is kept alive by `ctx`.
        unsafe {
            (self.ctx.commands().vkDestroyShaderModule)(
                self.ctx.handle(),
                self.handle,
                core::ptr::null(),
            )
        }
    }
}
