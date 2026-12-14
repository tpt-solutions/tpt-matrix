// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkComponentMapping, VkExtent3D, VkFormat, VkFormatProperties, VkImage, VkImageCreateInfo,
    VkImageSubresourceRange, VkImageView, VkImageViewCreateInfo, VkMemoryRequirements,
    VK_COMPONENT_SWIZZLE_IDENTITY, VK_FORMAT_FEATURE_STORAGE_IMAGE_BIT,
    VK_FORMAT_R32G32B32A32_SFLOAT, VK_FORMAT_R32_SFLOAT, VK_FORMAT_R8G8B8A8_UNORM,
    VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_TILING_OPTIMAL,
    VK_IMAGE_TYPE_2D, VK_IMAGE_USAGE_STORAGE_BIT, VK_IMAGE_USAGE_TRANSFER_DST_BIT,
    VK_IMAGE_USAGE_TRANSFER_SRC_BIT, VK_IMAGE_VIEW_TYPE_2D, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
    VK_SAMPLE_COUNT_1_BIT, VK_SHARING_MODE_EXCLUSIVE, VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
    VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
};
use tpt_matrix_core::{Error, Result};

use super::device::{Device, DeviceInner};
use super::memory::Allocation;

/// Pixel formats supported for storage images in v1.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// One 32-bit float channel.
    R32Float,
    /// Four 32-bit float channels.
    Rgba32Float,
    /// Four 8-bit normalized channels.
    Rgba8Unorm,
}

impl ImageFormat {
    /// Bytes per pixel. Used to size staging buffers.
    pub fn bytes_per_pixel(self) -> u64 {
        match self {
            ImageFormat::R32Float => 4,
            ImageFormat::Rgba32Float => 16,
            ImageFormat::Rgba8Unorm => 4,
        }
    }

    fn vk(self) -> VkFormat {
        match self {
            ImageFormat::R32Float => VK_FORMAT_R32_SFLOAT,
            ImageFormat::Rgba32Float => VK_FORMAT_R32G32B32A32_SFLOAT,
            ImageFormat::Rgba8Unorm => VK_FORMAT_R8G8B8A8_UNORM,
        }
    }
}

/// The layouts a storage image moves between. Callers name both ends of each
/// transition, since the library does not track layouts across submissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageLayout {
    /// Contents undefined. Only valid as the source of the first transition.
    Undefined,
    /// Readable and writable by shaders.
    General,
    /// Source of a copy.
    TransferSrc,
    /// Destination of a copy.
    TransferDst,
}

pub(crate) struct ImageInner {
    pub(crate) device: Arc<DeviceInner>,
    pub(crate) handle: VkImage,
    pub(crate) view: VkImageView,
    allocation: Allocation,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: ImageFormat,
}

// SAFETY: the image and view are immutable after creation. The GPU accesses
// them only through recorded commands, and those keep this object alive.
unsafe impl Send for ImageInner {}
unsafe impl Sync for ImageInner {}

impl Drop for ImageInner {
    fn drop(&mut self) {
        let cmds = &self.device.cmds;
        // SAFETY: last reference, so no command can still use the view or image.
        // The view is destroyed before the image, and the memory is freed last.
        unsafe {
            (cmds.vkDestroyImageView)(self.device.handle, self.view, core::ptr::null());
            (cmds.vkDestroyImage)(self.device.handle, self.handle, core::ptr::null());
        }
        self.device.pools().free(self.allocation);
    }
}

/// A 2D image that compute shaders read and write as `image2D` (no sampling).
///
/// Images live in device-local memory where the hardware has it. Host data
/// moves in and out through buffers with recorded copies.
#[derive(Clone)]
pub struct StorageImage {
    pub(crate) inner: Arc<ImageInner>,
}

