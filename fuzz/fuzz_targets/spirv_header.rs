// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

#![no_main]

use libfuzzer_sys::fuzz_target;

const SPIRV_MAGIC: u32 = 0x0723_0203;

fuzz_target!(|data: &[u8]| {
    if tpt_matrix_compute::fuzz_validate_spirv(data) {
        // Whatever the check accepts must be a whole, header-sized, SPIR-V blob.
        assert!(data.len() % 4 == 0 && data.len() >= 20, "accepted a malformed length");
        let magic = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        assert_eq!(magic, SPIRV_MAGIC, "accepted a bad magic number");
    }
});
