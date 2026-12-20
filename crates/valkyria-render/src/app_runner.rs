//! Windowed event loop, pipelined render thread, vanilla 1.8.9 mouse smoothing, and `run_viewer*` entry points.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, Vec3};
use valkyria_assets::{BlockAtlas, VanillaGuiTextures};
use valkyria_core::ChunkPos;
use valkyria_mesher::BakedBlockCache;
use valkyria_world::ClientWorld;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use crate::camera::Camera;
use crate::chunk_worker::{ChunkMeshWorker, player_chunk_pos};
use crate::glint_and_fb_capture::LightmapParams;
use crate::gpu_buffers::{pace_frame_to_max_fps, should_throttle_static_menu};
use crate::mesher::{
    BiomeColormapBuffers, ChunkMeshData, MesherOptions, TerrainVertex,
    build_crack_overlay_mesh_for_baked, mesh_chunk, mesh_chunk_with_colormaps,
};
use crate::perf_capture::LivePerfCapture;
use crate::shaderpack;
use crate::texture_upload::{
    fallback_gui_textures, fallback_render_resources, reload_resource_snapshot_from_packs,
    resolve_startup_biome_colormaps, sync_font_metrics_from_resources,
};
use crate::types::{
    CHUNK_UPLOAD_BUDGET, FrameExtras, FrameInput, LiveController, LiveKeyBindings,
    MAX_DIRTY_CHUNKS_PER_FRAME, MAX_IN_FLIGHT_MESH_JOBS, RenderResources, STATIC_MENU_THROTTLE_MS,
    keycode_name, mc_yaw_pitch_to_camera,
};
use crate::ui_batcher::{read_clipboard_text, write_clipboard_text};
use crate::{GpuState, vk_fast};

fn window_title(account: Option<&str>) -> String {
    match account.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("VALK Muninn 1.8.9 / {name}"),
        None => "VALK Muninn 1.8.9".to_owned(),
    }
}

#[test]
fn window_title_only_shows_version_and_account() {
    assert_eq!(window_title(Some("Player_01")), "VALK Muninn 1.8.9 / Player_01");
    assert_eq!(window_title(Some("  ")), "VALK Muninn 1.8.9");
    assert_eq!(window_title(None), "VALK Muninn 1.8.9");
}

pub(crate) enum WorldSource {
    Static {
        pending_uploads: Vec<(ChunkPos, ChunkMeshData)>,
    },
    Live {
        world: ClientWorld,
        controller: Box<dyn LiveController>,
        dirty_queue: Vec<ChunkPos>,
        dirty_set: HashSet<ChunkPos>,
        worker: Option<ChunkMeshWorker>,
    },
}

/// Exact vanilla 1.8.9 `net.minecraft.util.MouseFilter` (`MouseFilter.java:3-25`).
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct MouseFilter189 {
    pub(crate) target_val: f32,
    pub(crate) remaining_val: f32,
    pub(crate) last_amount: f32,
}

impl MouseFilter189 {
    pub(crate) fn smooth(&mut self, input: f32, sensitivity: f32) -> f32 {
        self.target_val += input;
        let mut amount = (self.target_val - self.remaining_val) * sensitivity;
        self.last_amount += (amount - self.last_amount) * 0.5;
        if (amount > 0.0 && amount > self.last_amount) || (amount < 0.0 && amount < self.last_amount)
        {
            amount = self.last_amount;
        }
        self.remaining_val += amount;
        amount
    }

    pub(crate) fn reset(&mut self) {
        self.target_val = 0.0;
        self.remaining_val = 0.0;
        self.last_amount = 0.0;
    }
}

pub(crate) enum RenderChunkOp {
    Upload(ChunkPos, ChunkMeshData),
    Remove(ChunkPos),
}

pub(crate) struct RenderFrameJob {
    pub(crate) chunk_ops: Vec<RenderChunkOp>,
    pub(crate) render_cam: Camera,
    pub(crate) frame_extras: FrameExtras,
    pub(crate) atlas: Option<Arc<BlockAtlas>>,
    pub(crate) lightmap_override: Option<LightmapParams>,
    pub(crate) entity_light_uv: [f32; 2],
    pub(crate) crack_bounds: Vec<([f32; 6], u8)>,
    pub(crate) prebuilt_crack_verts: Vec<TerrainVertex>,
    pub(crate) prebuilt_crack_indices: Vec<u32>,
    pub(crate) use_prebuilt_cracks: bool,
    pub(crate) perf_context: Option<String>,
    pub(crate) perf_ctrl_ns: u64,
    pub(crate) perf_chunk_ns: u64,
}

impl RenderFrameJob {
    pub(crate) fn empty() -> Self {
        Self {
            chunk_ops: Vec::new(),
            render_cam: Camera {
                pos: DVec3::ZERO,
                yaw: 0.0,
                pitch: 0.0,
                fov_deg: 70.0,
            },
            frame_extras: FrameExtras::default(),
            atlas: None,
            lightmap_override: None,
            entity_light_uv: [0.5 / 16.0, 15.5 / 16.0],
            crack_bounds: Vec::new(),
            prebuilt_crack_verts: Vec::new(),
            prebuilt_crack_indices: Vec::new(),
            use_prebuilt_cracks: false,
            perf_context: None,
            perf_ctrl_ns: 0,
            perf_chunk_ns: 0,
        }
    }

    pub(crate) fn reset_for_frame(&mut self) {
        self.chunk_ops.clear();
        self.frame_extras.clear_for_reuse();
        self.atlas = None;
        self.lightmap_override = None;
        self.entity_light_uv = [0.5 / 16.0, 15.5 / 16.0];
        self.crack_bounds.clear();
        self.prebuilt_crack_verts.clear();
        self.prebuilt_crack_indices.clear();
        self.use_prebuilt_cracks = false;
        self.perf_context = None;
        self.perf_ctrl_ns = 0;
        self.perf_chunk_ns = 0;
    }
}

pub(crate) enum RenderMsg {
    Frame(Box<RenderFrameJob>),
    Resize(PhysicalSize<u32>),
    SetFullscreenExclusive {
        enabled: bool,
        hmonitor: isize,
        ack: Option<std::sync::mpsc::Sender<bool>>,
    },
    ReloadResources(Box<RenderResources>, std::sync::mpsc::Sender<()>),
    SetShaderPack(
        Option<Box<shaderpack::CompiledShaderPack>>,
        std::sync::mpsc::Sender<Result<(), String>>,
    ),
    Shutdown(std::sync::mpsc::Sender<()>),
}

#[derive(Default)]
pub(crate) struct RenderShared {
    device_lost: std::sync::atomic::AtomicBool,
    pub(crate) loaded_chunk_count: std::sync::atomic::AtomicUsize,
    pub(crate) live_vsync: std::sync::atomic::AtomicBool,
    pub(crate) current_fps_x10: std::sync::atomic::AtomicU32,
    pub(crate) want_perf_context: std::sync::atomic::AtomicBool,
}

pub(crate) struct PipelinedRenderer {
    pub(crate) tx: Option<std::sync::mpsc::SyncSender<RenderMsg>>,
    pub(crate) recycle_rx: std::sync::mpsc::Receiver<Box<RenderFrameJob>>,
    pub(crate) join: Option<std::thread::JoinHandle<()>>,
    pub(crate) shared: Arc<RenderShared>,
}

