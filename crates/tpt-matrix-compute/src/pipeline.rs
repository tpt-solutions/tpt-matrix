// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::ffi::CString;
use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkComputePipelineCreateInfo, VkDescriptorSetLayout, VkDescriptorSetLayoutBinding,
    VkDescriptorSetLayoutCreateInfo, VkDescriptorType, VkPipeline, VkPipelineCache,
    VkPipelineLayout, VkPipelineLayoutCreateInfo, VkPipelineShaderStageCreateInfo,
    VK_DESCRIPTOR_TYPE_SAMPLER, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
    VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
    VK_SHADER_STAGE_COMPUTE_BIT, VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
    VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
    VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
    VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
};
use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::vulkan::raw::Context;
use tpt_matrix_device::Device;

use crate::shader::ShaderModule;

/// The resource type a shader binding expects. Binding `i` takes the kind at index `i`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingKind {
    /// `buffer` block: read and write.
    StorageBuffer,
    /// `uniform` block: read only.
    UniformBuffer,
    /// `image2D`: read and write, no sampling.
    StorageImage,
    /// `sampler`: for use with separately bound textures.
    Sampler,
}

impl BindingKind {
    pub(crate) fn vk(self) -> VkDescriptorType {
        match self {
            BindingKind::StorageBuffer => VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
            BindingKind::UniformBuffer => VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
            BindingKind::StorageImage => VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
            BindingKind::Sampler => VK_DESCRIPTOR_TYPE_SAMPLER,
        }
    }
}

/// Maximum number of bindings in one set. Matches the lowest limit the spec guarantees.
pub(crate) const MAX_BINDINGS: usize = 32;

/// A compute pipeline and the layouts it needs.
///
/// Bindings live in descriptor set 0 and are visible to the compute stage.
/// Cloning is cheap and shares the pipeline.
#[derive(Clone)]
pub struct ComputePipeline {
    pub(crate) inner: Arc<PipelineInner>,
}

pub(crate) struct PipelineInner {
    pub(crate) ctx: Context,
    pub(crate) set_layout: VkDescriptorSetLayout,
    pub(crate) layout: VkPipelineLayout,
    pub(crate) pipeline: VkPipeline,
    bindings: Vec<BindingKind>,
}

// SAFETY: all fields are immutable handles after creation. Pipelines are usable
// from any thread. Destruction runs once, when the last Arc drops.
unsafe impl Send for PipelineInner {}
// SAFETY: the same invariant as the `Send` impl above.
unsafe impl Sync for PipelineInner {}

impl ComputePipeline {
    /// Creates a compute pipeline from `shader`'s `entry_point` with the given bindings.
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        entry_point: &str,
        bindings: &[BindingKind],
    ) -> Result<Self> {
        if bindings.is_empty() {
            return Err(Error::InvalidArgument(
                "a compute pipeline needs at least one binding",
            ));
        }
        if bindings.len() > MAX_BINDINGS {
            return Err(Error::InvalidArgument("at most 32 bindings are supported"));
        }
        let ctx = device.raw();
        let cmds = ctx.commands();
        let dev = ctx.handle();
        let entry = CString::new(entry_point)
            .map_err(|_| Error::InvalidArgument("entry point contains a NUL byte"))?;

        // Start with null handles so `Drop` cleans up whatever was created before a failure.
        let mut this = PipelineInner {
            ctx: ctx.clone(),
            set_layout: VkDescriptorSetLayout(0),
            layout: VkPipelineLayout(0),
            pipeline: VkPipeline(0),
            bindings: bindings.to_vec(),
        };

        let layout_bindings: Vec<VkDescriptorSetLayoutBinding> = bindings
            .iter()
            .enumerate()
            .map(|(i, kind)| VkDescriptorSetLayoutBinding {
                binding: i as u32,
                descriptorType: kind.vk(),
                descriptorCount: 1,
                stageFlags: VK_SHADER_STAGE_COMPUTE_BIT,
                pImmutableSamplers: core::ptr::null(),
            })
            .collect();
        let set_info = VkDescriptorSetLayoutCreateInfo {
            sType: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            bindingCount: layout_bindings.len() as u32,
            pBindings: layout_bindings.as_ptr(),
        };
        // SAFETY: `set_info` and `layout_bindings` are valid for the call.
        check("vkCreateDescriptorSetLayout", unsafe {
            (cmds.vkCreateDescriptorSetLayout)(
                dev,
                &set_info,
                core::ptr::null(),
                &mut this.set_layout,
            )
        })?;

        let layout_info = VkPipelineLayoutCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            setLayoutCount: 1,
            pSetLayouts: &this.set_layout,
            pushConstantRangeCount: 0,
            pPushConstantRanges: core::ptr::null(),
        };
        // SAFETY: `layout_info` points at `this.set_layout`, which lives for the call.
        check("vkCreatePipelineLayout", unsafe {
            (cmds.vkCreatePipelineLayout)(dev, &layout_info, core::ptr::null(), &mut this.layout)
        })?;

        let stage = VkPipelineShaderStageCreateInfo {
            sType: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            stage: VK_SHADER_STAGE_COMPUTE_BIT,
            module: shader.handle,
            pName: entry.as_ptr(),
            pSpecializationInfo: core::ptr::null(),
        };
        let create = VkComputePipelineCreateInfo {
            sType: VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            stage,
            layout: this.layout,
            basePipelineHandle: VkPipeline(0),
            basePipelineIndex: -1,
        };
        // SAFETY: `create` and the strings and handles it references are valid for the call.
        check("vkCreateComputePipelines", unsafe {
            (cmds.vkCreateComputePipelines)(
                dev,
                VkPipelineCache(0),
                1,
                &create,
                core::ptr::null(),
                &mut this.pipeline,
            )
        })?;
        Ok(Self {
            inner: Arc::new(this),
        })
    }

    /// The binding kinds, in binding order.
    pub fn bindings(&self) -> &[BindingKind] {
        &self.inner.bindings
    }
}

impl Drop for PipelineInner {
    fn drop(&mut self) {
        let cmds = self.ctx.commands();
        let dev = self.ctx.handle();
        // SAFETY: each handle is destroyed at most once and only if created (non-zero).
        // The pipeline goes first, since it references the layouts.
        unsafe {
            if self.pipeline.0 != 0 {
                (cmds.vkDestroyPipeline)(dev, self.pipeline, core::ptr::null());
            }
            if self.layout.0 != 0 {
                (cmds.vkDestroyPipelineLayout)(dev, self.layout, core::ptr::null());
            }
            if self.set_layout.0 != 0 {
                (cmds.vkDestroyDescriptorSetLayout)(dev, self.set_layout, core::ptr::null());
            }
        }
    }
}
