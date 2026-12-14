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
/// The SPIR-V header is five words: magic, version, generator, bound, schema.
const SPIRV_HEADER_WORDS: usize = 5;

/// Checks the header of a SPIR-V blob without touching the driver, and returns its words.
///
/// This is the only validation tpt-matrix does itself. It rejects blobs that are
/// truncated, misaligned or not SPIR-V. It does not check the instructions;
/// the driver does that when the module is created.
pub(crate) fn validate_spirv(spirv: &[u8]) -> Result<Vec<u32>> {
    if spirv.len() % 4 != 0 || spirv.len() < SPIRV_HEADER_WORDS * 4 {
        return Err(Error::InvalidArgument(
            "SPIR-V must be a whole number of words, at least a header long",
        ));
    }
    let words: Vec<u32> = spirv
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    if words[0] != SPIRV_MAGIC {
        return Err(Error::InvalidArgument("not SPIR-V (bad magic number)"));
    }
    Ok(words)
}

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
        let words = validate_spirv(spirv)?;

        let ctx = device.raw();
        let info = VkShaderModuleCreateInfo {
            sType: VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            codeSize: words.len() * 4,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Vec<u8> {
        let words = [SPIRV_MAGIC, 0x0001_0500, 0, 16, 0];
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn accepts_a_bare_header() {
        assert_eq!(validate_spirv(&header()).unwrap().len(), 5);
    }

    #[test]
    fn rejects_truncated_misaligned_and_empty_input() {
        let h = header();
        assert!(validate_spirv(&[]).is_err());
        assert!(validate_spirv(&h[..16]).is_err());
        assert!(validate_spirv(&h[..19]).is_err());
        assert!(validate_spirv(&h[..h.len() - 1]).is_err());
    }

    #[test]
    fn rejects_bad_magic() {
        let mut h = header();
        h[0] ^= 0xFF;
        assert!(validate_spirv(&h).is_err());
    }

    /// Deterministic random inputs: the validator must return a result and never panic.
    #[test]
    fn random_bytes_never_panic() {
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        for round in 0..2000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let len = (state % 96) as usize;
            let mut bytes: Vec<u8> = (0..len).map(|i| (state >> ((i % 8) * 8)) as u8).collect();
            // Every other round, start from a valid magic so the body is inspected too.
            if round % 2 == 0 && bytes.len() >= 4 {
                bytes[..4].copy_from_slice(&SPIRV_MAGIC.to_le_bytes());
            }
            let _ = validate_spirv(&bytes);
        }
    }
}