impl PipelinedRenderer {
    pub(crate) fn spawn(mut gpu: GpuState, mut perf_capture: LivePerfCapture) -> Self {
        // Capacity 0 rendezvous channel: Main thread builds Frame N+1 strictly in parallel with
        // Render thread encoding & presenting Frame N (max(Sim, Render) frame time, 1-frame latency).
        let (tx, rx) = std::sync::mpsc::sync_channel::<RenderMsg>(0);
        // Zero-allocation `RenderFrameJob` + `FrameExtras` recycler: 2 jobs ping-pong forever
        // between Main Thread and Render Thread so steady-state frames do 0 `Vec` malloc/frees!
        let (recycle_tx, recycle_rx) = std::sync::mpsc::sync_channel::<Box<RenderFrameJob>>(2);
        let _ = recycle_tx.try_send(Box::new(RenderFrameJob::empty()));
        let _ = recycle_tx.try_send(Box::new(RenderFrameJob::empty()));
        let shared = Arc::new(RenderShared {
            device_lost: std::sync::atomic::AtomicBool::new(false),
            loaded_chunk_count: std::sync::atomic::AtomicUsize::new(gpu.loaded_chunk_count()),
            live_vsync: std::sync::atomic::AtomicBool::new(gpu.live_vsync.unwrap_or(false)),
            current_fps_x10: std::sync::atomic::AtomicU32::new(0),
            want_perf_context: std::sync::atomic::AtomicBool::new(perf_capture.enabled),
        });
        let shared_thread = Arc::clone(&shared);
        let join = std::thread::Builder::new()
            .name("valkyria-render".to_string())
            .spawn(move || {
                let mut fps_timer = Instant::now();
                let mut fps_frames = 0u32;
                let mut cached_perf_context = String::new();
                while let Ok(msg) = rx.recv() {
                    match msg {
                        RenderMsg::Resize(sz) => {
                            if sz.width > 0 && sz.height > 0 {
                                gpu.resize(sz);
                            }
                        }
                        RenderMsg::SetFullscreenExclusive {
                            enabled,
                            hmonitor,
                            ack,
                        } => {
                            let active = gpu.set_fullscreen_exclusive(enabled, hmonitor);
                            if let Some(ack_tx) = ack {
                                let _ = ack_tx.send(active);
                            }
                        }
                        RenderMsg::ReloadResources(res, ack) => {
                            gpu.reload_all_resources(&res);
                            let _ = ack.send(());
                        }
                        RenderMsg::SetShaderPack(pack, ack) => {
                            let res = gpu.set_shader_pack(pack.map(|b| *b));
                            let _ = ack.send(res);
                        }
                        RenderMsg::Shutdown(ack) => {
                            drop(gpu);
                            let _ = ack.send(());
                            return;
                        }
                        RenderMsg::Frame(mut job) => {
                            let recv_now = Instant::now();
                            let gap_ns = perf_capture
                                .last_render_end
                                .map(|prev| recv_now.saturating_duration_since(prev).as_nanos() as u64)
                                .unwrap_or(0);
                            if job.frame_extras.world_changed { gpu.begin_world(); }
                            for op in job.chunk_ops.drain(..) {
                                match op {
                                    RenderChunkOp::Upload(pos, mesh) => gpu.upload_chunk(pos, &mesh),
                                    RenderChunkOp::Remove(pos) => {
                                        let _ = gpu.remove_chunk(pos);
                                    }
                                }
                            }
                            if let Some(context) = job.perf_context.take() {
                                cached_perf_context = context;
                            }
                            let prebuilt = if job.use_prebuilt_cracks {
                                Some((
                                    job.prebuilt_crack_verts.as_slice(),
                                    job.prebuilt_crack_indices.as_slice(),
                                ))
                            } else {
                                None
                            };
                            let atlas_ref = job.atlas.as_ref().expect("render job atlas");
                            let stats = gpu.render(
                                &job.render_cam,
                                &job.frame_extras,
                                atlas_ref,
                                job.lightmap_override,
                                job.entity_light_uv,
                                &job.crack_bounds,
                                prebuilt,
                            );
                            if gpu.lost_device() {
                                shared_thread.device_lost.store(true, std::sync::atomic::Ordering::Release);
                                return;
                            }
                            shared_thread.loaded_chunk_count.store(
                                gpu.loaded_chunk_count(),
                                std::sync::atomic::Ordering::Relaxed,
                            );
                            shared_thread.live_vsync.store(
                                gpu.live_vsync.unwrap_or(false),
                                std::sync::atomic::Ordering::Relaxed,
                            );
                            perf_capture.record(
                                gap_ns,
                                job.perf_ctrl_ns,
                                job.perf_chunk_ns,
                                job.frame_extras.perf_cpu,
                                gpu.last_perf,
                            );
                            let screen_open_now = job.frame_extras.screen_open;
                            job.atlas = None;
                            // Return the job immediately before logging so Main
                            // Thread can recycle its warm `Vec`s right away with zero allocation!
                            let _ = recycle_tx.try_send(job);
                            fps_frames += 1;
                            let elapsed = fps_timer.elapsed().as_secs_f32();
                            if elapsed >= 0.5 {
                                let fps = fps_frames as f32 / elapsed;
                                shared_thread.current_fps_x10.store(
                                    (fps * 10.0).clamp(0.0, u32::MAX as f32) as u32,
                                    std::sync::atomic::Ordering::Relaxed,
                                );
                                perf_capture.flush_window(
                                    elapsed,
                                    fps,
                                    &gpu,
                                    &stats,
                                    screen_open_now,
                                    &cached_perf_context,
                                );
                                if perf_capture.enabled {
                                    shared_thread.want_perf_context.store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                                fps_frames = 0;
                                fps_timer = Instant::now();
                            }
                            perf_capture.last_render_end = Some(Instant::now());
                        }
                    }
                }
            })
            .expect("spawn valkyria-render thread");
        Self {
            tx: Some(tx),
            recycle_rx,
            join: Some(join),
            shared,
        }
    }

    pub(crate) fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let (ack_tx, ack_rx) = std::sync::mpsc::channel();
            if tx.send(RenderMsg::Shutdown(ack_tx)).is_ok() {
                let _ = ack_rx.recv();
            }
            drop(tx);
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PipelinedRenderer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) enum RenderHost {
    Sync(Box<GpuState>),
    Pipelined(PipelinedRenderer),
}

impl RenderHost {
    fn set_shader_pack(&mut self, pack: Option<shaderpack::CompiledShaderPack>) -> shaderpack::ShaderPackUpdate {
        use shaderpack::ShaderPackUpdate;
        let result = match self {
            Self::Sync(gpu) => gpu.set_shader_pack(pack),
            Self::Pipelined(renderer) => {
                match renderer.request(|ack| RenderMsg::SetShaderPack(pack.map(Box::new), ack)) {
                    Ok(result) => result,
                    Err(error) => return ShaderPackUpdate::Unavailable(error),
                }
            }
        };
        match result {
            Ok(()) => ShaderPackUpdate::Applied,
            Err(error) => ShaderPackUpdate::Rejected(error),
        }
    }

    fn upload_resources(&mut self, resources: RenderResources) -> Result<(), String> {
        match self {
            Self::Sync(gpu) => {
                gpu.reload_all_resources(&resources);
                Ok(())
            }
            Self::Pipelined(renderer) => {
                renderer.request(|ack| RenderMsg::ReloadResources(Box::new(resources), ack))
            }
        }
    }
}

impl PipelinedRenderer {
    // Only the render thread can confirm the GPU resources are ready. A closed
    // channel on either side is a failed update, even after a successful send.
    fn request<T>(&self, message: impl FnOnce(std::sync::mpsc::Sender<T>) -> RenderMsg) -> Result<T, String> {
        let tx = self.tx.as_ref().ok_or("renderer has stopped")?;
        let (ack_tx, ack_rx) = std::sync::mpsc::channel();
        tx.send(message(ack_tx)).map_err(|_| "render worker disconnected")?;
        ack_rx.recv().map_err(|_| "render worker did not confirm the update".to_owned())
    }
}

#[cfg(test)]
mod reload_tests {
    use super::*;
    use std::sync::mpsc;

    fn worker() -> (PipelinedRenderer, mpsc::Receiver<RenderMsg>) {
        let (tx, rx) = mpsc::sync_channel(1);
        let renderer = PipelinedRenderer {
            tx: Some(tx),
            recycle_rx: mpsc::channel().1,
            join: None,
            shared: Arc::default(),
        };
        (renderer, rx)
    }

    #[test]
    fn disconnected_worker_cannot_confirm_a_reload() {
        let (renderer, rx) = worker();
        drop(rx);
        assert!(renderer.request(|ack| RenderMsg::SetShaderPack(None, ack)).is_err());
    }

    #[test]
    fn accepted_command_requires_a_reply() {
        let (renderer, rx) = worker();
        let thread = std::thread::spawn(move || {
            let RenderMsg::SetShaderPack(_, reply) = rx.recv().unwrap() else { panic!() };
            reply.send(Err("compile failed".to_owned())).unwrap();
            drop(rx.recv().unwrap());
        });
        let reply = renderer.request(|ack| RenderMsg::SetShaderPack(None, ack)).unwrap();
        assert_eq!(reply.unwrap_err(), "compile failed");
        assert!(renderer.request(|ack| RenderMsg::SetShaderPack(None, ack)).is_err());
        thread.join().unwrap();
    }

