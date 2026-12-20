//! Retained GPU ring buffers (`VkSharedBuffer`, `VkRetainedBuf`, `FrameLinearArena`),
//! host-coherent memory allocators, and cached Vulkan texture descriptor sets.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use ash::vk;
use bytemuck::Pod;
use wgpu::hal::api::Vulkan as HalVulkan;

use crate::{
    CameraUniform, EntityVertex, GlintUniform, GpuEntityBoxInstance, GpuExtrudedSpriteMeshData,
    GpuExtrudedSpriteVertex, GpuNametagVertex, GpuParticleInstance, LitEntityBatch,
    NametagGlobalsUniform, ParticleVertex, UiUniforms, UiVertex,
};

use super::swapchain::AsyncPresentHandle;
use super::{
    FrameSlot, MAX_DROPPED_BLOCK_SSBO_WINDOW, MAX_DROPPED_UV_SSBO_WINDOW,
    MAX_ENTITY_BOX_SSBO_WINDOW, MAX_FRAMES_IN_FLIGHT, MAX_NAMETAG_SSBO_WINDOW, RETAINED_RING_SLOTS,
    VkFastRenderer, VkLitStreamBatch, VkSamplerKind, VkTexHandle,
};

pub(super) struct MappedPtr(pub(super) *mut u8);
unsafe impl Send for MappedPtr {}

pub(super) struct VkMemOwner {
    pub(super) device: ash::Device,
    pub(super) memory: vk::DeviceMemory,
    pub(super) mapped: Option<MappedPtr>,
}

impl Drop for VkMemOwner {
    fn drop(&mut self) {
        unsafe {
            if self.mapped.is_some() {
                self.device.unmap_memory(self.memory);
            }
            self.device.free_memory(self.memory, None);
        }
    }
}

/// GPU buffer shared seamlessly between `wgpu` and raw `ash` Vulkan (zero duplicate VRAM!).
///
/// Field declaration order guarantees `wgpu_buf` drops (destroying `vk::Buffer`) strictly BEFORE
/// `_vk_mem` frees `vk::DeviceMemory`.
pub(crate) struct VkSharedBuffer {
    pub wgpu_buf: wgpu::Buffer,
    pub raw_vk: vk::Buffer,
    mapped: Option<MappedPtr>,
    _vk_mem: Option<VkMemOwner>,
}

impl VkSharedBuffer {
    pub(crate) fn new(
        device: &wgpu::Device,
        size: u64,
        usage: wgpu::BufferUsages,
        label: &'static str,
    ) -> Self {
        let size = size.max(256);
        let hal_created: Option<(wgpu::Buffer, vk::Buffer, Option<MappedPtr>, VkMemOwner)> = unsafe {
            device.as_hal::<HalVulkan, _, _>(|opt| {
                let hal_dev = opt?;
                let ash_dev = hal_dev.raw_device().clone();
                let pdev = hal_dev.raw_physical_device();
                let inst = hal_dev.shared_instance().raw_instance();
                let mem_props = inst.get_physical_device_memory_properties(pdev);

                let mut vk_usage = vk::BufferUsageFlags::TRANSFER_DST;
                if usage.contains(wgpu::BufferUsages::VERTEX) {
                    vk_usage |= vk::BufferUsageFlags::VERTEX_BUFFER;
                }
                if usage.contains(wgpu::BufferUsages::INDEX) {
                    vk_usage |= vk::BufferUsageFlags::INDEX_BUFFER;
                }
                if usage.contains(wgpu::BufferUsages::UNIFORM) {
                    vk_usage |= vk::BufferUsageFlags::UNIFORM_BUFFER;
                }
                if usage.contains(wgpu::BufferUsages::STORAGE) {
                    vk_usage |= vk::BufferUsageFlags::STORAGE_BUFFER;
                }
                if usage.contains(wgpu::BufferUsages::INDIRECT) {
                    vk_usage |= vk::BufferUsageFlags::INDIRECT_BUFFER;
                }

                let buf_info = vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk_usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE);
                let raw_buf = ash_dev.create_buffer(&buf_info, None).ok()?;
                let req = ash_dev.get_buffer_memory_requirements(raw_buf);

                // Prefer Resizable BAR (`DEVICE_LOCAL | HOST_VISIBLE | HOST_COHERENT`) on large
                // heaps (>= 1 GiB) so chunk uploads write directly into VRAM with zero staging;
                // automatically fall back to plain `DEVICE_LOCAL` then `HOST_VISIBLE | HOST_COHERENT`
                // if a small ReBAR/VRAM heap runs out of memory so `raw_vk` is NEVER null!
                let rebar_flags = vk::MemoryPropertyFlags::DEVICE_LOCAL
                    | vk::MemoryPropertyFlags::HOST_VISIBLE
                    | vk::MemoryPropertyFlags::HOST_COHERENT;
                let host_coh_flags = vk::MemoryPropertyFlags::HOST_VISIBLE
                    | vk::MemoryPropertyFlags::HOST_COHERENT;
                let mut candidates = [(0u32, false); 3];
                let mut cand_len = 0usize;
                if let Some(idx) = find_memory_type_min_heap(
                    &mem_props,
                    req.memory_type_bits,
                    rebar_flags,
                    1024 * 1024 * 1024,
                ) {
                    candidates[cand_len] = (idx, true);
                    cand_len += 1;
                }
                if let Some(idx) = find_memory_type(
                    &mem_props,
                    req.memory_type_bits,
                    vk::MemoryPropertyFlags::DEVICE_LOCAL,
                ) && !candidates[..cand_len].iter().any(|&(c, _)| c == idx)
                {
                    candidates[cand_len] = (idx, false);
                    cand_len += 1;
                }
                if let Some(idx) =
                    find_memory_type(&mem_props, req.memory_type_bits, host_coh_flags)
                    && !candidates[..cand_len].iter().any(|&(c, _)| c == idx)
                {
                    candidates[cand_len] = (idx, true);
                    cand_len += 1;
                }
                let mut allocated = None;
                for &(mem_type_idx, is_host_vis) in &candidates[..cand_len] {
                    let alloc_info = vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(mem_type_idx);
                    if let Ok(m) = ash_dev.allocate_memory(&alloc_info, None) {
                        allocated = Some((m, is_host_vis));
                        break;
                    }
                }
                let Some((mem, is_host_visible)) = allocated else {
                    ash_dev.destroy_buffer(raw_buf, None);
                    return None;
                };
                if ash_dev.bind_buffer_memory(raw_buf, mem, 0).is_err() {
                    ash_dev.free_memory(mem, None);
                    ash_dev.destroy_buffer(raw_buf, None);
                    return None;
                }
                let mapped = if is_host_visible {
                    ash_dev
                        .map_memory(mem, 0, req.size, vk::MemoryMapFlags::empty())
                        .ok()
                        .map(|p| MappedPtr(p as *mut u8))
                } else {
                    None
                };

                let hal_buf = wgpu_hal::vulkan::Device::buffer_from_raw(raw_buf);
                let wgpu_buf = device.create_buffer_from_hal::<HalVulkan>(
                    hal_buf,
                    &wgpu::BufferDescriptor {
                        label: Some(label),
                        size,
                        usage: usage | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    },
                );
                let mapped_copy = mapped.as_ref().map(|m| MappedPtr(m.0));
                let owner = VkMemOwner {
                    device: ash_dev,
                    memory: mem,
                    mapped,
                };
                Some((wgpu_buf, raw_buf, mapped_copy, owner))
            })
        };

