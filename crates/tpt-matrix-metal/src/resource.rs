// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Storage buffers, uniform buffers, storage images and samplers, with the same names and
//! method signatures as the other backends.

use std::ffi::c_void;

use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::{AddressMode, Filter, ImageFormat, SamplerDesc};

use crate::device::{Buffer, CommandQueue, Device};
use crate::objc::{self, Id, Object};

/// `MTLPixelFormatR32Float`.
const PIXEL_FORMAT_R32_FLOAT: usize = 55;
/// `MTLPixelFormatRGBA32Float`.
const PIXEL_FORMAT_RGBA32_FLOAT: usize = 125;
/// `MTLPixelFormatRGBA8Unorm`.
const PIXEL_FORMAT_RGBA8_UNORM: usize = 70;
/// `MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite`.
const TEXTURE_USAGE_READ_WRITE: usize = 1 | 2;
/// `MTLStorageModeManaged`. Works on Intel and Apple silicon. CPU readback needs a sync.
const STORAGE_MODE_MANAGED: usize = 1;

/// `MTLRegion`: an origin and a size, three `NSUInteger`s each.
#[repr(C)]
#[derive(Clone, Copy)]
struct MtlRegion {
    origin: [usize; 3],
    size: [usize; 3],
}

fn to_usize(value: u64) -> Result<usize> {
    usize::try_from(value).map_err(|_| Error::InvalidArgument("offset does not fit in usize"))
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

macro_rules! host_buffer {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        pub struct $name {
            buffer: Buffer,
        }

        impl $name {
            /// Creates a shared-storage buffer of `size` bytes.
            pub fn new(device: &Device, size: u64) -> Result<Self> {
                let len = usize::try_from(size).map_err(|_| Error::AllocationFailed { size })?;
                Ok(Self {
                    buffer: device.new_buffer(len)?,
                })
            }

            /// A retained reference to the buffer object, for keeping it alive in recorded work.
            pub(crate) fn object(&self) -> Object {
                self.buffer.object()
            }

            /// Size in bytes.
            pub fn size(&self) -> u64 {
                self.buffer.len() as u64
            }

            /// Copies `data` into the buffer at `offset`.
            pub fn write_bytes(&mut self, offset: u64, data: &[u8]) -> Result<()> {
                self.buffer.write(to_usize(offset)?, data)
            }

            /// Copies bytes from the buffer at `offset` into `out`.
            pub fn read_bytes(&self, offset: u64, out: &mut [u8]) -> Result<()> {
                self.buffer.read(to_usize(offset)?, out)
            }

            /// Copies `values` into the start of the buffer.
            pub fn write_f32(&mut self, values: &[f32]) -> Result<()> {
                self.write_bytes(0, &f32_bytes(values))
            }

            /// Copies the start of the buffer into `out`.
            pub fn read_f32(&self, out: &mut [f32]) -> Result<()> {
                let mut bytes = vec![0u8; out.len() * 4];
                self.read_bytes(0, &mut bytes)?;
                for (value, chunk) in out.iter_mut().zip(bytes.chunks_exact(4)) {
                    *value = f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                }
                Ok(())
            }
        }
    };
}

host_buffer! {
    /// A buffer the compute kernels read and write.
    StorageBuffer
}

host_buffer! {
    /// A small read-only buffer for kernel parameters.
    UniformBuffer
}

/// A 2D storage image (`MTLTexture`) that kernels can read and write.
pub struct StorageImage {
    texture: Object,
    queue: CommandQueue,
    width: u32,
    height: u32,
    format: ImageFormat,
}

fn pixel_format(format: ImageFormat) -> usize {
    match format {
        ImageFormat::R32Float => PIXEL_FORMAT_R32_FLOAT,
        ImageFormat::Rgba32Float => PIXEL_FORMAT_RGBA32_FLOAT,
        ImageFormat::Rgba8Unorm => PIXEL_FORMAT_RGBA8_UNORM,
    }
}

