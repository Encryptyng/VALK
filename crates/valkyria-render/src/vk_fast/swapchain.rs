//! Vulkan swapchain lifecycle, fullscreen-exclusive (`VK_EXT_full_screen_exclusive`),
//! Stage-3 async present thread, and cold fallback blit presentation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use ash::{ext, khr, vk};
use winit::window::Window;

use super::pipelines::create_depth_attachment;
use super::record::{
    VkRecordedBufCopy, VkRecordedTexCopy, record_pending_buf_copies, record_pending_tex_copies,
};
use super::{MAX_FRAMES_IN_FLIGHT, SwapchainState, dual_queue_enabled};

#[inline]
pub(super) fn pack_extent_u64(ext: vk::Extent2D) -> u64 {
    ((ext.width as u64) << 32) | (ext.height as u64)
}

#[inline]
pub(super) fn unpack_extent_u64(v: u64) -> vk::Extent2D {
    vk::Extent2D {
        width: (v >> 32) as u32,
        height: (v & 0xFFFF_FFFF) as u32,
    }
}

pub(super) struct AsyncPresentShared {
    pub(super) swapchain_extent_wh: AtomicU64,
    pub(super) vsync_flag: AtomicBool,
    pub(super) exclusive_active: AtomicBool,
    pub(super) need_resize: AtomicBool,
    pub(super) submitted_seq: AtomicU64,
    pub(super) last_acquire_ns: AtomicU64,
    pub(super) last_present_ns: AtomicU64,
}

/// Bounded Vulkan fence wait (`2.0 s` matching Windows WDDM TDR) that flags `device_lost` on
/// `VK_ERROR_DEVICE_LOST` instead of hanging forever on `u64::MAX`.
#[inline]
pub(super) fn wait_fence_safe(
    device: &ash::Device,
    fence: vk::Fence,
    device_lost: &AtomicBool,
) -> Result<(), String> {
    if device_lost.load(Ordering::Acquire) {
        return Err("VK_ERROR_DEVICE_LOST".to_string());
    }
    match unsafe { device.wait_for_fences(&[fence], true, 2_000_000_000) } {
        Ok(()) => Ok(()),
        Err(vk::Result::ERROR_DEVICE_LOST) => {
            device_lost.store(true, Ordering::Release);
            Err("wait_for_fences: ERROR_DEVICE_LOST".to_string())
        }
        Err(vk::Result::TIMEOUT) => {
            log::error!("valkyria-vk: wait_for_fences timed out after 2s (GPU stall/TDR)");
            Err("wait_for_fences: TIMEOUT".to_string())
        }
        Err(e) => Err(format!("wait_for_fences: {e:?}")),
    }
}

/// RAII recovery guard guaranteeing that any early `?` error in `render_hot_frame` returns an
/// acquired async-present slot or cancels a pre-acquired dual-queue image so Thread 2 and Thread 3
/// can never enter a channel deadlock.
pub(super) struct FrameSlotRecoveryGuard {
    pub(super) free_slot_tx: Option<std::sync::mpsc::SyncSender<usize>>,
    pub(super) return_slot: Option<usize>,
    pub(super) present_tx: Option<std::sync::mpsc::SyncSender<PresentMsg>>,
    pub(super) cancel_dual: Option<(Option<usize>, u64)>,
}

