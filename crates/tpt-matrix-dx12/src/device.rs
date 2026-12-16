// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Instances, adapters, devices, the direct queue and the shared fence.
//!
//! One direct queue and one fence per device. Every submission signals the fence
//! with the next value, and keeps the resources it uses alive until the fence
//! passes that value. Host-side copies run through a helper command list that is
//! always waited on before it returns.

use std::collections::VecDeque;
use std::ffi::CStr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tpt_matrix_core::library::SharedLibrary;
use tpt_matrix_core::{Error, Result};

use crate::ffi::{
    self, check, method, vt, ComPtr, CommandQueueDesc, D3d12CreateDeviceFn,
    D3d12SerializeRootSignatureFn, Event, Hresult, Ptr, COMMAND_LIST_TYPE_DIRECT,
    COMMAND_QUEUE_FLAG_NONE, D3D_FEATURE_LEVEL_11_0, FENCE_FLAG_NONE, INFINITE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use crate::pipeline::PipelineRes;
use crate::resource::BufferRes;

/// Semaphore fences that one submission waits on and then signals. Each entry is a fence
/// pointer and the value it waits for or signals.
#[derive(Default)]
pub(crate) struct QueueSync {
    pub(crate) waits: Vec<(Ptr, u64)>,
    pub(crate) signals: Vec<(Ptr, u64)>,
}

/// A keepalive for a resource that pending GPU work may still use.
#[derive(Clone)]
pub(crate) enum Keep {
    Buffer(Arc<BufferRes>),
    /// Held only so the pipeline outlives the work that uses it.
    #[allow(dead_code)]
    Pipeline(Arc<PipelineRes>),
    /// A texture the work reads or writes. Held only so it outlives the work.
    #[allow(dead_code)]
    Image(Arc<crate::resource::ImageRes>),
    /// A descriptor heap the work reads through its tables. Held only so it outlives the work.
    #[allow(dead_code)]
    Heap(Arc<crate::pipeline::HeapRes>),
    /// A semaphore the work waits on or signals. Held only so its fence outlives the work.
    #[allow(dead_code)]
    Semaphore(Arc<crate::fence::SemaphoreRes>),
}

/// The process-level handle. Loads `d3d12.dll` and `dxgi.dll`, and enumerates adapters.
///
/// Field order matters. Fields drop in declaration order, so the COM pointer must be
/// released before the library that holds its code is unloaded.
pub struct Instance {
    factory: ComPtr,
    create_device: D3d12CreateDeviceFn,
    serialize: D3d12SerializeRootSignatureFn,
    _dxgi: Arc<SharedLibrary>,
    _d3d12: Arc<SharedLibrary>,
}

/// A GPU that can run D3D12 compute work, as reported by DXGI.
///
/// The adapter keeps `dxgi.dll` loaded, so it stays valid after the instance is dropped.
pub struct Adapter {
    name: String,
    dedicated_video_memory: u64,
    shared_system_memory: u64,
    software: bool,
    raw: ComPtr,
    _dxgi: Arc<SharedLibrary>,
}

impl Adapter {
    /// The adapter's name, as reported to the user.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Bytes of dedicated video memory. Zero for integrated or software adapters.
    pub fn dedicated_video_memory(&self) -> u64 {
        self.dedicated_video_memory
    }

    /// True for the software renderer (WARP), false for a hardware adapter.
    pub fn is_software(&self) -> bool {
        self.software
    }
}

impl Instance {
    /// Loads `d3d12.dll` and `dxgi.dll`, and creates a DXGI factory for adapter enumeration.
    ///
    /// `application_name` is not used by D3D12. It is accepted so the signature
    /// matches the Vulkan backend.
    pub fn new(application_name: &str) -> Result<Self> {
        let _ = application_name;
        let d3d12 = Arc::new(SharedLibrary::open(&["d3d12.dll"])?);
        let dxgi = Arc::new(SharedLibrary::open(&["dxgi.dll"])?);
        // SAFETY: the signatures match the Windows SDK declarations in d3d12.h.
        let create_device = unsafe {
            d3d12.symbol::<D3d12CreateDeviceFn>(
                CStr::from_bytes_with_nul(b"D3D12CreateDevice\0").map_err(|_| {
                    Error::MissingFunction {
                        name: "D3D12CreateDevice",
                    }
                })?,
            )
        }
        .ok_or(Error::MissingFunction {
            name: "D3D12CreateDevice",
        })?;
        // SAFETY: see above.
        let serialize = unsafe {
            d3d12.symbol::<D3d12SerializeRootSignatureFn>(
                CStr::from_bytes_with_nul(b"D3D12SerializeRootSignature\0").map_err(|_| {
                    Error::MissingFunction {
                        name: "D3D12SerializeRootSignature",
                    }
                })?,
            )
        }
        .ok_or(Error::MissingFunction {
            name: "D3D12SerializeRootSignature",
        })?;
        // SAFETY: the signature matches CreateDXGIFactory1 in dxgi.h.
        let create_factory = unsafe {
            dxgi.symbol::<ffi::CreateDxgiFactory1Fn>(
                CStr::from_bytes_with_nul(b"CreateDXGIFactory1\0").map_err(|_| {
                    Error::MissingFunction {
                        name: "CreateDXGIFactory1",
                    }
                })?,
            )
        }
        .ok_or(Error::MissingFunction {
            name: "CreateDXGIFactory1",
        })?;

        let mut factory_raw: Ptr = core::ptr::null_mut();
        // SAFETY: the out pointer is valid, and the IID is the one for IDXGIFactory1.
        check("CreateDXGIFactory1", unsafe {
            create_factory(&ffi::IID_IDXGIFACTORY1, &mut factory_raw)
        })?;
        Ok(Self {
            factory: ComPtr::from_raw(factory_raw),
            create_device,
            serialize,
            _dxgi: dxgi,
            _d3d12: d3d12,
        })
    }

    /// Lists every adapter DXGI reports, including the software renderer if present.
    pub fn adapters(&self) -> Result<Vec<Adapter>> {
        let mut adapters = Vec::new();
        let mut index = 0u32;
        loop {
            let mut raw: Ptr = core::ptr::null_mut();
            // SAFETY: the factory is live; the out pointer is valid. Index 12 is EnumAdapters1.
            let hr = unsafe {
                let f: unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> Hresult =
                    method(self.factory.as_ptr(), ffi::vt::FACTORY_ENUM_ADAPTERS1);
                f(self.factory.as_ptr(), index, &mut raw)
            };
            if hr == ffi::DXGI_ERROR_NOT_FOUND {
                break;
            }
            check("IDXGIFactory1::EnumAdapters1", hr)?;
            let raw = ComPtr::from_raw(raw);

            let mut desc = ffi::AdapterDesc1 {
                description: [0; 128],
                vendor_id: 0,
                device_id: 0,
                sub_sys_id: 0,
                revision: 0,
                dedicated_video_memory: 0,
                dedicated_system_memory: 0,
                shared_system_memory: 0,
                luid_low: 0,
                luid_high: 0,
                flags: 0,
            };
            // SAFETY: the adapter is live and `desc` is a valid out pointer. Index 10 is GetDesc1.
            check("IDXGIAdapter1::GetDesc1", unsafe {
                let f: unsafe extern "system" fn(Ptr, *mut ffi::AdapterDesc1) -> Hresult =
                    method(raw.as_ptr(), ffi::vt::ADAPTER1_GET_DESC1);
                f(raw.as_ptr(), &mut desc)
            })?;
            let end = desc
                .description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.description.len());
            adapters.push(Adapter {
                name: String::from_utf16_lossy(&desc.description[..end]),
                dedicated_video_memory: desc.dedicated_video_memory as u64,
                shared_system_memory: desc.shared_system_memory as u64,
                software: desc.flags & ffi::DXGI_ADAPTER_FLAG_SOFTWARE != 0,
                raw,
                _dxgi: self._dxgi.clone(),
            });
            index += 1;
        }
        Ok(adapters)
    }

    /// The adapter to use when no choice is made: the hardware adapter with the most
    /// dedicated video memory, or the software renderer if there is no hardware adapter.
    pub fn select_adapter(&self) -> Result<Adapter> {
        let mut adapters = self.adapters()?;
        adapters.sort_by_key(|a| (a.software, std::cmp::Reverse(a.dedicated_video_memory)));
        adapters.into_iter().next().ok_or(Error::NoSuitableDevice)
    }

    /// Creates a device on `adapter`.
    pub fn create_device(&self, adapter: &Adapter) -> Result<Device> {
        let budget = adapter
            .dedicated_video_memory
            .saturating_add(adapter.shared_system_memory);
        let inner = DeviceInner::new(
            adapter.raw.as_ptr(),
            budget,
            self._d3d12.clone(),
            self.create_device,
            self.serialize,
        )?;
        Ok(Device {
            inner: Arc::new(inner),
        })
    }
}