        if let Some((wgpu_buf, raw_vk, mapped, owner)) = hal_created {
            Self {
                wgpu_buf,
                raw_vk,
                mapped,
                _vk_mem: Some(owner),
            }
        } else {
            let wgpu_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            Self {
                wgpu_buf,
                raw_vk: vk::Buffer::null(),
                mapped: None,
                _vk_mem: None,
            }
        }
    }

    /// Write bytes into the shared buffer. Returns `true` if `wgpu::Queue::write_buffer` was used
    /// (requiring a `queue.submit([])` flush before raw Vulkan reads it), or `false` if written
    /// directly via persistently mapped ReBAR VRAM (`0` staging copies!).
    #[inline]
    pub(crate) fn write(&self, queue: &wgpu::Queue, byte_offset: u64, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return false;
        }
        if let Some(ref ptr) = self.mapped {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    ptr.0.add(byte_offset as usize),
                    bytes.len(),
                );
            }
            false
        } else {
            queue.write_buffer(&self.wgpu_buf, byte_offset, bytes);
            true
        }
    }
}

pub(super) struct RetainedSlot {
    pub(super) buffer: vk::Buffer,
    pub(super) memory: vk::DeviceMemory,
    pub(super) mapped: MappedPtr,
    pub(super) capacity: u64,
    pub(super) last_read_seq: u64,
    pub(super) last_read_slot: usize,
}

/// Triple-buffered persistently mapped retained GPU buffer owned by `VkFastRenderer`
/// (for cached HUD, clouds, and retained nametag glyph buffers that rarely change between frames).
/// Rotating across `MAX_FRAMES_IN_FLIGHT` slots guarantees zero CPU-GPU race without `queue_wait_idle`.
pub(crate) struct VkRetainedBuf {
    device: ash::Device,
    slots: Vec<RetainedSlot>,
    active: usize,
    usage: vk::BufferUsageFlags,
}

impl VkRetainedBuf {
    pub(super) fn new(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        initial_cap: u64,
        usage: vk::BufferUsageFlags,
    ) -> Result<Self, String> {
        let cap = initial_cap.max(256).next_power_of_two();
        let mut slots = Vec::with_capacity(RETAINED_RING_SLOTS);
        for _ in 0..RETAINED_RING_SLOTS {
            let (buffer, memory, mapped) = alloc_host_coherent_buffer(device, mem_props, cap, usage)?;
            slots.push(RetainedSlot {
                buffer,
                memory,
                mapped,
                capacity: cap,
                last_read_seq: u64::MAX,
                last_read_slot: 0,
            });
        }
        Ok(Self {
            device: device.clone(),
            slots,
            active: 0,
            usage,
        })
    }

    #[inline]
    pub(super) fn active_buffer(&self) -> vk::Buffer {
        self.slots[self.active].buffer
    }

    #[inline]
    pub(super) fn active_slot_index(&self) -> usize {
        self.active
    }

    #[inline]
    pub(super) fn slot_buffer(&self, idx: usize) -> vk::Buffer {
        self.slots[idx].buffer
    }

    #[inline]
    pub(super) fn active_mapped_ptr(&self) -> *mut u8 {
        self.slots[self.active].mapped.0
    }

    #[inline]
    pub(super) fn mark_read(&mut self, seq: u64, slot_idx: usize) {
        let s = &mut self.slots[self.active];
        s.last_read_seq = seq;
        s.last_read_slot = slot_idx;
    }

    #[inline]
    pub(super) fn next_slot_last_read_seq(&self) -> u64 {
        let next = (self.active + 1) % self.slots.len();
        self.slots[next].last_read_seq
    }

    pub(super) fn write_bytes(
        &mut self,
        frames: &[FrameSlot],
        cur_seq: u64,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        bytes: &[u8],
    ) {
        let _ = self.write_bytes_report(frames, cur_seq, mem_props, bytes);
    }