    #[test]
    fn shader_rejection_and_lost_renderer_have_different_outcomes() {
        use shaderpack::ShaderPackUpdate;
        let (renderer, rx) = worker();
        let mut host = RenderHost::Pipelined(renderer);
        let thread = std::thread::spawn(move || {
            let RenderMsg::SetShaderPack(_, reply) = rx.recv().unwrap() else { panic!() };
            reply.send(Err("GPU validation".to_owned())).unwrap();
            let RenderMsg::SetShaderPack(_, reply) = rx.recv().unwrap() else { panic!() };
            reply.send(Ok(())).unwrap();
        });
        assert_eq!(host.set_shader_pack(None), ShaderPackUpdate::Rejected("GPU validation".to_owned()));
        assert_eq!(host.set_shader_pack(None), ShaderPackUpdate::Applied);
        thread.join().unwrap();
        assert!(matches!(host.set_shader_pack(None), ShaderPackUpdate::Unavailable(_)));
    }
}

pub(crate) struct App {
    exclusive_fullscreen: bool,
    pub(crate) init_resources: Option<RenderResources>,
    pub(crate) block_atlas: Option<Arc<BlockAtlas>>,
    pub(crate) baked_models: Option<Arc<BakedBlockCache>>,
    pub(crate) biome_colormaps: Option<Arc<BiomeColormapBuffers>>,
    pub(crate) source: WorldSource,
    /// Declared BEFORE `window` so `RenderHost::Pipelined` always joins and destroys the swapchain
    /// before the Win32 `HWND` owned by `window` is dropped.
    pub(crate) renderer: Option<RenderHost>,
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) display_size: (u32, u32),
    pub(crate) camera: Camera,
    pub(crate) keys: HashSet<KeyCode>,
    pub(crate) mouse_grabbed: bool,
    pub(crate) screen_open: bool,
    pub(crate) mouse_x_px: f32,
    pub(crate) mouse_y_px: f32,
    pub(crate) left_mouse_down: bool,
    pub(crate) right_mouse_down: bool,
    pub(crate) middle_mouse_down: bool,
    pub(crate) pending_left_click: u8,
    pub(crate) pending_right_click: u8,
    pub(crate) pending_left_release: bool,
    pub(crate) pending_right_release: bool,
    pub(crate) pending_middle_release: bool,
    pub(crate) pending_toggle_fly: bool,
    pub(crate) pending_scroll_delta: i32,
    pub(crate) pending_hotbar_key: Option<u8>,
    pub(crate) pending_toggle_inventory: bool,
    pub(crate) pending_open_chat: bool,
    pub(crate) pending_open_command: bool,
    pub(crate) pending_escape: bool,
    pub(crate) pending_enter: bool,
    pub(crate) pending_backspace: bool,
    pub(crate) pending_up: bool,
    pub(crate) pending_down: bool,
    pub(crate) pending_arrow_left: bool,
    pub(crate) pending_arrow_right: bool,
    pub(crate) pending_home: bool,
    pub(crate) pending_end: bool,
    pub(crate) pending_delete: bool,
    pub(crate) pending_last_pressed_key_name: Option<String>,
    pub(crate) pending_cycle_camera: bool,
    pub(crate) pending_drop_item: bool,
    pub(crate) pending_drop_stack: bool,
    pub(crate) pending_f3: bool,
    pub(crate) pending_middle_click: bool,
    pub(crate) pending_tab: bool,
    pub(crate) pending_f1: bool,
    pub(crate) pending_f2: bool,
    pub(crate) pending_f3_b: bool,
    pub(crate) pending_f3_a: bool,
    pub(crate) pending_f3_d: bool,
    pub(crate) pending_f3_h: bool,
    pub(crate) pending_f11: bool,
    pub(crate) pending_copy: bool,
    pub(crate) pending_cut: bool,
    pub(crate) pending_select_all: bool,
    pub(crate) pending_paste_text: Option<String>,
    pub(crate) pending_focus_lost: bool,
    pub(crate) minimized: bool,
    pub(crate) live_keybinds: LiveKeyBindings,
    pub(crate) mouse_sensitivity: f32,
    pub(crate) smooth_camera: bool,
    pub(crate) invert_y_mouse: bool,
    pub(crate) smooth_cam_yaw: f32,
    pub(crate) smooth_cam_pitch: f32,
    pub(crate) smooth_cam_filter_x: f32,
    pub(crate) smooth_cam_filter_y: f32,
    pub(crate) smooth_cam_partial_ticks: f32,
    pub(crate) smooth_cam_tick_accum: f32,
    pub(crate) mouse_filter_x: MouseFilter189,
    pub(crate) mouse_filter_y: MouseFilter189,
    pub(crate) pending_typed_chars: Vec<char>,
    pub(crate) last_frame: Instant,
    pub(crate) fps_timer: Instant,
    pub(crate) fps_frames: u32,
    pub(crate) current_fps: f32,
    pub(crate) perf_capture: LivePerfCapture,
    /// Recycled `RenderFrameJob` (carries warm `FrameExtras` `Vec` capacities across frames).
    pub(crate) recycled_job: Option<Box<RenderFrameJob>>,
    /// Tracks whether an OptiFine/Iris shaderpack is currently active (disables greedy meshing
    /// while shaders are ON so shaderpacks receive full 2D atlas UVs & per-block waving).
    pub(crate) shader_pack_active: bool,
}

pub(crate) fn dispatch_fullscreen_exclusive(
    renderer: &mut Option<RenderHost>,
    window: Option<&Window>,
    enabled: bool,
    wait_ack: bool,
) {
    let hmonitor = if enabled {
        window.map(vk_fast::window_hmonitor).unwrap_or(0)
    } else {
        0
    };
    match renderer {
        Some(RenderHost::Sync(gpu)) => {
            let _ = gpu.set_fullscreen_exclusive(enabled, hmonitor);
        }
        Some(RenderHost::Pipelined(p)) => {
            if let Some(ref tx) = p.tx {
                if wait_ack {
                    let (ack_tx, ack_rx) = std::sync::mpsc::channel();
                    if tx
                        .send(RenderMsg::SetFullscreenExclusive {
                            enabled,
                            hmonitor,
                            ack: Some(ack_tx),
                        })
                        .is_ok()
                    {
                        let _ = ack_rx.recv();
                    }
                } else {
                    let _ = tx.send(RenderMsg::SetFullscreenExclusive {
                        enabled,
                        hmonitor,
                        ack: None,
                    });
                }
            }
        }
        None => {}
    }
}

impl App {
    pub(crate) fn shutdown_renderer(&mut self) {
        if let Some(RenderHost::Pipelined(ref mut p)) = self.renderer {
            p.shutdown();
        }
        self.renderer = None;
    }

    pub(crate) fn set_fullscreen_exclusive(&mut self, enabled: bool, wait_ack: bool) {
        dispatch_fullscreen_exclusive(
            &mut self.renderer,
            self.window.as_deref(),
            enabled,
            wait_ack,
        );
    }

    pub(crate) fn take_frame_input(&mut self) -> FrameInput {
        let (display_width, display_height) = self.display_size;
        let shift_down = self.keys.contains(&KeyCode::ShiftLeft)
            || self.keys.contains(&KeyCode::ShiftRight);
        let ctrl_down = self.keys.contains(&KeyCode::ControlLeft)
            || self.keys.contains(&KeyCode::ControlRight)
            || (cfg!(target_os = "macos")
                && (self.keys.contains(&KeyCode::SuperLeft) || self.keys.contains(&KeyCode::SuperRight)));
        let allow_move = !self.screen_open;
        let cam_right = self.camera.right();
        let cam_up = self.camera.up();
        let (forward, back, left, right, jump, sneak, sprint) =
            self.live_keybinds.poll_movement_keys(&self.keys, allow_move);
        let tab_down = self
            .live_keybinds
            .poll_player_list_key(&self.keys, allow_move);

        let input = FrameInput {
            forward,
            back,
            left,
            right,
            jump,
            sneak,
            sprint,
            left_click_pressed: self.pending_left_click > 0,
            right_click_pressed: self.pending_right_click > 0,
            left_click_count: self.pending_left_click,
            right_click_count: self.pending_right_click,
            left_click_released: self.pending_left_release,
            right_click_released: self.pending_right_release,
            left_mouse_down: self.left_mouse_down,
            right_mouse_down: self.right_mouse_down,
            middle_mouse_down: self.middle_mouse_down,
            middle_click_released: self.pending_middle_release,
            toggle_fly_pressed: self.pending_toggle_fly,
            scroll_delta: self.pending_scroll_delta,
            hotbar_key: self.pending_hotbar_key,
            mouse_grabbed: self.mouse_grabbed,
            yaw_rad: self.camera.yaw,
            pitch_rad: self.camera.pitch,
            mouse_x_px: self.mouse_x_px,
            mouse_y_px: self.mouse_y_px,
            display_width,
            display_height,
            toggle_inventory_pressed: self.pending_toggle_inventory,
            open_chat_pressed: self.pending_open_chat,
            open_command_pressed: self.pending_open_command,
            escape_pressed: self.pending_escape,
            enter_pressed: self.pending_enter,
            backspace_pressed: self.pending_backspace,
            up_pressed: self.pending_up,
            down_pressed: self.pending_down,
            arrow_left_pressed: self.pending_arrow_left,
            arrow_right_pressed: self.pending_arrow_right,
            home_pressed: self.pending_home,
            end_pressed: self.pending_end,
            delete_pressed: self.pending_delete,
            last_pressed_key_name: self.pending_last_pressed_key_name.take(),
            held_key_names: if self.keys.is_empty() {
                Vec::new()
            } else {
                self.keys.iter().copied().map(keycode_name).collect()
            },
            typed_chars: std::mem::take(&mut self.pending_typed_chars),
            shift_down,
            camera_right: cam_right.to_array(),
            camera_up: cam_up.to_array(),
            tab_down,
            cycle_camera_pressed: self.pending_cycle_camera,
            drop_item_pressed: self.pending_drop_item,
            drop_stack_pressed: self.pending_drop_stack,
            f3_pressed: self.pending_f3,
            middle_click_pressed: self.pending_middle_click,
            tab_pressed: self.pending_tab,
            f1_pressed: self.pending_f1,
            f2_pressed: self.pending_f2,
            f3_b_pressed: self.pending_f3_b,
            f3_a_pressed: self.pending_f3_a,
            f3_d_pressed: self.pending_f3_d,
            f3_h_pressed: self.pending_f3_h,
            f11_pressed: self.pending_f11,
            ctrl_down,
            copy_pressed: self.pending_copy,
            cut_pressed: self.pending_cut,
            select_all_pressed: self.pending_select_all,
            paste_text: self.pending_paste_text.take(),
            focus_lost: std::mem::take(&mut self.pending_focus_lost),
        };
        self.pending_left_click = 0;
        self.pending_right_click = 0;
        self.pending_left_release = false;
        self.pending_right_release = false;
        self.pending_middle_release = false;
        self.pending_toggle_fly = false;
        self.pending_scroll_delta = 0;
        self.pending_hotbar_key = None;
        self.pending_toggle_inventory = false;
        self.pending_open_chat = false;
        self.pending_open_command = false;
        self.pending_escape = false;
        self.pending_enter = false;
        self.pending_backspace = false;
        self.pending_up = false;
        self.pending_down = false;
        self.pending_arrow_left = false;
        self.pending_arrow_right = false;
        self.pending_home = false;
        self.pending_end = false;
        self.pending_delete = false;
        self.pending_cycle_camera = false;
        self.pending_drop_item = false;
        self.pending_drop_stack = false;
        self.pending_f3 = false;
        self.pending_middle_click = false;
        self.pending_tab = false;
        self.pending_f1 = false;
        self.pending_f2 = false;
        self.pending_f3_b = false;
        self.pending_f3_a = false;
        self.pending_f3_d = false;
        self.pending_f3_h = false;
        self.pending_f11 = false;
        self.pending_copy = false;
        self.pending_cut = false;
        self.pending_select_all = false;
        input
    }