/// A logical device with one direct queue.
pub struct Device {
    pub(crate) inner: Arc<DeviceInner>,
}

impl Device {
    /// Blocks until all submitted GPU work has finished.
    pub fn wait_idle(&self) -> Result<()> {
        self.inner.wait_idle()
    }

    /// True when storage buffers are host-visible and written in place (the adapter is
    /// unified and cache-coherent). False when host writes go through a staging copy.
    pub fn uses_in_place_storage(&self) -> bool {
        self.inner.host_coherent_storage()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // Work submitted by this device must finish before its resources go away.
        // If the wait fails, the device is lost and there is nothing left to wait for.
        let _ = self.inner.wait_idle();
        self.inner.clear_pending();
    }
}

struct SubmitState {
    next_value: u64,
    pending: VecDeque<(u64, Vec<Keep>)>,
}

struct Helper {
    allocator: ComPtr,
    list: ComPtr,
}

/// Device state shared by every resource and command buffer.
pub(crate) struct DeviceInner {
    pub(crate) serialize: D3d12SerializeRootSignatureFn,
    /// Largest single allocation the adapter can back: dedicated plus shared memory.
    memory_budget: u64,
    /// True when storage buffers can live in host-visible memory the GPU reads directly:
    /// the adapter is unified (UMA) and cache-coherent. Otherwise they use staging copies.
    host_coherent_storage: bool,
    pub(crate) device: ComPtr,
    queue: ComPtr,
    fence: ComPtr,
    event: Event,
    event_lock: Mutex<()>,
    state: Mutex<SubmitState>,
    helper: Mutex<Helper>,
    _library: Arc<SharedLibrary>,
}