    /// Writes `bytes` into the next free ring slot and returns `(active_slot_idx, buffer_reallocated)`.
    pub(super) fn write_bytes_report(
        &mut self,
        frames: &[FrameSlot],
        cur_seq: u64,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        bytes: &[u8],
    ) -> (usize, bool) {
        if bytes.is_empty() {
            return (self.active, false);
        }
        let next = (self.active + 1) % self.slots.len();
        let last_seq = self.slots[next].last_read_seq;
        let last_slot = self.slots[next].last_read_slot % frames.len();
        if last_seq != u64::MAX && cur_seq.saturating_sub(last_seq) <= MAX_FRAMES_IN_FLIGHT as u64 {
            let fence = frames[last_slot].in_flight_fence;
            unsafe {
                let _ = self.device.wait_for_fences(&[fence], true, 2_000_000_000);
            }
        }
        let slot = &mut self.slots[next];
        let needed = bytes.len() as u64;
        let mut reallocated = false;
        if needed > slot.capacity {
            unsafe {
                if slot.buffer != vk::Buffer::null() {
                    self.device.unmap_memory(slot.memory);
                    self.device.destroy_buffer(slot.buffer, None);
                    self.device.free_memory(slot.memory, None);
                }
            }
            let new_cap = needed.next_power_of_two().max(256);
            if let Ok((b, m, p)) =
                alloc_host_coherent_buffer(&self.device, mem_props, new_cap, self.usage)
            {
                slot.buffer = b;
                slot.memory = m;
                slot.mapped = p;
                slot.capacity = new_cap;
                reallocated = true;
            } else {
                slot.buffer = vk::Buffer::null();
                slot.memory = vk::DeviceMemory::null();
                slot.capacity = 0;
                return (self.active, false);
            }
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), slot.mapped.0, bytes.len());
        }
        self.active = next;
        (next, reallocated)
    }
}

impl Drop for VkRetainedBuf {
    fn drop(&mut self) {
        for slot in &mut self.slots {
            if slot.buffer != vk::Buffer::null() {
                unsafe {
                    self.device.unmap_memory(slot.memory);
                    self.device.destroy_buffer(slot.buffer, None);
                    self.device.free_memory(slot.memory, None);
                }
            }
        }
    }
}

pub(super) struct FrameLinearArena {
    pub(super) device: ash::Device,
    pub(super) buffer: vk::Buffer,
    pub(super) memory: vk::DeviceMemory,
    pub(super) mapped: MappedPtr,
    pub(super) capacity: u64,
    pub(super) cursor: u64,
}

impl FrameLinearArena {
    pub(super) fn new(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        capacity: u64,
    ) -> Result<Self, String> {
        let usage = vk::BufferUsageFlags::UNIFORM_BUFFER
            | vk::BufferUsageFlags::STORAGE_BUFFER
            | vk::BufferUsageFlags::VERTEX_BUFFER
            | vk::BufferUsageFlags::INDEX_BUFFER
            | vk::BufferUsageFlags::INDIRECT_BUFFER
            | vk::BufferUsageFlags::TRANSFER_SRC
            | vk::BufferUsageFlags::TRANSFER_DST;
        let (buffer, memory, mapped) =
            alloc_host_coherent_buffer(device, mem_props, capacity, usage)?;
        Ok(Self {
            device: device.clone(),
            buffer,
            memory,
            mapped,
            capacity,
            cursor: 0,
        })
    }

    #[inline]
    pub(super) fn reset(&mut self) {
        self.cursor = 0;
    }

