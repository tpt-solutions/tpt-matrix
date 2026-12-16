// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

use std::sync::Arc;

use tpt_matrix_core::vulkan::check;
use tpt_matrix_core::vulkan::sys::{
    VkDescriptorBufferInfo, VkDescriptorImageInfo, VkDescriptorPool, VkDescriptorPoolCreateInfo,
    VkDescriptorPoolSize, VkDescriptorSet, VkDescriptorSetAllocateInfo, VkDescriptorSetLayout,
    VkImageView, VkSampler, VkWriteDescriptorSet, VK_IMAGE_LAYOUT_GENERAL,
    VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
    VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, VK_WHOLE_SIZE,
};
use tpt_matrix_core::{Error, Result};
use tpt_matrix_device::vulkan::raw::Context;
use tpt_matrix_device::{Sampler, StorageBuffer, StorageImage, UniformBuffer};

use crate::pipeline::{BindingKind, ComputePipeline};

/// A resource to bind to one slot. Borrowed for the call; the set keeps its own clone.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Resource<'a> {
    /// A storage buffer, for a [`BindingKind::StorageBuffer`] slot.
    StorageBuffer(&'a StorageBuffer),
    /// A uniform buffer, for a [`BindingKind::UniformBuffer`] slot.
    UniformBuffer(&'a UniformBuffer),
    /// A storage image, for a [`BindingKind::StorageImage`] slot.
    StorageImage(&'a StorageImage),
    /// A sampler, for a [`BindingKind::Sampler`] slot.
    Sampler(&'a Sampler),
}

/// An owned clone of a bound resource, held so the set keeps it alive.
#[derive(Clone)]
pub(crate) enum Held {
    Storage(StorageBuffer),
    Uniform(UniformBuffer),
    Image(StorageImage),
    Sampler(Sampler),
}

/// Binds concrete resources to a pipeline's slots.
///
/// Recording the set into a command buffer keeps its resources alive, and marks
/// its buffers as in use until the submission's fence signals.
#[derive(Clone)]
pub struct DescriptorSet {
    pub(crate) inner: Arc<SetInner>,
}

pub(crate) struct SetInner {
    ctx: Context,
    pub(crate) pool: VkDescriptorPool,
    pub(crate) set: VkDescriptorSet,
    pub(crate) layout: VkDescriptorSetLayout,
    pub(crate) held: Vec<Held>,
}

// SAFETY: handles are immutable after creation. The set is written only inside
// `new`, before it is shared. Vulkan allows one set to be used in several command buffers.
unsafe impl Send for SetInner {}
// SAFETY: the same invariant as the `Send` impl above.
unsafe impl Sync for SetInner {}

impl DescriptorSet {
    /// Allocates a set for `pipeline` and binds `resources` to slots `0..n` in order.
    ///
    /// Each resource must match the kind of its slot, or the call fails with `InvalidArgument`.
    pub fn new(pipeline: &ComputePipeline, resources: &[Resource<'_>]) -> Result<Self> {
        let kinds = pipeline.bindings();
        if resources.len() != kinds.len() {
            return Err(Error::InvalidArgument(
                "resource count does not match the pipeline's bindings",
            ));
        }
        let mut held = Vec::with_capacity(resources.len());
        for (kind, res) in kinds.iter().zip(resources) {
            let matches = matches!(
                (kind, res),
                (BindingKind::StorageBuffer, Resource::StorageBuffer(_))
                    | (BindingKind::UniformBuffer, Resource::UniformBuffer(_))
                    | (BindingKind::StorageImage, Resource::StorageImage(_))
                    | (BindingKind::Sampler, Resource::Sampler(_))
            );
            if !matches {
                return Err(Error::InvalidArgument(
                    "resource kind does not match its binding",
                ));
            }
            held.push(match *res {
                Resource::StorageBuffer(b) => Held::Storage(b.clone()),
                Resource::UniformBuffer(b) => Held::Uniform(b.clone()),
                Resource::StorageImage(i) => Held::Image(i.clone()),
                Resource::Sampler(s) => Held::Sampler(s.clone()),
            });
        }

        let ctx = pipeline.inner.ctx.clone();
        let cmds = ctx.commands();
        let dev = ctx.handle();
        let layout = pipeline.inner.set_layout;

        let mut this = SetInner {
            ctx: ctx.clone(),
            pool: VkDescriptorPool(0),
            set: VkDescriptorSet(0),
            layout,
            held,
        };

        // One pool per set keeps lifetime trivial: destroying the pool frees the set.
        let pool_sizes: Vec<VkDescriptorPoolSize> = kinds
            .iter()
            .map(|k| VkDescriptorPoolSize {
                r#type: k.vk(),
                descriptorCount: 1,
            })
            .collect();
        let pool_info = VkDescriptorPoolCreateInfo {
            sType: VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
            pNext: core::ptr::null(),
            flags: 0,
            maxSets: 1,
            poolSizeCount: pool_sizes.len() as u32,
            pPoolSizes: pool_sizes.as_ptr(),
        };
        // SAFETY: `pool_info` and `pool_sizes` are valid for the call.
        check("vkCreateDescriptorPool", unsafe {
            (cmds.vkCreateDescriptorPool)(dev, &pool_info, core::ptr::null(), &mut this.pool)
        })?;

        let alloc = VkDescriptorSetAllocateInfo {
            sType: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
            pNext: core::ptr::null(),
            descriptorPool: this.pool,
            descriptorSetCount: 1,
            pSetLayouts: &layout,
        };
        // SAFETY: `alloc` and `layout` are valid for the call; the pool has room for one set.
        check("vkAllocateDescriptorSets", unsafe {
            (cmds.vkAllocateDescriptorSets)(dev, &alloc, &mut this.set)
        })?;

        // Descriptor info structs must outlive the update call, so collect them first.
        enum Info {
            Buffer(VkDescriptorBufferInfo),
            Image(VkDescriptorImageInfo),
        }
        let infos: Vec<Info> = this
            .held
            .iter()
            .map(|h| match h {
                Held::Storage(b) => Info::Buffer(VkDescriptorBufferInfo {
                    buffer: b.raw_handle(),
                    offset: 0,
                    range: VK_WHOLE_SIZE,
                }),
                Held::Uniform(b) => Info::Buffer(VkDescriptorBufferInfo {
                    buffer: b.raw_handle(),
                    offset: 0,
                    range: VK_WHOLE_SIZE,
                }),
                Held::Image(i) => Info::Image(VkDescriptorImageInfo {
                    sampler: VkSampler(0),
                    imageView: i.raw_view(),
                    imageLayout: VK_IMAGE_LAYOUT_GENERAL,
                }),
                Held::Sampler(s) => Info::Image(VkDescriptorImageInfo {
                    sampler: s.raw_handle(),
                    imageView: VkImageView(0),
                    imageLayout: VK_IMAGE_LAYOUT_GENERAL,
                }),
            })
            .collect();
        let writes: Vec<VkWriteDescriptorSet> = infos
            .iter()
            .enumerate()
            .map(|(i, info)| {
                let (buffer_info, image_info): (
                    *const VkDescriptorBufferInfo,
                    *const VkDescriptorImageInfo,
                ) = match info {
                    Info::Buffer(b) => (b, core::ptr::null()),
                    Info::Image(im) => (core::ptr::null(), im),
                };
                VkWriteDescriptorSet {
                    sType: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                    pNext: core::ptr::null(),
                    dstSet: this.set,
                    dstBinding: i as u32,
                    dstArrayElement: 0,
                    descriptorCount: 1,
                    descriptorType: kinds[i].vk(),
                    pImageInfo: image_info,
                    pBufferInfo: buffer_info,
                    pTexelBufferView: core::ptr::null(),
                }
            })
            .collect();
        // SAFETY: every pointer in `writes` targets an element of `infos`, which
        // lives until the call returns. The set was allocated above.
        unsafe {
            (cmds.vkUpdateDescriptorSets)(
                dev,
                writes.len() as u32,
                writes.as_ptr(),
                0,
                core::ptr::null(),
            )
        };

        Ok(Self {
            inner: Arc::new(this),
        })
    }
}

impl Drop for SetInner {
    fn drop(&mut self) {
        // SAFETY: the pool is destroyed once, which also frees its only set.
        unsafe {
            (self.ctx.commands().vkDestroyDescriptorPool)(
                self.ctx.handle(),
                self.pool,
                core::ptr::null(),
            )
        }
    }
}