/// Asks the runtime whether the device is unified and cache-coherent. Only then can the
/// CPU write storage buffers in place. Without cache coherence the CPU and GPU could see
/// different bytes, so those adapters keep the staging-copy path.
fn query_host_coherent_storage(device: &ComPtr) -> Result<bool> {
    let mut arch = ffi::FeatureDataArchitecture {
        node_index: 0,
        tile_based_renderer: 0,
        uma: 0,
        cache_coherent_uma: 0,
    };
    // SAFETY: the device is live. The data pointer and size describe `arch`, which lives
    // for the call. Index 13 is ID3D12Device::CheckFeatureSupport.
    check("ID3D12Device::CheckFeatureSupport", unsafe {
        let f: unsafe extern "system" fn(Ptr, u32, *mut std::ffi::c_void, u32) -> Hresult =
            method(device.as_ptr(), vt::DEVICE_CHECK_FEATURE_SUPPORT);
        f(
            device.as_ptr(),
            ffi::FEATURE_ARCHITECTURE,
            (&mut arch as *mut ffi::FeatureDataArchitecture).cast(),
            core::mem::size_of::<ffi::FeatureDataArchitecture>() as u32,
        )
    })?;
    Ok(arch.uma != 0 && arch.cache_coherent_uma != 0)
}