    #[inline]
    pub(super) fn alloc_bytes(&mut self, bytes: &[u8], align: u64) -> Option<(vk::Buffer, u64)> {
        let a = align.max(16);
        let offset = (self.cursor + (a - 1)) & !(a - 1);
        let end = offset + bytes.len() as u64;
        if end > self.capacity {
            return None;
        }
        if !bytes.is_empty() {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    self.mapped.0.add(offset as usize),
                    bytes.len(),
                );
            }
        }
        self.cursor = end;
        Some((self.buffer, offset))
    }

    #[inline]
    pub(super) fn alloc_bytes_with_ptr(
        &mut self,
        bytes: &[u8],
        align: u64,
    ) -> Option<(vk::Buffer, u64, *mut u8)> {
        let a = align.max(16);
        let offset = (self.cursor + (a - 1)) & !(a - 1);
        let end = offset + bytes.len() as u64;
        if end > self.capacity {
            return None;
        }
        let ptr = unsafe { self.mapped.0.add(offset as usize) };
        if !bytes.is_empty() {
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            }
        }
        self.cursor = end;
        Some((self.buffer, offset, ptr))
    }

    #[inline]
    pub(super) fn alloc_uninit(&mut self, byte_len: u64, align: u64) -> Option<(vk::Buffer, u64)> {
        let a = align.max(16);
        let offset = (self.cursor + (a - 1)) & !(a - 1);
        let end = offset + byte_len;
        if end > self.capacity {
            return None;
        }
        self.cursor = end;
        Some((self.buffer, offset))
    }

    #[inline]
    pub(super) fn alloc_slice<T: Pod>(&mut self, slice: &[T], align: u64) -> Option<(vk::Buffer, u64)> {
        self.alloc_bytes(bytemuck::cast_slice(slice), align)
    }

    #[inline]
    pub(super) fn alloc_pod<T: Pod>(&mut self, val: &T, align: u64) -> Option<(vk::Buffer, u64)> {
        self.alloc_bytes(bytemuck::bytes_of(val), align)
    }

    #[inline]
    pub(super) fn append_packed_slice<T: Pod>(&mut self, slice: &[T]) -> Option<u64> {
        let bytes: &[u8] = bytemuck::cast_slice(slice);
        let offset = self.cursor;
        let end = offset + bytes.len() as u64;
        if end > self.capacity {
            return None;
        }
        if !bytes.is_empty() {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    self.mapped.0.add(offset as usize),
                    bytes.len(),
                );
            }
        }
        self.cursor = end;
        Some(offset)
    }

    /// Streams 3 entity-box slices (`plain`, `glint`, `translucent`) straight into the mapped GPU
    /// ring buffer while resolving `SKIN_KEY_FLAG` layer indices on the fly — ZERO staging-Vec
    /// double-copy and strictly sequential writes (optimal for write-combined BAR memory).
    #[inline]
    pub(super) fn alloc_entity_boxes_resolved(
        &mut self,
        slices: [&[GpuEntityBoxInstance]; 3],
        resolved_layers: &[u32],
        align: u64,
    ) -> Option<u64> {
        let total_elems = slices[0].len() + slices[1].len() + slices[2].len();
        let total_bytes = (total_elems * std::mem::size_of::<GpuEntityBoxInstance>()) as u64;
        let a = align.max(16);
        let offset = (self.cursor + (a - 1)) & !(a - 1);
        let end = offset + total_bytes;
        if end > self.capacity {
            return None;
        }
        if total_elems > 0 {
            let mut dst = unsafe {
                self.mapped.0.add(offset as usize).cast::<GpuEntityBoxInstance>()
            };
            for (slice_idx, slice) in slices.into_iter().enumerate() {
                if slice.is_empty() {
                    continue;
                }
                // `slices[1]` (`glint_armor`) never carries `SKIN_KEY_FLAG`; blast in one bulk copy!
                if slice_idx == 1 {
                    unsafe {
                        std::ptr::copy_nonoverlapping(slice.as_ptr(), dst, slice.len());
                        dst = dst.add(slice.len());
                    }
                    continue;
                }
                // Coalesce contiguous runs of non-skin boxes into bulk `copy_nonoverlapping`
                // bursts (optimal write-combining PCIe/BAR throughput), patching only skin boxes.
                let mut run_start = 0usize;
                for (i, &b_in) in slice.iter().enumerate() {
                    let raw_layer = b_in.tex_layer();
                    if (raw_layer & crate::entity_box_layers::SKIN_KEY_FLAG) != 0 {
                        let run_len = i - run_start;
                        if run_len > 0 {
                            unsafe {
                                std::ptr::copy_nonoverlapping(
                                    slice.as_ptr().add(run_start),
                                    dst,
                                    run_len,
                                );
                                dst = dst.add(run_len);
                            }
                        }
                        let mut b = b_in;
                        let idx = (raw_layer & crate::entity_box_layers::SKIN_INDEX_MASK) as usize;
                        let fallback = if (raw_layer
                            & crate::entity_box_layers::SKIN_FALLBACK_ALEX_FLAG)
                            != 0
                        {
                            crate::entity_box_layers::ALEX
                        } else {
                            crate::entity_box_layers::STEVE
                        };
                        let resolved = resolved_layers.get(idx).copied().unwrap_or(u32::MAX);
                        b.set_tex_layer(if resolved != u32::MAX {
                            resolved
                        } else {
                            fallback
                        });
                        unsafe {
                            dst.write(b);
                            dst = dst.add(1);
                        }
                        run_start = i + 1;
                    }
                }
                let rem = slice.len() - run_start;
                if rem > 0 {
                    unsafe {
                        std::ptr::copy_nonoverlapping(slice.as_ptr().add(run_start), dst, rem);
                        dst = dst.add(rem);
                    }
                }
            }
        }
        self.cursor = end;
        Some(offset)
    }

    /// Streams ordered `LitEntityBatch` vertex/index slices straight into the mapped GPU ring
    /// buffer while baking per-batch lightmap RGB multipliers & index offsets on the fly — ZERO
    /// staging-Vec double-copy and strictly sequential single-stream writes (WC-buffer friendly).
    #[inline]
    pub(super) fn alloc_lit_entity_stream(
        &mut self,
        batches: &[LitEntityBatch],
        plan: &[VkLitStreamBatch],
        total_verts: usize,
        total_indices: usize,
    ) -> Option<((vk::Buffer, u64), (vk::Buffer, u64))> {
        let v_bytes = (total_verts * std::mem::size_of::<EntityVertex>()) as u64;
        let i_bytes = (total_indices * std::mem::size_of::<u32>()) as u64;
        let v_off = (self.cursor + 15) & !15;
        let i_off = (v_off + v_bytes + 15) & !15;
        let end = i_off + i_bytes;
        if end > self.capacity {
            return None;
        }
        unsafe {
            let mut dst_v = self.mapped.0.add(v_off as usize).cast::<EntityVertex>();
            for item in plan {
                let verts = &batches[item.batch_idx as usize].verts;
                if item.untinted {
                    std::ptr::copy_nonoverlapping(verts.as_ptr(), dst_v, verts.len());
                    dst_v = dst_v.add(verts.len());
                } else {
                    let [r_f, g_f, b_f] = item.light_mul;
                    for &v in verts {
                        let mut nv = v;
                        nv.color[0] *= r_f;
                        nv.color[1] *= g_f;
                        nv.color[2] *= b_f;
                        dst_v.write(nv);
                        dst_v = dst_v.add(1);
                    }
                }
            }
            let mut dst_i = self.mapped.0.add(i_off as usize).cast::<u32>();
            for item in plan {
                let indices = &batches[item.batch_idx as usize].indices;
                let base_v = item.base_v;
                if base_v == 0 {
                    std::ptr::copy_nonoverlapping(indices.as_ptr(), dst_i, indices.len());
                    dst_i = dst_i.add(indices.len());
                } else {
                    for &idx in indices {
                        dst_i.write(idx + base_v);
                        dst_i = dst_i.add(1);
                    }
                }
            }
        }
        self.cursor = end;
        Some(((self.buffer, v_off), (self.buffer, i_off)))
    }
}

impl Drop for FrameLinearArena {
    fn drop(&mut self) {
        if self.buffer != vk::Buffer::null() {
            unsafe {
                self.device.unmap_memory(self.memory);
                self.device.destroy_buffer(self.buffer, None);
                self.device.free_memory(self.memory, None);
            }
        }
    }
}

#[inline]
pub(super) fn align_up(v: u64, align: u64) -> u64 {
    let a = align.max(1);
    (v + (a - 1)) & !(a - 1)
}

pub(crate) fn find_memory_type(
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    type_bits: u32,
    required: vk::MemoryPropertyFlags,
) -> Option<u32> {
    for i in 0..mem_props.memory_type_count {
        if (type_bits & (1 << i)) != 0
            && mem_props.memory_types[i as usize]
                .property_flags
                .contains(required)
        {
            return Some(i);
        }
    }
    None
}

