// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Checks on DXIL blobs that need no Direct3D. Kept out of the Windows-only modules so that
//! the fuzz target can run on any host.

use tpt_matrix_core::{Error, Result};

/// Checks the DXBC container header of a DXIL blob, without touching the driver.
pub(crate) fn check_dxil(dxil: &[u8]) -> Result<()> {
    // A DXBC container header is 32 bytes: magic, hash, version, total size, part count.
    if dxil.len() < 32 || &dxil[..4] != b"DXBC" {
        return Err(Error::InvalidArgument(
            "not a DXIL container (missing DXBC header)",
        ));
    }
    let total = u32::from_le_bytes([dxil[24], dxil[25], dxil[26], dxil[27]]) as usize;
    if total != dxil.len() {
        return Err(Error::InvalidArgument(
            "DXIL container size does not match its header",
        ));
    }
    Ok(())
}

/// Fuzzing entry point: runs the container check on arbitrary bytes. Built only under
/// `cargo fuzz` (`--cfg fuzzing`), so it is not part of the public API.
#[cfg(fuzzing)]
#[doc(hidden)]
pub fn fuzz_check_dxil(dxil: &[u8]) -> bool {
    check_dxil(dxil).is_ok()
}
