// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Backend-neutral descriptor types shared by every backend.
//!
//! These are plain data. Each backend maps them to its own API constants in its own
//! module, so the public names and variants are the same on every backend.

/// Pixel formats supported for storage images in v1.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
}

/// The layouts a storage image moves between. Callers name both ends of each
/// transition, since the library does not track layouts across submissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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

/// Texel filtering for a sampler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Filter {
    /// Pick the nearest texel.
    Nearest,
    /// Blend the four nearest texels.
    Linear,
}

/// Behaviour for coordinates outside `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AddressMode {
    /// Repeat the texture.
    Repeat,
    /// Clamp to the edge texel.
    ClampToEdge,
}

/// Sampler configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SamplerDesc {
    /// Filter used for both magnification and minification.
    pub filter: Filter,
    /// Address mode applied to all three axes.
    pub address: AddressMode,
}

impl Default for SamplerDesc {
    fn default() -> Self {
        Self {
            filter: Filter::Linear,
            address: AddressMode::ClampToEdge,
        }
    }
}