pub(super) fn find_memory_type_min_heap(
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    type_bits: u32,
    required: vk::MemoryPropertyFlags,
    min_heap_bytes: u64,
) -> Option<u32> {
    for i in 0..mem_props.memory_type_count {
        if (type_bits & (1 << i)) != 0 {
            let mt = mem_props.memory_types[i as usize];
            if mt.property_flags.contains(required)
                && mem_props.memory_heaps[mt.heap_index as usize].size >= min_heap_bytes
            {
                return Some(i);
            }
        }
    }
    None
}

pub(super) fn alloc_host_coherent_buffer(
    device: &ash::Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    size: u64,
    usage: vk::BufferUsageFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory, MappedPtr), String> {
    let buf_info = vk::BufferCreateInfo::default()
        .size(size)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let buffer = unsafe {
        device
            .create_buffer(&buf_info, None)
            .map_err(|e| format!("create_buffer({size}): {e:?}"))?
    };
    let req = unsafe { device.get_buffer_memory_requirements(buffer) };
    let rebar = vk::MemoryPropertyFlags::DEVICE_LOCAL
        | vk::MemoryPropertyFlags::HOST_VISIBLE
        | vk::MemoryPropertyFlags::HOST_COHERENT;
    let host_coh = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
    let rebar_type = find_memory_type_min_heap(mem_props, req.memory_type_bits, rebar, 1024 * 1024 * 1024);
    let host_type = find_memory_type(mem_props, req.memory_type_bits, host_coh);
    let memory = unsafe {
        let first_try = rebar_type.and_then(|mt| {
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(mt);
            device.allocate_memory(&info, None).ok()
        });
        if let Some(m) = first_try {
            m
        } else if let Some(mt) = host_type {
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(mt);
            match device.allocate_memory(&info, None) {
                Ok(m) => m,
                Err(e) => {
                    device.destroy_buffer(buffer, None);
                    return Err(format!("allocate_memory: {e:?}"));
                }
            }
        } else {
            device.destroy_buffer(buffer, None);
            return Err("no HOST_VISIBLE | HOST_COHERENT memory type".to_string());
        }
    };
    unsafe {
        if let Err(e) = device.bind_buffer_memory(buffer, memory, 0) {
            device.free_memory(memory, None);
            device.destroy_buffer(buffer, None);
            return Err(format!("bind_buffer_memory: {e:?}"));
        }
        let ptr = match device.map_memory(memory, 0, req.size, vk::MemoryMapFlags::empty()) {
            Ok(p) => MappedPtr(p as *mut u8),
            Err(e) => {
                device.free_memory(memory, None);
                device.destroy_buffer(buffer, None);
                return Err(format!("map_memory: {e:?}"));
            }
        };
        Ok((buffer, memory, ptr))
    }
}

pub(super) fn create_tex_desc_pool(device: &ash::Device) -> Result<vk::DescriptorPool, String> {
    let sizes = [
        vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
            .descriptor_count(2048),
        vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::SAMPLED_IMAGE)
            .descriptor_count(6144),
        vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::SAMPLER)
            .descriptor_count(6144),
    ];
    unsafe {
        device
            .create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(4096)
                    .pool_sizes(&sizes),
                None,
            )
            .map_err(|e| format!("create_tex_desc_pool: {e:?}"))
    }
}

