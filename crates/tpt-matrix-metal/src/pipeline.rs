// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Shaders, pipelines and descriptor sets. MSL source is compiled at run time, so no offline
//! `.metallib` build is needed yet.

use std::ffi::{c_char, c_void, CString};
use std::ptr;

use tpt_matrix_core::{Error, Result};

use crate::device::Device;
use crate::dispatch::Bound;
use crate::objc::{self, Id, Object};

/// The `add_arrays` kernel in Metal Shading Language. Shipped as source.
pub const ADD_ARRAYS_MSL: &str = include_str!("../shaders/add_arrays.metal");
/// The `fill_image` kernel in Metal Shading Language. Writes `x + y * width` into an R32Float
/// image. Shipped as source.
pub const FILL_IMAGE_MSL: &str = include_str!("../shaders/fill_image.metal");
/// The `scale_uniform` kernel in Metal Shading Language. Shipped as source.
pub const SCALE_UNIFORM_MSL: &str = include_str!("../shaders/scale_uniform.metal");

/// Threadgroup size used by [`ComputePipeline::new`] until [`ComputePipeline::set_threads_per_group`]
/// changes it. Matches the `[numthreads(64, 1, 1)]` of the shared kernels.
const DEFAULT_THREADS_PER_GROUP: [usize; 3] = [64, 1, 1];

/// A compiled Metal library (`MTLLibrary`).
pub struct Library {
    raw: Object,
}

/// A function from a library (`MTLFunction`).
pub struct Function {
    raw: Object,
}

/// A compute pipeline state object (`MTLComputePipelineState`), the low-level object that
/// [`crate::CommandQueue::dispatch`] takes. Most code uses [`ComputePipeline`] instead.
pub struct PipelineState {
    raw: Object,
}

/// A compiled shader, ready to make pipelines from.
pub struct ShaderModule {
    library: Library,
}

/// What a shader binding expects. Matches the other backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingKind {
    /// A read-write buffer (`device` memory in MSL).
    StorageBuffer,
    /// A read-only parameter block (`constant` memory in MSL).
    UniformBuffer,
    /// A storage image (`texture2d<..., access::read_write>` or `access::write` in MSL).
    StorageImage,
    /// A sampler (`sampler` in MSL).
    Sampler,
}