impl DeviceInner {
    fn new(
        adapter: Ptr,
        memory_budget: u64,
        library: Arc<SharedLibrary>,
        create_device: D3d12CreateDeviceFn,
        serialize: D3d12SerializeRootSignatureFn,
    ) -> Result<Self> {
        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: `adapter` is a live DXGI adapter that the caller keeps alive. The out pointer is valid.
        check("D3D12CreateDevice", unsafe {
            create_device(
                adapter,
                D3D_FEATURE_LEVEL_11_0,
                &ffi::IID_ID3D12DEVICE,
                &mut raw,
            )
        })?;
        let device = ComPtr::from_raw(raw);
        let host_coherent_storage = query_host_coherent_storage(&device)?;

        let desc = CommandQueueDesc {
            command_queue_type: COMMAND_LIST_TYPE_DIRECT,
            priority: 0,
            flags: COMMAND_QUEUE_FLAG_NONE,
            node_mask: 0,
        };
        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: `device` is live; `desc` and the out pointer are valid for the call.
        check("ID3D12Device::CreateCommandQueue", unsafe {
            let f: unsafe extern "system" fn(
                Ptr,
                *const CommandQueueDesc,
                *const ffi::Guid,
                *mut Ptr,
            ) -> Hresult = method(device.as_ptr(), vt::DEVICE_CREATE_COMMAND_QUEUE);
            f(
                device.as_ptr(),
                &desc,
                &ffi::IID_ID3D12COMMANDQUEUE,
                &mut raw,
            )
        })?;
        let queue = ComPtr::from_raw(raw);

        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: `device` is live; the out pointer is valid. The fence starts at 0.
        check("ID3D12Device::CreateFence", unsafe {
            let f: unsafe extern "system" fn(Ptr, u64, u32, *const ffi::Guid, *mut Ptr) -> Hresult =
                method(device.as_ptr(), vt::DEVICE_CREATE_FENCE);
            f(
                device.as_ptr(),
                0,
                FENCE_FLAG_NONE,
                &ffi::IID_ID3D12FENCE,
                &mut raw,
            )
        })?;
        let fence = ComPtr::from_raw(raw);

        let (allocator, list) = crate::command::create_closed_list(&device)?;

        let event = Event::new()?;

        Ok(Self {
            serialize,
            memory_budget,
            host_coherent_storage,
            device,
            queue,
            fence,
            event,
            event_lock: Mutex::new(()),
            state: Mutex::new(SubmitState {
                next_value: 0,
                pending: VecDeque::new(),
            }),
            helper: Mutex::new(Helper { allocator, list }),
            _library: library,
        })
    }

    /// Whether storage buffers may use host-visible memory directly (see the field docs).
    pub(crate) fn host_coherent_storage(&self) -> bool {
        self.host_coherent_storage
    }

