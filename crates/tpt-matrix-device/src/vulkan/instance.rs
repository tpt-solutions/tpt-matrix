// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::ffi::CStr;
use std::sync::Arc;

use tpt_matrix_core::vulkan::loader::Loader;
use tpt_matrix_core::vulkan::sys::{
    InstanceCommands, VkApplicationInfo, VkInstance, VkInstanceCreateInfo, VkPhysicalDevice,
    VkPhysicalDeviceMemoryProperties, VkPhysicalDeviceProperties, VkQueueFamilyProperties,
    VK_PHYSICAL_DEVICE_TYPE_CPU, VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU,
    VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU, VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU,
    VK_QUEUE_COMPUTE_BIT, VK_STRUCTURE_TYPE_APPLICATION_INFO,
    VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
};
use tpt_matrix_core::vulkan::{self, API_VERSION_1_2};
use tpt_matrix_core::Result;

use super::device::Device;

/// Owns the loader and the `VkInstance`. Destroyed when the last clone drops.
pub(crate) struct InstanceInner {
    /// Keeps the library loaded while any handle derived from it exists.
    pub(crate) _loader: Loader,
    pub(crate) handle: VkInstance,
    pub(crate) cmds: InstanceCommands,
}

// SAFETY: the instance handle and its function table are immutable after
// creation, and the Vulkan spec allows the instance to be used from any thread
// as long as it is externally synchronized for its own destruction (done once,
// in `Drop`, when no other reference exists).
unsafe impl Send for InstanceInner {}
// SAFETY: see the Send impl above; shared access follows the same rules.
unsafe impl Sync for InstanceInner {}

impl Drop for InstanceInner {
    fn drop(&mut self) {
        // SAFETY: no other reference to the instance exists, so it is destroyed
        // exactly once with no allocator callbacks.
        unsafe { (self.cmds.vkDestroyInstance)(self.handle, core::ptr::null()) }
    }
}

/// Coarse classification of a physical GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AdapterKind {
    /// A discrete GPU with its own memory.
    Discrete,
    /// A GPU integrated with the CPU.
    Integrated,
    /// A virtualized GPU.
    Virtual,
    /// A software (CPU) implementation such as Lavapipe.
    Cpu,
    /// Anything the driver does not classify.
    Other,
}

/// A GPU that exposes a compute-capable queue family.
#[derive(Clone)]
pub struct Adapter {
    pub(crate) _instance: Arc<InstanceInner>,
    pub(crate) handle: VkPhysicalDevice,
    pub(crate) properties: VkPhysicalDeviceProperties,
    pub(crate) memory: VkPhysicalDeviceMemoryProperties,
    pub(crate) queue_family: u32,
    pub(crate) name: String,
    kind: AdapterKind,
}

impl Adapter {
    /// Driver-reported device name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The Vulkan API version the driver supports, packed as `VK_MAKE_API_VERSION`.
    pub fn api_version(&self) -> u32 {
        self.properties.apiVersion
    }

    /// Coarse device classification.
    pub fn kind(&self) -> AdapterKind {
        self.kind
    }

    /// The index of the queue family that supports compute.
    pub fn compute_queue_family(&self) -> u32 {
        self.queue_family
    }
}

impl std::fmt::Debug for Adapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Adapter")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("compute_queue_family", &self.queue_family)
            .finish()
    }
}

/// A Vulkan instance. Cheap to clone; all clones share one `VkInstance`.
#[derive(Clone)]
pub struct Instance {
    pub(crate) inner: Arc<InstanceInner>,
}

impl Instance {
    /// Loads the system Vulkan loader and creates an instance for Vulkan 1.2.
    pub fn new(application_name: &str) -> Result<Self> {
        let loader = Loader::load()?;
        let mut name = application_name.as_bytes().to_vec();
        name.push(0);
        let engine = b"tpt-matrix\0";

        let app = VkApplicationInfo {
            sType: VK_STRUCTURE_TYPE_APPLICATION_INFO,
            pNext: core::ptr::null(),
            pApplicationName: name.as_ptr() as *const _,
            applicationVersion: 0,
            pEngineName: engine.as_ptr() as *const _,
            engineVersion: 0,
            apiVersion: API_VERSION_1_2,
        };
        let create = VkInstanceCreateInfo {
            sType: VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            pApplicationInfo: &app,
            enabledLayerCount: 0,
            ppEnabledLayerNames: core::ptr::null(),
            enabledExtensionCount: 0,
            ppEnabledExtensionNames: core::ptr::null(),
        };

        let mut handle = VkInstance(core::ptr::null_mut());
        // SAFETY: `create` and `app` are valid for the call; the name buffers
        // outlive it; no allocator callbacks are used.
        let result =
            unsafe { (loader.global().vkCreateInstance)(&create, core::ptr::null(), &mut handle) };
        vulkan::check("vkCreateInstance", result)?;

        // SAFETY: the instance was just created from this loader's global table.
        let cmds = unsafe { InstanceCommands::load(loader.get_instance_proc_addr(), handle) }
            .map_err(|name| tpt_matrix_core::Error::MissingFunction { name })?;

        Ok(Self {
            inner: Arc::new(InstanceInner {
                _loader: loader,
                handle,
                cmds,
            }),
        })
    }