impl StorageImage {
    /// Creates a `width` x `height` storage image. Returns [`Error::Unsupported`]
    /// if the device cannot use `format` for storage.
    pub fn new(device: &Device, width: u32, height: u32, format: ImageFormat) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidArgument("image dimensions must be non-zero"));
        }
        let dev = Arc::clone(&device.inner);
        let cmds = &dev.cmds;
        let vk_format = format.vk();

        // SAFETY: the physical device belongs to this instance; the output is fully written by the driver.
        let props = unsafe {
            let mut props: VkFormatProperties = core::mem::zeroed();
            (dev._instance.cmds.vkGetPhysicalDeviceFormatProperties)(
                dev.physical,
                vk_format,
                &mut props,
            );
            props
        };
        if props.optimalTilingFeatures & VK_FORMAT_FEATURE_STORAGE_IMAGE_BIT == 0 {
            return Err(Error::Unsupported("storage images in this format"));
        }

        let create = VkImageCreateInfo {
            sType: VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            imageType: VK_IMAGE_TYPE_2D,
            format: vk_format,
            extent: VkExtent3D {
                width,
                height,
                depth: 1,
            },
            mipLevels: 1,
            arrayLayers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            tiling: VK_IMAGE_TILING_OPTIMAL,
            usage: VK_IMAGE_USAGE_STORAGE_BIT
                | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
                | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
            sharingMode: VK_SHARING_MODE_EXCLUSIVE,
            queueFamilyIndexCount: 0,
            pQueueFamilyIndices: core::ptr::null(),
            initialLayout: VK_IMAGE_LAYOUT_UNDEFINED,
        };
        let mut handle = VkImage(0);
        // SAFETY: `create` is fully initialized; no allocator callbacks are used.
        check("vkCreateImage", unsafe {
            (cmds.vkCreateImage)(dev.handle, &create, core::ptr::null(), &mut handle)
        })?;

        // Each failure below releases exactly what was created before it.
        // SAFETY: VkMemoryRequirements holds only integers, so all-zero is a valid value.
        let mut req: VkMemoryRequirements = unsafe { core::mem::zeroed() };
        // SAFETY: `handle` was created above and is valid.
        unsafe { (cmds.vkGetImageMemoryRequirements)(dev.handle, handle, &mut req) };
        let Some(memory_type) =
            dev.find_memory_type(req.memoryTypeBits, 0, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT)
        else {
            destroy_partial(&dev, handle, None, None);
            return Err(Error::NoSuitableDevice);
        };
        let allocation = match dev.pools().allocate(&dev, req, memory_type) {
            Ok(allocation) => allocation,
            Err(e) => {
                destroy_partial(&dev, handle, None, None);
                return Err(e);
            }
        };
        // SAFETY: memory and offset come from a live block and meet the image's alignment.
        if let Err(e) = check("vkBindImageMemory", unsafe {
            (cmds.vkBindImageMemory)(dev.handle, handle, allocation.memory, allocation.offset)
        }) {
            destroy_partial(&dev, handle, None, Some(allocation));
            return Err(e);
        }

        let view_info = VkImageViewCreateInfo {
            sType: VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            image: handle,
            viewType: VK_IMAGE_VIEW_TYPE_2D,
            format: vk_format,
            components: VkComponentMapping {
                r: VK_COMPONENT_SWIZZLE_IDENTITY,
                g: VK_COMPONENT_SWIZZLE_IDENTITY,
                b: VK_COMPONENT_SWIZZLE_IDENTITY,
                a: VK_COMPONENT_SWIZZLE_IDENTITY,
            },
            subresourceRange: VkImageSubresourceRange {
                aspectMask: VK_IMAGE_ASPECT_COLOR_BIT,
                baseMipLevel: 0,
                levelCount: 1,
                baseArrayLayer: 0,
                layerCount: 1,
            },
        };
        let mut view = VkImageView(0);
        // SAFETY: the image is bound above; `view_info` is valid for the call.
        if let Err(e) = check("vkCreateImageView", unsafe {
            (cmds.vkCreateImageView)(dev.handle, &view_info, core::ptr::null(), &mut view)
        }) {
            destroy_partial(&dev, handle, None, Some(allocation));
            return Err(e);
        }

        Ok(Self {
            inner: Arc::new(ImageInner {
                device: dev,
                handle,
                view,
                allocation,
                width,
                height,
                format,
            }),
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.inner.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.inner.height
    }

    /// Pixel format.
    pub fn format(&self) -> ImageFormat {
        self.inner.format
    }

    /// The underlying `VkImage`, for sibling crates that record commands.
    pub fn raw_handle(&self) -> VkImage {
        self.inner.handle
    }

    /// The image view used by descriptor sets.
    pub fn raw_view(&self) -> VkImageView {
        self.inner.view
    }
}

/// Releases a partially built image. Used on construction failure only.
fn destroy_partial(
    dev: &DeviceInner,
    image: VkImage,
    view: Option<VkImageView>,
    allocation: Option<Allocation>,
) {
    // SAFETY: these objects were created by `dev` in this constructor and never escaped.
    unsafe {
        if let Some(view) = view {
            (dev.cmds.vkDestroyImageView)(dev.handle, view, core::ptr::null());
        }
        (dev.cmds.vkDestroyImage)(dev.handle, image, core::ptr::null());
    }
    if let Some(allocation) = allocation {
        dev.pools().free(allocation);
    }
}
