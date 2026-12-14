// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::ffi::{c_char, c_void, CStr};

use tpt_matrix_core::{Error, Result};

use crate::objc::{self, Id, Object};

/// `MTLResourceStorageModeShared`: CPU and GPU share one allocation.
const STORAGE_MODE_SHARED: usize = 0;

/// A Metal device (`MTLDevice`) and its default command queue.
pub struct Device {
    raw: Object,
    queue: CommandQueue,
}

/// A Metal command queue (`MTLCommandQueue`). Cloning shares the same queue.
#[derive(Clone)]
pub struct CommandQueue {
    raw: Object,
    device_key: usize,
}

/// A shared-storage Metal buffer (`MTLBuffer`). Host reads and writes go straight to the
/// allocation the GPU also uses.
pub struct Buffer {
    raw: Object,
    contents: *mut u8,
    len: usize,
}

/// Entry point for the backend. Metal has no adapter list, so this only holds the state
/// needed to create devices.
pub struct Instance;

impl Instance {
    /// Creates the backend instance. Always succeeds on macOS.
    pub fn new(_application_name: &str) -> Result<Self> {
        Ok(Self)
    }

    /// Creates a device on the system default Metal device.
    pub fn create_device(&self) -> Result<Device> {
        Device::system_default()
    }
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
        let queue = command_queue_for(&raw)?;
        Ok(Self { raw, queue })
    }

    /// The device's default command queue. Used for work the public API runs synchronously.
    pub(crate) fn queue(&self) -> &CommandQueue {
        &self.queue
    }

    /// Identifies this device, so objects made on it can be checked against it.
    pub(crate) fn key(&self) -> usize {
        self.raw.as_ptr() as usize
    }

    /// The underlying `MTLDevice` object, owned by this device.
    pub(crate) fn raw(&self) -> &Object {
        &self.raw
    }

    /// The device name, as reported by `-[MTLDevice name]`.
    pub fn name(&self) -> Result<String> {
        // SAFETY: `raw` is a valid `MTLDevice`, and `name` is a zero-argument property
        // that returns an `NSString *`.
        let ns: Id = unsafe { objc::send0(self.raw.as_ptr(), objc::sel("name")) };
        if ns.is_null() {
            return Err(Error::Unsupported("MTLDevice name is unavailable"));
        }
        // SAFETY: `ns` is a valid `NSString`, and `UTF8String` returns a NUL-terminated
        // C string owned by the string. We copy it out before any autorelease pool drains.
        let utf8: *const c_char = unsafe { objc::send0(ns, objc::sel("UTF8String")) };
        if utf8.is_null() {
            return Err(Error::Unsupported("MTLDevice name is not UTF-8"));
        }
        // SAFETY: `utf8` is non-null and NUL-terminated per the `UTF8String` contract.
        let name = unsafe { CStr::from_ptr(utf8) };
        Ok(name.to_string_lossy().into_owned())
    }

    /// Creates a command queue (`-[MTLDevice newCommandQueue]`).
    pub fn new_command_queue(&self) -> Result<CommandQueue> {
        command_queue_for(&self.raw)
    }

    /// Creates a shared-storage buffer of `len` bytes, zero-initialised by the system.
    pub fn new_buffer(&self, len: usize) -> Result<Buffer> {
        if len == 0 {
            return Err(Error::InvalidArgument("buffer length must be non-zero"));
        }
        // SAFETY: `raw` is a valid `MTLDevice`. `newBufferWithLength:options:` takes an
        // `NSUInteger` length and `MTLResourceOptions` (an `NSUInteger`), and returns a new
        // `id<MTLBuffer>` that the caller owns.
        let ptr: Id = unsafe {
            objc::send2(
                self.raw.as_ptr(),
                objc::sel("newBufferWithLength:options:"),
                len,
                STORAGE_MODE_SHARED,
            )
        };
        if ptr.is_null() {
            return Err(Error::AllocationFailed { size: len as u64 });
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule above.
        let raw = unsafe { Object::from_owned(ptr) };
        // SAFETY: `ptr` is a valid `MTLBuffer`. `contents` returns the CPU address of the
        // shared allocation, which stays valid for as long as `raw` is alive.
        let contents: *mut c_void = unsafe { objc::send0(ptr, objc::sel("contents")) };
        if contents.is_null() {
            return Err(Error::Unsupported(
                "MTLBuffer contents is nil for shared storage",
            ));
        }
        Ok(Buffer {
            raw,
            contents: contents.cast::<u8>(),
            len,
        })
    }
}

/// Creates a command queue on `device` (`-[MTLDevice newCommandQueue]`).
fn command_queue_for(device: &Object) -> Result<CommandQueue> {
    // SAFETY: `device` is a valid `MTLDevice`. `newCommandQueue` takes no arguments and
    // returns a new `id<MTLCommandQueue>` that the caller owns (the `new` rule).
    let ptr: Id = unsafe { objc::send0(device.as_ptr(), objc::sel("newCommandQueue")) };
    if ptr.is_null() {
        return Err(Error::Unsupported("MTLDevice newCommandQueue returned nil"));
    }
    // SAFETY: `ptr` is non-null and owned, per the `new` rule above.
    let raw = unsafe { Object::from_owned(ptr) };
    Ok(CommandQueue {
        raw,
        device_key: device.as_ptr() as usize,
    })
}

impl CommandQueue {
    /// Identifies the device this queue belongs to.
    pub(crate) fn device_key(&self) -> usize {
        self.device_key
    }

    /// Returns the underlying `MTLCommandQueue` pointer. The queue still owns it.
    pub fn as_ptr(&self) -> Id {
        self.raw.as_ptr()
    }
}

impl Buffer {
    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True if the buffer is zero bytes long. Always false for buffers from `new_buffer`.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the underlying `MTLBuffer` pointer. The buffer still owns it.
    pub fn as_ptr(&self) -> Id {
        self.raw.as_ptr()
    }

    /// A retained reference to the buffer object, for keeping it alive in recorded work.
    pub(crate) fn object(&self) -> Object {
        self.raw.clone()
    }

    /// Copies `data` into the buffer starting at `offset`.
    pub fn write(&mut self, offset: usize, data: &[u8]) -> Result<()> {
        self.check_range(offset, data.len())?;
        // SAFETY: `check_range` keeps `offset..end` inside the allocation of `len` bytes,
        // `contents` is valid while `self` lives, and `data` cannot overlap the buffer
        // because `&mut self` is exclusive and `data` is a shared slice of host memory.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), self.contents.add(offset), data.len());
        }
        Ok(())
    }

    /// Copies bytes from the buffer starting at `offset` into `out`.
    pub fn read(&self, offset: usize, out: &mut [u8]) -> Result<()> {
        self.check_range(offset, out.len())?;
        // SAFETY: `check_range` keeps `offset..offset + out.len()` inside the allocation,
        // `contents` is valid while `self` lives, and `out` is exclusive host memory, so
        // it cannot overlap the buffer.
        unsafe {
            std::ptr::copy_nonoverlapping(self.contents.add(offset), out.as_mut_ptr(), out.len());
        }
        Ok(())
    }

    /// Fails unless `offset..offset + count` lies inside the buffer.
    fn check_range(&self, offset: usize, count: usize) -> Result<()> {
        match offset.checked_add(count) {
            Some(end) if end <= self.len => Ok(()),
            _ => Err(Error::InvalidArgument("buffer access is out of bounds")),
        }
    }
}
