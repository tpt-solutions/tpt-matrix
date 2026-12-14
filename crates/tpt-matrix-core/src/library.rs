// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Runtime loading of driver libraries.
//!
//! Uses `LoadLibraryA` / `GetProcAddress` on Windows and `dlopen` / `dlsym`
//! elsewhere. Nothing is linked at build time, so the crate builds without
//! any Vulkan, Metal, or D3D SDK installed.

use crate::error::{Error, Result};
use core::ffi::{c_char, c_void, CStr};

#[cfg(windows)]
mod sys {
    use core::ffi::{c_char, c_void};

    #[link(name = "kernel32")]
    extern "system" {
        pub fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        pub fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *const c_void;
        pub fn FreeLibrary(module: *mut c_void) -> i32;
    }

    pub unsafe fn open(name: *const c_char) -> *mut c_void {
        unsafe { LoadLibraryA(name) }
    }
    pub unsafe fn symbol(handle: *mut c_void, name: *const c_char) -> *const c_void {
        unsafe { GetProcAddress(handle, name) }
    }
    pub unsafe fn close(handle: *mut c_void) {
        unsafe {
            FreeLibrary(handle);
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use core::ffi::{c_char, c_int, c_void};

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    const RTLD_NOW: c_int = 2;

    pub unsafe fn open(name: *const c_char) -> *mut c_void {
        unsafe { dlopen(name, RTLD_NOW) }
    }
    pub unsafe fn symbol(handle: *mut c_void, name: *const c_char) -> *const c_void {
        unsafe { dlsym(handle, name) as *const c_void }
    }
    pub unsafe fn close(handle: *mut c_void) {
        unsafe {
            dlclose(handle);
        }
    }
}

/// A dynamically loaded shared library. Unloaded on drop.
pub struct SharedLibrary {
    handle: *mut c_void,
}

// The handle is an OS module handle; the OS permits use from any thread.
unsafe impl Send for SharedLibrary {}
unsafe impl Sync for SharedLibrary {}

impl SharedLibrary {
    /// Tries each candidate file name in order and returns the first that opens.
    pub fn open(candidates: &'static [&'static str]) -> Result<Self> {
        for name in candidates {
            let mut bytes = Vec::with_capacity(name.len() + 1);
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
            let cname = match CStr::from_bytes_with_nul(&bytes) {
                Ok(c) => c,
                Err(_) => continue,
            };
            // SAFETY: `cname` is a valid NUL-terminated string for the call.
            let handle = unsafe { sys::open(cname.as_ptr()) };
            if !handle.is_null() {
                return Ok(Self { handle });
            }
        }
        Err(Error::LibraryUnavailable { tried: candidates })
    }

    /// Looks up a symbol and reinterprets it as `F`.
    ///
    /// # Safety
    /// `F` must be a function pointer type whose signature matches the symbol.
    /// Returns `None` if the symbol is absent.
    pub unsafe fn symbol<F: Copy>(&self, name: &CStr) -> Option<F> {
        assert_eq!(
            core::mem::size_of::<F>(),
            core::mem::size_of::<*const c_void>(),
            "symbol type must be pointer-sized"
        );
        // SAFETY: the handle is valid until `drop`; `name` is NUL-terminated.
        let ptr = unsafe { sys::symbol(self.handle, name.as_ptr() as *const c_char) };
        if ptr.is_null() {
            None
        } else {
            // SAFETY: sizes checked above; the caller vouches for the signature.
            Some(unsafe { core::mem::transmute_copy::<*const c_void, F>(&ptr) })
        }
    }
}

impl Drop for SharedLibrary {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by `open` and is closed exactly once.
        unsafe { sys::close(self.handle) }
    }
}