impl StorageImage {
    /// Creates a `width` by `height` image in `format`.
    pub fn new(device: &Device, width: u32, height: u32, format: ImageFormat) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidArgument("image dimensions must be non-zero"));
        }
        let class = objc::class("MTLTextureDescriptor");
        if class.is_null() {
            return Err(Error::Unsupported(
                "MTLTextureDescriptor class is not loaded",
            ));
        }
        // SAFETY: `class` is the valid `MTLTextureDescriptor` class. The factory method takes
        // a pixel format, two `NSUInteger` sizes and a `BOOL`, and returns an autoreleased
        // descriptor, which `own_borrowed` retains.
        let desc_ptr: Id = unsafe {
            objc::send4::<usize, usize, usize, bool, Id>(
                class,
                objc::sel("texture2DDescriptorWithPixelFormat:width:height:mipmapped:"),
                pixel_format(format),
                width as usize,
                height as usize,
                false,
            )
        };
        if desc_ptr.is_null() {
            return Err(Error::Unsupported(
                "texture descriptor could not be created",
            ));
        }
        // SAFETY: `desc_ptr` is valid and non-null, as checked above.
        let desc = unsafe { objc::own_borrowed(desc_ptr) };
        // SAFETY: `desc` is a valid descriptor. Both setters take an `NSUInteger` and return
        // nothing.
        unsafe {
            objc::send1::<usize, ()>(
                desc.as_ptr(),
                objc::sel("setUsage:"),
                TEXTURE_USAGE_READ_WRITE,
            );
            objc::send1::<usize, ()>(
                desc.as_ptr(),
                objc::sel("setStorageMode:"),
                STORAGE_MODE_MANAGED,
            );
        }
        // SAFETY: the device and `desc` are valid. `newTextureWithDescriptor:` returns a new
        // `id<MTLTexture>` that the caller owns, or nil.
        let tex_ptr: Id = unsafe {
            objc::send1::<Id, Id>(
                device.raw().as_ptr(),
                objc::sel("newTextureWithDescriptor:"),
                desc.as_ptr(),
            )
        };
        if tex_ptr.is_null() {
            let size = u64::from(width) * u64::from(height) * format.bytes_per_pixel();
            return Err(Error::AllocationFailed { size });
        }
        // SAFETY: `tex_ptr` is non-null and owned, per the `new` rule above.
        let texture = unsafe { Object::from_owned(tex_ptr) };
        Ok(Self {
            texture,
            queue: device.queue().clone(),
            width,
            height,
            format,
        })
    }

    /// A retained reference to the texture object, for keeping it alive in recorded work.
    pub(crate) fn object(&self) -> Object {
        self.texture.clone()
    }

    /// Width in texels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in texels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Pixel format.
    pub fn format(&self) -> ImageFormat {
        self.format
    }

    /// Bytes in one row of texels. Rows are tightly packed.
    fn row_bytes(&self) -> usize {
        self.width as usize * self.format.bytes_per_pixel() as usize
    }

    /// Bytes in the whole image.
    fn image_bytes(&self) -> usize {
        self.row_bytes() * self.height as usize
    }

    fn region(&self) -> MtlRegion {
        MtlRegion {
            origin: [0, 0, 0],
            size: [self.width as usize, self.height as usize, 1],
        }
    }

    /// Uploads `data`, which must hold exactly `width * height` tightly packed texels.
    pub fn write_bytes(&mut self, data: &[u8]) -> Result<()> {
        if data.len() != self.image_bytes() {
            return Err(Error::InvalidArgument("image upload has the wrong length"));
        }
        // SAFETY: `texture` is a valid `MTLTexture`. `replaceRegion:mipmapLevel:withBytes:
        // bytesPerRow:` reads `bytesPerRow * height` bytes from `data`, which the check above
        // makes exact, and returns nothing.
        unsafe {
            objc::send4::<MtlRegion, usize, *const c_void, usize, ()>(
                self.texture.as_ptr(),
                objc::sel("replaceRegion:mipmapLevel:withBytes:bytesPerRow:"),
                self.region(),
                0,
                data.as_ptr().cast(),
                self.row_bytes(),
            );
        }
        Ok(())
    }

    /// Downloads the image into `out`, which must hold exactly `width * height` texels. Waits
    /// for any GPU work that writes the image.
    pub fn read_bytes(&self, out: &mut [u8]) -> Result<()> {
        if out.len() != self.image_bytes() {
            return Err(Error::InvalidArgument(
                "image download has the wrong length",
            ));
        }
        self.queue.synchronize_texture(&self.texture)?;
        // SAFETY: `texture` is a valid `MTLTexture`. `getBytes:bytesPerRow:fromRegion:
        // mipmapLevel:` writes `bytesPerRow * height` bytes into `out`, which the check above
        // makes exact, and the GPU has finished writing the texture (see the sync above).
        unsafe {
            objc::send4::<*mut c_void, usize, MtlRegion, usize, ()>(
                self.texture.as_ptr(),
                objc::sel("getBytes:bytesPerRow:fromRegion:mipmapLevel:"),
                out.as_mut_ptr().cast(),
                self.row_bytes(),
                self.region(),
                0,
            );
        }
        Ok(())
    }
}

