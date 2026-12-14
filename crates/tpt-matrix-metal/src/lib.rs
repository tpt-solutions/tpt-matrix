// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Metal compute backend for tpt-matrix. Scaffold.
//!
//! The backend is macOS-only. On other platforms this crate is empty, so the workspace
//! still builds everywhere. It links to the Objective-C runtime and the Metal framework
//! at build time; there is no build script and no bindgen step.
//!
//! Implemented so far: the Objective-C message-send bindings and the system default
//! `MTLDevice`. Everything else is still to come (see `todo.md`, Phase 4).
//!
//! Status: this scaffold type-checks for `x86_64-apple-darwin` from any host, but has not
//! been run on macOS hardware. Treat every call as unverified until the macOS CI job runs.

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "macos")]
mod device;
#[cfg(target_os = "macos")]
mod objc;

#[cfg(target_os = "macos")]
pub use device::Device;
#[cfg(target_os = "macos")]
pub use tpt_matrix_core::{Error, Result};
