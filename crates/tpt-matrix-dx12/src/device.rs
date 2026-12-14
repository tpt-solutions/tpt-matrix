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

/// A keepalive for a resource that pending GPU work may still use.
#[derive(Clone)]
pub(crate) enum Keep {
    Buffer(Arc<BufferRes>),
    /// Held only so the pipeline outlives the work that uses it.
    #[allow(dead_code)]
    Pipeline(Arc<PipelineRes>),
}

/// The process-level handle. Loads `d3d12.dll` once.
pub struct Instance {
    library: Arc<SharedLibrary>,
    create_device: D3d12CreateDeviceFn,
    serialize: D3d12SerializeRootSignatureFn,
}

/// A GPU that can run D3D12 compute work.
pub struct Adapter {
    name: String,
}

impl Adapter {
    /// The adapter's name, as reported to the user.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Instance {
    /// Loads `d3d12.dll` and looks up the entry points this backend needs.
    ///
    /// `application_name` is not used by D3D12. It is accepted so the signature
    /// matches the Vulkan backend.
    pub fn new(application_name: &str) -> Result<Self> {
        let _ = application_name;
        let library = Arc::new(SharedLibrary::open(&["d3d12.dll"])?);
        // SAFETY: the signatures match the Windows SDK declarations in d3d12.h.
        let create_device = unsafe {
            library.symbol::<D3d12CreateDeviceFn>(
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
            library.symbol::<D3d12SerializeRootSignatureFn>(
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
        Ok(Self {
            library,
            create_device,
            serialize,
        })
    }

    /// The adapters this backend can use. D3D12 gives one device here: the primary adapter.
    pub fn adapters(&self) -> Result<Vec<Adapter>> {
        Ok(vec![Adapter {
            name: "Direct3D 12 primary adapter".to_string(),
        }])
    }

    /// The adapter to use when no choice is made.
    pub fn select_adapter(&self) -> Result<Adapter> {
        self.adapters()?
            .into_iter()
            .next()
            .ok_or(Error::NoSuitableDevice)
    }

    /// Creates a device on the primary adapter. `_adapter` must come from this instance.
    pub fn create_device(&self, _adapter: &Adapter) -> Result<Device> {
        let inner = DeviceInner::new(self.library.clone(), self.create_device, self.serialize)?;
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
    pub(crate) device: ComPtr,
    queue: ComPtr,
    fence: ComPtr,
    event: Event,
    event_lock: Mutex<()>,
    state: Mutex<SubmitState>,
    helper: Mutex<Helper>,
    _library: Arc<SharedLibrary>,
}

impl DeviceInner {
    fn new(
        library: Arc<SharedLibrary>,
        create_device: D3d12CreateDeviceFn,
        serialize: D3d12SerializeRootSignatureFn,
    ) -> Result<Self> {
        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: a null adapter selects the primary one; the out pointer is valid.
        check("D3D12CreateDevice", unsafe {
            create_device(
                core::ptr::null_mut(),
                D3D_FEATURE_LEVEL_11_0,
                &ffi::IID_ID3D12DEVICE,
                &mut raw,
            )
        })?;
        let device = ComPtr::from_raw(raw);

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
    /// alive until the fence passes the returned value.
    pub(crate) fn execute(&self, lists: &[Ptr], keeps: Vec<Keep>) -> Result<u64> {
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
        // SAFETY: the queue and lists are live, and every list is closed.
        unsafe {
            let f: unsafe extern "system" fn(Ptr, u32, *const Ptr) =
                method(self.queue.as_ptr(), vt::QUEUE_EXECUTE_COMMAND_LISTS);
            f(self.queue.as_ptr(), lists.len() as u32, lists.as_ptr());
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
        let value = self.execute(&[list], keeps)?;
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
        let heap = ffi::HeapProperties {
            heap_type,
            cpu_page_property: ffi::CPU_PAGE_PROPERTY_UNKNOWN,
            memory_pool_preference: ffi::MEMORY_POOL_UNKNOWN,
            creation_node_mask: 1,
            visible_node_mask: 1,
        };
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
        let mut raw: Ptr = core::ptr::null_mut();
        // SAFETY: the device is live; `heap`, `desc` and the out pointer are valid for the call.
        // A null clear value is allowed for buffers.
        check("ID3D12Device::CreateCommittedResource", unsafe {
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
                &desc,
                initial_state,
                core::ptr::null(),
                &ffi::IID_ID3D12RESOURCE,
                &mut raw,
            )
        })?;
        Ok(ComPtr::from_raw(raw))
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
