// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Libraries, functions and compute pipelines. MSL source is compiled at run time, so no
//! offline `.metallib` build is needed yet.

use std::ffi::{c_char, c_void, CString};
use std::ptr;

use tpt_matrix_core::{Error, Result};

use crate::device::Device;
use crate::objc::{self, Id, Object};

/// The `add_arrays` kernel in Metal Shading Language. Shipped as source; see the `.metal` file.
pub const ADD_ARRAYS_MSL: &str = include_str!("../shaders/add_arrays.metal");
/// The `fill_image` kernel in Metal Shading Language. Writes `x + y * width` into an R32Float
/// image. Shipped as source.
pub const FILL_IMAGE_MSL: &str = include_str!("../shaders/fill_image.metal");
/// The `scale_uniform` kernel in Metal Shading Language. Shipped as source.
pub const SCALE_UNIFORM_MSL: &str = include_str!("../shaders/scale_uniform.metal");

/// A compiled Metal library (`MTLLibrary`).
pub struct Library {
    raw: Object,
}

/// A function from a library (`MTLFunction`).
pub struct Function {
    raw: Object,
}

/// A compute pipeline state (`MTLComputePipelineState`).
pub struct ComputePipeline {
    raw: Object,
}

/// Creates an `NSString` from UTF-8 bytes, owned by the caller.
fn ns_string(text: &str) -> Result<Object> {
    let c = CString::new(text).map_err(|_| Error::InvalidArgument("string contains a NUL byte"))?;
    let class = objc::class("NSString");
    if class.is_null() {
        return Err(Error::Unsupported("NSString class is not loaded"));
    }
    // SAFETY: `class` is a valid `NSString` class object. `stringWithUTF8String:` takes a
    // NUL-terminated C string and returns an autoreleased string. We retain it into an
    // owned `Object` so it outlives the autorelease pool.
    let ptr: Id = unsafe {
        objc::send1::<*const c_char, Id>(class, objc::sel("stringWithUTF8String:"), c.as_ptr())
    };
    if ptr.is_null() {
        return Err(Error::Unsupported("NSString could not be created"));
    }
    // SAFETY: `ptr` is a valid, non-null string that the autorelease pool keeps alive for now.
    Ok(unsafe { objc::own_borrowed(ptr) })
}

impl Device {
    /// Compiles Metal Shading Language source into a library
    /// (`-[MTLDevice newLibraryWithSource:options:error:]`).
    ///
    /// On failure the compiler's message is not surfaced yet, because `Error` cannot carry a
    /// dynamic string. Use `xcrun metal` to read the diagnostics while this is missing.
    pub fn new_library_from_source(&self, source: &str) -> Result<Library> {
        let source = ns_string(source)?;
        let mut error: Id = ptr::null_mut();
        // SAFETY: the device is a valid `MTLDevice`. `source` is a valid `NSString`. The
        // options argument is nil, which selects the default. `error` is a valid out-pointer
        // for an `NSError *`. The method returns a new `id<MTLLibrary>`, or nil with `error`
        // set.
        let ptr: Id = unsafe {
            objc::send3(
                self.raw().as_ptr(),
                objc::sel("newLibraryWithSource:options:error:"),
                source.as_ptr(),
                ptr::null_mut::<c_void>(),
                &mut error as *mut Id,
            )
        };
        if ptr.is_null() {
            return Err(Error::InvalidArgument("Metal source did not compile"));
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule.
        Ok(Library {
            raw: unsafe { Object::from_owned(ptr) },
        })
    }

    /// Creates a compute pipeline for `function` (`newComputePipelineStateWithFunction:error:`).
    pub fn new_compute_pipeline(&self, function: &Function) -> Result<ComputePipeline> {
        let mut error: Id = ptr::null_mut();
        // SAFETY: the device and `function` are valid Metal objects. `error` is a valid
        // out-pointer for an `NSError *`. The method returns a new pipeline, or nil with
        // `error` set.
        let ptr: Id = unsafe {
            objc::send2(
                self.raw().as_ptr(),
                objc::sel("newComputePipelineStateWithFunction:error:"),
                function.raw.as_ptr(),
                &mut error as *mut Id,
            )
        };
        if ptr.is_null() {
            return Err(Error::Unsupported("compute pipeline could not be created"));
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule.
        Ok(ComputePipeline {
            raw: unsafe { Object::from_owned(ptr) },
        })
    }
}

impl Library {
    /// Looks up a function by name (`newFunctionWithName:`).
    pub fn function(&self, name: &str) -> Result<Function> {
        let name = ns_string(name)?;
        // SAFETY: `raw` is a valid `MTLLibrary` and `name` is a valid `NSString`. The method
        // returns a new `id<MTLFunction>` or nil.
        let ptr: Id = unsafe {
            objc::send1(
                self.raw.as_ptr(),
                objc::sel("newFunctionWithName:"),
                name.as_ptr(),
            )
        };
        if ptr.is_null() {
            return Err(Error::InvalidArgument(
                "no function with that name in the library",
            ));
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule.
        Ok(Function {
            raw: unsafe { Object::from_owned(ptr) },
        })
    }
}

impl ComputePipeline {
    /// Returns the underlying `MTLComputePipelineState` pointer. The pipeline still owns it.
    pub fn as_ptr(&self) -> Id {
        self.raw.as_ptr()
    }
}
