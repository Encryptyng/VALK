//! Select a backend and adapter, negotiate device limits and configure the render target.
//! Surface creation has to precede the final adapter/device choice for windowed output.

use super::*;

pub(super) struct DeviceSetup {
    pub(super) instance: wgpu::Instance,
    pub(super) surface: Option<wgpu::Surface<'static>>,
    pub(super) window: Option<Arc<Window>>,
    pub(super) adapter: wgpu::Adapter,
    pub(super) hardware_profile: hardware::HardwareProfile,
    pub(super) adapter_name: String,
    pub(super) backend_name: String,
    pub(super) supports_mdi: bool,
    pub(super) want_vk_fast: bool,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) vk_dual_present_queue: bool,
    pub(super) config: wgpu::SurfaceConfiguration,
    pub(super) offscreen_color: Option<(wgpu::Texture, wgpu::TextureView, ash::vk::Image, ash::vk::ImageView)>,
    pub(super) uncapped_present_mode: wgpu::PresentMode,
    pub(super) surface_copy_src: bool,
    pub(super) is_christmas_season: bool,
}

impl GpuState {
    pub(crate) fn clamp_limits_to_adapter(mut desired: wgpu::Limits, adapter: &wgpu::Limits) -> wgpu::Limits {
        desired.max_texture_dimension_1d = desired.max_texture_dimension_1d.min(adapter.max_texture_dimension_1d);
        desired.max_texture_dimension_2d = desired.max_texture_dimension_2d.min(adapter.max_texture_dimension_2d);
        desired.max_texture_dimension_3d = desired.max_texture_dimension_3d.min(adapter.max_texture_dimension_3d);
        desired.max_texture_array_layers = desired.max_texture_array_layers.min(adapter.max_texture_array_layers);
        desired.max_bind_groups = desired.max_bind_groups.min(adapter.max_bind_groups);
        desired.max_bindings_per_bind_group = desired
            .max_bindings_per_bind_group
            .min(adapter.max_bindings_per_bind_group);
        desired.max_dynamic_uniform_buffers_per_pipeline_layout = desired
            .max_dynamic_uniform_buffers_per_pipeline_layout
            .min(adapter.max_dynamic_uniform_buffers_per_pipeline_layout);
        desired.max_dynamic_storage_buffers_per_pipeline_layout = desired
            .max_dynamic_storage_buffers_per_pipeline_layout
            .min(adapter.max_dynamic_storage_buffers_per_pipeline_layout);
        desired.max_sampled_textures_per_shader_stage = desired
            .max_sampled_textures_per_shader_stage
            .min(adapter.max_sampled_textures_per_shader_stage);
        desired.max_samplers_per_shader_stage = desired
            .max_samplers_per_shader_stage
            .min(adapter.max_samplers_per_shader_stage);
        desired.max_storage_buffers_per_shader_stage = desired
            .max_storage_buffers_per_shader_stage
            .min(adapter.max_storage_buffers_per_shader_stage);
        desired.max_storage_textures_per_shader_stage = desired
            .max_storage_textures_per_shader_stage
            .min(adapter.max_storage_textures_per_shader_stage);
        desired.max_uniform_buffers_per_shader_stage = desired
            .max_uniform_buffers_per_shader_stage
            .min(adapter.max_uniform_buffers_per_shader_stage);
        desired.max_uniform_buffer_binding_size = desired
            .max_uniform_buffer_binding_size
            .min(adapter.max_uniform_buffer_binding_size);
        desired.max_storage_buffer_binding_size = desired
            .max_storage_buffer_binding_size
            .min(adapter.max_storage_buffer_binding_size);
        desired.max_buffer_size = desired.max_buffer_size.min(adapter.max_buffer_size);
        desired.max_vertex_buffers = desired.max_vertex_buffers.min(adapter.max_vertex_buffers);
        desired.max_vertex_attributes = desired.max_vertex_attributes.min(adapter.max_vertex_attributes);
        desired.max_vertex_buffer_array_stride = desired
            .max_vertex_buffer_array_stride
            .min(adapter.max_vertex_buffer_array_stride);
        desired.max_inter_stage_shader_components = desired
            .max_inter_stage_shader_components
            .min(adapter.max_inter_stage_shader_components);
        desired.max_color_attachments = desired.max_color_attachments.min(adapter.max_color_attachments);
        desired.max_color_attachment_bytes_per_sample = desired
            .max_color_attachment_bytes_per_sample
            .min(adapter.max_color_attachment_bytes_per_sample);
        desired.max_compute_workgroup_storage_size = desired
            .max_compute_workgroup_storage_size
            .min(adapter.max_compute_workgroup_storage_size);
        desired.max_compute_invocations_per_workgroup = desired
            .max_compute_invocations_per_workgroup
            .min(adapter.max_compute_invocations_per_workgroup);
        desired.max_compute_workgroup_size_x = desired
            .max_compute_workgroup_size_x
            .min(adapter.max_compute_workgroup_size_x);
        desired.max_compute_workgroup_size_y = desired
            .max_compute_workgroup_size_y
            .min(adapter.max_compute_workgroup_size_y);
        desired.max_compute_workgroup_size_z = desired
            .max_compute_workgroup_size_z
            .min(adapter.max_compute_workgroup_size_z);
        desired.max_compute_workgroups_per_dimension = desired
            .max_compute_workgroups_per_dimension
            .min(adapter.max_compute_workgroups_per_dimension);
        desired.min_uniform_buffer_offset_alignment = desired
            .min_uniform_buffer_offset_alignment
            .max(adapter.min_uniform_buffer_offset_alignment);
        desired.min_storage_buffer_offset_alignment = desired
            .min_storage_buffer_offset_alignment
            .max(adapter.min_storage_buffer_offset_alignment);
        desired
    }