    pub(crate) fn apply_free_fly(&mut self, delta_secs: f32) {
        let (fwd_down, back_down, left_down, right_down, jump_down, sneak_down, sprint_down) =
            self.live_keybinds.poll_movement_keys(&self.keys, true);
        let speed = if sprint_down { 40.0f64 } else { 14.0f64 };
        let fwd = self.camera.forward();
        let flat_fwd = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or_zero();
        let right = self.camera.right();
        let step = speed * delta_secs as f64;

        if fwd_down {
            self.camera.pos += DVec3::new(flat_fwd.x as f64, 0.0, flat_fwd.z as f64) * step;
        }
        if back_down {
            self.camera.pos -= DVec3::new(flat_fwd.x as f64, 0.0, flat_fwd.z as f64) * step;
        }
        if right_down {
            self.camera.pos += DVec3::new(right.x as f64, right.y as f64, right.z as f64) * step;
        }
        if left_down {
            self.camera.pos -= DVec3::new(right.x as f64, right.y as f64, right.z as f64) * step;
        }
        if jump_down {
            self.camera.pos.y += step;
        }
        if sneak_down {
            self.camera.pos.y -= step;
        }
    }

    pub(crate) fn grab_mouse(&mut self) {
        if let Some(win) = &self.window {
            let _ = win
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| win.set_cursor_grab(CursorGrabMode::Confined));
            win.set_cursor_visible(false);
            self.mouse_grabbed = true;
        }
    }

    pub(crate) fn release_mouse(&mut self) {
        if let Some(win) = &self.window {
            let _ = win.set_cursor_grab(CursorGrabMode::None);
            win.set_cursor_visible(true);
        }
        self.mouse_grabbed = false;
        self.left_mouse_down = false;
        self.right_mouse_down = false;
        self.middle_mouse_down = false;
    }
}