impl Drop for FrameSlotRecoveryGuard {
    fn drop(&mut self) {
        if let (Some(tx), Some(slot)) = (self.free_slot_tx.take(), self.return_slot.take()) {
            let _ = tx.send(slot);
        }
        if let (Some(tx), Some((retired_acq_sem, sc_gen))) =
            (self.present_tx.take(), self.cancel_dual.take())
        {
            let _ = tx.send(PresentMsg::CancelDual {
                retired_acq_sem,
                sc_gen,
            });
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct AcquiredSwapchainImage {
    pub(super) image_index: u32,
    pub(super) framebuffer: vk::Framebuffer,
    pub(super) depth_view: vk::ImageView,
    pub(super) extent: vk::Extent2D,
    pub(super) acq_sem_idx: usize,
    pub(super) img_avail_sem: vk::Semaphore,
    pub(super) render_done_sem: vk::Semaphore,
    pub(super) sc_gen: u64,
}

pub(super) enum PresentMsg {
    SubmitHot {
        slot_idx: usize,
        p_cmd: vk::CommandBuffer,
        pre_rp_cmd: Option<vk::CommandBuffer>,
        sec_cmd: vk::CommandBuffer,
        resolve_rp: Option<vk::RenderPass>,
        clear_rgb: [f32; 3],
        recorded_extent: vk::Extent2D,
        seq: u64,
        req_w: u32,
        req_h: u32,
        tex_copies: Vec<VkRecordedTexCopy>,
        buf_copies: Vec<VkRecordedBufCopy>,
        hiz_job: Option<crate::hiz::HizFrameJob>,
    },
    /// Dual-Queue fast path: Thread 2 already recorded a primary command buffer and submitted on
    /// Queue 0; Thread 3 immediately pre-acquires the next swapchain image and calls
    /// `vkQueuePresentKHR` on dedicated Queue 1 strictly in parallel with Frame `N+1`!
    PresentDual {
        image_index: u32,
        render_done_sem: vk::Semaphore,
        retired_acq_sem: Option<usize>,
        sc_gen: u64,
    },
    /// Cancel a pre-acquired Dual-Queue frame if Thread 2 failed before `queue_submit`,
    /// returning `retired_acq_sem` and re-acquiring so Thread 2 never blocks on an empty `acquired_rx`.
    CancelDual {
        retired_acq_sem: Option<usize>,
        sc_gen: u64,
    },
    PresentFallback {
        fallback_image: vk::Image,
        fallback_ds: vk::DescriptorSet,
        fallback_blit_pl: vk::PipelineLayout,
        p_fallback_blit: vk::Pipeline,
        fallback_was_copy_src: bool,
        width: u32,
        height: u32,
        pre_acquired: Option<(u32, vk::Semaphore)>,
        ack: std::sync::mpsc::Sender<(Result<(), String>, u64)>,
    },
    Resize {
        width: u32,
        height: u32,
        vsync: bool,
        force: bool,
        ack: std::sync::mpsc::Sender<u64>,
    },
    SetFullscreenExclusive {
        enabled: bool,
        hmonitor: isize,
        width: u32,
        height: u32,
        ack: std::sync::mpsc::Sender<(bool, u64)>,
    },
    Drain(std::sync::mpsc::Sender<()>),
    Shutdown(std::sync::mpsc::Sender<()>),
}

/// Dedicated Stage-3 Vulkan Present thread (`valkyria-vk-present`).
///
/// - **Dual-Queue Mode (`present_queue.is_some()`):** Thread 2 submits direct primary command buffers
///   on Queue 0 while Thread 3 pre-acquires swapchain images (`0.1 µs`) and executes `vkQueuePresentKHR`
///   on dedicated Queue 1 strictly in parallel — overlapping WDDM present (`36 µs`) with Frame `N+1`
///   gameplay + upload + primary record + `vkQueueSubmit` with ZERO secondary command buffer overhead!
/// - **Single-Queue Fallback:** Thread 2 records `VK_COMMAND_BUFFER_LEVEL_SECONDARY` and Thread 3
///   submits + presents on Queue 0.
pub(super) struct AsyncPresentHandle {
    pub(super) dual_queue: bool,
    pub(super) tx: Option<std::sync::mpsc::SyncSender<PresentMsg>>,
    pub(super) free_slot_tx: std::sync::mpsc::SyncSender<usize>,
    pub(super) free_slot_rx: std::sync::mpsc::Receiver<usize>,
    pub(super) acquired_rx: Option<std::sync::mpsc::Receiver<AcquiredSwapchainImage>>,
    pub(super) join: Option<std::thread::JoinHandle<()>>,
    pub(super) shared: Arc<AsyncPresentShared>,
}

impl AsyncPresentHandle {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn spawn(
        device: ash::Device,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        present_queue: Option<vk::Queue>,
        queue_family_index: u32,
        mem_props: vk::PhysicalDeviceMemoryProperties,
        render_pass_present: vk::RenderPass,
        render_pass_present_hiz: vk::RenderPass,
        hiz: Option<Arc<std::sync::Mutex<crate::hiz::HizGpuState>>>,
        color_format: vk::Format,
        sc: SwapchainState,
        fences: [vk::Fence; MAX_FRAMES_IN_FLIGHT],
        img_avail_sems: [vk::Semaphore; MAX_FRAMES_IN_FLIGHT],
        slot_fence_pending: Arc<[AtomicBool; MAX_FRAMES_IN_FLIGHT]>,
        device_lost: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let dual_queue = present_queue.is_some();
        let pres_q = present_queue.unwrap_or(queue);
        let mut primary_pools = [vk::CommandPool::null(); MAX_FRAMES_IN_FLIGHT];
        let mut primary_cmds = [vk::CommandBuffer::null(); MAX_FRAMES_IN_FLIGHT];
        for i in 0..MAX_FRAMES_IN_FLIGHT {
            let pool = unsafe {
                device
                    .create_command_pool(
                        &vk::CommandPoolCreateInfo::default()
                            .queue_family_index(queue_family_index)
                            .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                        None,
                    )
                    .map_err(|e| format!("create async primary pool: {e:?}"))?
            };
            let cmd = unsafe {
                device
                    .allocate_command_buffers(
                        &vk::CommandBufferAllocateInfo::default()
                            .command_pool(pool)
                            .level(vk::CommandBufferLevel::PRIMARY)
                            .command_buffer_count(1),
                    )
                    .map_err(|e| format!("alloc async primary cmd: {e:?}"))?[0]
            };
            primary_pools[i] = pool;
            primary_cmds[i] = cmd;
        }
        let mut dual_acq_sems = [vk::Semaphore::null(); MAX_FRAMES_IN_FLIGHT + 1];
        if dual_queue {
            for sem in &mut dual_acq_sems {
                *sem = unsafe {
                    device
                        .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                        .map_err(|e| format!("create dual acq sem: {e:?}"))?
                };
            }
        }

        let chan_cap = if dual_queue {
            MAX_FRAMES_IN_FLIGHT
        } else {
            MAX_FRAMES_IN_FLIGHT - 1
        };
        let (tx, rx) = std::sync::mpsc::sync_channel::<PresentMsg>(chan_cap);
        let (free_slot_tx, free_slot_rx) =
            std::sync::mpsc::sync_channel::<usize>(MAX_FRAMES_IN_FLIGHT);
        for idx in 0..MAX_FRAMES_IN_FLIGHT {
            let _ = free_slot_tx.send(idx);
        }
        let (acquired_tx, acquired_rx) = if dual_queue {
            let (atx, arx) = std::sync::mpsc::channel::<AcquiredSwapchainImage>();
            (Some(atx), Some(arx))
        } else {
            (None, None)
        };
        let shared = Arc::new(AsyncPresentShared {
            swapchain_extent_wh: AtomicU64::new(pack_extent_u64(sc.extent)),
            vsync_flag: AtomicBool::new(sc.vsync),
            exclusive_active: AtomicBool::new(false),
            need_resize: AtomicBool::new(false),
            submitted_seq: AtomicU64::new(0),
            last_acquire_ns: AtomicU64::new(0),
            last_present_ns: AtomicU64::new(0),
        });
        let shared_t = Arc::clone(&shared);
        let free_tx_t = free_slot_tx.clone();
        let join = std::thread::Builder::new()
            .name("valkyria-vk-present".to_string())
            .spawn(move || {
                let mut sc = sc;
                let mut sc_gen: u64 = 1;
                let mut need_resize = false;
                let mut free_acq_sems: std::collections::VecDeque<usize> =
                    (0..(MAX_FRAMES_IN_FLIGHT + 1)).collect();
                let pre_acquire_one = |sc: &mut SwapchainState,
                                       free_acq_sems: &mut std::collections::VecDeque<usize>,
                                       need_resize: &mut bool,
                                       sc_gen: u64| {
                    let Some(ref atx) = acquired_tx else {
                        return;
                    };
                    if *need_resize || sc.extent.width == 0 || sc.extent.height == 0 {
                        let _ = atx.send(AcquiredSwapchainImage {
                            image_index: u32::MAX,
                            framebuffer: vk::Framebuffer::null(),
                            depth_view: vk::ImageView::null(),
                            extent: vk::Extent2D { width: 0, height: 0 },
                            acq_sem_idx: 0,
                            img_avail_sem: vk::Semaphore::null(),
                            render_done_sem: vk::Semaphore::null(),
                            sc_gen,
                        });
                        return;
                    }
                    let Some(sem_idx) = free_acq_sems.pop_front() else {
                        return;
                    };
                    let sem = dual_acq_sems[sem_idx];
                    let t_acq = Instant::now();
                    let acq = unsafe {
                        sc.swapchain_loader.acquire_next_image(
                            sc.swapchain,
                            u64::MAX,
                            sem,
                            vk::Fence::null(),
                        )
                    };
                    shared_t
                        .last_acquire_ns
                        .store(t_acq.elapsed().as_nanos() as u64, Ordering::Relaxed);
                    match acq {
                        Ok((image_index, _suboptimal))
                            if (image_index as usize) < sc.framebuffers.len()
                                && (image_index as usize) < sc.render_finished_sems.len() =>
                        {
                            let _ = atx.send(AcquiredSwapchainImage {
                                image_index,
                                framebuffer: sc.framebuffers[image_index as usize],
                                depth_view: sc.depth_views[image_index as usize],
                                extent: sc.extent,
                                acq_sem_idx: sem_idx,
                                img_avail_sem: sem,
                                render_done_sem: sc.render_finished_sems[image_index as usize],
                                sc_gen,
                            });
                        }
                        Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT) => {
                            free_acq_sems.push_front(sem_idx);
                            sc.fse_acquired = false;
                            sc.fse_desired = false;
                            sc.fse_retry_on_resize = false;
                            *need_resize = true;
                            shared_t.need_resize.store(true, Ordering::Release);
                            let _ = atx.send(AcquiredSwapchainImage {
                                image_index: u32::MAX,
                                framebuffer: vk::Framebuffer::null(),
                                depth_view: vk::ImageView::null(),
                                extent: vk::Extent2D { width: 0, height: 0 },
                                acq_sem_idx: 0,
                                img_avail_sem: vk::Semaphore::null(),
                                render_done_sem: vk::Semaphore::null(),
                                sc_gen,
                            });
                        }
                        Err(vk::Result::ERROR_DEVICE_LOST) => {
                            free_acq_sems.push_front(sem_idx);
                            device_lost.store(true, Ordering::Release);
                            log::error!(
                                "valkyria-vk-present pre-acquire failed: ERROR_DEVICE_LOST"
                            );
                            let _ = atx.send(AcquiredSwapchainImage {
                                image_index: u32::MAX,
                                framebuffer: vk::Framebuffer::null(),
                                depth_view: vk::ImageView::null(),
                                extent: vk::Extent2D { width: 0, height: 0 },
                                acq_sem_idx: 0,
                                img_avail_sem: vk::Semaphore::null(),
                                render_done_sem: vk::Semaphore::null(),
                                sc_gen,
                            });
                        }
                        _ => {
                            free_acq_sems.push_front(sem_idx);
                            *need_resize = true;
                            shared_t.need_resize.store(true, Ordering::Release);
                            let _ = atx.send(AcquiredSwapchainImage {
                                image_index: u32::MAX,
                                framebuffer: vk::Framebuffer::null(),
                                depth_view: vk::ImageView::null(),
                                extent: vk::Extent2D { width: 0, height: 0 },
                                acq_sem_idx: 0,
                                img_avail_sem: vk::Semaphore::null(),
                                render_done_sem: vk::Semaphore::null(),
                                sc_gen,
                            });
                        }
                    }
                };
                if dual_queue {
                    pre_acquire_one(&mut sc, &mut free_acq_sems, &mut need_resize, sc_gen);
                }
                while let Ok(msg) = rx.recv() {
                    match msg {
                        PresentMsg::CancelDual {
                            retired_acq_sem,
                            sc_gen: msg_gen,
                        } => {
                            if let Some(s) = retired_acq_sem {
                                free_acq_sems.push_back(s);
                            }
                            if msg_gen == sc_gen && !device_lost.load(Ordering::Acquire) {
                                pre_acquire_one(
                                    &mut sc,
                                    &mut free_acq_sems,
                                    &mut need_resize,
                                    sc_gen,
                                );
                            }
                        }
                        PresentMsg::PresentDual {
                            image_index,
                            render_done_sem,
                            retired_acq_sem,
                            sc_gen: msg_gen,
                        } => {
                            if let Some(s) = retired_acq_sem {
                                free_acq_sems.push_back(s);
                            }
                            if msg_gen != sc_gen {
                                continue;
                            }
                            if need_resize {
                                // Still emit the `u32::MAX` resize sentinel on `acquired_tx` so
                                // Thread 2 wakes up to resize instead of blocking on `acquired_rx`!
                                pre_acquire_one(
                                    &mut sc,
                                    &mut free_acq_sems,
                                    &mut need_resize,
                                    sc_gen,
                                );
                                continue;
                            }
                            // Pre-acquire Frame N+1's swapchain image (`0.1 µs`) strictly BEFORE
                            // blocking in `vkQueuePresentKHR` (`36 µs` WDDM call on Queue 1) so
                            // Thread 2 runs Frame N+1 + `vkQueueSubmit` (Queue 0) in full parallel!
                            pre_acquire_one(&mut sc, &mut free_acq_sems, &mut need_resize, sc_gen);
                            let t_pres = Instant::now();
                            let sig_sems = [render_done_sem];
                            let swapchains = [sc.swapchain];
                            let img_indices = [image_index];
                            let present_info = vk::PresentInfoKHR::default()
                                .wait_semaphores(&sig_sems)
                                .swapchains(&swapchains)
                                .image_indices(&img_indices);
                            let pres = unsafe {
                                sc.swapchain_loader.queue_present(pres_q, &present_info)
                            };
                            shared_t
                                .last_present_ns
                                .store(t_pres.elapsed().as_nanos() as u64, Ordering::Relaxed);
                            if matches!(pres, Err(vk::Result::ERROR_DEVICE_LOST)) {
                                device_lost.store(true, Ordering::Release);
                                log::error!(
                                    "valkyria-vk-present queue_present dual failed: ERROR_DEVICE_LOST"
                                );
                            } else if matches!(
                                pres,
                                Err(vk::Result::ERROR_OUT_OF_DATE_KHR)
                                    | Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)
                                    | Ok(true)
                            ) {
                                if matches!(
                                    pres,
                                    Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)
                                ) {
                                    sc.fse_acquired = false;
                                    sc.fse_desired = false;
                                    sc.fse_retry_on_resize = false;
                                }
                                need_resize = true;
                                shared_t.need_resize.store(true, Ordering::Release);
                            }
                        }
                        PresentMsg::SubmitHot {
                            slot_idx,
                            p_cmd,
                            pre_rp_cmd,
                            sec_cmd,
                            resolve_rp,
                            clear_rgb,
                            recorded_extent,
                            seq,
                            req_w,
                            req_h,
                            tex_copies,
                            buf_copies,
                            hiz_job,
                        } => {
                            let fence = fences[slot_idx];
                            let img_avail_sem = img_avail_sems[slot_idx];
                            let t_acq = Instant::now();
                            let acq = unsafe {
                                sc.swapchain_loader.acquire_next_image(
                                    sc.swapchain,
                                    u64::MAX,
                                    img_avail_sem,
                                    vk::Fence::null(),
                                )
                            };
                            let image_index = match acq {
                                Ok((idx, _suboptimal)) => idx,
                                Err(vk::Result::ERROR_OUT_OF_DATE_KHR)
                                | Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT) => {
                                    if matches!(
                                        acq,
                                        Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)
                                    ) {
                                        sc.fse_acquired = false;
                                        sc.fse_desired = false;
                                        sc.fse_retry_on_resize = false;
                                    }
                                    let vsync = sc.vsync;
                                    resize_swapchain_in_place(
                                        &device,
                                        physical_device,
                                        queue,
                                        &mem_props,
                                        render_pass_present,
                                        color_format,
                                        &mut sc,
                                        req_w,
                                        req_h,
                                        vsync,
                                        true,
                                    );
                                    shared_t
                                        .swapchain_extent_wh
                                        .store(pack_extent_u64(sc.extent), Ordering::Release);
                                    shared_t
                                        .exclusive_active
                                        .store(sc.fse_acquired, Ordering::Release);
                                    shared_t.submitted_seq.store(seq, Ordering::Release);
                                    let _ = free_tx_t.send(slot_idx);
                                    continue;
                                }
                                Err(e) => {
                                    if e == vk::Result::ERROR_DEVICE_LOST {
                                        device_lost.store(true, Ordering::Release);
                                    }
                                    slot_fence_pending[slot_idx].store(false, Ordering::Release);
                                    log::warn!("valkyria-vk-present acquire_next_image failed: {e:?}");
                                    shared_t.submitted_seq.store(seq, Ordering::Release);
                                    let _ = free_tx_t.send(slot_idx);
                                    continue;
                                }
                            };
                            shared_t
                                .last_acquire_ns
                                .store(t_acq.elapsed().as_nanos() as u64, Ordering::Relaxed);
                            if (image_index as usize) >= sc.framebuffers.len()
                                || (image_index as usize) >= sc.render_finished_sems.len()
                            {
                                let vsync = sc.vsync;
                                resize_swapchain_in_place(
                                    &device,
                                    physical_device,
                                    queue,
                                    &mem_props,
                                    render_pass_present,
                                    color_format,
                                    &mut sc,
                                    req_w,
                                    req_h,
                                    vsync,
                                    true,
                                );
                                shared_t
                                    .swapchain_extent_wh
                                    .store(pack_extent_u64(sc.extent), Ordering::Release);
                                shared_t.submitted_seq.store(seq, Ordering::Release);
                                let _ = free_tx_t.send(slot_idx);
                                continue;
                            }

                            let render_done_sem = sc.render_finished_sems[image_index as usize];
                            let fb = sc.framebuffers[image_index as usize];
                            let clear_values = [
                                vk::ClearValue {
                                    color: vk::ClearColorValue {
                                        float32: [clear_rgb[0], clear_rgb[1], clear_rgb[2], 1.0],
                                    },
                                },
                                vk::ClearValue {
                                    depth_stencil: vk::ClearDepthStencilValue {
                                        depth: 1.0,
                                        stencil: 0,
                                    },
                                },
                            ];
                            let scissor = vk::Rect2D {
                                offset: vk::Offset2D { x: 0, y: 0 },
                                extent: sc.extent,
                            };
                            // `p_cmd`'s pool AND `fence` were ALREADY reset on Thread 2 after
                            // `wait_fence_safe`, shaving both driver calls off Thread 3's serial path!
                            let submit_ok = unsafe {
                                if device
                                    .begin_command_buffer(
                                        p_cmd,
                                        &vk::CommandBufferBeginInfo::default()
                                            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                                    )
                                    .is_err()
                                {
                                    false
                                } else {
                                    if !tex_copies.is_empty() {
                                        record_pending_tex_copies(&device, p_cmd, &tex_copies);
                                    }
                                    if !buf_copies.is_empty() {
                                        record_pending_buf_copies(&device, p_cmd, &buf_copies);
                                    }
                                    let run_hiz =
                                        hiz_job.is_some() && hiz.is_some() && sc.extent == recorded_extent;
                                    if let Some(ref hj) = hiz_job
                                        && run_hiz
                                        && let Some(ref hiz_arc) = hiz
                                        && let Ok(mut h) = hiz_arc.lock()
                                    {
                                        h.record_cull(p_cmd, sc.extent, hj);
                                    }
                                    let active_rp = if let Some(rrp) = resolve_rp
                                        && sc.extent == recorded_extent
                                    {
                                        rrp
                                    } else if run_hiz {
                                        render_pass_present_hiz
                                    } else {
                                        render_pass_present
                                    };
                                    let rp_begin = vk::RenderPassBeginInfo::default()
                                        .render_pass(active_rp)
                                        .framebuffer(fb)
                                        .render_area(scissor)
                                        .clear_values(&clear_values);
                                    device.cmd_begin_render_pass(
                                        p_cmd,
                                        &rp_begin,
                                        vk::SubpassContents::SECONDARY_COMMAND_BUFFERS,
                                    );
                                    if sc.extent == recorded_extent {
                                        device.cmd_execute_commands(p_cmd, &[sec_cmd]);
                                    }
                                    device.cmd_end_render_pass(p_cmd);
                                    if let Some(ref hj) = hiz_job
                                        && run_hiz
                                        && let Some(ref hiz_arc) = hiz
                                        && let Ok(mut h) = hiz_arc.lock()
                                    {
                                        h.record_build(
                                            p_cmd,
                                            queue,
                                            sc.extent,
                                            sc.depth_views[image_index as usize],
                                            hj.slot_idx,
                                        );
                                    }
                                    let ok_end = device.end_command_buffer(p_cmd).is_ok();
                                    if ok_end {
                                        let wait_sems = [img_avail_sem];
                                        let wait_stages =
                                            [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
                                        let sig_sems = [render_done_sem];
                                        let submit_res = if let Some(pre_cmd) = pre_rp_cmd
                                            && sc.extent == recorded_extent
                                        {
                                            // Submit private offscreen `pre_rp_cmd` (`world_aa` /
                                            // shaderpack / staging copies) WITHOUT waiting on
                                            // `img_avail_sem` so the GPU overlaps 3D world rendering
                                            // with DWM swapchain flip! Only `p_cmd` (swapchain
                                            // resolve + HUD) waits on `img_avail_sem`.
                                            let pre_bufs = [pre_cmd];
                                            let main_bufs = [p_cmd];
                                            let submits = [
                                                vk::SubmitInfo::default().command_buffers(&pre_bufs),
                                                vk::SubmitInfo::default()
                                                    .wait_semaphores(&wait_sems)
                                                    .wait_dst_stage_mask(&wait_stages)
                                                    .command_buffers(&main_bufs)
                                                    .signal_semaphores(&sig_sems),
                                            ];
                                            device.queue_submit(queue, &submits, fence)
                                        } else {
                                            let main_bufs = [p_cmd];
                                            let submit = vk::SubmitInfo::default()
                                                .wait_semaphores(&wait_sems)
                                                .wait_dst_stage_mask(&wait_stages)
                                                .command_buffers(&main_bufs)
                                                .signal_semaphores(&sig_sems);
                                            device.queue_submit(queue, &[submit], fence)
                                        };
                                        match submit_res {
                                            Ok(()) => true,
                                            Err(e) => {
                                                log::error!(
                                                    "valkyria-vk-present queue_submit failed: {e:?}"
                                                );
                                                if e == vk::Result::ERROR_DEVICE_LOST {
                                                    device_lost.store(true, Ordering::Release);
                                                }
                                                false
                                            }
                                        }
                                    } else {
                                        false
                                    }
                                }
                            };
                            // Record whether `fence` was actually armed by `queue_submit` BEFORE
                            // returning `slot_idx` so Thread 2 never waits on an unsignaled fence!
                            slot_fence_pending[slot_idx].store(submit_ok, Ordering::Release);
                            // Publish `submitted_seq` and release `slot_idx` BEFORE `queue_present`
                            // so Thread 2 can overlap Frame N+2 prep + Secondary recording with DWM Present!
                            shared_t.submitted_seq.store(seq, Ordering::Release);
                            let _ = free_tx_t.send(slot_idx);
                            if !submit_ok {
                                continue;
                            }
                            let t_pres = Instant::now();
                            let sig_sems = [render_done_sem];
                            let swapchains = [sc.swapchain];
                            let img_indices = [image_index];
                            let present_info = vk::PresentInfoKHR::default()
                                .wait_semaphores(&sig_sems)
                                .swapchains(&swapchains)
                                .image_indices(&img_indices);
                            let pres = unsafe {
                                sc.swapchain_loader.queue_present(queue, &present_info)
                            };
                            shared_t
                                .last_present_ns
                                .store(t_pres.elapsed().as_nanos() as u64, Ordering::Relaxed);
                            if matches!(
                                pres,
                                Err(vk::Result::ERROR_OUT_OF_DATE_KHR)
                                    | Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)
                                    | Ok(true)
                            ) {
                                if matches!(
                                    pres,
                                    Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)
                                ) {
                                    sc.fse_acquired = false;
                                    sc.fse_desired = false;
                                    sc.fse_retry_on_resize = false;
                                }
                                let vsync = sc.vsync;
                                resize_swapchain_in_place(
                                    &device,
                                    physical_device,
                                    queue,
                                    &mem_props,
                                    render_pass_present,
                                    color_format,
                                    &mut sc,
                                    req_w,
                                    req_h,
                                    vsync,
                                    true,
                                );
                                shared_t
                                    .swapchain_extent_wh
                                    .store(pack_extent_u64(sc.extent), Ordering::Release);
                                shared_t
                                    .exclusive_active
                                    .store(sc.fse_acquired, Ordering::Release);
                            }
                        }
                        PresentMsg::PresentFallback {
                            fallback_image,
                            fallback_ds,
                            fallback_blit_pl,
                            p_fallback_blit,
                            fallback_was_copy_src,
                            width,
                            height,
                            pre_acquired,
                            ack,
                        } => {
                            if dual_queue {
                                unsafe {
                                    let _ = device.queue_wait_idle(pres_q);
                                }
                            }
                            let res = present_fallback_on_swapchain(
                                &device,
                                physical_device,
                                &mem_props,
                                queue,
                                render_pass_present,
                                color_format,
                                &mut sc,
                                primary_pools[0],
                                primary_cmds[0],
                                fences[0],
                                img_avail_sems[0],
                                fallback_image,
                                fallback_ds,
                                fallback_blit_pl,
                                p_fallback_blit,
                                fallback_was_copy_src,
                                width,
                                height,
                                pre_acquired,
                            );
                            if res.is_ok() {
                                unsafe {
                                    let _ = device.wait_for_fences(
                                        &[fences[0]],
                                        true,
                                        2_000_000_000,
                                    );
                                }
                            }
                            slot_fence_pending[0].store(false, Ordering::Release);
                            shared_t
                                .swapchain_extent_wh
                                .store(pack_extent_u64(sc.extent), Ordering::Release);
                            if dual_queue {
                                unsafe {
                                    let _ = device.queue_wait_idle(queue);
                                }
                                sc_gen = sc_gen.wrapping_add(1);
                                need_resize = false;
                                shared_t.need_resize.store(false, Ordering::Release);
                                free_acq_sems.clear();
                                free_acq_sems.extend(0..(MAX_FRAMES_IN_FLIGHT + 1));
                                pre_acquire_one(&mut sc, &mut free_acq_sems, &mut need_resize, sc_gen);
                            }
                            let _ = ack.send((res, sc_gen));
                        }
                        PresentMsg::Resize {
                            width,
                            height,
                            vsync,
                            force,
                            ack,
                        } => {
                            if dual_queue {
                                unsafe {
                                    let _ = device.queue_wait_idle(pres_q);
                                }
                            }
                            let do_force = force || need_resize;
                            resize_swapchain_in_place(
                                &device,
                                physical_device,
                                queue,
                                &mem_props,
                                render_pass_present,
                                color_format,
                                &mut sc,
                                width,
                                height,
                                vsync,
                                do_force,
                            );
                            shared_t
                                .swapchain_extent_wh
                                .store(pack_extent_u64(sc.extent), Ordering::Release);
                            shared_t.vsync_flag.store(sc.vsync, Ordering::Release);
                            shared_t
                                .exclusive_active
                                .store(sc.fse_acquired, Ordering::Release);
                            if dual_queue {
                                sc_gen = sc_gen.wrapping_add(1);
                                need_resize = false;
                                shared_t.need_resize.store(false, Ordering::Release);
                                free_acq_sems.clear();
                                free_acq_sems.extend(0..(MAX_FRAMES_IN_FLIGHT + 1));
                                pre_acquire_one(&mut sc, &mut free_acq_sems, &mut need_resize, sc_gen);
                            }
                            let _ = ack.send(sc_gen);
                        }
                        PresentMsg::SetFullscreenExclusive {
                            enabled,
                            hmonitor,
                            width,
                            height,
                            ack,
                        } => {
                            if dual_queue {
                                unsafe {
                                    let _ = device.queue_wait_idle(pres_q);
                                }
                            }
                            let active = apply_fullscreen_exclusive_in_place(
                                &device,
                                physical_device,
                                queue,
                                &mem_props,
                                render_pass_present,
                                color_format,
                                &mut sc,
                                enabled,
                                hmonitor,
                                width,
                                height,
                            );
                            shared_t
                                .swapchain_extent_wh
                                .store(pack_extent_u64(sc.extent), Ordering::Release);
                            shared_t
                                .exclusive_active
                                .store(sc.fse_acquired, Ordering::Release);
                            if dual_queue {
                                sc_gen = sc_gen.wrapping_add(1);
                                need_resize = false;
                                shared_t.need_resize.store(false, Ordering::Release);
                                free_acq_sems.clear();
                                free_acq_sems.extend(0..(MAX_FRAMES_IN_FLIGHT + 1));
                                pre_acquire_one(&mut sc, &mut free_acq_sems, &mut need_resize, sc_gen);
                            }
                            let _ = ack.send((active, sc_gen));
                        }
                        PresentMsg::Drain(ack) => {
                            unsafe {
                                let _ = device.queue_wait_idle(pres_q);
                                if !dual_queue {
                                    let _ = device.queue_wait_idle(queue);
                                }
                            }
                            let _ = ack.send(());
                        }
                        PresentMsg::Shutdown(ack) => {
                            unsafe {
                                let _ = device.queue_wait_idle(pres_q);
                                let _ = device.queue_wait_idle(queue);
                                release_fse_if_acquired(&mut sc);
                                destroy_swapchain_attachments(&device, &mut sc);
                                sc.swapchain_loader.destroy_swapchain(sc.swapchain, None);
                                sc.surface_loader.destroy_surface(sc.surface, None);
                                for pool in primary_pools {
                                    device.destroy_command_pool(pool, None);
                                }
                                for sem in dual_acq_sems {
                                    if sem != vk::Semaphore::null() {
                                        device.destroy_semaphore(sem, None);
                                    }
                                }
                            }
                            let _ = ack.send(());
                            return;
                        }
                    }
                }
            })
            .map_err(|e| format!("spawn valkyria-vk-present: {e}"))?;

        Ok(Self {
            dual_queue,
            tx: Some(tx),
            free_slot_tx,
            free_slot_rx,
            acquired_rx,
            join: Some(join),
            shared,
        })
    }

    pub(super) fn try_take_acquired(&self, min_gen: u64) -> Option<AcquiredSwapchainImage> {
        let rx = self.acquired_rx.as_ref()?;
        let mut latest = None;
        while let Ok(acq) = rx.try_recv() {
            if acq.sc_gen >= min_gen && acq.image_index != u32::MAX {
                latest = Some(acq);
            }
        }
        latest
    }

    pub(super) fn drain(&self) {
        if let Some(ref tx) = self.tx {
            let (ack_tx, ack_rx) = std::sync::mpsc::channel();
            if tx.send(PresentMsg::Drain(ack_tx)).is_ok() {
                let _ = ack_rx.recv();
            }
        }
    }

    pub(super) fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let (ack_tx, ack_rx) = std::sync::mpsc::channel();
            if tx.send(PresentMsg::Shutdown(ack_tx)).is_ok() {
                let _ = ack_rx.recv();
            }
            drop(tx);
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(target_os = "windows")]
pub(super) fn create_win32_or_platform_surface(
    entry: &ash::Entry,
    instance: &ash::Instance,
    window: &Window,
) -> Result<vk::SurfaceKHR, String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window
        .window_handle()
        .map_err(|e| format!("window_handle: {e:?}"))?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return Err("non-Win32 window handle on Windows".to_string());
    };
    let win32_loader = khr::win32_surface::Instance::new(entry, instance);
    let info = vk::Win32SurfaceCreateInfoKHR::default()
        .hwnd(win32.hwnd.get())
        .hinstance(win32.hinstance.map(|h| h.get()).unwrap_or(0));
    unsafe {
        win32_loader
            .create_win32_surface(&info, None)
            .map_err(|e| format!("create_win32_surface: {e:?}"))
    }
}

