// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Buffers and the host-access rules that protect them.
//!
//! A storage buffer lives in the default heap, so the GPU can write it. The host
//! reaches it through a staging copy, run on the helper list and waited on.
//! A uniform buffer lives in an upload heap that stays mapped, and the host writes it
//! directly. Both record the last submission that used them, and host access returns
//! [`Error::InUse`] until the GPU has passed that submission.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::{ImageFormat, ImageLayout, SamplerDesc};

use crate::command::{copy_region, transition};
use crate::device::{Device, DeviceInner, Keep};
use crate::ffi::{
    self, method, vt, ComPtr, Ptr, Range, HEAP_TYPE_CUSTOM, HEAP_TYPE_DEFAULT, HEAP_TYPE_READBACK,
    HEAP_TYPE_UPLOAD, RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, RESOURCE_FLAG_NONE,
    RESOURCE_STATE_COMMON, RESOURCE_STATE_COPY_DEST, RESOURCE_STATE_COPY_SOURCE,
    RESOURCE_STATE_GENERIC_READ, RESOURCE_STATE_UNORDERED_ACCESS,
};

/// Constant buffer views must be 256-byte aligned and sized.
const CBV_ALIGNMENT: u64 = 256;

/// A mapped pointer that stays valid until the resource is unmapped.
pub(crate) struct Mapped(*mut u8);

// SAFETY: the pointer refers to driver-owned memory that stays mapped while the
// owning resource is alive. Access is guarded by `BufferRes::last_submit`.
unsafe impl Send for Mapped {}
// SAFETY: see the Send impl above.
unsafe impl Sync for Mapped {}

/// The GPU-side state of one buffer, shared by the public wrappers and pending work.
pub(crate) struct BufferRes {
    pub(crate) resource: ComPtr,
    pub(crate) gpu_va: u64,
    mapped: Option<Mapped>,
    pub(crate) last_submit: AtomicU64,
    pub(crate) size: u64,
    pub(crate) device: Arc<DeviceInner>,
}

impl BufferRes {
    /// Creates a buffer of `alloc` bytes (at least `size`), in the given heap.
    /// Upload and readback heaps are mapped for their lifetime.
    fn create(
        device: &Arc<DeviceInner>,
        size: u64,
        alloc: u64,
        heap_type: u32,
        flags: u32,
        state: u32,
    ) -> Result<Self> {
        let resource = device.create_resource(alloc, heap_type, flags, state)?;

        // SAFETY: the resource is live. Index 11 is ID3D12Resource::GetGPUVirtualAddress.
        let gpu_va = unsafe {
            let f: unsafe extern "system" fn(Ptr) -> u64 =
                method(resource.as_ptr(), vt::RESOURCE_GET_GPU_VIRTUAL_ADDRESS);
            f(resource.as_ptr())
        };

        let mapped = if heap_type == HEAP_TYPE_DEFAULT {
            None
        } else {
            let mut data: *mut std::ffi::c_void = core::ptr::null_mut();
            // An upload resource is written, not read, so the read range is empty.
            // A readback resource is read in full, so the read range is null.
            let empty = Range { begin: 0, end: 0 };
            let read_range: *const Range = if heap_type == HEAP_TYPE_UPLOAD {
                &empty
            } else {
                core::ptr::null()
            };
            // SAFETY: the resource is live and `data` is a valid out pointer.
            // Index 8 is ID3D12Resource::Map.
            let hr = unsafe {
                let f: unsafe extern "system" fn(
                    Ptr,
                    u32,
                    *const Range,
                    *mut *mut std::ffi::c_void,
                ) -> ffi::Hresult = method(resource.as_ptr(), vt::RESOURCE_MAP);
                f(resource.as_ptr(), 0, read_range, &mut data)
            };
            ffi::check("ID3D12Resource::Map", hr)?;
            Some(Mapped(data as *mut u8))
        };

        Ok(Self {
            resource,
            gpu_va,
            mapped,
            last_submit: AtomicU64::new(0),
            size,
            device: device.clone(),
        })
    }

    /// The mapped base pointer. Only upload and readback buffers are mapped; other
    /// buffers return an error.
    fn mapped_ptr(&self) -> Result<*mut u8> {
        self.mapped
            .as_ref()
            .map(|m| m.0)
            .ok_or(Error::InvalidArgument("buffer is not host-visible"))
    }

