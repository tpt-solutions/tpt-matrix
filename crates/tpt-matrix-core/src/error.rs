// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! The single error type used across tpt-matrix.
//!
//! Errors are returned as values. The crates never log: callers decide how to
//! report them. See `docs/decisions.md` for the rationale.

use core::fmt;

/// Result alias used throughout tpt-matrix.
pub type Result<T> = core::result::Result<T, Error>;

/// Errors reported by tpt-matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A driver library could not be opened. Lists the names that were tried.
    LibraryUnavailable {
        /// Library file names that were attempted, in order.
        tried: &'static [&'static str],
    },
    /// A required entry point is missing from the driver.
    MissingFunction {
        /// Name of the missing entry point.
        name: &'static str,
    },
    /// No physical device satisfies the requirements.
    NoSuitableDevice,
    /// The caller passed an argument the API cannot accept.
    InvalidArgument(&'static str),
    /// The device was lost (driver reset, hot-unplug). Recreate all resources.
    DeviceLost,
    /// The host ran out of memory.
    OutOfHostMemory,
    /// The device ran out of memory.
    OutOfDeviceMemory,
    /// The allocator could not satisfy a request of this many bytes.
    AllocationFailed {
        /// Requested size in bytes.
        size: u64,
    },
    /// A wait expired before the GPU finished.
    Timeout,
    /// The resource is still referenced by pending GPU work. Wait on its fence first.
    InUse,
    /// A backend call returned a result code with no more specific mapping.
    Backend {
        /// Which API produced the code, for example `"vkQueueSubmit"`.
        api: &'static str,
        /// The raw result code as the API reported it.
        code: i32,
    },
    /// The requested operation is not implemented by this backend.
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::LibraryUnavailable { tried } => {
                write!(f, "no driver library could be opened (tried {:?})", tried)
            }
            Error::MissingFunction { name } => {
                write!(f, "driver does not provide required function `{}`", name)
            }
            Error::NoSuitableDevice => write!(f, "no suitable GPU device was found"),
            Error::InvalidArgument(what) => write!(f, "invalid argument: {}", what),
            Error::DeviceLost => write!(f, "the GPU device was lost"),
            Error::OutOfHostMemory => write!(f, "out of host memory"),
            Error::OutOfDeviceMemory => write!(f, "out of device memory"),
            Error::AllocationFailed { size } => {
                write!(f, "could not allocate {} bytes of device memory", size)
            }
            Error::Timeout => write!(f, "timed out waiting for the GPU"),
            Error::InUse => write!(f, "resource is in use by pending GPU work"),
            Error::Backend { api, code } => write!(f, "{} failed with code {}", api, code),
            Error::Unsupported(what) => write!(f, "not supported by this backend: {}", what),
        }
    }
}

impl std::error::Error for Error {}