pub(super) fn write_frame_slot_descriptors(
    device: &ash::Device,
    arena_buf: vk::Buffer,
    camera_set: vk::DescriptorSet,
    entity_light_set: vk::DescriptorSet,
    glint_set: vk::DescriptorSet,
    entity_box_set: vk::DescriptorSet,
    dropped_block_set: vk::DescriptorSet,
    nametag_set: vk::DescriptorSet,
) {
    let cam_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(std::mem::size_of::<CameraUniform>() as u64)];
    let el_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(32)];
    let glint_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(GlintUniform::BYTE_SIZE as u64)];
    let box_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(MAX_ENTITY_BOX_SSBO_WINDOW)];
    let db_inst_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(MAX_DROPPED_BLOCK_SSBO_WINDOW)];
    let db_uv_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(MAX_DROPPED_UV_SSBO_WINDOW)];
    let ng_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(std::mem::size_of::<NametagGlobalsUniform>() as u64)];
    let na_info = [vk::DescriptorBufferInfo::default()
        .buffer(arena_buf)
        .offset(0)
        .range(MAX_NAMETAG_SSBO_WINDOW)];

    let writes = [
        vk::WriteDescriptorSet::default()
            .dst_set(camera_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
            .buffer_info(&cam_info),
        vk::WriteDescriptorSet::default()
            .dst_set(entity_light_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
            .buffer_info(&el_info),
        vk::WriteDescriptorSet::default()
            .dst_set(glint_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
            .buffer_info(&glint_info),
        vk::WriteDescriptorSet::default()
            .dst_set(entity_box_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .buffer_info(&box_info),
        vk::WriteDescriptorSet::default()
            .dst_set(dropped_block_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .buffer_info(&db_inst_info),
        vk::WriteDescriptorSet::default()
            .dst_set(dropped_block_set)
            .dst_binding(1)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .buffer_info(&db_uv_info),
        vk::WriteDescriptorSet::default()
            .dst_set(nametag_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
            .buffer_info(&ng_info),
        vk::WriteDescriptorSet::default()
            .dst_set(nametag_set)
            .dst_binding(1)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .buffer_info(&na_info),
    ];
    unsafe {
        device.update_descriptor_sets(&writes, &[]);
    }
}

impl VkFastRenderer {
    /// Incrementally appends any newly created static extruded 2D sprite meshes into the persistent
    /// Vulkan VB/IB cache with ZERO fence waits or queue drains (strictly append-only on new items;
    /// resets cleanly only on resource-pack `epoch` change).
    pub(crate) fn sync_extruded_meshes(&mut self, epoch: u64, meshes: &[Arc<GpuExtrudedSpriteMeshData>]) {
        if self.extruded_mesh_epoch == epoch && self.extruded_mesh_slices.len() == meshes.len() {
            return;
        }
        let vert_stride = std::mem::size_of::<GpuExtrudedSpriteVertex>() as u64;
        if self.extruded_mesh_epoch != epoch || meshes.len() < self.extruded_mesh_slices.len() {
            if let Some(ref ap) = self.async_present {
                ap.drain();
            } else {
                self.wait_idle();
            }
            self.extruded_mesh_vb.reset();
            self.extruded_mesh_ib.reset();
            self.extruded_mesh_slices.clear();
            self.extruded_mesh_epoch = epoch;
        }
        let mut idx = self.extruded_mesh_slices.len();
        while idx < meshes.len() {
            let m = &meshes[idx];
            let v_need = (m.verts.len() as u64) * vert_stride;
            let i_need = (m.indices.len() as u64) * 4;
            if self.extruded_mesh_vb.cursor + v_need > self.extruded_mesh_vb.capacity
                || self.extruded_mesh_ib.cursor + i_need > self.extruded_mesh_ib.capacity
            {
                if let Some(ref ap) = self.async_present {
                    ap.drain();
                } else {
                    self.wait_idle();
                }
                let total_v: u64 = meshes.iter().map(|x| x.verts.len() as u64 * vert_stride).sum();
                let total_i: u64 = meshes.iter().map(|x| x.indices.len() as u64 * 4).sum();
                let new_vcap = (total_v.max(self.extruded_mesh_vb.capacity) * 2).next_power_of_two();
                let new_icap = (total_i.max(self.extruded_mesh_ib.capacity) * 2).next_power_of_two();
                if let (Ok(vb), Ok(ib)) = (
                    FrameLinearArena::new(&self.device, &self.mem_props, new_vcap),
                    FrameLinearArena::new(&self.device, &self.mem_props, new_icap),
                ) {
                    self.extruded_mesh_vb = vb;
                    self.extruded_mesh_ib = ib;
                    self.extruded_mesh_slices.clear();
                    idx = 0;
                    continue;
                } else {
                    break;
                }
            }
            let v_off = self.extruded_mesh_vb.append_packed_slice(&m.verts).unwrap_or(0);
            let i_off = self.extruded_mesh_ib.append_packed_slice(&m.indices).unwrap_or(0);
            self.extruded_mesh_slices.push((
                (v_off / vert_stride) as i32,
                (i_off / 4) as u32,
                m.indices.len() as u32,
            ));
            idx += 1;
        }
    }

    /// Clear cached texture descriptor sets (called on resource-pack reload or dynamic texture eviction).
    pub(crate) fn invalidate_texture_descriptors(
        &mut self,
        new_ui_glint_view: vk::ImageView,
        new_ui_glint_sampler: VkSamplerKind,
    ) {
        self.wait_idle();
        self.ui_glint_view = new_ui_glint_view;
        self.ui_glint_sampler = new_ui_glint_sampler;
        self.hot_tex2d_cache = [(VkTexHandle::null(), vk::DescriptorSet::null()); 17];
        self.hot_ui_cache = [(VkTexHandle::null(), vk::DescriptorSet::null()); 6];
        self.hot_ui_cursor = 0;
        self.tex2d_cache.clear();
        self.ui_tex_cache.clear();
        unsafe {
            let _ = self
                .device
                .reset_descriptor_pool(self.tex_desc_pool, vk::DescriptorPoolResetFlags::empty());
        }
    }

    #[inline]
    fn ensure_retained_slot_submitted(&self, seq_v: u64, seq_i: u64) {
        if let Some(ref ap) = self.async_present {
            let need_v = seq_v != u64::MAX
                && self.frame_seq.saturating_sub(seq_v) <= MAX_FRAMES_IN_FLIGHT as u64
                && ap.shared.submitted_seq.load(Ordering::Acquire) < seq_v;
            let need_i = seq_i != u64::MAX
                && self.frame_seq.saturating_sub(seq_i) <= MAX_FRAMES_IN_FLIGHT as u64
                && ap.shared.submitted_seq.load(Ordering::Acquire) < seq_i;
            if need_v || need_i {
                ap.drain();
            }
        }
    }

    #[inline]
    fn upload_retained_pair(
        async_present: Option<&AsyncPresentHandle>,
        frames: &[FrameSlot],
        frame_seq: u64,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        vbuf: &mut VkRetainedBuf,
        ibuf: &mut VkRetainedBuf,
        vert_bytes: &[u8],
        idx_bytes: &[u8],
    ) {
        if let Some(ap) = async_present {
            let seq_v = vbuf.next_slot_last_read_seq();
            let seq_i = ibuf.next_slot_last_read_seq();
            let need_v = seq_v != u64::MAX
                && frame_seq.saturating_sub(seq_v) <= MAX_FRAMES_IN_FLIGHT as u64
                && ap.shared.submitted_seq.load(Ordering::Acquire) < seq_v;
            let need_i = seq_i != u64::MAX
                && frame_seq.saturating_sub(seq_i) <= MAX_FRAMES_IN_FLIGHT as u64
                && ap.shared.submitted_seq.load(Ordering::Acquire) < seq_i;
            if need_v || need_i {
                ap.drain();
            }
        }
        vbuf.write_bytes(frames, frame_seq, mem_props, vert_bytes);
        ibuf.write_bytes(frames, frame_seq, mem_props, idx_bytes);
    }

    pub(crate) fn update_retained_cloud(&mut self, verts: &[ParticleVertex], indices: &[u32]) {
        Self::upload_retained_pair(
            self.async_present.as_ref(),
            &self.frames,
            self.frame_seq,
            &self.mem_props,
            &mut self.cloud_vbuf,
            &mut self.cloud_ibuf,
            bytemuck::cast_slice(verts),
            bytemuck::cast_slice(indices),
        );
    }

    pub(crate) fn update_retained_nametag(&mut self, verts: &[GpuNametagVertex], indices: &[u32]) {
        Self::upload_retained_pair(
            self.async_present.as_ref(),
            &self.frames,
            self.frame_seq,
            &self.mem_props,
            &mut self.nametag_vbuf,
            &mut self.nametag_ibuf,
            bytemuck::cast_slice(verts),
            bytemuck::cast_slice(indices),
        );
    }

    /// Uploads a new 20 TPS snapshot of GPU-instanced particles into the retained SSBO ring.
    /// Zero descriptor writes unless the ring slot grew!
    pub(crate) fn update_retained_particles(&mut self, instances: &[GpuParticleInstance]) {
        if instances.is_empty() {
            return;
        }
        self.ensure_retained_slot_submitted(
            self.particle_inst_buf.next_slot_last_read_seq(),
            u64::MAX,
        );
        let (ring_slot, reallocated) = self.particle_inst_buf.write_bytes_report(
            &self.frames,
            self.frame_seq,
            &self.mem_props,
            bytemuck::cast_slice(instances),
        );
        if reallocated {
            let buf = self.particle_inst_buf.slot_buffer(ring_slot);
            if buf != vk::Buffer::null() {
                let s_info = [vk::DescriptorBufferInfo::default()
                    .buffer(buf)
                    .offset(0)
                    .range(vk::WHOLE_SIZE)];
                for f in &self.frames {
                    let write = [vk::WriteDescriptorSet::default()
                        .dst_set(f.particle_inst_sets[ring_slot])
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .buffer_info(&s_info)];
                    unsafe {
                        self.device.update_descriptor_sets(&write, &[]);
                    }
                }
            }
        }
    }

    pub(crate) fn update_retained_hud_static(&mut self, verts: &[UiVertex], indices: &[u32]) {
        Self::upload_retained_pair(
            self.async_present.as_ref(),
            &self.frames,
            self.frame_seq,
            &self.mem_props,
            &mut self.hud_static_vbuf,
            &mut self.hud_static_ibuf,
            bytemuck::cast_slice(verts),
            bytemuck::cast_slice(indices),
        );
    }

    pub(crate) fn update_retained_lit_entities(&mut self, verts: &[EntityVertex], indices: &[u32]) {
        Self::upload_retained_pair(
            self.async_present.as_ref(),
            &self.frames,
            self.frame_seq,
            &self.mem_props,
            &mut self.retained_lit_vbuf,
            &mut self.retained_lit_ibuf,
            bytemuck::cast_slice(verts),
            bytemuck::cast_slice(indices),
        );
    }

    /// Uploads a new versioned snapshot of GPU-retained static TileEntity + Entity `GpuEntityBoxInstance`s
    /// into the retained SSBO/VB ring. Pre-buckets both the plain (`0..plain`) and glint (`plain..total`)
    /// halves by `(resolved_layer, is_hurt)` while preserving the exact `[plain | glint]` split so BOTH
    /// vanilla `VkFast` AND OptiFine/Iris shaderpacks read straight from VRAM with ZERO per-frame copy!
    pub(crate) fn update_retained_entity_boxes(
        &mut self,
        boxes: &[GpuEntityBoxInstance],
        glint_count: u32,
        resolved_layers: &[u32],
    ) {
        self.retained_shader_box_runs.clear();
        if boxes.is_empty() {
            return;
        }
        let glint_len = (glint_count as usize).min(boxes.len());
        let plain_len = boxes.len() - glint_len;
        self.shader_box_scratch.clear();
        let bucket_half = |src: &[GpuEntityBoxInstance],
                           resolved: &[u32],
                           scratch: &mut Vec<GpuEntityBoxInstance>,
                           buckets: &mut Vec<((u32, bool), u32, u32)>,
                           lut: &mut Vec<u16>,
                           keys_buf: &mut Vec<u16>,
                           runs: &mut Vec<(u32, bool, u32, u32)>| {
            if src.is_empty() {
                return;
            }
            buckets.clear();
            keys_buf.clear();
            keys_buf.reserve(src.len());
            for b in src {
                let raw_layer = b.tex_layer();
                let layer = if (raw_layer & crate::entity_box_layers::SKIN_KEY_FLAG) != 0 {
                    let idx = (raw_layer & crate::entity_box_layers::SKIN_INDEX_MASK) as usize;
                    let fallback = if (raw_layer
                        & crate::entity_box_layers::SKIN_FALLBACK_ALEX_FLAG)
                        != 0
                    {
                        crate::entity_box_layers::ALEX
                    } else {
                        crate::entity_box_layers::STEVE
                    };
                    resolved
                        .get(idx)
                        .copied()
                        .filter(|&l| l != u32::MAX)
                        .unwrap_or(fallback)
                } else {
                    raw_layer
                };
                let is_hurt = b.overlay_rgba8 != 0;
                let slot = ((layer as usize) << 1) | usize::from(is_hurt);
                let b_idx = if slot < 4096 {
                    if slot >= lut.len() {
                        lut.resize((slot + 1).next_power_of_two().min(4096), u16::MAX);
                    }
                    let existing = lut[slot];
                    if existing != u16::MAX {
                        buckets[existing as usize].1 += 1;
                        existing
                    } else {
                        let ni = buckets.len() as u16;
                        lut[slot] = ni;
                        buckets.push(((layer, is_hurt), 1, 0));
                        ni
                    }
                } else if let Some(pos) = buckets.iter().position(|e| e.0 == (layer, is_hurt)) {
                    buckets[pos].1 += 1;
                    pos as u16
                } else {
                    let ni = buckets.len() as u16;
                    buckets.push(((layer, is_hurt), 1, 0));
                    ni
                };
                keys_buf.push(b_idx);
            }
            let base = scratch.len();
            let mut cursor = base as u32;
            for entry in buckets.iter_mut() {
                let slot = ((entry.0.0 as usize) << 1) | usize::from(entry.0.1);
                if slot < lut.len() {
                    lut[slot] = u16::MAX;
                }
                let first = cursor;
                let cnt = entry.1;
                entry.2 = first;
                runs.push((entry.0.0, entry.0.1, first, cnt));
                cursor += cnt;
            }
            let new_len = cursor as usize;
            scratch.reserve(new_len - base);
            unsafe {
                let out_ptr = scratch.as_mut_ptr();
                for (ki, b_in) in src.iter().enumerate() {
                    let b_idx = *keys_buf.get_unchecked(ki) as usize;
                    let entry = buckets.get_unchecked_mut(b_idx);
                    let dst_i = entry.2 as usize;
                    entry.2 += 1;
                    let mut b = *b_in;
                    b.set_tex_layer(entry.0.0);
                    out_ptr.add(dst_i).write(b);
                }
                scratch.set_len(new_len);
            }
        };
        bucket_half(
            &boxes[..plain_len],
            resolved_layers,
            &mut self.shader_box_scratch,
            &mut self.shader_box_buckets,
            &mut self.shader_box_lut,
            &mut self.shader_box_keys,
            &mut self.retained_shader_box_runs,
        );
        bucket_half(
            &boxes[plain_len..],
            resolved_layers,
            &mut self.shader_box_scratch,
            &mut self.shader_box_buckets,
            &mut self.shader_box_lut,
            &mut self.shader_box_keys,
            &mut self.retained_shader_box_runs,
        );
        self.ensure_retained_slot_submitted(
            self.retained_entity_box_buf.next_slot_last_read_seq(),
            u64::MAX,
        );
        let (ring_slot, reallocated) = self.retained_entity_box_buf.write_bytes_report(
            &self.frames,
            self.frame_seq,
            &self.mem_props,
            bytemuck::cast_slice(&self.shader_box_scratch),
        );
        if reallocated {
            let buf = self.retained_entity_box_buf.slot_buffer(ring_slot);
            if buf != vk::Buffer::null() {
                let b_info = [vk::DescriptorBufferInfo::default()
                    .buffer(buf)
                    .offset(0)
                    .range(vk::WHOLE_SIZE)];
                let write = [vk::WriteDescriptorSet::default()
                    .dst_set(self.retained_entity_box_sets[ring_slot])
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .buffer_info(&b_info)];
                unsafe {
                    self.device.update_descriptor_sets(&write, &[]);
                }
            }
        }
    }

    pub(crate) fn update_retained_ui(&mut self, verts: &[UiVertex], indices: &[u32]) {
        Self::upload_retained_pair(
            self.async_present.as_ref(),
            &self.frames,
            self.frame_seq,
            &self.mem_props,
            &mut self.ui_vbuf,
            &mut self.ui_ibuf,
            bytemuck::cast_slice(verts),
            bytemuck::cast_slice(indices),
        );
    }

    #[inline]
    pub(super) fn get_or_create_tex2d_set(&mut self, handle: VkTexHandle) -> Result<vk::DescriptorSet, String> {
        if let Some(&set) = self.tex2d_cache.get(&handle) {
            return Ok(set);
        }
        let set = unsafe {
            self.device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(self.tex_desc_pool)
                        .set_layouts(&[self.pipelines.tex2d_dsl]),
                )
                .map_err(|e| format!("alloc tex2d desc set: {e:?}"))?[0]
        };
        self.write_tex2d_set(set, handle);
        self.tex2d_cache.insert(handle, set);
        Ok(set)
    }

    /// The caller retains the old image view until all reads of the old set finish.
    pub(crate) fn set_panorama(&self, handle: VkTexHandle) {
        self.wait_idle();
        self.write_tex2d_set(self.panorama_set, handle);
    }

    fn write_tex2d_set(&self, set: vk::DescriptorSet, handle: VkTexHandle) {
        let img_info = [vk::DescriptorImageInfo::default()
            .image_view(handle.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let samp_info = [vk::DescriptorImageInfo::default()
            .sampler(self.samplers[handle.sampler as usize])];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .image_info(&img_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::SAMPLER)
                .image_info(&samp_info),
        ];
        unsafe {
            self.device.update_descriptor_sets(&writes, &[]);
        }
    }

    #[inline]
    pub(super) fn get_or_create_ui_set(&mut self, handle: VkTexHandle) -> Result<vk::DescriptorSet, String> {
        if let Some(&set) = self.ui_tex_cache.get(&handle) {
            return Ok(set);
        }
        let set = unsafe {
            self.device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(self.tex_desc_pool)
                        .set_layouts(&[self.pipelines.ui_dsl]),
                )
                .map_err(|e| format!("alloc ui desc set: {e:?}"))?[0]
        };
        let ubo_info = [vk::DescriptorBufferInfo::default()
            .buffer(self.ui_uniform_ring.active_buffer())
            .offset(0)
            .range(std::mem::size_of::<UiUniforms>() as u64)];
        let img_info = [vk::DescriptorImageInfo::default()
            .image_view(handle.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let samp_info = [vk::DescriptorImageInfo::default()
            .sampler(self.samplers[handle.sampler as usize])];
        let glint_img = [vk::DescriptorImageInfo::default()
            .image_view(self.ui_glint_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let glint_samp = [vk::DescriptorImageInfo::default()
            .sampler(self.samplers[self.ui_glint_sampler as usize])];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .buffer_info(&ubo_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .image_info(&img_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(2)
                .descriptor_type(vk::DescriptorType::SAMPLER)
                .image_info(&samp_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(3)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .image_info(&glint_img),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(4)
                .descriptor_type(vk::DescriptorType::SAMPLER)
                .image_info(&glint_samp),
        ];
        unsafe {
            self.device.update_descriptor_sets(&writes, &[]);
        }
        self.ui_tex_cache.insert(handle, set);
        Ok(set)
    }
}