    /// The value the GPU has completed up to.
    pub(crate) fn completed_value(&self) -> u64 {
        // SAFETY: the fence is live while `self` is; the signature matches
        // ID3D12Fence::GetCompletedValue.
        unsafe {
            let f: unsafe extern "system" fn(Ptr) -> u64 =
                method(self.fence.as_ptr(), vt::FENCE_GET_COMPLETED_VALUE);
            f(self.fence.as_ptr())
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, SubmitState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Blocks until the fence reaches `value`, or until `timeout` passes.
    pub(crate) fn wait_value(&self, value: u64, timeout: Option<Duration>) -> Result<()> {
        if self.completed_value() >= value {
            return Ok(());
        }
        let _guard = self.event_lock.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the fence and event are live; SetEventOnCompletion returns void.
        unsafe {
            let f: unsafe extern "system" fn(Ptr, u64, Ptr) =
                method(self.fence.as_ptr(), vt::FENCE_SET_EVENT_ON_COMPLETION);
            f(self.fence.as_ptr(), value, self.event.handle());
        }
        let ms = match timeout {
            None => INFINITE,
            Some(d) => d.as_millis().min(u128::from(INFINITE - 1)) as u32,
        };
        // SAFETY: the event handle is live.
        let r = unsafe { ffi::WaitForSingleObject(self.event.handle(), ms) };
        match r {
            WAIT_OBJECT_0 => Ok(()),
            WAIT_TIMEOUT => Err(Error::Timeout),
            other => Err(Error::Backend {
                api: "WaitForSingleObject",
                code: other as i32,
            }),
        }
    }

    /// Waits for everything submitted so far and drops the keepalives.
    pub(crate) fn wait_idle(&self) -> Result<()> {
        let target = self.lock_state().next_value;
        self.wait_value(target, None)?;
        self.prune();
        Ok(())
    }

    /// Drops keepalives whose work has finished.
    fn prune(&self) {
        let completed = self.completed_value();
        let mut state = self.lock_state();
        while state.pending.front().is_some_and(|(v, _)| *v <= completed) {
            state.pending.pop_front();
        }
    }

    pub(crate) fn clear_pending(&self) {
        self.lock_state().pending.clear();
    }

    /// Executes closed command lists on the queue, signals the fence, and keeps `keeps`
    /// alive until the fence passes the returned value. `sync` holds the semaphore waits
    /// placed before the lists and the semaphore signals placed after them.
    pub(crate) fn execute(&self, lists: &[Ptr], keeps: Vec<Keep>, sync: &QueueSync) -> Result<u64> {
        let mut state = self.lock_state();
        state.next_value += 1;
        let value = state.next_value;
        for keep in &keeps {
            if let Keep::Buffer(buffer) = keep {
                buffer
                    .last_submit
                    .store(value, std::sync::atomic::Ordering::Release);
            }
        }
        // SAFETY: the queue and the semaphore fences are live (kept by `keeps`). Index 15 is
        // ID3D12CommandQueue::Wait.
        for &(fence, value) in &sync.waits {
            // SAFETY: the queue and the fence are live, as stated above.
            check("ID3D12CommandQueue::Wait", unsafe {
                let f: unsafe extern "system" fn(Ptr, Ptr, u64) -> Hresult =
                    method(self.queue.as_ptr(), vt::QUEUE_WAIT);
                f(self.queue.as_ptr(), fence, value)
            })?;
        }
        // SAFETY: the queue and lists are live, and every list is closed.
        unsafe {
            let f: unsafe extern "system" fn(Ptr, u32, *const Ptr) =
                method(self.queue.as_ptr(), vt::QUEUE_EXECUTE_COMMAND_LISTS);
            f(self.queue.as_ptr(), lists.len() as u32, lists.as_ptr());
        }
        for &(fence, value) in &sync.signals {
            // SAFETY: the queue and the semaphore fence are live. Index 14 is Signal.
            check("ID3D12CommandQueue::Signal (semaphore)", unsafe {
                let f: unsafe extern "system" fn(Ptr, Ptr, u64) -> Hresult =
                    method(self.queue.as_ptr(), vt::QUEUE_SIGNAL);
                f(self.queue.as_ptr(), fence, value)
            })?;
        }
        // SAFETY: the queue and fence are live.
        check("ID3D12CommandQueue::Signal", unsafe {
            let f: unsafe extern "system" fn(Ptr, Ptr, u64) -> Hresult =
                method(self.queue.as_ptr(), vt::QUEUE_SIGNAL);
            f(self.queue.as_ptr(), self.fence.as_ptr(), value)
        })?;
        state.pending.push_back((value, keeps));
        drop(state);
        self.prune();
        Ok(value)
    }

    /// Records and runs a short command list, then waits for it. Used for host copies.
    pub(crate) fn run_helper<F>(&self, record: F) -> Result<()>
    where
        F: FnOnce(Ptr, &mut Vec<Keep>) -> Result<()>,
    {
        let helper = self.helper.lock().unwrap_or_else(|e| e.into_inner());
        // The previous helper run was waited on before it returned, so the allocator is idle.
        // SAFETY: the allocator and list are live. The list was closed by the previous run.
        check("ID3D12CommandAllocator::Reset", unsafe {
            let f: unsafe extern "system" fn(Ptr) -> Hresult =
                method(helper.allocator.as_ptr(), vt::ALLOCATOR_RESET);
            f(helper.allocator.as_ptr())
        })?;
        // SAFETY: the list is closed and its allocator was just reset.
        check("ID3D12GraphicsCommandList::Reset", unsafe {
            let f: unsafe extern "system" fn(Ptr, Ptr, Ptr) -> Hresult =
                method(helper.list.as_ptr(), vt::LIST_RESET);
            f(
                helper.list.as_ptr(),
                helper.allocator.as_ptr(),
                core::ptr::null_mut(),
            )
        })?;
        let mut keeps = Vec::new();
        let recorded = record(helper.list.as_ptr(), &mut keeps);
        // SAFETY: the list is open and must be closed before it is executed.
        let closed = check("ID3D12GraphicsCommandList::Close", unsafe {
            let f: unsafe extern "system" fn(Ptr) -> Hresult =
                method(helper.list.as_ptr(), vt::LIST_CLOSE);
            f(helper.list.as_ptr())
        });
        recorded?;
        closed?;
        let list = helper.list.as_ptr();
        let value = self.execute(&[list], keeps, &QueueSync::default())?;
        drop(helper);
        self.wait_value(value, None)
    }

    /// Creates a buffer resource of `size` bytes with the given heap and state.
    pub(crate) fn create_resource(
        &self,
        size: u64,
        heap_type: u32,
        flags: u32,
        initial_state: u32,
    ) -> Result<ComPtr> {
        if size > self.memory_budget {
            return Err(Error::AllocationFailed { size });
        }
        let desc = ffi::ResourceDesc {
            dimension: ffi::RESOURCE_DIMENSION_BUFFER,
            alignment: 0,
            width: size,
            height: 1,
            depth_or_array_size: 1,
            mip_levels: 1,
            format: ffi::DXGI_FORMAT_UNKNOWN,
            sample_count: 1,
            sample_quality: 0,
            layout: ffi::TEXTURE_LAYOUT_ROW_MAJOR,
            flags,
        };
        self.create_committed(&desc, heap_type, initial_state, size)
    }

    /// Creates a 2D texture in the default heap, usable as an unordered access view.
    pub(crate) fn create_texture(
        &self,
        width: u32,
        height: u32,
        format: u32,
        initial_state: u32,
    ) -> Result<ComPtr> {
        let desc = ffi::ResourceDesc {
            dimension: ffi::RESOURCE_DIMENSION_TEXTURE2D,
            alignment: 0,
            width: width as u64,
            height,
            depth_or_array_size: 1,
            mip_levels: 1,
            format,
            sample_count: 1,
            sample_quality: 0,
            layout: ffi::TEXTURE_LAYOUT_UNKNOWN,
            flags: ffi::RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        };
        let requested = width as u64 * height as u64 * 16;
        self.create_committed(&desc, ffi::HEAP_TYPE_DEFAULT, initial_state, requested)
    }

    /// Creates a committed resource from `desc`. `requested` is the size reported when the
    /// runtime refuses the allocation.
    fn create_committed(
        &self,
        desc: &ffi::ResourceDesc,
        heap_type: u32,
        initial_state: u32,
        requested: u64,
    ) -> Result<ComPtr> {
        // A custom heap is system memory that both the CPU and the GPU can reach. It is
        // used only where the adapter is unified and cache-coherent (see `host_coherent_storage`).
        let (cpu_page_property, memory_pool_preference) = if heap_type == ffi::HEAP_TYPE_CUSTOM {
            (ffi::CPU_PAGE_PROPERTY_WRITE_BACK, ffi::MEMORY_POOL_L0)
        } else {
            (ffi::CPU_PAGE_PROPERTY_UNKNOWN, ffi::MEMORY_POOL_UNKNOWN)
        };
        let heap = ffi::HeapProperties {
            heap_type,
            cpu_page_property,
            memory_pool_preference,
            creation_node_mask: 1,
            visible_node_mask: 1,
        };
        // Ask the runtime whether the size is valid before creating anything. An impossible size
        // comes back as UINT64_MAX. Creating such a resource can take the device down, which
        // would also affect other devices on the same adapter.
        let mut info = ffi::AllocationInfo {
            size_in_bytes: 0,
            alignment: 0,
        };
        // SAFETY: the device is live and `desc` is valid for the call. The C vtable declaration
        // in d3d12.h takes (This, RetVal, visibleMask, numResourceDescs, pResourceDescs), and the
        // return buffer is `info`. Index 25 is GetResourceAllocationInfo.
        unsafe {
            let f: unsafe extern "system" fn(
                Ptr,
                *mut ffi::AllocationInfo,
                u32,
                u32,
                *const ffi::ResourceDesc,
            ) -> *mut ffi::AllocationInfo = method(
                self.device.as_ptr(),
                vt::DEVICE_GET_RESOURCE_ALLOCATION_INFO,
            );
            f(self.device.as_ptr(), &mut info, 1, 1, desc);
        }
        if info.size_in_bytes == u64::MAX || info.size_in_bytes > self.memory_budget {
            let size = if info.size_in_bytes == u64::MAX {
                requested
            } else {
                info.size_in_bytes
            };
            return Err(Error::AllocationFailed { size });
        }

        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: the device is live; `heap`, `desc` and the out pointer are valid for the call.
        // A null clear value is allowed for buffers and for textures that are not render targets.
        let hr = unsafe {
            let f: unsafe extern "system" fn(
                Ptr,
                *const ffi::HeapProperties,
                u32,
                *const ffi::ResourceDesc,
                u32,
                *const std::ffi::c_void,
                *const ffi::Guid,
                *mut Ptr,
            ) -> Hresult = method(self.device.as_ptr(), vt::DEVICE_CREATE_COMMITTED_RESOURCE);
            f(
                self.device.as_ptr(),
                &heap,
                ffi::HEAP_FLAG_NONE,
                desc,
                initial_state,
                core::ptr::null(),
                &ffi::IID_ID3D12RESOURCE,
                &mut raw,
            )
        };
        let resource = ComPtr::from_raw(raw);
        check("ID3D12Device::CreateCommittedResource", hr)?;
        Ok(resource)
    }

    /// Creates a shader-visible descriptor heap of `count` descriptors of `heap_type`.
    pub(crate) fn create_descriptor_heap(&self, heap_type: u32, count: u32) -> Result<ComPtr> {
        let desc = ffi::DescriptorHeapDesc {
            heap_type,
            num_descriptors: count,
            flags: ffi::DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            node_mask: 0,
        };
        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: the device is live; `desc` and the out pointer are valid for the call.
        // Index 14 is CreateDescriptorHeap.
        let hr = unsafe {
            let f: unsafe extern "system" fn(
                Ptr,
                *const ffi::DescriptorHeapDesc,
                *const ffi::Guid,
                *mut Ptr,
            ) -> Hresult = method(self.device.as_ptr(), vt::DEVICE_CREATE_DESCRIPTOR_HEAP);
            f(
                self.device.as_ptr(),
                &desc,
                &ffi::IID_ID3D12DESCRIPTORHEAP,
                &mut raw,
            )
        };
        let heap = ComPtr::from_raw(raw);
        check("ID3D12Device::CreateDescriptorHeap", hr)?;
        Ok(heap)
    }

    /// Creates a timeline fence that starts at 0. Semaphores are built on these.
    pub(crate) fn create_timeline_fence(&self) -> Result<ComPtr> {
        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: the device is live; the out pointer is valid. Index 36 is CreateFence.
        let hr = unsafe {
            let f: unsafe extern "system" fn(Ptr, u64, u32, *const ffi::Guid, *mut Ptr) -> Hresult =
                method(self.device.as_ptr(), vt::DEVICE_CREATE_FENCE);
            f(
                self.device.as_ptr(),
                0,
                FENCE_FLAG_NONE,
                &ffi::IID_ID3D12FENCE,
                &mut raw,
            )
        };
        let fence = ComPtr::from_raw(raw);
        check("ID3D12Device::CreateFence", hr)?;
        Ok(fence)
    }

    /// The size of one descriptor of `heap_type` in this device's heaps.
    pub(crate) fn descriptor_increment(&self, heap_type: u32) -> u32 {
        // SAFETY: the device is live. Index 15 is GetDescriptorHandleIncrementSize.
        unsafe {
            let f: unsafe extern "system" fn(Ptr, u32) -> u32 = method(
                self.device.as_ptr(),
                vt::DEVICE_GET_DESCRIPTOR_HANDLE_INCREMENT_SIZE,
            );
            f(self.device.as_ptr(), heap_type)
        }
    }

    /// The serialize entry point, for root signatures.
    pub(crate) fn serialize_fn(&self) -> D3d12SerializeRootSignatureFn {
        self.serialize
    }
}

impl Drop for DeviceInner {
    fn drop(&mut self) {
        // The user-facing Device waits for the GPU before this runs. Any keepalives left
        // here belong to work that has already finished, so dropping them is safe.
        self.state
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .clear();
    }
}