    pub(crate) fn try_open_instance_and_adapter(
        backends: wgpu::Backends,
        try_vk_fse: bool,
        force_fallback_adapter: bool,
        window: Option<&Arc<Window>>,
        preferred: Option<&str>,
    ) -> Option<(wgpu::Instance, Option<wgpu::Surface<'static>>, wgpu::Adapter)> {
        let instance = if try_vk_fse
            && window.is_some()
            && backends.contains(wgpu::Backends::VULKAN)
            && let Some(fse_inst) = vk_fast::try_create_vulkan_instance_with_fse()
        {
            fse_inst
        } else {
            wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends,
                ..Default::default()
            })
        };
        let surface = match window {
            Some(win) => match instance.create_surface(win.clone()) {
                Ok(s) => Some(s),
                Err(e) => {
                    log::warn!("create_surface failed for {backends:?}: {e}");
                    return None;
                }
            },
            None => None,
        };
        if let Some(id) = preferred {
            let adapter = instance.enumerate_adapters(wgpu::Backends::VULKAN)
                .into_iter()
                .find(|a| hardware::adapter_id(a) == id
                    && surface.as_ref().is_none_or(|s| a.is_surface_supported(s)))?;
            return Some((instance, surface, adapter));
        }
        let mut adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter,
        }));
        if adapter.is_none() && !force_fallback_adapter {
            adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: surface.as_ref(),
                force_fallback_adapter: false,
            }));
        }
        adapter.map(|a| (instance, surface, a))
    }

    pub(super) fn open_device(target: GpuTargetInit) -> DeviceSetup {
        let backend_env = std::env::var("VALKYRIA_BACKEND")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase());
        let (explicit_backends, explicit_software) = match backend_env.as_deref() {
            Some("dx12") | Some("d3d12") => (Some(wgpu::Backends::DX12), false),
            Some("vulkan") | Some("vk") => (Some(wgpu::Backends::VULKAN), false),
            Some("metal") => (Some(wgpu::Backends::METAL), false),
            Some("gl") | Some("opengl") => (Some(wgpu::Backends::GL), false),
            Some("warp") | Some("software") => (
                Some(wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::METAL),
                true,
            ),
            _ => (None, false),
        };
        let want_vk_fast_env = std::env::var("VALKYRIA_VK_FAST")
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);

        let is_christmas_season = matches!(target, GpuTargetInit::Windowed(_)) && is_christmas_season();

        let (window, req_w, req_h) = match target {
            GpuTargetInit::Windowed(win) => {
                let sz = win.inner_size();
                (Some(win), sz.width.max(1), sz.height.max(1))
            }
            GpuTargetInit::Offscreen { width, height } => (None, width.max(1), height.max(1)),
        };

        // Ordered compatibility probe chain:
        // 1. Explicit backend (if requested via VALKYRIA_BACKEND)
        // 2. Vulkan (with FSE instance when windowed) -> Vulkan|DX12|Metal (fixes Intel laptops
        //    that have vulkan-1.dll installed without a Vulkan ICD so DX12 still gets picked!)
        // 3. Last-resort legacy hardware OpenGL 4.3+ (`Backends::GL`)
        // 4. Last-resort software adapter (Windows DX12 WARP / Linux llvmpipe)
        let selected = std::env::var(valkyria_core::gpu::DEVICE_ENV).ok()
            .filter(|s| !s.trim().is_empty() && !explicit_software
                && explicit_backends.is_none_or(|b| b.contains(wgpu::Backends::VULKAN)));
        let probe = |backends, fse, software| Self::try_open_instance_and_adapter(
            backends, fse, software, window.as_ref(), selected.as_deref(),
        );
        let opened = if selected.is_some() {
            // Never silently benchmark the default GPU when a particular card was requested.
            probe(wgpu::Backends::VULKAN, want_vk_fast_env, false)
                .or_else(|| probe(wgpu::Backends::VULKAN, false, false))
        } else if let Some(b) = explicit_backends {
            probe(b, want_vk_fast_env && !explicit_software, explicit_software)
            .or_else(|| {
                if !explicit_software {
                    probe(b, false, false)
                } else {
                    None
                }
            })
        } else {
            let primary = wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::METAL;
            probe(primary, want_vk_fast_env, false)
                .or_else(|| {
                    log::warn!("Primary Vulkan FSE instance found no adapter; retrying Vulkan/DX12/Metal");
                    probe(primary, false, false)
                })
                .or_else(|| {
                    log::warn!("No Vulkan/DX12/Metal hardware adapter found; trying DX12/Metal only");
                    probe(wgpu::Backends::DX12 | wgpu::Backends::METAL, false, false)
                })
                .or_else(|| {
                    log::warn!("No Vulkan/DX12/Metal GPU found; trying last-resort OpenGL backend");
                    probe(wgpu::Backends::GL, false, false)
                })
                .or_else(|| {
                    log::warn!("No hardware GPU found; trying software fallback adapter (WARP/llvmpipe)");
                    probe(primary, false, true)
                })
        };

        let (instance, surface, adapter) = match opened {
            Some(pair) => pair,
            None if selected.is_some() => {
                let message = "Selected Vulkan GPU is unavailable or cannot present to this display. Choose Auto or another GPU in VALK Settings > Minecraft.";
                if window.is_some() {
                    hardware::show_startup_error_dialog("GPU unavailable", message);
                }
                panic!("{message}");
            }
            None => {
                hardware::show_startup_error_dialog(
                    "No Compatible Graphics Driver Found",
                    "Valkyria could not initialize Vulkan, DirectX 12, Metal, or OpenGL.\n\n\
                     Please update your GPU driver (Intel / AMD / NVIDIA), or try switching Graphics Backend \
                     to DirectX 12 or Software (WARP) in the Launcher Settings.",
                );
                panic!("no compatible Vulkan/DX12/Metal/OpenGL/WARP GPU adapter found");
            }
        };

        let hardware_profile = hardware::HardwareProfile::detect_for_adapter(&adapter);
        let info = adapter.get_info();
        let adapter_name = info.name.clone();
        let backend_name = format!("{:?}", info.backend);
        log::info!(
            "GPU: {} ({}) | Tier: {} | VRAM: ~{} MiB | RAM: {} MiB | Cores: {}",
            adapter_name,
            backend_name,
            hardware_profile.tier.label(),
            hardware_profile.vram_mib,
            hardware_profile.system_ram_mib,
            hardware_profile.cpu_cores,
        );

        let want_vk_fast = info.backend == wgpu::Backend::Vulkan && want_vk_fast_env;

        // On wgpu 24 / DX12, indirect terrain draws can lose the non-zero
        // instance offsets used to locate chunk data. Use the existing direct
        // indexed path on DX12 so solid, cutout and translucent blocks all draw.
        let supports_mdi = info.backend != wgpu::Backend::Dx12
            && adapter.features().contains(
                wgpu::Features::MULTI_DRAW_INDIRECT | wgpu::Features::INDIRECT_FIRST_INSTANCE,
            );
        let supports_mdi_count =
            supports_mdi && adapter.features().contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT);
        let mut required_features = wgpu::Features::empty();
        if supports_mdi {
            required_features |=
                wgpu::Features::MULTI_DRAW_INDIRECT | wgpu::Features::INDIRECT_FIRST_INSTANCE;
        }
        if supports_mdi_count {
            required_features |= wgpu::Features::MULTI_DRAW_INDIRECT_COUNT;
        }
        let adapter_limits = adapter.limits();
        let mut desired_limits = wgpu::Limits::default();
        desired_limits.max_texture_array_layers = 2048;
        let required_limits = Self::clamp_limits_to_adapter(desired_limits, &adapter_limits);
        let device_desc = wgpu::DeviceDescriptor {
            label: Some("valkyria-device"),
            required_features,
            required_limits,
            memory_hints: hardware_profile.wgpu_memory_hints(),
        };
        let (device, queue, vk_dual_present_queue) = if want_vk_fast
            && window.is_some()
            && let Some(vk_dev) = vk_fast::try_create_vulkan_device(&adapter, &device_desc, vk_fast::fse_env_enabled())
        {
            vk_dev
        } else {
            let (d, q) = match pollster::block_on(adapter.request_device(&device_desc, None)) {
                Ok(pair) => pair,
                Err(e) => {
                    hardware::show_startup_error_dialog(
                        "Failed to Initialize Graphics Device",
                        &format!(
                            "GPU: {} ({:?})\nError: {}\n\n\
                             Try switching Graphics Backend to DirectX 12 or enabling Low-Memory Mode in the Launcher.",
                            adapter_name, info.backend, e
                        ),
                    );
                    panic!("request wgpu device failed: {e}");
                }
            };
            (d, q, false)
        };

        let (config, uncapped_present_mode, surface_copy_src, offscreen_color) = if let Some(ref surf) = surface {
            let caps = surf.get_capabilities(&adapter);
            // Vanilla Minecraft 1.8.9 runs OpenGL 2.1 without GL_FRAMEBUFFER_SRGB:
            // prefer non-sRGB Bgra8Unorm / Rgba8Unorm for exact 1-to-1 colors, UI alpha,
            // tooltips, hover highlight, biome tints, and smooth lighting.
            let format = caps
                .formats
                .iter()
                .copied()
                .find(|f| !f.is_srgb())
                .unwrap_or(caps.formats[0]);

            let uncapped_present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
                wgpu::PresentMode::Immediate
            } else if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
                wgpu::PresentMode::Mailbox
            } else {
                wgpu::PresentMode::Fifo
            };
            let surface_copy_src = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
            let frame_latency = match hardware_profile.tier {
                hardware::HardwareTier::UltraLow | hardware::HardwareTier::Low => 2,
                hardware::HardwareTier::Medium | hardware::HardwareTier::High => 3,
            };
            let cfg = wgpu::SurfaceConfiguration {
                usage: if surface_copy_src {
                    wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
                } else {
                    wgpu::TextureUsages::RENDER_ATTACHMENT
                },
                format,
                width: req_w,
                height: req_h,
                present_mode: uncapped_present_mode,
                alpha_mode: caps.alpha_modes[0],
                view_formats: vec![],
                desired_maximum_frame_latency: frame_latency,
            };
            if !want_vk_fast {
                surf.configure(&device, &cfg);
            }
            (cfg, uncapped_present_mode, surface_copy_src, None)
        } else {
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let off = Self::create_offscreen_color(&device, req_w, req_h, format);
            let cfg = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                format,
                width: req_w,
                height: req_h,
                present_mode: wgpu::PresentMode::Immediate,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                view_formats: vec![],
                desired_maximum_frame_latency: 1,
            };
            (cfg, wgpu::PresentMode::Immediate, true, Some(off))
        };
        DeviceSetup {
            instance,
            surface,
            window,
            adapter,
            hardware_profile,
            adapter_name,
            backend_name,
            supports_mdi,
            want_vk_fast,
            device,
            queue,
            vk_dual_present_queue,
            config,
            offscreen_color,
            uncapped_present_mode,
            surface_copy_src,
            is_christmas_season,
        }
    }
}