/// A resource to bind to a [`BindingKind`] slot.
#[derive(Clone, Copy)]
pub enum Resource<'a> {
    /// For a [`BindingKind::StorageBuffer`] binding.
    StorageBuffer(&'a crate::StorageBuffer),
    /// For a [`BindingKind::UniformBuffer`] binding.
    UniformBuffer(&'a crate::UniformBuffer),
    /// For a [`BindingKind::StorageImage`] binding.
    StorageImage(&'a crate::StorageImage),
    /// For a [`BindingKind::Sampler`] binding.
    Sampler(&'a crate::Sampler),
}

/// A compute pipeline with its binding layout and threadgroup size.
pub struct ComputePipeline {
    state: PipelineState,
    kinds: Vec<BindingKind>,
    threads_per_group: [usize; 3],
}

/// Resources for one pipeline, in binding order. Holds retained references, so the resources
/// stay alive while work that uses the set is pending.
pub struct DescriptorSet {
    pub(crate) pipeline_key: usize,
    pub(crate) bound: Vec<Bound>,
}

/// Creates an `NSString` from UTF-8 text, owned by the caller.
fn ns_string(text: &str) -> Result<Object> {
    let c = CString::new(text).map_err(|_| Error::InvalidArgument("string contains a NUL byte"))?;
    let class = objc::class("NSString");
    if class.is_null() {
        return Err(Error::Unsupported("NSString class is not loaded"));
    }
    // SAFETY: `class` is a valid `NSString` class object. `stringWithUTF8String:` takes a
    // NUL-terminated C string and returns an autoreleased string.
    let ptr: Id = unsafe {
        objc::send1::<*const c_char, Id>(class, objc::sel("stringWithUTF8String:"), c.as_ptr())
    };
    if ptr.is_null() {
        return Err(Error::Unsupported("NSString could not be created"));
    }
    // SAFETY: `ptr` is a valid, non-null string that the autorelease pool keeps alive for now.
    Ok(unsafe { objc::own_borrowed(ptr) })
}

impl Device {
    /// Compiles Metal Shading Language source into a library
    /// (`-[MTLDevice newLibraryWithSource:options:error:]`).
    ///
    /// On failure the compiler's message is not surfaced yet, because `Error` cannot carry a
    /// dynamic string. Use `xcrun metal` to read the diagnostics while this is missing.
    pub fn new_library_from_source(&self, source: &str) -> Result<Library> {
        let source = ns_string(source)?;
        let mut error: Id = ptr::null_mut();
        // SAFETY: the device is a valid `MTLDevice`. `source` is a valid `NSString`. The
        // options argument is nil, which selects the default. `error` is a valid out-pointer
        // for an `NSError *`. The method returns a new `id<MTLLibrary>`, or nil with `error`
        // set.
        let ptr: Id = unsafe {
            objc::send3(
                self.raw().as_ptr(),
                objc::sel("newLibraryWithSource:options:error:"),
                source.as_ptr(),
                ptr::null_mut::<c_void>(),
                &mut error as *mut Id,
            )
        };
        if ptr.is_null() {
            return Err(Error::InvalidArgument("Metal source did not compile"));
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule.
        Ok(Library {
            raw: unsafe { Object::from_owned(ptr) },
        })
    }

    /// Creates a low-level compute pipeline state for `function`
    /// (`newComputePipelineStateWithFunction:error:`).
    pub fn new_compute_pipeline(&self, function: &Function) -> Result<PipelineState> {
        let mut error: Id = ptr::null_mut();
        // SAFETY: the device and `function` are valid Metal objects. `error` is a valid
        // out-pointer for an `NSError *`. The method returns a new pipeline, or nil with
        // `error` set.
        let ptr: Id = unsafe {
            objc::send2(
                self.raw().as_ptr(),
                objc::sel("newComputePipelineStateWithFunction:error:"),
                function.raw.as_ptr(),
                &mut error as *mut Id,
            )
        };
        if ptr.is_null() {
            return Err(Error::Unsupported("compute pipeline could not be created"));
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule.
        Ok(PipelineState {
            raw: unsafe { Object::from_owned(ptr) },
        })
    }
}

impl Library {
    /// Looks up a function by name (`newFunctionWithName:`).
    pub fn function(&self, name: &str) -> Result<Function> {
        let name = ns_string(name)?;
        // SAFETY: `raw` is a valid `MTLLibrary` and `name` is a valid `NSString`. The method
        // returns a new `id<MTLFunction>` or nil.
        let ptr: Id = unsafe {
            objc::send1(
                self.raw.as_ptr(),
                objc::sel("newFunctionWithName:"),
                name.as_ptr(),
            )
        };
        if ptr.is_null() {
            return Err(Error::InvalidArgument(
                "no function with that name in the library",
            ));
        }
        // SAFETY: `ptr` is non-null and owned, per the `new` rule.
        Ok(Function {
            raw: unsafe { Object::from_owned(ptr) },
        })
    }
}

impl ShaderModule {
    /// Compiles Metal Shading Language source. The kernels in the source are then looked up
    /// by name with [`ComputePipeline::new`].
    pub fn from_msl(device: &Device, source: &str) -> Result<Self> {
        Ok(Self {
            library: device.new_library_from_source(source)?,
        })
    }
}

impl PipelineState {
    /// Returns the underlying `MTLComputePipelineState` pointer. The pipeline still owns it.
    pub fn as_ptr(&self) -> Id {
        self.raw.as_ptr()
    }

    /// A retained reference to the pipeline object.
    pub(crate) fn raw_object(&self) -> Object {
        self.raw.clone()
    }
}

impl ComputePipeline {
    /// Creates a pipeline for the kernel named `entry` in `shader`. `bindings` lists what the
    /// kernel expects, in order, and [`DescriptorSet::new`] checks resources against it.
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        entry: &str,
        bindings: &[BindingKind],
    ) -> Result<Self> {
        let function = shader.library.function(entry)?;
        let state = device.new_compute_pipeline(&function)?;
        Ok(Self {
            state,
            kinds: bindings.to_vec(),
            threads_per_group: DEFAULT_THREADS_PER_GROUP,
        })
    }

    /// The binding layout this pipeline was created with.
    pub fn binding_kinds(&self) -> &[BindingKind] {
        &self.kinds
    }

    /// Sets the threadgroup size used by [`crate::Recorder::dispatch`]. Metal, unlike DX12, does
    /// not read the size from the shader, so it has to be given here. The default is
    /// `[64, 1, 1]`.
    pub fn set_threads_per_group(&mut self, threads: [u32; 3]) -> Result<()> {
        if threads.contains(&0) {
            return Err(Error::InvalidArgument("threadgroup size must be non-zero"));
        }
        self.threads_per_group = threads.map(|t| t as usize);
        Ok(())
    }

    pub(crate) fn state(&self) -> &PipelineState {
        &self.state
    }

    pub(crate) fn threads_per_group(&self) -> [usize; 3] {
        self.threads_per_group
    }

    /// Identifies this pipeline, so a descriptor set can be checked against it.
    pub(crate) fn key(&self) -> usize {
        self.state.as_ptr() as usize
    }
}

impl DescriptorSet {
    /// Builds a set for `pipeline` from `resources`, one per binding, in binding order.
    ///
    /// # Errors
    ///
    /// `InvalidArgument` if the count or a kind does not match the pipeline's layout.
    pub fn new(pipeline: &ComputePipeline, resources: &[Resource<'_>]) -> Result<Self> {
        if resources.len() != pipeline.kinds.len() {
            return Err(Error::InvalidArgument(
                "resource count does not match the pipeline",
            ));
        }
        let mut bound = Vec::with_capacity(resources.len());
        for (resource, kind) in resources.iter().zip(&pipeline.kinds) {
            let item = match (resource, kind) {
                (Resource::StorageBuffer(b), BindingKind::StorageBuffer) => {
                    Bound::Buffer(b.object())
                }
                (Resource::UniformBuffer(b), BindingKind::UniformBuffer) => {
                    Bound::Buffer(b.object())
                }
                (Resource::StorageImage(i), BindingKind::StorageImage) => Bound::Image(i.object()),
                (Resource::Sampler(s), BindingKind::Sampler) => Bound::Sampler(s.object()),
                _ => {
                    return Err(Error::InvalidArgument(
                        "resource kind does not match the binding",
                    ))
                }
            };
            bound.push(item);
        }
        Ok(Self {
            pipeline_key: pipeline.key(),
            bound,
        })
    }
}
