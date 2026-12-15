// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if tpt_matrix_dx12::fuzz_check_dxil(data) {
        // Whatever the check accepts must be a DXBC container whose size field matches its length.
        assert!(data.len() >= 32 && &data[..4] == b"DXBC", "accepted a missing DXBC header");
        let total = u32::from_le_bytes([data[24], data[25], data[26], data[27]]) as usize;
        assert_eq!(total, data.len(), "accepted a size that does not match the header");
    }
});