    /// Lists every physical GPU with a compute-capable queue family.
    pub fn adapters(&self) -> Result<Vec<Adapter>> {
        let cmds = &self.inner.cmds;
        let mut count = 0u32;
        // SAFETY: two-call enumeration: first query the count, then fill a
        // vector of exactly that length.
        let r = unsafe {
            (cmds.vkEnumeratePhysicalDevices)(self.inner.handle, &mut count, core::ptr::null_mut())
        };
        vulkan::check("vkEnumeratePhysicalDevices", r)?;
        let mut devices = vec![VkPhysicalDevice(core::ptr::null_mut()); count as usize];
        // SAFETY: `devices` has room for `count` handles, as reported by the first call.
        let r = unsafe {
            (cmds.vkEnumeratePhysicalDevices)(self.inner.handle, &mut count, devices.as_mut_ptr())
        };
        vulkan::check("vkEnumeratePhysicalDevices", r)?;
        devices.truncate(count as usize);

        let mut adapters = Vec::new();
        for pd in devices {
            // SAFETY: `pd` is a valid physical device of this instance; the
            // POD output structs are fully overwritten by the driver.
            let (properties, memory, families) = unsafe {
                let mut properties: VkPhysicalDeviceProperties = core::mem::zeroed();
                (cmds.vkGetPhysicalDeviceProperties)(pd, &mut properties);
                let mut memory: VkPhysicalDeviceMemoryProperties = core::mem::zeroed();
                (cmds.vkGetPhysicalDeviceMemoryProperties)(pd, &mut memory);
                let mut n = 0u32;
                (cmds.vkGetPhysicalDeviceQueueFamilyProperties)(pd, &mut n, core::ptr::null_mut());
                let mut families: Vec<VkQueueFamilyProperties> =
                    vec![core::mem::zeroed(); n as usize];
                (cmds.vkGetPhysicalDeviceQueueFamilyProperties)(pd, &mut n, families.as_mut_ptr());
                families.truncate(n as usize);
                (properties, memory, families)
            };
            let Some(queue_family) = families
                .iter()
                .position(|f| f.queueFlags & VK_QUEUE_COMPUTE_BIT != 0)
            else {
                continue;
            };
            // SAFETY: the driver guarantees a NUL-terminated name in this array.
            let name = unsafe { CStr::from_ptr(properties.deviceName.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            let kind = match properties.deviceType {
                VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU => AdapterKind::Discrete,
                VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU => AdapterKind::Integrated,
                VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU => AdapterKind::Virtual,
                VK_PHYSICAL_DEVICE_TYPE_CPU => AdapterKind::Cpu,
                _ => AdapterKind::Other,
            };
            adapters.push(Adapter {
                _instance: Arc::clone(&self.inner),
                handle: pd,
                properties,
                memory,
                queue_family: queue_family as u32,
                name,
                kind,
            });
        }
        Ok(adapters)
    }

    /// Picks the preferred adapter: discrete, then integrated, then anything else.
    pub fn select_adapter(&self) -> Result<Adapter> {
        let mut adapters = self.adapters()?;
        adapters.sort_by_key(|a| match a.kind {
            AdapterKind::Discrete => 0,
            AdapterKind::Integrated => 1,
            AdapterKind::Virtual => 2,
            AdapterKind::Other => 3,
            AdapterKind::Cpu => 4,
        });
        adapters
            .into_iter()
            .next()
            .ok_or(tpt_matrix_core::Error::NoSuitableDevice)
    }

    /// Creates a logical device with one compute queue on `adapter`.
    pub fn create_device(&self, adapter: &Adapter) -> Result<Device> {
        Device::create(self.inner.clone(), adapter)
    }
}