/// A texture sampler (`MTLSamplerState`).
pub struct Sampler {
    state: Object,
    desc: SamplerDesc,
}

impl Sampler {
    /// Creates a sampler from `desc`.
    pub fn new(device: &Device, desc: SamplerDesc) -> Result<Self> {
        let class = objc::class("MTLSamplerDescriptor");
        if class.is_null() {
            return Err(Error::Unsupported(
                "MTLSamplerDescriptor class is not loaded",
            ));
        }
        // SAFETY: `class` is the valid `MTLSamplerDescriptor` class. `new` returns an owned
        // descriptor (the `new` rule).
        let d_ptr: Id = unsafe { objc::send0(class, objc::sel("new")) };
        if d_ptr.is_null() {
            return Err(Error::Unsupported(
                "sampler descriptor could not be created",
            ));
        }
        // SAFETY: `d_ptr` is non-null and owned, per the `new` rule above.
        let d = unsafe { Object::from_owned(d_ptr) };
        let filter = match desc.filter {
            Filter::Nearest => 0usize,
            Filter::Linear => 1,
        };
        let address = match desc.address {
            AddressMode::ClampToEdge => 0usize,
            AddressMode::Repeat => 2,
        };
        // SAFETY: `d` is a valid descriptor. Each setter takes an `NSUInteger` and returns
        // nothing.
        unsafe {
            objc::send1::<usize, ()>(d.as_ptr(), objc::sel("setMinFilter:"), filter);
            objc::send1::<usize, ()>(d.as_ptr(), objc::sel("setMagFilter:"), filter);
            objc::send1::<usize, ()>(d.as_ptr(), objc::sel("setSAddressMode:"), address);
            objc::send1::<usize, ()>(d.as_ptr(), objc::sel("setTAddressMode:"), address);
            objc::send1::<usize, ()>(d.as_ptr(), objc::sel("setRAddressMode:"), address);
        }
        // SAFETY: the device and `d` are valid. `newSamplerStateWithDescriptor:` returns a new
        // `id<MTLSamplerState>` that the caller owns, or nil.
        let s_ptr: Id = unsafe {
            objc::send1::<Id, Id>(
                device.raw().as_ptr(),
                objc::sel("newSamplerStateWithDescriptor:"),
                d.as_ptr(),
            )
        };
        if s_ptr.is_null() {
            return Err(Error::Unsupported("sampler state could not be created"));
        }
        // SAFETY: `s_ptr` is non-null and owned, per the `new` rule above.
        let state = unsafe { Object::from_owned(s_ptr) };
        Ok(Self { state, desc })
    }

    /// A retained reference to the sampler state, for keeping it alive in recorded work.
    pub(crate) fn object(&self) -> Object {
        self.state.clone()
    }

    /// The configuration this sampler was created with.
    pub fn desc(&self) -> SamplerDesc {
        self.desc
    }
}
