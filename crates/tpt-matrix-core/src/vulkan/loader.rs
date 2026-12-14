// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Loads the Vulkan loader library and its global entry points.

use super::sys::{GlobalCommands, PFN_vkGetInstanceProcAddr};
use crate::error::{Error, Result};
use crate::library::SharedLibrary;
use core::ffi::CStr;

#[cfg(windows)]
const LIBRARY_NAMES: &[&str] = &["vulkan-1.dll"];
#[cfg(target_os = "macos")]
const LIBRARY_NAMES: &[&str] = &["libvulkan.1.dylib", "libMoltenVK.dylib"];
#[cfg(not(any(windows, target_os = "macos")))]
const LIBRARY_NAMES: &[&str] = &["libvulkan.so.1", "libvulkan.so"];

/// An opened Vulkan loader with its global-level commands resolved.
///
/// Dropping the loader unloads the library, so every instance and device
/// created from it must already be destroyed.
pub struct Loader {
    library: SharedLibrary,
    get_instance_proc_addr: PFN_vkGetInstanceProcAddr,
    global: GlobalCommands,
}

impl Loader {
    /// Opens the system Vulkan loader.
    pub fn load() -> Result<Self> {
        let library = SharedLibrary::open(LIBRARY_NAMES)?;
        let name = CStr::from_bytes_with_nul(b"vkGetInstanceProcAddr\0")
            .expect("static name is NUL-terminated");
        // SAFETY: the loader exports vkGetInstanceProcAddr with this signature.
        let get_instance_proc_addr: PFN_vkGetInstanceProcAddr = unsafe { library.symbol(name) }
            .ok_or(Error::MissingFunction {
                name: "vkGetInstanceProcAddr",
            })?;
        // SAFETY: `get_instance_proc_addr` came from the loader itself.
        let global = unsafe { GlobalCommands::load(get_instance_proc_addr) }
            .map_err(|name| Error::MissingFunction { name })?;
        Ok(Self {
            library,
            get_instance_proc_addr,
            global,
        })
    }

    /// Global-level commands such as `vkCreateInstance`.
    pub fn global(&self) -> &GlobalCommands {
        &self.global
    }

    /// The loader's `vkGetInstanceProcAddr`.
    pub fn get_instance_proc_addr(&self) -> PFN_vkGetInstanceProcAddr {
        self.get_instance_proc_addr
    }

    /// Keeps the library alive for as long as the loader is alive.
    pub fn library(&self) -> &SharedLibrary {
        &self.library
    }
}
