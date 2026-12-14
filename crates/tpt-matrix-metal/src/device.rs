// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::ffi::CStr;

use tpt_matrix_core::{Error, Result};

use crate::objc::{self, Object};

/// A Metal device (`MTLDevice`) and the entry point for the backend.
pub struct Device {
    raw: Object,
}

impl Device {
    /// Returns the system default Metal device.
    ///
    /// Fails with `NoSuitableDevice` when no Metal device is present.
    pub fn system_default() -> Result<Self> {
        let ptr = objc::create_system_default_device();
        if ptr.is_null() {
            return Err(Error::NoSuitableDevice);
        }
        // SAFETY: `ptr` is non-null and follows the Create rule, so we own one reference.
        let raw = unsafe { Object::from_owned(ptr) };
        Ok(Self { raw })
    }

    /// The device name, as reported by `-[MTLDevice name]`.
    pub fn name(&self) -> Result<String> {
        // SAFETY: `raw` is a valid `MTLDevice`, and `name` is a zero-argument property
        // that returns an `NSString *`.
        let ns: objc::Id = unsafe { objc::send0(self.raw.as_ptr(), objc::sel("name")) };
        if ns.is_null() {
            return Err(Error::Unsupported("MTLDevice name is unavailable"));
        }
        // SAFETY: `ns` is a valid `NSString`, and `UTF8String` returns a NUL-terminated
        // C string owned by the string. We copy it out before any autorelease pool drains.
        let utf8: *const std::ffi::c_char = unsafe { objc::send0(ns, objc::sel("UTF8String")) };
        if utf8.is_null() {
            return Err(Error::Unsupported("MTLDevice name is not UTF-8"));
        }
        // SAFETY: `utf8` is non-null and NUL-terminated per the `UTF8String` contract.
        let name = unsafe { CStr::from_ptr(utf8) };
        Ok(name.to_string_lossy().into_owned())
    }
}
