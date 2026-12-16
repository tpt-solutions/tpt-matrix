// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Vulkan FFI: generated bindings, the runtime loader, and result mapping.

pub mod loader;
/// Generated Vulkan 1.2 compute FFI (see `tools/ffi-gen`).
///
/// Generated code has no per-block SAFETY comments, so the safety lint is off for this module only.
#[allow(clippy::undocumented_unsafe_blocks)]
pub mod sys;

use crate::error::{Error, Result};

/// Packs a Vulkan API version, equivalent to the C `VK_MAKE_API_VERSION` macro.
pub const fn make_api_version(variant: u32, major: u32, minor: u32, patch: u32) -> u32 {
    (variant << 29) | (major << 22) | (minor << 12) | patch
}

/// Vulkan 1.2, the minimum version the compute path requires.
pub const API_VERSION_1_2: u32 = make_api_version(0, 1, 2, 0);

/// Converts a raw `VkResult` into a tpt-matrix result. Non-negative codes are success.
pub fn check(api: &'static str, code: sys::VkResult) -> Result<()> {
    if code >= 0 {
        return Ok(());
    }
    Err(match code {
        sys::VK_ERROR_OUT_OF_HOST_MEMORY => Error::OutOfHostMemory,
        sys::VK_ERROR_OUT_OF_DEVICE_MEMORY => Error::OutOfDeviceMemory,
        sys::VK_ERROR_DEVICE_LOST => Error::DeviceLost,
        sys::VK_ERROR_FEATURE_NOT_PRESENT | sys::VK_ERROR_EXTENSION_NOT_PRESENT => {
            Error::Unsupported(api)
        }
        _ => Error::Backend { api, code },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_version_packs_fields() {
        assert_eq!(API_VERSION_1_2, (1 << 22) | (2 << 12));
        assert_eq!(make_api_version(0, 1, 0, 0) >> 22, 1);
    }

    #[test]
    fn check_maps_known_codes() {
        assert_eq!(check("t", sys::VK_SUCCESS), Ok(()));
        assert_eq!(check("t", sys::VK_INCOMPLETE), Ok(()));
        assert_eq!(
            check("t", sys::VK_ERROR_DEVICE_LOST),
            Err(Error::DeviceLost)
        );
        assert_eq!(
            check("t", sys::VK_ERROR_OUT_OF_DEVICE_MEMORY),
            Err(Error::OutOfDeviceMemory)
        );
        assert_eq!(
            check("vkX", -999),
            Err(Error::Backend {
                api: "vkX",
                code: -999
            })
        );
    }
}