#[cfg(target_os = "linux")]
pub(super) fn create_win32_or_platform_surface(
    entry: &ash::Entry,
    instance: &ash::Instance,
    window: &Window,
) -> Result<vk::SurfaceKHR, String> {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    let disp = window
        .display_handle()
        .map_err(|e| format!("display_handle: {e:?}"))?;
    let win = window
        .window_handle()
        .map_err(|e| format!("window_handle: {e:?}"))?;
    match (disp.as_raw(), win.as_raw()) {
        (RawDisplayHandle::Wayland(wd), RawWindowHandle::Wayland(ww)) => {
            let loader = khr::wayland_surface::Instance::new(entry, instance);
            let info = vk::WaylandSurfaceCreateInfoKHR::default()
                .display(wd.display.as_ptr())
                .surface(ww.surface.as_ptr());
            unsafe {
                loader
                    .create_wayland_surface(&info, None)
                    .map_err(|e| format!("create_wayland_surface: {e:?}"))
            }
        }
        (RawDisplayHandle::Xlib(xd), RawWindowHandle::Xlib(xw)) => {
            let dpy = xd
                .display
                .ok_or_else(|| "null Xlib display handle".to_string())?;
            let loader = khr::xlib_surface::Instance::new(entry, instance);
            let info = vk::XlibSurfaceCreateInfoKHR::default()
                .dpy(dpy.as_ptr().cast())
                .window(xw.window);
            unsafe {
                loader
                    .create_xlib_surface(&info, None)
                    .map_err(|e| format!("create_xlib_surface: {e:?}"))
            }
        }
        (RawDisplayHandle::Xcb(xd), RawWindowHandle::Xcb(xw)) => {
            let conn = xd
                .connection
                .ok_or_else(|| "null XCB connection handle".to_string())?;
            let loader = khr::xcb_surface::Instance::new(entry, instance);
            let info = vk::XcbSurfaceCreateInfoKHR::default()
                .connection(conn.as_ptr())
                .window(xw.window.get());
            unsafe {
                loader
                    .create_xcb_surface(&info, None)
                    .map_err(|e| format!("create_xcb_surface: {e:?}"))
            }
        }
        (d, w) => Err(format!("unsupported Linux window handle pair: ({d:?}, {w:?})")),
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub(super) fn create_win32_or_platform_surface(
    _entry: &ash::Entry,
    _instance: &ash::Instance,
    _window: &Window,
) -> Result<vk::SurfaceKHR, String> {
    Err("raw Vulkan swapchain fast-path currently enabled on Windows and Linux".to_string())
}

pub(super) fn release_fse_if_acquired(sc: &mut SwapchainState) {
    if sc.fse_acquired {
        if let Some(ref fse) = sc.fse_loader {
            let _ = unsafe { fse.release_full_screen_exclusive_mode(sc.swapchain) };
        }
        sc.fse_acquired = false;
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_fullscreen_exclusive_in_place(
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    queue: vk::Queue,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    render_pass_present: vk::RenderPass,
    color_format: vk::Format,
    sc: &mut SwapchainState,
    enabled: bool,
    hmonitor: isize,
    width: u32,
    height: u32,
) -> bool {
    if sc.fse_loader.is_none() {
        sc.fse_desired = false;
        sc.fse_retry_on_resize = false;
        sc.fse_acquired = false;
        return false;
    }
    if !enabled {
        let was_acquired = sc.fse_acquired;
        sc.fse_desired = false;
        sc.fse_retry_on_resize = false;
        sc.fse_hmonitor = 0;
        if was_acquired {
            let w = width.max(sc.extent.width).max(1);
            let h = height.max(sc.extent.height).max(1);
            let vsync = sc.vsync;
            resize_swapchain_in_place(
                device,
                physical_device,
                queue,
                mem_props,
                render_pass_present,
                color_format,
                sc,
                w,
                h,
                vsync,
                true,
            );
        }
        return false;
    }
    let req_w = width.max(sc.extent.width).max(1);
    let req_h = height.max(sc.extent.height).max(1);
    if sc.fse_acquired
        && sc.fse_hmonitor == hmonitor
        && sc.extent.width == req_w
        && sc.extent.height == req_h
    {
        return true;
    }
    sc.fse_desired = true;
    sc.fse_hmonitor = hmonitor;
    sc.fse_retry_on_resize = true;
    let vsync = sc.vsync;
    resize_swapchain_in_place(
        device,
        physical_device,
        queue,
        mem_props,
        render_pass_present,
        color_format,
        sc,
        req_w,
        req_h,
        vsync,
        true,
    );
    sc.fse_acquired
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resize_swapchain_in_place(
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    queue: vk::Queue,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    render_pass_present: vk::RenderPass,
    color_format: vk::Format,
    sc: &mut SwapchainState,
    width: u32,
    height: u32,
    vsync: bool,
    force: bool,
) {
    if width == 0 || height == 0 {
        return;
    }
    let want_fse_retry = sc.fse_desired && !sc.fse_acquired && sc.fse_retry_on_resize;
    if !force
        && !want_fse_retry
        && !sc.framebuffers.is_empty()
        && sc.extent.width == width
        && sc.extent.height == height
        && sc.vsync == vsync
    {
        return;
    }
    // Check surface capabilities BEFORE destroying existing swapchain attachments so a
    // transient 0x0 minimized extent never leaves `sc.framebuffers` empty!
    let caps_ok = unsafe {
        sc.surface_loader
            .get_physical_device_surface_capabilities(physical_device, sc.surface)
            .ok()
            .is_some_and(|c| {
                (c.current_extent.width == u32::MAX
                    || (c.current_extent.width > 0 && c.current_extent.height > 0))
                    && c.max_image_extent.width > 0
                    && c.max_image_extent.height > 0
            })
    };
    if !caps_ok {
        return;
    }
    unsafe {
        let _ = device.queue_wait_idle(queue);
    }
    let surface_loader = sc.surface_loader.clone();
    let swapchain_loader = sc.swapchain_loader.clone();
    let fse_loader = sc.fse_loader.clone();
    let surface = sc.surface;
    let fse_desired = sc.fse_desired;
    let fse_hmonitor = sc.fse_hmonitor;
    // Consume the one-shot post-resize retry if this resize came from an actual window size change
    // (or non-forced resize), while keeping retry armed if this was the initial F11 toggle before
    // Windows finished resizing the HWND to full monitor dimensions!
    let retry_next = if want_fse_retry && !force {
        false
    } else {
        sc.fse_retry_on_resize
    };
    let transitioning_fse = sc.fse_acquired || fse_desired;
    release_fse_if_acquired(sc);
    let old_swapchain = if transitioning_fse {
        // Windows WDDM requires tearing down the previous swapchain cleanly before transitioning
        // between DEFAULT and APPLICATION_CONTROLLED exclusive fullscreen swapchains.
        destroy_swapchain_attachments(device, sc);
        if sc.swapchain != vk::SwapchainKHR::null() {
            unsafe {
                sc.swapchain_loader.destroy_swapchain(sc.swapchain, None);
            }
            sc.swapchain = vk::SwapchainKHR::null();
        }
        vk::SwapchainKHR::null()
    } else {
        sc.swapchain
    };
    match build_swapchain_state(
        device,
        physical_device,
        mem_props,
        surface_loader,
        swapchain_loader,
        fse_loader,
        surface,
        old_swapchain,
        render_pass_present,
        width,
        height,
        color_format,
        sc.depth_format,
        sc.depth_sampled,
        vsync,
        fse_desired,
        retry_next,
        fse_hmonitor,
    ) {
        Ok(new_sc) => {
            if !transitioning_fse {
                destroy_swapchain_attachments(device, sc);
                if old_swapchain != vk::SwapchainKHR::null() {
                    unsafe {
                        new_sc.swapchain_loader.destroy_swapchain(old_swapchain, None);
                    }
                }
            }
            *sc = new_sc;
        }
        Err(e) => {
            log::warn!("VkFastRenderer swapchain resize failed: {e}");
        }
    }
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn present_fallback_on_swapchain(
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    queue: vk::Queue,
    render_pass_present: vk::RenderPass,
    color_format: vk::Format,
    sc: &mut SwapchainState,
    cmd_pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    img_avail_sem: vk::Semaphore,
    fallback_image: vk::Image,
    fallback_ds: vk::DescriptorSet,
    fallback_blit_pl: vk::PipelineLayout,
    p_fallback_blit: vk::Pipeline,
    fallback_was_copy_src: bool,
    width: u32,
    height: u32,
    pre_acquired: Option<(u32, vk::Semaphore)>,
) -> Result<(), String> {
    unsafe {
        let _ = device.wait_for_fences(&[fence], true, 2_000_000_000);
    }
    let (image_index, img_avail_sem) = if let Some((idx, sem)) = pre_acquired {
        (idx, sem)
    } else {
        let acq = unsafe {
            sc.swapchain_loader
                .acquire_next_image(sc.swapchain, u64::MAX, img_avail_sem, vk::Fence::null())
        };
        let idx = match acq {
            Ok((idx, _suboptimal)) => idx,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR)
            | Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT) => {
                if matches!(acq, Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)) {
                    sc.fse_acquired = false;
                    sc.fse_desired = false;
                    sc.fse_retry_on_resize = false;
                }
                let vsync = sc.vsync;
                resize_swapchain_in_place(
                    device,
                    physical_device,
                    queue,
                    mem_props,
                    render_pass_present,
                    color_format,
                    sc,
                    width,
                    height,
                    vsync,
                    true,
                );
                return Ok(());
            }
            Err(e) => return Err(format!("acquire_next_image: {e:?}")),
        };
        (idx, img_avail_sem)
    };
    if (image_index as usize) >= sc.images.len()
        || (image_index as usize) >= sc.render_finished_sems.len()
    {
        let vsync = sc.vsync;
        resize_swapchain_in_place(
            device,
            physical_device,
            queue,
            mem_props,
            render_pass_present,
            color_format,
            sc,
            width,
            height,
            vsync,
            true,
        );
        return Ok(());
    }
    let swapchain_raw = sc.swapchain;
    let swapchain_loader = sc.swapchain_loader.clone();
    let fb = sc.framebuffers[image_index as usize];
    let render_done_sem = sc.render_finished_sems[image_index as usize];
    let extent = sc.extent;
    let src_orig_layout = if fallback_was_copy_src {
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL
    } else {
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
    };
    let subres = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    };

    unsafe {
        device
            .reset_command_pool(cmd_pool, vk::CommandPoolResetFlags::empty())
            .map_err(|e| format!("reset cmd pool: {e:?}"))?;
        device
            .begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .map_err(|e| format!("begin cmd: {e:?}"))?;

        let pre_barriers = [vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::TRANSFER_READ)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .old_layout(src_orig_layout)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image(fallback_image)
            .subresource_range(subres)];
        device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &pre_barriers,
        );

        let clear_values = [
            vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [0.0, 0.0, 0.0, 1.0],
                },
            },
            vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue {
                    depth: 1.0,
                    stencil: 0,
                },
            },
        ];
        let scissor = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent,
        };
        let w_f = extent.width.max(1) as f32;
        let h_f = extent.height.max(1) as f32;
        let vp = vk::Viewport {
            x: 0.0,
            y: h_f,
            width: w_f,
            height: -h_f,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let rp_begin = vk::RenderPassBeginInfo::default()
            .render_pass(render_pass_present)
            .framebuffer(fb)
            .render_area(scissor)
            .clear_values(&clear_values);
        device.cmd_begin_render_pass(cmd, &rp_begin, vk::SubpassContents::INLINE);
        device.cmd_set_viewport(cmd, 0, &[vp]);
        device.cmd_set_scissor(cmd, 0, &[scissor]);
        device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, p_fallback_blit);
        device.cmd_bind_descriptor_sets(
            cmd,
            vk::PipelineBindPoint::GRAPHICS,
            fallback_blit_pl,
            0,
            &[fallback_ds],
            &[],
        );
        device.cmd_draw(cmd, 3, 1, 0, 0);
        device.cmd_end_render_pass(cmd);

        let post_barriers = [vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::SHADER_READ)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::TRANSFER_READ)
            .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .new_layout(src_orig_layout)
            .image(fallback_image)
            .subresource_range(subres)];
        device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &post_barriers,
        );

        device
            .end_command_buffer(cmd)
            .map_err(|e| format!("end cmd: {e:?}"))?;

        device
            .reset_fences(&[fence])
            .map_err(|e| format!("reset fence: {e:?}"))?;
        let wait_sems = [img_avail_sem];
        let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let cmd_bufs = [cmd];
        let sig_sems = [render_done_sem];
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&wait_sems)
            .wait_dst_stage_mask(&wait_stages)
            .command_buffers(&cmd_bufs)
            .signal_semaphores(&sig_sems);
        device
            .queue_submit(queue, &[submit], fence)
            .map_err(|e| format!("queue_submit fallback: {e:?}"))?;

        let swapchains = [swapchain_raw];
        let img_indices = [image_index];
        let present_info = vk::PresentInfoKHR::default()
            .wait_semaphores(&sig_sems)
            .swapchains(&swapchains)
            .image_indices(&img_indices);
        let pres = swapchain_loader.queue_present(queue, &present_info);
        if matches!(
            pres,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR)
                | Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)
                | Ok(true)
        ) {
            if matches!(pres, Err(vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT)) {
                sc.fse_acquired = false;
                sc.fse_desired = false;
                sc.fse_retry_on_resize = false;
            }
            let vsync = sc.vsync;
            resize_swapchain_in_place(
                device,
                physical_device,
                queue,
                mem_props,
                render_pass_present,
                color_format,
                sc,
                width,
                height,
                vsync,
                true,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_swapchain_state(
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    surface_loader: khr::surface::Instance,
    swapchain_loader: khr::swapchain::Device,
    fse_loader: Option<ext::full_screen_exclusive::Device>,
    surface: vk::SurfaceKHR,
    old_swapchain: vk::SwapchainKHR,
    render_pass: vk::RenderPass,
    req_w: u32,
    req_h: u32,
    preferred_format: vk::Format,
    depth_format: vk::Format,
    depth_sampled: bool,
    vsync: bool,
    fse_desired: bool,
    fse_retry_on_resize: bool,
    fse_hmonitor: isize,
) -> Result<SwapchainState, String> {
    let caps = unsafe {
        surface_loader
            .get_physical_device_surface_capabilities(physical_device, surface)
            .map_err(|e| format!("surface caps: {e:?}"))?
    };
    let formats = unsafe {
        surface_loader
            .get_physical_device_surface_formats(physical_device, surface)
            .map_err(|e| format!("surface formats: {e:?}"))?
    };
    if formats.is_empty() {
        return Err("no supported Vulkan swapchain surface formats".to_string());
    }
    let present_modes = unsafe {
        surface_loader
            .get_physical_device_surface_present_modes(physical_device, surface)
            .map_err(|e| format!("present modes: {e:?}"))?
    };

    let sf = formats
        .iter()
        .copied()
        .find(|f| f.format == preferred_format)
        .unwrap_or(formats[0]);
    let present_mode = if vsync {
        vk::PresentModeKHR::FIFO
    } else if present_modes.contains(&vk::PresentModeKHR::IMMEDIATE) {
        vk::PresentModeKHR::IMMEDIATE
    } else if present_modes.contains(&vk::PresentModeKHR::MAILBOX) {
        vk::PresentModeKHR::MAILBOX
    } else {
        vk::PresentModeKHR::FIFO
    };
    let extent = if caps.current_extent.width != u32::MAX && caps.current_extent.width > 0 {
        caps.current_extent
    } else {
        vk::Extent2D {
            width: req_w.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
            height: req_h.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
        }
    };
    // Pure `COLOR_ATTACHMENT`-only swapchain (no `TRANSFER_SRC` / `TRANSFER_DST`) unlocks full
    // NVIDIA Delta Color Compression (DCC) and Windows 11 Hardware Independent Flip (`iFlip`).
    // Use 3 swapchain images in single-queue mode (optimal for iFlip), or 4 only in Dual-Queue mode.
    let desired_images = if vsync {
        3
    } else if dual_queue_enabled() {
        caps.min_image_count.saturating_add(2).max(4)
    } else {
        caps.min_image_count.max(3)
    };
    let mut image_count = caps.min_image_count.max(desired_images);
    if caps.max_image_count > 0 {
        image_count = image_count.min(caps.max_image_count);
    }
    let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;

    let composite_alpha = [
        vk::CompositeAlphaFlagsKHR::OPAQUE,
        vk::CompositeAlphaFlagsKHR::INHERIT,
        vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
    ]
    .into_iter()
    .find(|&flag| caps.supported_composite_alpha.contains(flag))
    .unwrap_or(vk::CompositeAlphaFlagsKHR::OPAQUE);

    let base_create_info = vk::SwapchainCreateInfoKHR::default()
        .surface(surface)
        .min_image_count(image_count)
        .image_format(sf.format)
        .image_color_space(sf.color_space)
        .image_extent(extent)
        .image_array_layers(1)
        .image_usage(usage)
        .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
        .pre_transform(caps.current_transform)
        .composite_alpha(composite_alpha)
        .present_mode(present_mode)
        .clipped(true);

    let mut fse_acquired = false;
    let mut next_fse_desired = fse_desired;
    let mut next_fse_retry = fse_retry_on_resize;
    let swapchain = if cfg!(target_os = "windows")
        && fse_desired
        && fse_hmonitor != 0
        && let Some(ref fse) = fse_loader
    {
        let mut fse_info = vk::SurfaceFullScreenExclusiveInfoEXT::default()
            .full_screen_exclusive(vk::FullScreenExclusiveEXT::APPLICATION_CONTROLLED);
        let mut win32_fse_info =
            vk::SurfaceFullScreenExclusiveWin32InfoEXT::default().hmonitor(fse_hmonitor);
        let fse_create_info = base_create_info
            .old_swapchain(old_swapchain)
            .push_next(&mut fse_info)
            .push_next(&mut win32_fse_info);
        match unsafe { swapchain_loader.create_swapchain(&fse_create_info, None) } {
            Ok(sc_fse) => match unsafe { fse.acquire_full_screen_exclusive_mode(sc_fse) } {
                Ok(()) => {
                    fse_acquired = true;
                    next_fse_retry = false;
                    log::info!(
                        "VkFastRenderer: acquired VK_EXT_full_screen_exclusive ({}x{})",
                        extent.width,
                        extent.height
                    );
                    sc_fse
                }
                Err(e) => {
                    log::debug!(
                        "VkFastRenderer: FSE acquire returned {:?} at {}x{}; using borderless flip",
                        e,
                        extent.width,
                        extent.height
                    );
                    unsafe {
                        swapchain_loader.destroy_swapchain(sc_fse, None);
                    }
                    if !next_fse_retry {
                        next_fse_desired = false;
                    }
                    let fallback_info = base_create_info.old_swapchain(vk::SwapchainKHR::null());
                    unsafe {
                        swapchain_loader
                            .create_swapchain(&fallback_info, None)
                            .map_err(|e2| format!("create_swapchain fallback: {e2:?}"))?
                    }
                }
            },
            Err(e) => {
                log::debug!(
                    "VkFastRenderer: FSE swapchain creation returned {:?}; using borderless flip",
                    e
                );
                if !next_fse_retry {
                    next_fse_desired = false;
                }
                let fallback_info = base_create_info.old_swapchain(old_swapchain);
                unsafe {
                    swapchain_loader
                        .create_swapchain(&fallback_info, None)
                        .map_err(|e2| format!("create_swapchain fallback: {e2:?}"))?
                }
            }
        }
    } else {
        let create_info = base_create_info.old_swapchain(old_swapchain);
        unsafe {
            swapchain_loader
                .create_swapchain(&create_info, None)
                .map_err(|e| format!("create_swapchain: {e:?}"))?
        }
    };
    let images = unsafe {
        swapchain_loader
            .get_swapchain_images(swapchain)
            .map_err(|e| format!("get_swapchain_images: {e:?}"))?
    };
    let mut views = Vec::with_capacity(images.len());
    let mut framebuffers = Vec::with_capacity(images.len());
    let mut render_finished_sems = Vec::with_capacity(images.len());
    let mut depth_images = Vec::with_capacity(images.len());
    let mut depth_mems = Vec::with_capacity(images.len());
    let mut depth_views = Vec::with_capacity(images.len());
    for &img in &images {
        let (d_img, d_mem, d_view) = create_depth_attachment(
            device,
            mem_props,
            extent.width,
            extent.height,
            depth_format,
            depth_sampled,
        )?;
        let view = unsafe {
            device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(img)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(sf.format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )
                .map_err(|e| format!("create swapchain view: {e:?}"))?
        };
        let attachments = [view, d_view];
        let fb = unsafe {
            device
                .create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(render_pass)
                        .attachments(&attachments)
                        .width(extent.width)
                        .height(extent.height)
                        .layers(1),
                    None,
                )
                .map_err(|e| format!("create swapchain fb: {e:?}"))?
        };
        let sem = unsafe {
            device
                .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                .map_err(|e| format!("create render_finished sem: {e:?}"))?
        };
        views.push(view);
        framebuffers.push(fb);
        render_finished_sems.push(sem);
        depth_images.push(d_img);
        depth_mems.push(d_mem);
        depth_views.push(d_view);
    }

    Ok(SwapchainState {
        surface_loader,
        swapchain_loader,
        fse_loader,
        surface,
        swapchain,
        images,
        views,
        framebuffers,
        render_finished_sems,
        extent,
        vsync,
        fse_desired: next_fse_desired,
        fse_retry_on_resize: next_fse_retry,
        fse_hmonitor,
        fse_acquired,
        depth_images,
        depth_mems,
        depth_views,
        depth_format,
        depth_sampled,
    })
}

pub(super) fn destroy_swapchain_attachments(device: &ash::Device, sc: &mut SwapchainState) {
    unsafe {
        for fb in sc.framebuffers.drain(..) {
            device.destroy_framebuffer(fb, None);
        }
        for v in sc.views.drain(..) {
            device.destroy_image_view(v, None);
        }
        for s in sc.render_finished_sems.drain(..) {
            device.destroy_semaphore(s, None);
        }
        for dv in sc.depth_views.drain(..) {
            device.destroy_image_view(dv, None);
        }
        for di in sc.depth_images.drain(..) {
            device.destroy_image(di, None);
        }
        for dm in sc.depth_mems.drain(..) {
            device.free_memory(dm, None);
        }
    }
}