    /// Fails with [`Error::InUse`] if the GPU has not yet finished the last submission
    /// that used this buffer.
    fn check_host_access(&self) -> Result<()> {
        if self.last_submit.load(Ordering::Acquire) > self.device.completed_value() {
            Err(Error::InUse)
        } else {
            Ok(())
        }
    }
}

impl Drop for BufferRes {
    fn drop(&mut self) {
        if self.mapped.is_some() {
            // SAFETY: the resource is mapped (checked above) and live. Index 9 is Unmap.
            unsafe {
                let f: unsafe extern "system" fn(Ptr, u32, *const Range) =
                    method(self.resource.as_ptr(), vt::RESOURCE_UNMAP);
                f(self.resource.as_ptr(), 0, core::ptr::null());
            }
        }
    }
}

fn check_range(size: u64, offset: u64, len: u64) -> Result<()> {
    match offset.checked_add(len) {
        Some(end) if end <= size => Ok(()),
        _ => Err(Error::InvalidArgument("range is outside the buffer")),
    }
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn f32_from_bytes(bytes: &[u8], out: &mut [f32]) {
    for (dst, chunk) in out.iter_mut().zip(bytes.chunks_exact(4)) {
        *dst = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
}

/// A buffer the GPU reads and writes through unordered access.
pub struct StorageBuffer {
    pub(crate) res: Arc<BufferRes>,
}

impl StorageBuffer {
    /// Creates a buffer of `size` bytes in device-local memory.
    pub fn new(device: &Device, size: u64) -> Result<Self> {
        if size == 0 {
            return Err(Error::InvalidArgument("buffer size must be non-zero"));
        }
        // Root UAVs are accessed as 32-bit words, so the allocation is padded to a word.
        let alloc = size.div_ceil(4) * 4;
        // Unified, cache-coherent adapters: the host maps the buffer and writes it in place.
        // Everywhere else the buffer stays in device-local memory behind staging copies.
        let heap_type = if device.inner.host_coherent_storage() {
            HEAP_TYPE_CUSTOM
        } else {
            HEAP_TYPE_DEFAULT
        };
        let res = BufferRes::create(
            &device.inner,
            size,
            alloc,
            heap_type,
            RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            RESOURCE_STATE_UNORDERED_ACCESS,
        )?;
        Ok(Self { res: Arc::new(res) })
    }

    /// The buffer size in bytes.
    pub fn size(&self) -> u64 {
        self.res.size
    }

    /// Copies `data` into the buffer at `offset`. Offset and length must be multiples of 4.
    ///
    /// Fails with [`Error::InUse`] while the GPU still uses the buffer.
    pub fn write_bytes(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        let len = data.len() as u64;
        check_range(self.size(), offset, len)?;
        if offset % 4 != 0 || len % 4 != 0 {
            return Err(Error::InvalidArgument(
                "offset and length must be multiples of 4",
            ));
        }
        if len == 0 {
            return Ok(());
        }
        self.res.check_host_access()?;

        if self.res.mapped.is_some() {
            // Host-visible storage: write in place. The GPU is idle (checked above).
            let base = self.res.mapped_ptr()?;
            // SAFETY: the range was checked against the size, the mapping covers the
            // allocation, and `data` does not overlap driver memory.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    data.as_ptr(),
                    base.add(offset as usize),
                    data.len(),
                );
            }
            return Ok(());
        }

        let staging = Arc::new(BufferRes::create(
            &self.res.device,
            len,
            len,
            HEAP_TYPE_UPLOAD,
            RESOURCE_FLAG_NONE,
            RESOURCE_STATE_GENERIC_READ,
        )?);
        // SAFETY: the staging buffer is mapped and at least `len` bytes long, and `data`
        // does not overlap driver memory.
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), staging.mapped_ptr()?, data.len());
        }
        let target = self.res.clone();
        self.res.device.run_helper(|list, keeps| {
            // SAFETY: `list` is the helper list, which is recording. Both resources are live
            // and stay in `keeps` until the copy has finished.
            unsafe {
                transition(
                    list,
                    target.resource.as_ptr(),
                    RESOURCE_STATE_UNORDERED_ACCESS,
                    RESOURCE_STATE_COPY_DEST,
                );
                copy_region(
                    list,
                    target.resource.as_ptr(),
                    offset,
                    staging.resource.as_ptr(),
                    0,
                    len,
                );
                transition(
                    list,
                    target.resource.as_ptr(),
                    RESOURCE_STATE_COPY_DEST,
                    RESOURCE_STATE_UNORDERED_ACCESS,
                );
            }
            keeps.push(Keep::Buffer(target.clone()));
            keeps.push(Keep::Buffer(staging.clone()));
            Ok(())
        })
    }

    /// Copies bytes out of the buffer into `out`, starting at `offset`.
    ///
    /// Fails with [`Error::InUse`] while the GPU still uses the buffer.
    pub fn read_bytes(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        let len = out.len() as u64;
        check_range(self.size(), offset, len)?;
        if offset % 4 != 0 || len % 4 != 0 {
            return Err(Error::InvalidArgument(
                "offset and length must be multiples of 4",
            ));
        }
        if len == 0 {
            return Ok(());
        }
        self.res.check_host_access()?;

        if self.res.mapped.is_some() {
            // Host-visible storage: read in place. The GPU is idle (checked above).
            let base = self.res.mapped_ptr()?;
            // SAFETY: as in `write_bytes`; `out` is a distinct Rust slice.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    base.add(offset as usize),
                    out.as_mut_ptr(),
                    out.len(),
                );
            }
            return Ok(());
        }

        let readback = Arc::new(BufferRes::create(
            &self.res.device,
            len,
            len,
            HEAP_TYPE_READBACK,
            RESOURCE_FLAG_NONE,
            RESOURCE_STATE_COPY_DEST,
        )?);
        let source = self.res.clone();
        self.res.device.run_helper(|list, keeps| {
            // SAFETY: `list` is the helper list, which is recording. Both resources are live
            // and stay in `keeps` until the copy has finished.
            unsafe {
                transition(
                    list,
                    source.resource.as_ptr(),
                    RESOURCE_STATE_UNORDERED_ACCESS,
                    RESOURCE_STATE_COPY_SOURCE,
                );
                copy_region(
                    list,
                    readback.resource.as_ptr(),
                    0,
                    source.resource.as_ptr(),
                    offset,
                    len,
                );
                transition(
                    list,
                    source.resource.as_ptr(),
                    RESOURCE_STATE_COPY_SOURCE,
                    RESOURCE_STATE_UNORDERED_ACCESS,
                );
            }
            keeps.push(Keep::Buffer(source.clone()));
            keeps.push(Keep::Buffer(readback.clone()));
            Ok(())
        })?;
        // The helper run waited for the copy, so the readback memory is now valid.
        // SAFETY: the readback buffer is mapped and at least `len` bytes long. The GPU
        // has finished writing it.
        unsafe {
            core::ptr::copy_nonoverlapping(readback.mapped_ptr()?, out.as_mut_ptr(), out.len());
        }
        Ok(())
    }

    /// Writes `values` at the start of the buffer.
    pub fn write_f32(&mut self, values: &[f32]) -> Result<()> {
        self.write_bytes(0, &f32_bytes(values))
    }

    /// Reads `out.len()` floats from the start of the buffer.
    pub fn read_f32(&self, out: &mut [f32]) -> Result<()> {
        let mut bytes = vec![0u8; out.len() * 4];
        self.read_bytes(0, &mut bytes)?;
        f32_from_bytes(&bytes, out);
        Ok(())
    }
}