pub(crate) fn keycode_to_hotbar_slot(code: KeyCode) -> Option<u8> {
    match code {
        KeyCode::Digit1 => Some(0),
        KeyCode::Digit2 => Some(1),
        KeyCode::Digit3 => Some(2),
        KeyCode::Digit4 => Some(3),
        KeyCode::Digit5 => Some(4),
        KeyCode::Digit6 => Some(5),
        KeyCode::Digit7 => Some(6),
        KeyCode::Digit8 => Some(7),
        KeyCode::Digit9 => Some(8),
        _ => None,
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_none() {
            let icon = valkyria_assets::valk_icon();
            let icon = winit::window::Icon::from_rgba(icon.rgba, icon.width, icon.height).ok();
            let account = match &self.source {
                WorldSource::Live { controller, .. } => controller.account_name(),
                WorldSource::Static { .. } => None,
            };
            let attrs = Window::default_attributes()
                .with_window_icon(icon)
                .with_title(window_title(account))
                .with_inner_size(PhysicalSize::new(1280, 720));
            let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
            let init_sz = window.inner_size();
            self.display_size = (init_sz.width.max(1), init_sz.height.max(1));
            let resources = self
                .init_resources
                .take()
                .expect("render resources already initialized");
            let mut gpu = GpuState::new(Arc::clone(&window), &resources);
            let backend = crate::hardware::renderer_label(&gpu.backend_name);
            let _ = crate::hardware::WINDOW_GPU.set((gpu.adapter_name.clone(), backend));
            sync_font_metrics_from_resources(&resources);
            let colormaps_arc = resolve_startup_biome_colormaps(&resources).map(Arc::new);
            let atlas_arc = Arc::new(resources.block_atlas);
            let baked_arc = resources.baked_models.map(Arc::new);

            match &mut self.source {
                WorldSource::Static { pending_uploads } => {
                    for (pos, mesh) in pending_uploads.drain(..) {
                        gpu.upload_chunk(pos, &mesh);
                    }
                }
                WorldSource::Live { worker, .. } => {
                    *worker = Some(ChunkMeshWorker::spawn_with_colormaps(
                        atlas_arc.clone(),
                        baked_arc.clone(),
                        MesherOptions {
                            greedy_enabled: !self.shader_pack_active,
                            ..MesherOptions::default()
                        },
                        colormaps_arc.clone(),
                    ));
                }
            }

            let use_pipeline = std::env::var("VALKYRIA_PIPELINE")
                .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
                .unwrap_or(true);
            self.block_atlas = Some(atlas_arc);
            self.baked_models = baked_arc;
            self.biome_colormaps = colormaps_arc;
            self.window = Some(window);
            if use_pipeline {
                let perf = std::mem::replace(&mut self.perf_capture, LivePerfCapture::disabled());
                self.renderer = Some(RenderHost::Pipelined(PipelinedRenderer::spawn(gpu, perf)));
            } else {
                self.renderer = Some(RenderHost::Sync(Box::new(gpu)));
            }
            self.last_frame = Instant::now();
            self.fps_timer = Instant::now();
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if self.mouse_grabbed
            && !self.screen_open
            && let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
        {
            // Exact Minecraft 1.8.9 EntityRenderer.updateCameraAndRender sensitivity formula
            let f = self.mouse_sensitivity.clamp(0.0, 1.0) * 0.6 + 0.2;
            let f1 = f * f * f * 8.0;
            let raw_yaw = (dx as f32) * f1;
            let raw_pitch = (dy as f32) * f1;
            if self.smooth_camera {
                // Exact `EntityRenderer.java:857-864`: accumulate scaled deltas; `RedrawRequested`
                // steps `MouseFilter189` at 20 TPS and applies `filter * delta_partial_ticks` smoothly!
                self.smooth_cam_yaw += raw_yaw;
                self.smooth_cam_pitch += raw_pitch;
            } else {
                self.smooth_cam_yaw = 0.0;
                self.smooth_cam_pitch = 0.0;
                let yaw_rad = (raw_yaw * 0.15).to_radians();
                let pitch_rad = (raw_pitch * 0.15).to_radians();
                self.camera.yaw += yaw_rad;
                let pitch_delta = if self.invert_y_mouse {
                    pitch_rad
                } else {
                    -pitch_rad
                };
                self.camera.pitch = (self.camera.pitch + pitch_delta)
                    .clamp(-std::f32::consts::FRAC_PI_2 + 0.001, std::f32::consts::FRAC_PI_2 - 0.001);
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.shutdown_renderer();
                event_loop.exit();
            }
            WindowEvent::Resized(sz) => {
                self.minimized = sz.width == 0 || sz.height == 0;
                if !self.minimized {
                    self.display_size = (sz.width, sz.height);
                    match &mut self.renderer {
                        Some(RenderHost::Sync(gpu)) => gpu.resize(sz),
                        Some(RenderHost::Pipelined(p)) => {
                            if let Some(ref tx) = p.tx {
                                let _ = tx.send(RenderMsg::Resize(sz));
                            }
                        }
                        None => {}
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.left_mouse_down = false;
                self.right_mouse_down = false;
                self.middle_mouse_down = false;
                self.pending_left_click = 0;
                self.pending_right_click = 0;
                self.pending_middle_click = false;
                self.pending_focus_lost = true;
                self.release_mouse();
                if self.exclusive_fullscreen && self.window.as_ref().is_some_and(|w| w.fullscreen().is_some()) {
                    self.set_fullscreen_exclusive(false, true);
                }
            }
            WindowEvent::Focused(true) => {
                if self.exclusive_fullscreen && self.window.as_ref().is_some_and(|w| w.fullscreen().is_some()) {
                    self.set_fullscreen_exclusive(true, false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_x_px = position.x as f32;
                self.mouse_y_px = position.y as f32;
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => {
                    if self.screen_open {
                        self.pending_left_click = self.pending_left_click.saturating_add(1);
                        self.left_mouse_down = true;
                    } else if !self.mouse_grabbed {
                        self.grab_mouse();
                    } else {
                        self.pending_left_click = self.pending_left_click.saturating_add(1);
                        self.left_mouse_down = true;
                    }
                }
                (MouseButton::Left, ElementState::Released) => {
                    self.left_mouse_down = false;
                    self.pending_left_release = true;
                }
                (MouseButton::Right, ElementState::Pressed) => {
                    if self.screen_open || self.mouse_grabbed {
                        self.pending_right_click = self.pending_right_click.saturating_add(1);
                        self.right_mouse_down = true;
                    }
                }
                (MouseButton::Right, ElementState::Released) => {
                    self.right_mouse_down = false;
                    self.pending_right_release = true;
                }
                (MouseButton::Middle, ElementState::Pressed) => {
                    if self.screen_open || self.mouse_grabbed {
                        self.pending_middle_click = true;
                        self.middle_mouse_down = true;
                    }
                }
                (MouseButton::Middle, ElementState::Released) => {
                    self.middle_mouse_down = false;
                    self.pending_middle_release = true;
                }
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        if y > 0.0 {
                            (y.round() as i32).max(1)
                        } else if y < 0.0 {
                            (y.round() as i32).min(-1)
                        } else {
                            0
                        }
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        if p.y > 0.0 {
                            1
                        } else if p.y < 0.0 {
                            -1
                        } else {
                            0
                        }
                    }
                };
                self.pending_scroll_delta = self.pending_scroll_delta.saturating_add(steps);
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key,
                        state,
                        repeat,
                        text,
                        ..
                    },
                ..
            } => match state {
                ElementState::Pressed => {
                    let ctrl_down = self.keys.contains(&KeyCode::ControlLeft)
                        || self.keys.contains(&KeyCode::ControlRight)
                        || (cfg!(target_os = "macos")
                            && (self.keys.contains(&KeyCode::SuperLeft) || self.keys.contains(&KeyCode::SuperRight)));
                    if let PhysicalKey::Code(code) = physical_key {
                        if !repeat {
                            self.pending_last_pressed_key_name = Some(keycode_name(code));
                        }
                        if code == KeyCode::Escape {
                            if matches!(self.source, WorldSource::Live { .. }) {
                                if !repeat {
                                    self.pending_escape = true;
                                }
                            } else if self.mouse_grabbed {
                                self.release_mouse();
                            } else {
                                self.shutdown_renderer();
                                event_loop.exit();
                            }
                        } else {
                            if !repeat {
                                let f3_down = self.keys.contains(&KeyCode::F3);
                                // Clipboard chords (`Ctrl+C`, `Ctrl+V`, `Ctrl+A`)
                                if ctrl_down && !f3_down {
                                    match code {
                                        KeyCode::KeyC => self.pending_copy = true,
                                        KeyCode::KeyX => self.pending_cut = true,
                                        KeyCode::KeyA => self.pending_select_all = true,
                                        KeyCode::KeyV => {
                                            self.pending_paste_text = read_clipboard_text();
                                        }
                                        _ => {}
                                    }
                                }

                                // Live remappable action keybinds (match vanilla defaults 100% identically)
                                if LiveKeyBindings::matches_keycode(
                                    code,
                                    &self.live_keybinds.inventory,
                                ) {
                                    self.pending_toggle_inventory = true;
                                }
                                if LiveKeyBindings::matches_keycode(code, &self.live_keybinds.chat)
                                {
                                    self.pending_open_chat = true;
                                }
                                if LiveKeyBindings::matches_keycode(
                                    code,
                                    &self.live_keybinds.command,
                                ) {
                                    self.pending_open_command = true;
                                }
                                if !self.screen_open
                                    && LiveKeyBindings::matches_keycode(
                                        code,
                                        &self.live_keybinds.toggle_perspective,
                                    )
                                {
                                    self.pending_cycle_camera = true;
                                }
                                if LiveKeyBindings::matches_keycode(code, &self.live_keybinds.drop)
                                {
                                    if ctrl_down {
                                        self.pending_drop_stack = true;
                                    } else {
                                        self.pending_drop_item = true;
                                    }
                                }

                                match code {
                                    KeyCode::Enter | KeyCode::NumpadEnter => {
                                        self.pending_enter = true;
                                    }
                                    KeyCode::ArrowUp => self.pending_up = true,
                                    KeyCode::ArrowDown => self.pending_down = true,
                                    KeyCode::Home => self.pending_home = true,
                                    KeyCode::End => self.pending_end = true,
                                    KeyCode::KeyF if !self.screen_open => {
                                        self.pending_toggle_fly = true;
                                    }
                                    KeyCode::F1 => {
                                        self.pending_f1 = true;
                                    }
                                    KeyCode::F2 => {
                                        self.pending_f2 = true;
                                    }
                                    KeyCode::F3 => {
                                        self.pending_f3 = true;
                                    }
                                    KeyCode::KeyB if f3_down => {
                                        self.pending_f3_b = true;
                                    }
                                    KeyCode::KeyA if f3_down => {
                                        self.pending_f3_a = true;
                                    }
                                    KeyCode::KeyD if f3_down => {
                                        self.pending_f3_d = true;
                                    }
                                    KeyCode::KeyH if f3_down => {
                                        self.pending_f3_h = true;
                                    }
                                    KeyCode::F11 => {
                                        self.pending_f11 = true;
                                    }
                                    KeyCode::Tab => {
                                        self.pending_tab = true;
                                    }
                                    other => {
                                        if let Some(slot) = keycode_to_hotbar_slot(other) {
                                            self.pending_hotbar_key = Some(slot);
                                        }
                                    }
                                }
                            }
                            match code {
                                KeyCode::Backspace => self.pending_backspace = true,
                                KeyCode::ArrowLeft => self.pending_arrow_left = true,
                                KeyCode::ArrowRight => self.pending_arrow_right = true,
                                KeyCode::Delete => self.pending_delete = true,
                                _ => {}
                            }
                            self.keys.insert(code);
                        }
                    }
                    if self.screen_open
                        && !ctrl_down
                        && let Some(text) = text
                    {
                        for ch in text.chars() {
                            if !ch.is_control() {
                                self.pending_typed_chars.push(ch);
                            }
                        }
                    }
                }
                ElementState::Released => {
                    if let PhysicalKey::Code(code) = physical_key {
                        self.keys.remove(&code);
                    }
                }
            },
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.minimized {
            std::thread::sleep(Duration::from_millis(16));
            return;
        }
        // Render directly inside `ControlFlow::Poll::about_to_wait` right after OS input events
        // drain — avoids posting a synthetic Win32 `RedrawWindow` / `WM_PAINT` / `ValidateRect`
        // kernel message roundtrip every single frame!
        if self.renderer.is_some() {
            self.render_frame(event_loop);
        }
    }
}

impl App {
    pub(crate) fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
                let lost = match &self.renderer {
                    Some(RenderHost::Pipelined(p)) => p.shared.device_lost.load(std::sync::atomic::Ordering::Acquire),
                    Some(RenderHost::Sync(gpu)) => gpu.lost_device(),
                    None => false,
                };
                if lost {
                    log::error!("Graphics device lost, stopping the renderer");
                    self.shutdown_renderer();
                    event_loop.exit();
                    return;
                }
                let now = Instant::now();
                let perf_gap_ns = self
                    .perf_capture
                    .last_render_end
                    .map(|prev| now.saturating_duration_since(prev).as_nanos() as u64)
                    .unwrap_or(0);
                let mut perf_ctrl_ns = 0u64;
                let mut perf_chunk_ns = 0u64;
                let delta_secs = (now - self.last_frame).as_secs_f32().min(0.1);
                self.last_frame = now;

                // Exact vanilla 1.8.9 `EntityRenderer.updateRenderer` (`:263-276`) &
                // `updateCameraAndRender` (`:857-865`) cinematic smooth camera (`MouseFilter`).
                if self.smooth_camera && self.mouse_grabbed && !self.screen_open {
                    let f = self.mouse_sensitivity.clamp(0.0, 1.0) * 0.6 + 0.2;
                    let f1 = f * f * f * 8.0;
                    self.smooth_cam_tick_accum += delta_secs;
                    while self.smooth_cam_tick_accum >= 0.05 {
                        self.smooth_cam_tick_accum -= 0.05;
                        self.smooth_cam_filter_x =
                            self.mouse_filter_x.smooth(self.smooth_cam_yaw, 0.05 * f1);
                        self.smooth_cam_filter_y =
                            self.mouse_filter_y.smooth(self.smooth_cam_pitch, 0.05 * f1);
                        self.smooth_cam_partial_ticks = 0.0;
                        self.smooth_cam_yaw = 0.0;
                        self.smooth_cam_pitch = 0.0;
                    }
                    let pt = (self.smooth_cam_tick_accum / 0.05).clamp(0.0, 1.0);
                    let dpt = pt - self.smooth_cam_partial_ticks;
                    self.smooth_cam_partial_ticks = pt;
                    let yaw_rad = (self.smooth_cam_filter_x * dpt * 0.15).to_radians();
                    let pitch_rad = (self.smooth_cam_filter_y * dpt * 0.15).to_radians();
                    self.camera.yaw += yaw_rad;
                    let pitch_delta = if self.invert_y_mouse {
                        pitch_rad
                    } else {
                        -pitch_rad
                    };
                    self.camera.pitch = (self.camera.pitch + pitch_delta).clamp(
                        -std::f32::consts::FRAC_PI_2 + 0.001,
                        std::f32::consts::FRAC_PI_2 - 0.001,
                    );
                } else {
                    self.smooth_cam_filter_x = 0.0;
                    self.smooth_cam_filter_y = 0.0;
                    self.smooth_cam_yaw = 0.0;
                    self.smooth_cam_pitch = 0.0;
                    self.smooth_cam_partial_ticks = 0.0;
                    self.smooth_cam_tick_accum = 0.0;
                    self.mouse_filter_x.reset();
                    self.mouse_filter_y.reset();
                }

                let fps_for_frame = if self.current_fps > 0.0 {
                    self.current_fps
                } else if delta_secs > 0.0 {
                    1.0 / delta_secs
                } else {
                    0.0
                };

                let input = self.take_frame_input();

                // Drive live controller (or offline free-fly) & incremental per-chunk meshing
                // Reuse a pre-allocated `RenderFrameJob` + `FrameExtras` from the recycler so
                // steady-state frames do zero cross-thread `Vec` malloc/free churn!
                let mut job = match &self.renderer {
                    Some(RenderHost::Pipelined(p)) => p
                        .recycle_rx
                        .try_recv()
                        .ok()
                        .or_else(|| self.recycled_job.take())
                        .unwrap_or_else(|| Box::new(RenderFrameJob::empty())),
                    _ => self
                        .recycled_job
                        .take()
                        .unwrap_or_else(|| Box::new(RenderFrameJob::empty())),
                };
                job.reset_for_frame();
                let mut use_free_fly = true;

                if let Some(RenderHost::Pipelined(ref p)) = self.renderer {
                    let fps10 = p.shared.current_fps_x10.load(std::sync::atomic::Ordering::Relaxed);
                    if fps10 > 0 {
                        self.current_fps = fps10 as f32 * 0.1;
                    }
                }

                if let WorldSource::Live {
                    world,
                    controller,
                    dirty_queue,
                    dirty_set,
                    worker,
                } = &mut self.source
                {
                    let cam_state = self.camera.state();
                    let t_ctrl = Instant::now();
                    controller.update_into(
                        world,
                        &cam_state,
                        &input,
                        delta_secs,
                        fps_for_frame,
                        &mut job.frame_extras,
                    );
                    perf_ctrl_ns = t_ctrl.elapsed().as_nanos() as u64;

                    if job.frame_extras.quit_requested {
                        self.recycled_job = Some(job);
                        self.shutdown_renderer();
                        event_loop.exit();
                        return;
                    }
                    if let Some(sens) = job.frame_extras.mouse_sensitivity {
                        self.mouse_sensitivity = sens.clamp(0.0, 1.0);
                    }
                    if let Some(ref overrides) = job.frame_extras.keybind_overrides {
                        self.live_keybinds = overrides.clone();
                    }
                    if let Some(ref clip_text) = job.frame_extras.set_clipboard {
                        write_clipboard_text(clip_text);
                    }
                    self.smooth_camera = job.frame_extras.smooth_camera;
                    self.invert_y_mouse = job.frame_extras.invert_y_mouse;
                    let mut added_dirty_reload = false;
                    if let Some(pack_req) = job.frame_extras.set_shader_pack.take() {
                        let pack_owned = pack_req.map(|a| (*a).clone());
                        let want_active = pack_owned.is_some();
                        use shaderpack::ShaderPackUpdate;
                        let result = match self.renderer.as_mut() {
                            Some(host) => host.set_shader_pack(pack_owned),
                            None => ShaderPackUpdate::Unavailable("renderer is unavailable".to_owned()),
                        };
                        match &result {
                            ShaderPackUpdate::Applied => self.shader_pack_active = want_active,
                            ShaderPackUpdate::Rejected(error) => log::warn!("Shaderpack rejected: {error}"),
                            ShaderPackUpdate::Unavailable(error) => {
                                self.shader_pack_active = false;
                                log::warn!("Shaderpack update failed: {error}");
                            }
                        }
                        controller.on_shader_pack_result(result);
                    }
                    let req_mesh_opts = MesherOptions {
                        fancy_leaves: job.frame_extras.fancy_leaves.unwrap_or(true),
                        ao_enabled: job.frame_extras.ao_enabled.unwrap_or(true),
                        block_alternatives: job.frame_extras.block_alternatives.unwrap_or(true),
                        greedy_enabled: !self.shader_pack_active,
                    };
                    let mesh_opts_changed = worker
                        .as_ref()
                        .is_some_and(|w| w.set_all_mesh_options(req_mesh_opts));
                    let mut replaced_worker = false;
                    if let Some(ref pack_paths) = job.frame_extras.reload_resource_packs
                        && let Some((snapshot, mut resources, colormaps)) = reload_resource_snapshot_from_packs(
                            pack_paths,
                            job.frame_extras.active_lang.as_deref().unwrap_or("en_US"),
                            job.frame_extras.mipmap_levels.unwrap_or(4),
                        )
                    {
                        let models = resources.baked_models.take();
                        let result = self.renderer.as_mut()
                            .ok_or_else(|| "renderer is unavailable".to_owned())
                            .and_then(|host| host.upload_resources(resources));
                        match result {
                            Err(error) => log::warn!("Resource reload not committed: {error}"),
                            Ok(()) => {
                                // GPU reload has published the shared font metrics. Only now
                                // may the client and the chunk worker adopt the new atlases.
                                controller.on_resources_reloaded(&snapshot);
                                if let Some(models) = models {
                                    self.baked_models = Some(Arc::new(models));
                                }
                                if let Some(colormaps) = colormaps {
                                    self.biome_colormaps = Some(Arc::new(colormaps));
                                }
                                self.block_atlas = Some(Arc::clone(&snapshot.block_atlas));
                                if let Some(old) = worker.as_mut() {
                                    old.cancel_nonblocking();
                                }
                                *worker = Some(ChunkMeshWorker::spawn_with_colormaps(
                                    snapshot.block_atlas,
                                    self.baked_models.clone(),
                                    req_mesh_opts,
                                    self.biome_colormaps.clone(),
                                ));
                                replaced_worker = true;
                            }
                        }
                    }
                    if replaced_worker || job.frame_extras.world_changed || job.frame_extras.reload_all_chunks || mesh_opts_changed {
                        dirty_queue.clear();
                        dirty_set.clear();
                        if !replaced_worker && let Some(w) = worker.as_mut() {
                            w.clear();
                        }
                        for &cp in world.chunks.keys() {
                            if dirty_set.insert(cp) {
                                dirty_queue.push(cp);
                                added_dirty_reload = true;
                            }
                        }
                    }
                    if self.exclusive_fullscreen != job.frame_extras.exclusive_fullscreen {
                        self.exclusive_fullscreen = job.frame_extras.exclusive_fullscreen;
                        if let Some(win) = self.window.as_deref().filter(|w| w.fullscreen().is_some() && w.has_focus()) {
                            dispatch_fullscreen_exclusive(&mut self.renderer, Some(win),
                                self.exclusive_fullscreen, !self.exclusive_fullscreen);
                        }
                    }
                    if job.frame_extras.toggle_fullscreen
                        && let Some(win) = self.window.as_deref()
                    {
                        if win.fullscreen().is_some() {
                            // Release exclusive display ownership cleanly BEFORE exiting fullscreen.
                            if self.exclusive_fullscreen {
                                dispatch_fullscreen_exclusive(&mut self.renderer, Some(win), false, true);
                            }
                            win.set_fullscreen(None);
                        } else {
                            win.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
                            // Acquire `VK_EXT_full_screen_exclusive` (if supported); retries once
                            // on the incoming full-monitor `WindowEvent::Resized` if HWND hasn't
                            // finished snapping yet.
                            if self.exclusive_fullscreen {
                                dispatch_fullscreen_exclusive(&mut self.renderer, Some(win), true, false);
                            }
                        }
                    }

                    if let Some((eye_pos, opt_rot)) = job.frame_extras.camera_override {
                        self.camera.pos = DVec3::new(eye_pos[0], eye_pos[1], eye_pos[2]);
                        if let Some((yaw_deg, pitch_deg)) = opt_rot {
                            let (yaw_rad, pitch_rad) = mc_yaw_pitch_to_camera(yaw_deg, pitch_deg);
                            self.camera.yaw = yaw_rad;
                            self.camera.pitch = pitch_rad;
                        }
                        use_free_fly = false;
                    }

                    // Auto-populate live world lightmap UV for entities & 1st-person hand
                    {
                        let bx = self.camera.pos.x.floor() as i32;
                        let by = (self.camera.pos.y.floor() as i32).clamp(0, 255);
                        let bz = self.camera.pos.z.floor() as i32;
                        let (bl, sl) = world.get_light_from_neighbors(bx, by, bz);
                        job.entity_light_uv = [(bl as f32 + 0.5) / 16.0, (sl as f32 + 0.5) / 16.0];
                    }

                    // Auto-resolve exact baked JSON model quads (or special-block AABB bounds)
                    // for active breaking crack overlays (`BlockRendererDispatcher.renderBlockDamage`).
                    // Skip TESR blocks when Pass 3b `LitEntityBatch::destroy_stage` renders them directly.
                    if !job.frame_extras.block_cracks.is_empty() {
                        let has_tesr_cracks = job
                            .frame_extras
                            .lit_entity_batches
                            .iter()
                            .any(|b| b.destroy_stage.is_some());
                        if let Some(atlas) = self.block_atlas.as_deref() {
                            job.use_prebuilt_cracks = true;
                            for &(pos, stage) in &job.frame_extras.block_cracks {
                                let st = world.get_block(pos.x, pos.y, pos.z);
                                if has_tesr_cracks
                                    && matches!(
                                        valkyria_world::blocks::block_id(st),
                                        54 | 63 | 68 | 119 | 130 | 144 | 146 | 176 | 177
                                    )
                                {
                                    continue;
                                }
                                let (cv, ci) = build_crack_overlay_mesh_for_baked(
                                    world,
                                    pos,
                                    st,
                                    stage,
                                    atlas,
                                    self.baked_models.as_deref(),
                                );
                                let base = job.prebuilt_crack_verts.len() as u32;
                                job.prebuilt_crack_verts.extend_from_slice(&cv);
                                job.prebuilt_crack_indices
                                    .extend(ci.into_iter().map(|i| i + base));
                            }
                        } else {
                            for &(pos, stage) in &job.frame_extras.block_cracks {
                                let st = world.get_block(pos.x, pos.y, pos.z);
                                let bounds =
                                    valkyria_world::block_shapes::selection_bounds_for_block(
                                        world, pos.x, pos.y, pos.z, st,
                                    )
                                    .map(|bb| {
                                        [
                                            bb.min_x as f32,
                                            bb.min_y as f32,
                                            bb.min_z as f32,
                                            bb.max_x as f32,
                                            bb.max_y as f32,
                                            bb.max_z as f32,
                                        ]
                                    })
                                    .unwrap_or([
                                        pos.x as f32,
                                        pos.y as f32,
                                        pos.z as f32,
                                        pos.x as f32 + 1.0,
                                        pos.y as f32 + 1.0,
                                        pos.z as f32 + 1.0,
                                    ]);
                                job.crack_bounds.push((bounds, stage));
                            }
                        }
                    }

                    job.lightmap_override = controller.lightmap_params();

                    if self.renderer.is_some() {
                        let t_chunk_work = Instant::now();
                        for unloaded in world.take_unloaded_chunks() {
                            // The old dimension can unload a coordinate that already has new data.
                            if job.frame_extras.world_changed { continue; }
                            job.chunk_ops.push(RenderChunkOp::Remove(unloaded));
                            dirty_set.remove(&unloaded);
                            if let Some(w) = worker.as_mut() {
                                w.remove_chunk(unloaded);
                            }
                        }

                        // Drain completed background chunk meshes onto GPU within <= 2.5ms budget
                        if let Some(w) = worker.as_mut() {
                            let upload_start = Instant::now();
                            let mut uploaded = 0usize;
                            while let Some(done) = w.try_recv_ready() {
                                if world.chunks.contains_key(&done.pos) {
                                    job.chunk_ops
                                        .push(RenderChunkOp::Upload(done.pos, done.mesh));
                                } else {
                                    job.chunk_ops.push(RenderChunkOp::Remove(done.pos));
                                    w.remove_chunk(done.pos);
                                }
                                uploaded += 1;
                                if uploaded > 0 && upload_start.elapsed() >= CHUNK_UPLOAD_BUDGET {
                                    break;
                                }
                            }
                        }

                        let mut added_dirty = added_dirty_reload;
                        for cp in world.take_dirty_chunks() {
                            if dirty_set.insert(cp) {
                                dirty_queue.push(cp);
                                added_dirty = true;
                            }
                        }

                        // 0-frame latency: immediately sync-mesh the player's own chunk on block edits
                        let immediate_chunk = player_chunk_pos(self.camera.pos);
                        if dirty_set.remove(&immediate_chunk)
                            && let Some(atlas) = self.block_atlas.as_deref()
                        {
                            if let Some(w) = worker.as_mut() {
                                w.mark_superseded(immediate_chunk);
                            }
                            if world.chunks.contains_key(&immediate_chunk) {
                                let chunk_mesh = mesh_chunk_with_colormaps(
                                    world,
                                    immediate_chunk,
                                    atlas,
                                    self.baked_models.as_deref(),
                                    req_mesh_opts,
                                    self.biome_colormaps.as_deref(),
                                );
                                job.chunk_ops
                                    .push(RenderChunkOp::Upload(immediate_chunk, chunk_mesh));
                            } else {
                                job.chunk_ops.push(RenderChunkOp::Remove(immediate_chunk));
                            }
                        }

                        // Prioritize chunks closest to the camera so nearby terrain appears immediately
                        if added_dirty && dirty_queue.len() > 1 {
                            let cam_cx = (self.camera.pos.x / 16.0) as f32;
                            let cam_cz = (self.camera.pos.z / 16.0) as f32;
                            dirty_queue.sort_unstable_by(|a, b| {
                                let da =
                                    (a.x as f32 - cam_cx).powi(2) + (a.z as f32 - cam_cz).powi(2);
                                let db =
                                    (b.x as f32 - cam_cx).powi(2) + (b.z as f32 - cam_cz).powi(2);
                                // Sort descending so `.pop()` yields the nearest chunk first
                                db.total_cmp(&da)
                            });
                        }

                        // Dispatch surrounding dirty chunks to the background worker thread
                        let mut dispatched = 0usize;
                        while dispatched < MAX_DIRTY_CHUNKS_PER_FRAME {
                            if worker
                                .as_ref()
                                .is_some_and(|w| w.queued_job_count() >= MAX_IN_FLIGHT_MESH_JOBS)
                            {
                                break;
                            }
                            let Some(cp) = dirty_queue.pop() else {
                                break;
                            };
                            if !dirty_set.remove(&cp) {
                                continue;
                            }
                            if world.chunks.contains_key(&cp) {
                                if let Some(w) = worker.as_mut() {
                                    if !w.submit(world, cp) {
                                        if dirty_set.insert(cp) {
                                            dirty_queue.push(cp);
                                        }
                                        break;
                                    }
                                } else if let Some(atlas) = self.block_atlas.as_deref() {
                                    let chunk_mesh = mesh_chunk_with_colormaps(
                                        world,
                                        cp,
                                        atlas,
                                        self.baked_models.as_deref(),
                                        req_mesh_opts,
                                        self.biome_colormaps.as_deref(),
                                    );
                                    job.chunk_ops.push(RenderChunkOp::Upload(cp, chunk_mesh));
                                }
                            } else {
                                if let Some(w) = worker.as_mut() {
                                    w.remove_chunk(cp);
                                }
                                job.chunk_ops.push(RenderChunkOp::Remove(cp));
                            }
                            dispatched += 1;
                        }
                        perf_chunk_ns = t_chunk_work.elapsed().as_nanos() as u64;
                    }
                }

                // Sync OS cursor grab/visibility when interactive screens open or close
                if job.frame_extras.screen_open {
                    if !self.screen_open || self.mouse_grabbed {
                        self.release_mouse();
                    }
                    self.screen_open = true;
                } else if self.screen_open {
                    self.screen_open = false;
                    self.grab_mouse();
                }

                if use_free_fly && !self.screen_open {
                    self.apply_free_fly(delta_secs);
                }

                if self.minimized || self.display_size.0 == 0 || self.display_size.1 == 0 {
                    self.recycled_job = Some(job);
                    std::thread::sleep(Duration::from_millis(16));
                    return;
                }

                if let Some(atlas_arc) = self.block_atlas.as_ref().map(Arc::clone) {
                    job.render_cam = if let Some((pos, yaw_deg, pitch_deg)) =
                        job.frame_extras.render_camera_override
                    {
                        let (yaw_rad, pitch_rad) = mc_yaw_pitch_to_camera(yaw_deg, pitch_deg);
                        Camera {
                            pos: DVec3::new(pos[0], pos[1], pos[2]),
                            yaw: yaw_rad,
                            pitch: pitch_rad,
                            fov_deg: self.camera.fov_deg,
                        }
                    } else {
                        Camera {
                            pos: self.camera.pos,
                            yaw: self.camera.yaw,
                            pitch: self.camera.pitch,
                            fov_deg: self.camera.fov_deg,
                        }
                    };
                    let screen_open_now = job.frame_extras.screen_open;
                    let max_fps_cap = job.frame_extras.max_fps;
                    job.perf_ctrl_ns = perf_ctrl_ns;
                    job.perf_chunk_ns = perf_chunk_ns;
                    match &mut self.renderer {
                        Some(RenderHost::Pipelined(p)) => {
                            let requested = &p.shared.want_perf_context;
                            if requested.load(std::sync::atomic::Ordering::Relaxed) {
                                requested.store(false, std::sync::atomic::Ordering::Relaxed);
                                if let WorldSource::Live { controller, .. } = &self.source {
                                    job.perf_context = Some(controller.perf_context());
                                }
                            }
                            job.atlas = Some(atlas_arc);
                            if let Some(ref tx) = p.tx {
                                let _ = tx.send(RenderMsg::Frame(job));
                            } else {
                                self.recycled_job = Some(job);
                            }
                            let loaded_chunks = p
                                .shared
                                .loaded_chunk_count
                                .load(std::sync::atomic::Ordering::Relaxed);
                            let live_vsync =
                                p.shared.live_vsync.load(std::sync::atomic::Ordering::Relaxed);
                            if should_throttle_static_menu(screen_open_now, loaded_chunks) {
                                std::thread::sleep(Duration::from_millis(STATIC_MENU_THROTTLE_MS));
                            } else if let Some(cap) = max_fps_cap {
                                pace_frame_to_max_fps(now, cap, live_vsync);
                            }
                        }
                        Some(RenderHost::Sync(gpu)) => {
                            if job.frame_extras.world_changed { gpu.begin_world(); }
                            for op in job.chunk_ops.drain(..) {
                                match op {
                                    RenderChunkOp::Upload(pos, mesh) => {
                                        gpu.upload_chunk(pos, &mesh)
                                    }
                                    RenderChunkOp::Remove(pos) => {
                                        let _ = gpu.remove_chunk(pos);
                                    }
                                }
                            }
                            let prebuilt_cracks = if job.use_prebuilt_cracks {
                                Some((
                                    job.prebuilt_crack_verts.as_slice(),
                                    job.prebuilt_crack_indices.as_slice(),
                                ))
                            } else {
                                None
                            };
                            let stats = gpu.render(
                                &job.render_cam,
                                &job.frame_extras,
                                &atlas_arc,
                                job.lightmap_override,
                                job.entity_light_uv,
                                &job.crack_bounds,
                                prebuilt_cracks,
                            );
                            self.perf_capture.record(
                                perf_gap_ns,
                                perf_ctrl_ns,
                                perf_chunk_ns,
                                job.frame_extras.perf_cpu,
                                gpu.last_perf,
                            );
                            self.recycled_job = Some(job);
                            self.fps_frames += 1;
                            let elapsed = self.fps_timer.elapsed().as_secs_f32();
                            if elapsed >= 0.5 {
                                let fps = self.fps_frames as f32 / elapsed;
                                self.current_fps = fps;
                                if self.perf_capture.enabled {
                                    let context = match &self.source {
                                        WorldSource::Live { controller, .. } => controller.perf_context(),
                                        WorldSource::Static { .. } => String::new(),
                                    };
                                    self.perf_capture.flush_window(
                                        elapsed, fps, gpu, &stats, screen_open_now, &context,
                                    );
                                }
                                self.fps_frames = 0;
                                self.fps_timer = Instant::now();
                            }
                            if should_throttle_static_menu(
                                screen_open_now,
                                gpu.loaded_chunk_count(),
                            ) {
                                std::thread::sleep(Duration::from_millis(STATIC_MENU_THROTTLE_MS));
                            } else if let Some(cap) = max_fps_cap {
                                pace_frame_to_max_fps(now, cap, gpu.live_vsync.unwrap_or(false));
                            }
                            self.perf_capture.last_render_end = Some(Instant::now());
                        }
                        None => {
                            self.recycled_job = Some(job);
                        }
                    }
                } else {
                    self.recycled_job = Some(job);
                }
    }
}

pub(crate) fn new_app(resources: RenderResources, source: WorldSource) -> App {
    App {
        exclusive_fullscreen: false,
        init_resources: Some(resources),
        block_atlas: None,
        baked_models: None,
        biome_colormaps: None,
        source,
        renderer: None,
        window: None,
        display_size: (1280, 720),
        camera: Camera {
            pos: DVec3::new(0.0, 77.0, 12.0),
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: -0.25,
            fov_deg: 70.0,
        },
        keys: HashSet::new(),
        mouse_grabbed: false,
        screen_open: false,
        mouse_x_px: 0.0,
        mouse_y_px: 0.0,
        left_mouse_down: false,
        right_mouse_down: false,
        middle_mouse_down: false,
        pending_left_click: 0,
        pending_right_click: 0,
        pending_left_release: false,
        pending_right_release: false,
        pending_middle_release: false,
        pending_toggle_fly: false,
        pending_scroll_delta: 0,
        pending_hotbar_key: None,
        pending_toggle_inventory: false,
        pending_open_chat: false,
        pending_open_command: false,
        pending_escape: false,
        pending_enter: false,
        pending_backspace: false,
        pending_up: false,
        pending_down: false,
        pending_arrow_left: false,
        pending_arrow_right: false,
        pending_home: false,
        pending_end: false,
        pending_delete: false,
        pending_last_pressed_key_name: None,
        pending_cycle_camera: false,
        pending_drop_item: false,
        pending_drop_stack: false,
        pending_f3: false,
        pending_middle_click: false,
        pending_tab: false,
        pending_f1: false,
        pending_f2: false,
        pending_f3_b: false,
        pending_f3_a: false,
        pending_f3_d: false,
        pending_f3_h: false,
        pending_f11: false,
        pending_copy: false,
        pending_cut: false,
        pending_select_all: false,
        pending_paste_text: None,
        pending_focus_lost: false,
        minimized: false,
        live_keybinds: LiveKeyBindings::default(),
        mouse_sensitivity: 0.5,
        smooth_camera: false,
        invert_y_mouse: false,
        smooth_cam_yaw: 0.0,
        smooth_cam_pitch: 0.0,
        smooth_cam_filter_x: 0.0,
        smooth_cam_filter_y: 0.0,
        smooth_cam_partial_ticks: 0.0,
        smooth_cam_tick_accum: 0.0,
        mouse_filter_x: MouseFilter189::default(),
        mouse_filter_y: MouseFilter189::default(),
        pending_typed_chars: Vec::new(),
        last_frame: Instant::now(),
        fps_timer: Instant::now(),
        fps_frames: 0,
        current_fps: 0.0,
        perf_capture: LivePerfCapture::new(),
        recycled_job: None,
        shader_pack_active: false,
    }
}

/// Launch the interactive Vulkan/DX12 viewport over a static offline `world` snapshot
/// using real 1.8.9 textures and per-chunk frustum-culled rendering (with 1x1 fallback GUI textures).
pub fn run_viewer(world: &ClientWorld, atlas: BlockAtlas) {
    run_viewer_with_gui(world, atlas, fallback_gui_textures());
}

/// Launch the interactive Vulkan/DX12 viewport over a static offline `world` snapshot
/// with loaded vanilla 1.8.9 GUI/skin textures.
pub fn run_viewer_with_gui(
    world: &ClientWorld,
    atlas: BlockAtlas,
    gui_textures: VanillaGuiTextures,
) {
    let t0 = Instant::now();
    let mut pending_uploads = Vec::with_capacity(world.chunks.len());
    let mut total_verts = 0usize;
    let mut total_indices = 0usize;

    for &cpos in world.chunks.keys() {
        let cm = mesh_chunk(world, cpos, &atlas);
        total_verts += cm.opaque_verts.len() + cm.cutout_verts.len() + cm.trans_verts.len();
        total_indices += cm.opaque_indices.len() + cm.cutout_indices.len() + cm.trans_indices.len();
        if !cm.is_empty() {
            pending_uploads.push((cpos, cm));
        }
    }

    log::info!(
        "Meshed {} chunks -> {} verts, {} tris in {:.2} ms",
        world.chunks.len(),
        total_verts,
        total_indices / 3,
        t0.elapsed().as_secs_f64() * 1000.0
    );

    let event_loop = EventLoop::new().expect("create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);

    let resources = fallback_render_resources(atlas, gui_textures);
    let mut app = new_app(resources, WorldSource::Static { pending_uploads });
    event_loop.run_app(&mut app).expect("run winit event loop");
}

/// Launch the interactive Vulkan/DX12 viewport backed by a live, mutable [`ClientWorld`],
/// full vanilla 1.8.9 [`RenderResources`], and [`LiveController`] for real-time multiplayer gameplay.
pub fn run_viewer_live(
    mut world: ClientWorld,
    resources: RenderResources,
    controller: Box<dyn LiveController>,
) {
    let mut dirty_set: HashSet<ChunkPos> = world.chunks.keys().copied().collect();
    for cp in world.take_dirty_chunks() {
        dirty_set.insert(cp);
    }
    let dirty_queue: Vec<ChunkPos> = dirty_set.iter().copied().collect();

    let event_loop = EventLoop::new().expect("create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = new_app(
        resources,
        WorldSource::Live {
            world,
            controller,
            dirty_queue,
            dirty_set,
            worker: None,
        },
    );
    event_loop.run_app(&mut app).expect("run winit event loop");
}
