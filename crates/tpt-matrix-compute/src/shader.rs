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
/// Fuzzing entry point: runs the SPIR-V header check on arbitrary bytes. Built only under
/// `cargo fuzz` (`--cfg fuzzing`), so it is not part of the public API.
#[cfg(fuzzing)]
#[doc(hidden)]
pub fn fuzz_validate_spirv(spirv: &[u8]) -> bool {
    validate_spirv(spirv).is_ok()
}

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

    /// Deterministic generator for the mutation tests (xorshift64*).
    struct Rng(u64);

    impl Rng {
        fn new(seed: u64) -> Self {
            Self(seed | 1)
        }
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    /// Applies one random edit to `bytes`: a bit flip, a byte overwrite, an aligned word
    /// overwrite (which reaches header fields), a truncation, an insertion, or a copy of one
    /// range over another.
    fn mutate(bytes: &mut Vec<u8>, rng: &mut Rng) {
        if bytes.len() < 4 {
            bytes.push(rng.next() as u8);
            return;
        }
        match rng.below(6) {
            0 => {
                let i = rng.below(bytes.len());
                bytes[i] ^= 1 << rng.below(8);
            }
            1 => {
                let i = rng.below(bytes.len());
                bytes[i] = rng.next() as u8;
            }
            2 => {
                let word = rng.below(bytes.len() / 4) * 4;
                bytes[word..word + 4].copy_from_slice(&(rng.next() as u32).to_le_bytes());
            }
            3 => {
                let n = rng.below(bytes.len());
                bytes.truncate(n);
            }
            4 => {
                let at = rng.below(bytes.len() + 1);
                let extra: Vec<u8> = (0..1 + rng.below(16)).map(|_| rng.next() as u8).collect();
                bytes.splice(at..at, extra);
            }
            _ => {
                let len = 1 + rng.below(bytes.len().min(32));
                let from = rng.below(bytes.len() - len + 1);
                let to = rng.below(bytes.len() - len + 1);
                let chunk = bytes[from..from + len].to_vec();
                bytes[to..to + len].copy_from_slice(&chunk);
            }
        }
    }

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

    /// Mutation fuzzing from a real module: a shipped blob with 1 to 4 random edits each.
    /// The validator must return a result for every input, and an accepted input must keep
    /// the word count and the magic number.
    #[test]
    fn mutated_real_module_never_panics() {
        let base: &[u8] = include_bytes!("../shaders/add_arrays.spv");
        assert!(validate_spirv(base).is_ok());
        let mut rng = Rng::new(0x5EED_0001);
        let mut accepted = 0usize;
        for _ in 0..20_000 {
            let mut bytes = base.to_vec();
            for _ in 0..1 + rng.below(4) {
                mutate(&mut bytes, &mut rng);
            }
            if let Ok(words) = validate_spirv(&bytes) {
                accepted += 1;
                assert_eq!(words.len() * 4, bytes.len());
                assert_eq!(words[0], SPIRV_MAGIC);
            }
        }
        // Edits that leave the header alone are still accepted, so the accepted path runs.
        assert!(accepted > 0);
    }
}