/// A small read-only buffer, bound as a root constant buffer view.
pub struct UniformBuffer {
    pub(crate) res: Arc<BufferRes>,
}

impl UniformBuffer {
    /// Creates a uniform buffer of `size` bytes in host-visible memory.
    pub fn new(device: &Device, size: u64) -> Result<Self> {
        if size == 0 {
            return Err(Error::InvalidArgument("buffer size must be non-zero"));
        }
        let alloc = size.div_ceil(CBV_ALIGNMENT) * CBV_ALIGNMENT;
        let res = BufferRes::create(
            &device.inner,
            size,
            alloc,
            HEAP_TYPE_UPLOAD,
            RESOURCE_FLAG_NONE,
            RESOURCE_STATE_GENERIC_READ,
        )?;
        Ok(Self { res: Arc::new(res) })
    }

    /// The buffer size in bytes.
    pub fn size(&self) -> u64 {
        self.res.size
    }

    /// Writes `data` into the buffer at `offset`.
    ///
    /// Fails with [`Error::InUse`] while the GPU still uses the buffer.
    pub fn write_bytes(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        check_range(self.size(), offset, data.len() as u64)?;
        self.res.check_host_access()?;
        let base = self.res.mapped_ptr()?;
        // SAFETY: the range was checked against the size, the mapping covers the allocation
        // (at least `size` bytes), and the GPU is not reading the buffer (checked above).
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), base.add(offset as usize), data.len());
        }
        Ok(())
    }

    /// Reads bytes from the buffer at `offset`.
    ///
    /// Fails with [`Error::InUse`] while the GPU still uses the buffer.
    pub fn read_bytes(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        check_range(self.size(), offset, out.len() as u64)?;
        self.res.check_host_access()?;
        let base = self.res.mapped_ptr()?;
        // SAFETY: as in `write_bytes`.
        unsafe {
            core::ptr::copy_nonoverlapping(base.add(offset as usize), out.as_mut_ptr(), out.len());
        }
        Ok(())
    }

    /// Writes `values` at the start of the buffer.
    pub fn write_f32(&mut self, values: &[f32]) -> Result<()> {
        self.write_bytes(0, &f32_bytes(values))
    }
}

/// The GPU-side state of one 2D image, shared by the public wrapper and pending work.
pub(crate) struct ImageRes {
    pub(crate) resource: ComPtr,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: ImageFormat,
    /// The state after the last transition recorded for this image. Used when a transition
    /// names [`ImageLayout::Undefined`] as its source.
    pub(crate) state: AtomicU32,
    pub(crate) device: Arc<DeviceInner>,
}

/// The DXGI format for each storage image format.
pub(crate) fn dxgi_format(format: ImageFormat) -> u32 {
    match format {
        ImageFormat::R32Float => ffi::DXGI_FORMAT_R32_FLOAT,
        ImageFormat::Rgba32Float => ffi::DXGI_FORMAT_R32G32B32A32_FLOAT,
        ImageFormat::Rgba8Unorm => ffi::DXGI_FORMAT_R8G8B8A8_UNORM,
        _ => unreachable!(
            "unhandled image format variant: this backend predates the tpt-matrix-device enum"
        ),
    }
}

/// The resource state for each layout a transition can name.
pub(crate) fn layout_state(layout: ImageLayout) -> Option<u32> {
    match layout {
        ImageLayout::Undefined => None,
        ImageLayout::General => Some(RESOURCE_STATE_UNORDERED_ACCESS),
        ImageLayout::TransferSrc => Some(RESOURCE_STATE_COPY_SOURCE),
        ImageLayout::TransferDst => Some(RESOURCE_STATE_COPY_DEST),
        _ => unreachable!(
            "unhandled image layout variant: this backend predates the tpt-matrix-device enum"
        ),
    }
}

/// A 2D image that compute shaders read and write as an unordered access view.
#[derive(Clone)]
pub struct StorageImage {
    pub(crate) res: Arc<ImageRes>,
}

impl StorageImage {
    /// Creates a `width` x `height` image in the default heap. It starts in
    /// [`ImageLayout::Undefined`]. Record a transition before the first use.
    pub fn new(device: &Device, width: u32, height: u32, format: ImageFormat) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidArgument(
                "image width and height must be non-zero",
            ));
        }
        let resource = device.inner.create_texture(
            width,
            height,
            dxgi_format(format),
            RESOURCE_STATE_COMMON,
        )?;
        Ok(Self {
            res: Arc::new(ImageRes {
                resource,
                width,
                height,
                format,
                state: AtomicU32::new(RESOURCE_STATE_COMMON),
                device: device.inner.clone(),
            }),
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.res.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.res.height
    }

    /// Pixel format.
    pub fn format(&self) -> ImageFormat {
        self.res.format
    }
}

/// A sampler. Direct3D 12 keeps samplers in descriptor heaps, so this holds the
/// description and each [`crate::DescriptorSet`] writes it into its own heap.
#[derive(Clone)]
pub struct Sampler {
    pub(crate) device: Arc<DeviceInner>,
    pub(crate) desc: SamplerDesc,
}

impl Sampler {
    /// Creates a sampler on `device`.
    pub fn new(device: &Device, desc: SamplerDesc) -> Result<Self> {
        Ok(Self {
            device: device.inner.clone(),
            desc,
        })
    }

    /// The sampler's configuration.
    pub fn desc(&self) -> SamplerDesc {
        self.desc
    }
}
