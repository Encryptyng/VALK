//! Assemble renderer resources once the device has been negotiated.
//! Keep creation separate from frame uploads and swapchain resize.

use super::device::DeviceSetup;
use super::*;

impl GpuState {
    pub(crate) fn new_with_target(target: GpuTargetInit, resources: &RenderResources) -> Self {
        let DeviceSetup {
            instance,
            mut surface,
            window,
            adapter,
            hardware_profile,
            adapter_name,
            mut backend_name,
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
        } = Self::open_device(target);
        let depth_view = Self::create_depth_view(&device, config.width, config.height);

        // Shared pixel-crisp nearest-neighbor sampler (UI, mobs, particles, items)
        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pixel-nearest-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        // Terrain mipmapped sampler: crisp nearest close-up + smooth linear mip transitions at distance
        let atlas_mipmap_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas-mipmap-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // Hardware-repeating anisotropic trilinear sampler for standalone-layer
        // `Texture2DArray` terrain & `CUTOUT_MIPPED` leaves (`terrain_array.wgsl` snaps close-up
        // magnification to exact texel centers so blocks up close stay 100% crisp pixel-art!).
        let supports_aniso = adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::ANISOTROPIC_FILTERING);
        let atlas_array_mipmap_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas-array-mipmap-aniso-repeat-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: if supports_aniso { crate::hardware::terrain_anisotropy_limit() } else { 1 },
            ..Default::default()
        });
        // Pixel-crisp repeating sampler for scrolling clouds & falling rain streaks
        let nearest_repeat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pixel-nearest-repeat-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        // Bilinear clamped sampler (`linear, clamp`) for 16x16 lightmap & `.png.mcmeta` blur+clamp textures
        let lightmap_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lightmap-linear-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        // Bilinear repeating sampler (`linear, repeat`) for `.png.mcmeta` `blur: true, clamp: false` textures
        let repeat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glint-repeat-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        // Upload 1.8.9 block atlas respecting stitcher-clamped `block_effective_mipmaps` & item atlas
        let effective_block_mipmap_cap = compute_block_mip_count(resources.block_effective_mipmaps);
        let atlas_rgba = RgbaTexture {
            width: resources.block_atlas.width,
            height: resources.block_atlas.height,
            rgba: resources.block_atlas.rgba.clone(),
        };
        let (atlas_texture, atlas_view, atlas_mip_levels) = upload_rgba_texture_with_mipmaps(
            &device,
            &queue,
            &atlas_rgba,
            effective_block_mipmap_cap,
            "mc-189-block-atlas",
        );
        let item_atlas_rgba = RgbaTexture {
            width: resources.item_atlas.width,
            height: resources.item_atlas.height,
            rgba: resources.item_atlas.rgba.clone(),
        };
        let (item_atlas_texture, item_atlas_view) =
            upload_rgba_texture_with_handle(&device, &queue, &item_atlas_rgba, "mc-189-item-atlas");

        // Dynamic 16x16 vanilla 1.8.9 lightmap texture (`EntityRenderer.updateLightmap`)
        let lightmap_cpu = LightmapTexture189::default();
        let lightmap_init_tex = RgbaTexture {
            width: LIGHTMAP_SIZE as u32,
            height: LIGHTMAP_SIZE as u32,
            rgba: lightmap_cpu.as_rgba8().to_vec(),
        };
        let (lightmap_texture, lightmap_view) =
            upload_rgba_texture_with_handle(&device, &queue, &lightmap_init_tex, "mc-189-dynamic-lightmap");
        let fullbright_lm = RgbaTexture {
            width: LIGHTMAP_SIZE as u32,
            height: LIGHTMAP_SIZE as u32,
            rgba: vec![255u8; LIGHTMAP_SIZE * LIGHTMAP_SIZE * 4],
        };
        let fullbright_lightmap_view =
            upload_rgba_texture(&device, &queue, &fullbright_lm, "mc-189-fullbright-lightmap");

        // Upload 1.8.9 GUI sprite sheets, container textures, ASCII font, and 1x1 white solid fallback
        let upload_screen = |tex: &RgbaTexture, label: &str| upload_rgba_texture(&device, &queue, tex, label);
        let widgets_view = upload_screen(&resources.gui_textures.gui_widgets, "mc-189-gui-widgets");
        let icons_view = upload_screen(&resources.gui_textures.gui_icons, "mc-189-gui-icons");
        let font_view = upload_screen(&resources.gui_textures.font_ascii, "mc-189-font-ascii");
        let inventory_view = upload_screen(&resources.screen_textures.inventory, "mc-189-gui-inventory");
        let generic_54_view = upload_screen(&resources.screen_textures.generic_54, "mc-189-gui-generic-54");
        let solid_white = white_1x1();
        let solid_view = upload_rgba_texture(&device, &queue, &solid_white, "ui-solid-white");
        let missing_tex = valkyria_assets::vanilla_missing_texture();
        let missing_view = upload_rgba_texture(&device, &queue, &missing_tex, "mc-189-missing");
        let particles_tex_ref = resources
            .environment_textures
            .as_ref()
            .map(|e| &e.particles)
            .or(resources.particles_texture.as_ref())
            .unwrap_or(&missing_tex);
        let particles_sheet_view = upload_rgba_texture(&device, &queue, particles_tex_ref, "mc-189-particles-sheet");
        let sun_view = upload_rgba_texture(
            &device,
            &queue,
            resources
                .environment_textures
                .as_ref()
                .map(|e| &e.sun)
                .unwrap_or(&missing_tex),
            "mc-189-sun",
        );
        let moon_view = upload_rgba_texture(
            &device,
            &queue,
            resources
                .environment_textures
                .as_ref()
                .map(|e| &e.moon_phases)
                .unwrap_or(&missing_tex),
            "mc-189-moon-phases",
        );
        let clouds_view = upload_rgba_texture(
            &device,
            &queue,
            resources
                .environment_textures
                .as_ref()
                .map(|e| &e.clouds)
                .unwrap_or(&missing_tex),
            "mc-189-clouds",
        );
        let rain_view = upload_rgba_texture(
            &device,
            &queue,
            resources
                .environment_textures
                .as_ref()
                .map(|e| &e.rain)
                .unwrap_or(&missing_tex),
            "mc-189-rain",
        );
        let mut vanilla_archive = try_open_vanilla_archive();
        let fallback_unicode_assets = if resources.unicode_font.is_none() {
            vanilla_archive.as_mut().map(UnicodeFontAssets::load)
        } else {
            None
        };
        let unicode_page_pngs = resources
            .unicode_font
            .as_ref()
            .or(fallback_unicode_assets.as_ref())
            .map(|u| u.unicode_page_pngs.clone())
            .unwrap_or_default();
        let snow_tex = resources
            .environment_textures
            .as_ref()
            .map(|e| e.snow.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/environment/snow.png",
                    64,
                    256,
                    [245, 250, 255, 230],
                )
            });
        let snow_view = upload_rgba_texture(&device, &queue, &snow_tex, "mc-189-snow");
        let end_sky_tex = resources
            .environment_textures
            .as_ref()
            .map(|e| e.end_sky.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/environment/end_sky.png",
                    128,
                    128,
                    [68, 48, 96, 255],
                )
            });
        let end_sky_view = upload_rgba_texture(&device, &queue, &end_sky_tex, "mc-189-end-sky");
        let font_unicode04_tex = resources
            .unicode_font
            .as_ref()
            .or(fallback_unicode_assets.as_ref())
            .map(|u| u.unicode_page_04.clone())
            .unwrap_or_else(|| resolve_unicode_page_04_texture(&mut vanilla_archive));
        let font_unicode04_view = upload_rgba_texture(&device, &queue, &font_unicode04_tex, "mc-189-font-unicode-04");
        let options_bg_view = upload_screen(&resources.screen_textures.options_background, "mc-189-options-bg");
        let title_mc_view = upload_screen(&resources.screen_textures.title_minecraft, "mc-189-title-minecraft");
        let crafting_table_view = upload_screen(&resources.screen_textures.crafting_table, "mc-189-crafting-table");
        let furnace_view = upload_screen(&resources.screen_textures.furnace, "mc-189-furnace");
        let creative_items_view = upload_screen(&resources.screen_textures.creative_items, "mc-189-creative-items");
        let creative_search_view = upload_screen(&resources.screen_textures.creative_search, "mc-189-creative-search");
        let creative_tabs_view = upload_screen(&resources.screen_textures.creative_tabs, "mc-189-creative-tabs");
        let creative_inventory_view = upload_screen(
            &resources.screen_textures.creative_inventory,
            "mc-189-creative-inventory",
        );
        let (block_icon_texture, block_icon_atlas_view) = upload_rgba_texture_with_handle(
            &device,
            &queue,
            resources.block_icon_atlas.as_ref().unwrap_or(&missing_tex),
            "mc-189-block-icon-atlas",
        );
        let anvil_view = upload_screen(&resources.screen_textures.anvil, "mc-189-anvil");
        let enchanting_view = upload_screen(&resources.screen_textures.enchanting_table, "mc-189-enchanting-table");
        let brewing_view = upload_screen(&resources.screen_textures.brewing_stand, "mc-189-brewing-stand");
        let dispenser_view = upload_screen(&resources.screen_textures.dispenser, "mc-189-dispenser");
        let hopper_view = upload_screen(&resources.screen_textures.hopper, "mc-189-hopper");

        // Bind group layouts
        let camera_bgl = pipelines::create_uniform_bgl(&device, "camera-bgl", wgpu::ShaderStages::VERTEX_FRAGMENT);
        let texture_bgl = pipelines::create_tex_sampler_bgl(&device, "texture-bgl", wgpu::TextureViewDimension::D2);

        let ui_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        // Camera uniform & bind group (shared by world 3D passes)
        let init_cam = CameraUniform::new(
            Mat4::IDENTITY.to_cols_array_2d(),
            [0.0; 4],
            [96.0, 192.0, 0.0, 0.0],
            DEFAULT_FOG_COLOR,
        );

        // Each pass needs its own buffer so later writes cannot overwrite earlier camera data.
        let camera_binding = |buffer_name: &str, group_name: &str| {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(buffer_name),
                contents: bytemuck::bytes_of(&init_cam),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(group_name),
                layout: &camera_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, group)
        };
        let (camera_buf, camera_bg) = camera_binding("camera-uniform", "camera-bg");

        // Dedicated view-space camera uniform & bind group for first-person right arm
        let (fp_camera_buf, fp_camera_bg) = camera_binding("fp-camera-uniform", "fp-camera-bg");
        // Clean identity-view camera uniform & bind group for Pass 5b first-person overlays
        // (`ItemRenderer.renderOverlays`: Suffocation, Underwater, Fire — `EntityRenderer.java:664-666`
        // pops `hurtCameraEffect` & `setupViewBobbing` BEFORE rendering overlays).
        let (fp_overlay_cam_buf, fp_overlay_cam_bg) =
            camera_binding("fp-overlay-camera-uniform", "fp-overlay-camera-bg");
        let (cloud_camera_buf, cloud_camera_bg) = camera_binding("cloud-camera-uniform", "cloud-camera-bg");
        let (star_camera_buf, star_camera_bg) = camera_binding("star-camera-uniform", "star-camera-bg");
        // Upload static vanilla 1.8.9 starfield (1,500-iteration JavaRandom(10842) constellation) ONCE.
        let (static_star_vbuf, static_star_ibuf, static_star_index_count) = {
            let sf = valkyria_particles::sky_mesh::Starfield189::new();
            let mut sv: Vec<LineVertex> = Vec::with_capacity(sf.star_count() * 4);
            let mut si: Vec<u32> = Vec::with_capacity(sf.star_count() * 6);
            for star in sf.stars() {
                let base = sv.len() as u32;
                for &corner in &star.corners {
                    sv.push(LineVertex {
                        pos: corner,
                        color: [1.0, 1.0, 1.0, 1.0],
                    });
                }
                si.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            let vbytes: &[u8] = bytemuck::cast_slice(&sv);
            let ibytes: &[u8] = bytemuck::cast_slice(&si);
            let vb = vk_fast::VkSharedBuffer::new(
                &device,
                vbytes.len() as u64,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                "static-starfield-vbuf",
            );
            let ib = vk_fast::VkSharedBuffer::new(
                &device,
                ibytes.len() as u64,
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                "static-starfield-ibuf",
            );
            let _ = vb.write(&queue, 0, vbytes);
            let _ = ib.write(&queue, 0, ibytes);
            (vb, ib, si.len() as u32)
        };

        // Terrain atlas & all 14 vanilla 1.8.9 mob skin bind groups
        let make_texture_bg = |label: &str, view: &wgpu::TextureView| {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&nearest_sampler),
                    },
                ],
            });
            TexBindGroup::new(bg, view, vk_fast::VkSamplerKind::NearestClamp)
        };
        let atlas_bg = TexBindGroup::new(
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("atlas-bg"),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&atlas_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&atlas_mipmap_sampler),
                    },
                ],
            }),
            &atlas_view,
            vk_fast::VkSamplerKind::AtlasMipmap,
        );
        let atlas_mip0_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("mc-189-block-atlas-mip0-view"),
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let atlas_cutout_bg = make_texture_bg("atlas-cutout-bg", &atlas_mip0_view);
        let item_atlas_3d_bg = make_texture_bg("item-atlas-3d-bg", &item_atlas_view);
        let particles_sheet_bg = make_texture_bg("particles-sheet-bg", &particles_sheet_view);
        let explosion_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.explosion.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/entity/explosion.png",
                    128,
                    128,
                    [220, 220, 220, 255],
                )
            });
        let explosion_view = upload_rgba_texture(&device, &queue, &explosion_tex, "mc-189-explosion");
        let explosion_bg = make_texture_bg("explosion-bg", &explosion_view);
        let footprint_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.footprint.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/particle/footprint.png",
                    16,
                    16,
                    [24, 24, 24, 200],
                )
            });
        let footprint_view = upload_rgba_texture(&device, &queue, &footprint_tex, "mc-189-footprint");
        let footprint_bg = make_texture_bg("footprint-bg", &footprint_view);
        let shadow_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.shadow.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/misc/shadow.png",
                    32,
                    32,
                    [0, 0, 0, 180],
                )
            });
        let shadow_mcmeta = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.shadow_mcmeta.clone())
            .unwrap_or_else(|| {
                vanilla_archive
                    .as_mut()
                    .map(|a| load_texture_mcmeta_from_assets(a, "assets/minecraft/textures/misc/shadow.png"))
                    .unwrap_or(TextureMcmeta {
                        blur: false,
                        clamp: true,
                        mipmaps: Vec::new(),
                    })
            });
        let shadow_sampler = select_sampler_for_mcmeta(
            &shadow_mcmeta,
            &nearest_repeat_sampler,
            &nearest_sampler,
            &repeat_sampler,
            &lightmap_sampler,
        );
        let shadow_view = upload_rgba_texture(&device, &queue, &shadow_tex, "mc-189-shadow");
        let shadow_bg = TexBindGroup::new(
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow-bg"),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&shadow_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(shadow_sampler),
                    },
                ],
            }),
            &shadow_view,
            classify_sampler(
                shadow_sampler,
                &nearest_repeat_sampler,
                &lightmap_sampler,
                &repeat_sampler,
                &atlas_mipmap_sampler,
            ),
        );
        let lightmap_bg = TexBindGroup::new(
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("dynamic-lightmap-bg"),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&lightmap_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&lightmap_sampler),
                    },
                ],
            }),
            &lightmap_view,
            vk_fast::VkSamplerKind::LinearClamp,
        );
        let fullbright_lightmap_bg = TexBindGroup::new(
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fullbright-lightmap-bg"),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&fullbright_lightmap_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&lightmap_sampler),
                    },
                ],
            }),
            &fullbright_lightmap_view,
            vk_fast::VkSamplerKind::LinearClamp,
        );
        let sun_bg = make_texture_bg("sun-bg", &sun_view);
        let moon_bg = make_texture_bg("moon-bg", &moon_view);
        let make_nearest_repeat_bg = |label: &str, view: &wgpu::TextureView| {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&nearest_repeat_sampler),
                    },
                ],
            });
            TexBindGroup::new(bg, view, vk_fast::VkSamplerKind::NearestRepeat)
        };
        let clouds_bg = make_nearest_repeat_bg("clouds-bg", &clouds_view);
        let rain_bg = make_nearest_repeat_bg("rain-bg", &rain_view);
        let snow_bg = make_nearest_repeat_bg("snow-bg", &snow_view);
        let end_sky_bg = make_nearest_repeat_bg("end-sky-bg", &end_sky_view);
        let panorama_fallbacks: [([u8; 4], &str); 6] = [
            (
                [122, 168, 232, 255],
                "assets/minecraft/textures/gui/title/background/panorama_0.png",
            ),
            (
                [118, 164, 228, 255],
                "assets/minecraft/textures/gui/title/background/panorama_1.png",
            ),
            (
                [114, 160, 224, 255],
                "assets/minecraft/textures/gui/title/background/panorama_2.png",
            ),
            (
                [110, 156, 220, 255],
                "assets/minecraft/textures/gui/title/background/panorama_3.png",
            ),
            (
                [136, 186, 244, 255],
                "assets/minecraft/textures/gui/title/background/panorama_4.png",
            ),
            (
                [86, 118, 84, 255],
                "assets/minecraft/textures/gui/title/background/panorama_5.png",
            ),
        ];
        let panorama_bgs: [TexBindGroup; 6] = std::array::from_fn(|face_idx| {
            let (fallback_rgba, path) = panorama_fallbacks[face_idx];
            let tex = resources
                .environment_textures
                .as_ref()
                .map(|e| e.panorama[face_idx].clone())
                .unwrap_or_else(|| load_archive_or_fallback(&mut vanilla_archive, path, 256, 256, fallback_rgba));
            let label = format!("mc-189-panorama-{face_idx}");
            let view = upload_rgba_texture(&device, &queue, &tex, &label);
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("panorama-bg-{face_idx}")),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&lightmap_sampler),
                    },
                ],
            });
            TexBindGroup::new(bg, &view, vk_fast::VkSamplerKind::LinearClamp)
        });
        let (pano_verts, pano_indices) = build_main_menu_panorama_mesh();
        let panorama_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("main-menu-panorama-vbuf"),
            contents: bytemuck::cast_slice(&pano_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let panorama_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("main-menu-panorama-ibuf"),
            contents: bytemuck::cast_slice(&pano_indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let panorama_cam_init = CameraUniform::new(
            Mat4::IDENTITY.to_cols_array_2d(),
            [0.0, 0.0, 0.0, 1.0],
            [1000.0, 2000.0, 1.0, 1.0],
            [0.0, 0.0, 0.0, 0.0],
        );
        let panorama_cam_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("main-menu-panorama-cam-uniform"),
            contents: bytemuck::bytes_of(&panorama_cam_init),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let panorama_cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("main-menu-panorama-cam-bg"),
            layout: &camera_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: panorama_cam_buf.as_entire_binding(),
            }],
        });
        let make_panorama_rt = |label: &str| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("{label}-bg")),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&lightmap_sampler),
                    },
                ],
            });
            (view, bg)
        };
        let (panorama_rt_a_view, panorama_rt_a_bg) = make_panorama_rt("main-menu-panorama-rt-a");
        let (panorama_rt_b_view, panorama_rt_b_bg) = make_panorama_rt("main-menu-panorama-rt-b");
        let make_panorama_param_bg = |label: &str, step_x: f32, step_y: f32| {
            let u = CameraUniform::new(
                Mat4::IDENTITY.to_cols_array_2d(),
                [0.0; 4],
                [step_x, step_y, 0.0, 0.0],
                [0.0; 4],
            );
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(&u),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("{label}-bg")),
                layout: &camera_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            });
            (buf, bg)
        };
        let (_panorama_blur_h_buf, panorama_blur_h_bg) =
            make_panorama_param_bg("main-menu-panorama-blur-h", 1.0 / 256.0, 0.0);
        let (_panorama_blur_v_buf, panorama_blur_v_bg) =
            make_panorama_param_bg("main-menu-panorama-blur-v", 0.0, 1.0 / 256.0);
        let (panorama_present_buf, panorama_present_bg) =
            make_panorama_param_bg("main-menu-panorama-present", 120.0 / 256.0, 67.5 / 256.0);
        let make_repeat_bg = |label: &str, view: &wgpu::TextureView| {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&repeat_sampler),
                    },
                ],
            });
            TexBindGroup::new(bg, view, vk_fast::VkSamplerKind::LinearRepeat)
        };
        let forcefield_tex = resources
            .extra_entity_assets
            .as_ref()
            .map(|e| e.special_world.forcefield.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/misc/forcefield.png",
                    128,
                    128,
                    [128, 200, 255, 255],
                )
            });
        let forcefield_view = upload_rgba_texture(&device, &queue, &forcefield_tex, "mc-189-forcefield");
        let forcefield_bg = make_repeat_bg("forcefield-bg", &forcefield_view);
        let underwater_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.underwater.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/misc/underwater.png",
                    256,
                    256,
                    [36, 78, 170, 180],
                )
            });
        let underwater_view = upload_rgba_texture(&device, &queue, &underwater_tex, "mc-189-underwater");
        let underwater_3d_bg = make_repeat_bg("underwater-3d-bg", &underwater_view);

        let glint_fallback;
        let glint_tex = if let Some(extra) = resources.extra_entity_assets.as_ref() {
            &extra.special_world.enchanted_item_glint
        } else {
            glint_fallback = load_archive_or_fallback(
                &mut vanilla_archive,
                ENCHANTED_ITEM_GLINT_TEXTURE_PATH,
                128,
                128,
                [160, 160, 160, 255],
            );
            &glint_fallback
        };
        let glint_mcmeta = resources.glint_mcmeta.clone().unwrap_or_else(|| {
            vanilla_archive
                .as_mut()
                .map(|a| load_texture_mcmeta_from_assets(a, ENCHANTED_ITEM_GLINT_TEXTURE_PATH))
                .unwrap_or(TextureMcmeta {
                    blur: true,
                    clamp: false,
                    mipmaps: Vec::new(),
                })
        });
        let glint_sampler = select_sampler_for_mcmeta(
            &glint_mcmeta,
            &nearest_repeat_sampler,
            &nearest_sampler,
            &repeat_sampler,
            &lightmap_sampler,
        );
        let glint_view = upload_rgba_texture(&device, &queue, glint_tex, "mc-189-glint");
        let glint_vk_sampler = classify_sampler(
            glint_sampler,
            &nearest_repeat_sampler,
            &lightmap_sampler,
            &repeat_sampler,
            &atlas_mipmap_sampler,
        );
        let glint_tex_bg = TexBindGroup::new(
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glint-tex-bg"),
                layout: &texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&glint_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(glint_sampler),
                    },
                ],
            }),
            &glint_view,
            glint_vk_sampler,
        );

        // Dynamic 128×128 FilledMap, 3D SignFont (bound directly to font_view), 64×64 DynamicBanner,
        // and 64×64 CustomPlayerSkin GPU textures for Pass 3 ExtraEntityTexture batches.
        let filled_map_raw = resources
            .extra_entity_assets
            .as_ref()
            .map(|e| e.special_world.map_background.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/map/map_background.png",
                    128,
                    128,
                    [214, 191, 146, 255],
                )
            });
        let filled_map_init = fit_rgba_to_size(&filled_map_raw, 128, 128);
        let (filled_map_tex, filled_map_view) =
            upload_rgba_texture_with_handle(&device, &queue, &filled_map_init, "mc-189-dynamic-filled-map");
        let filled_map_bg = make_texture_bg("extra-entity-FilledMap", &filled_map_view);
        let blank_map_tex = RgbaTexture {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0],
        };
        let blank_map_view = upload_rgba_texture(&device, &queue, &blank_map_tex, "mc-189-blank-map-fallback");
        let blank_map_bg = make_texture_bg("extra-entity-BlankMapFallback", &blank_map_view);
        let sign_font_bg = make_texture_bg("extra-entity-SignFont", &font_view);
        let banner_raw = resources
            .extra_entity_assets
            .as_ref()
            .map(|e| e.special_world.banner_base.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/entity/banner_base.png",
                    64,
                    64,
                    [255, 255, 255, 255],
                )
            });
        let banner_init = fit_rgba_to_size(&banner_raw, 64, 64);
        let (dynamic_banner_tex, dynamic_banner_view) =
            upload_rgba_texture_with_handle(&device, &queue, &banner_init, "mc-189-dynamic-banner");
        let dynamic_banner_bg = make_texture_bg("extra-entity-DynamicBanner", &dynamic_banner_view);
        let custom_skin_init = resolve_custom_skin_init(&resources.gui_textures.skin_steve);
        let (custom_skin_tex, custom_skin_view) =
            upload_rgba_texture_with_handle(&device, &queue, &custom_skin_init, "mc-189-dynamic-custom-skin");
        let custom_skin_bg = make_texture_bg("extra-entity-CustomPlayerSkin", &custom_skin_view);
        let custom_cape_init = transparent_cape_64x32();
        let (custom_cape_tex, custom_cape_view) =
            upload_rgba_texture_with_handle(&device, &queue, &custom_cape_init, "mc-189-dynamic-custom-cape");
        let custom_cape_bg = make_texture_bg("extra-entity-CustomCape", &custom_cape_view);
        let skin_cache = DynamicTextureCache::new(64, 64, MAX_SKIN_CACHE_ENTRIES);
        let banner_cache = DynamicTextureCache::new(64, 64, MAX_BANNER_CACHE_ENTRIES);
        let map_cache = DynamicTextureCache::new(128, 128, MAX_MAP_CACHE_ENTRIES);
        let cape_cache = DynamicTextureCache::new(64, 32, MAX_CAPE_CACHE_ENTRIES);

        let mut extra_entity_bgs: HashMap<ExtraEntityTexture, TexBindGroup> = HashMap::new();
        for kind in ExtraEntityTexture::ALL {
            if matches!(
                kind,
                ExtraEntityTexture::BlockAtlas
                    | ExtraEntityTexture::ItemAtlas
                    | ExtraEntityTexture::FilledMap
                    | ExtraEntityTexture::SignFont
                    | ExtraEntityTexture::DynamicBanner
                    | ExtraEntityTexture::CustomPlayerSkin
                    | ExtraEntityTexture::CustomCape
                    | ExtraEntityTexture::EndPortalSky
                    | ExtraEntityTexture::SkullSkeleton
                    | ExtraEntityTexture::SkullWitherSkeleton
                    | ExtraEntityTexture::SkullZombie
                    | ExtraEntityTexture::SkullPlayer
                    | ExtraEntityTexture::SkullCreeper
            ) {
                continue;
            }
            let lbl = format!("extra-entity-{kind:?}");
            let tex = resolve_extra_entity_texture(kind, resources, &mut vanilla_archive);
            let v = upload_rgba_texture(&device, &queue, &tex, &lbl);
            let bg = if kind.uses_repeat_sampler() {
                make_nearest_repeat_bg(&lbl, &v)
            } else {
                make_texture_bg(&lbl, &v)
            };
            extra_entity_bgs.insert(kind, bg);
        }

        // Glint uniform & additive dual-pass pipeline (`GLINT_SHADER_WGSL`)
        let glint_bgl =
            pipelines::create_uniform_bgl(&device, "glint-uniform-bgl", wgpu::ShaderStages::VERTEX_FRAGMENT);
        let make_glint_uniform = |label_buf: &str, label_bg: &str, init: &[u8]| {
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label_buf),
                contents: init,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label_bg),
                layout: &glint_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            });
            (buf, bg)
        };
        let init_glint = GlintUniform::for_item(0).to_bytes();
        let (glint_uniform_buf, glint_uniform_bg) =
            make_glint_uniform("glint-uniform-buf", "glint-uniform-bg", &init_glint);
        let init_world_item_glint = GlintUniform::for_world_item(0).to_bytes();
        let (glint_world_item_uniform_buf, glint_world_item_uniform_bg) = make_glint_uniform(
            "glint-world-item-uniform-buf",
            "glint-world-item-uniform-bg",
            &init_world_item_glint,
        );
        let init_armor_glint = GlintUniform::for_armor(0.0).to_bytes();
        let (glint_armor_uniform_buf, glint_armor_uniform_bg) =
            make_glint_uniform("glint-armor-uniform-buf", "glint-armor-uniform-bg", &init_armor_glint);
        let mut init_pd_armor_glint = GlintUniform::for_armor(0.0);
        init_pd_armor_glint.params[2] = 0.0;
        let init_pd_armor_glint_bytes = init_pd_armor_glint.to_bytes();
        let (glint_paper_doll_armor_uniform_buf, glint_paper_doll_armor_uniform_bg) = make_glint_uniform(
            "glint-paper-doll-armor-uniform-buf",
            "glint-paper-doll-armor-uniform-bg",
            &init_pd_armor_glint_bytes,
        );

        let mob_skin_bgs: [TexBindGroup; 32] = std::array::from_fn(|idx| {
            let key = MobTextureKey::ALL[idx];
            let name = mob_texture_key_name(key);
            let tex = resolve_mob_skin_texture(key, resources, &mut vanilla_archive);
            let tex_label = format!("mc-189-mob-skin-{name}");
            let bg_label = format!("mob-skin-bg-{name}");
            let view = upload_rgba_texture(&device, &queue, &tex, &tex_label);
            make_texture_bg(&bg_label, &view)
        });

        // UI uniform & all 8 ScreenTexture bind groups
        let init_ui = UiUniforms::new(config.width as f32, config.height as f32);
        let ui_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ui-uniform"),
            contents: bytemuck::bytes_of(&init_ui),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let make_ui_bg_with_sampler = |label: &str, view: &wgpu::TextureView, tex_sampler: &wgpu::Sampler| {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &ui_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: ui_uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(tex_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&glint_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(glint_sampler),
                    },
                ],
            });
            let sk = classify_sampler(
                tex_sampler,
                &nearest_repeat_sampler,
                &lightmap_sampler,
                &repeat_sampler,
                &atlas_mipmap_sampler,
            );
            TexBindGroup::new(bg, view, sk)
        };
        let make_ui_bg = |label: &str, view: &wgpu::TextureView| make_ui_bg_with_sampler(label, view, &nearest_sampler);
        let ui_bg_solid = make_ui_bg("ui-bg-solid", &solid_view);
        let ui_bg_missing = make_ui_bg("ui-bg-missing", &missing_view);
        let entity_sign_tex = resolve_mob_skin_texture(MobTextureKey::Sign, resources, &mut vanilla_archive);
        let entity_sign_view = upload_rgba_texture(&device, &queue, &entity_sign_tex, "mc-189-ui-entity-sign");
        let ui_bg_entity_sign = make_ui_bg("ui-bg-entity-sign", &entity_sign_view);
        let ui_bg_font = make_ui_bg("ui-bg-font", &font_view);
        let font_unicode04_bg = make_ui_bg("ui-bg-font-unicode-04", &font_unicode04_view);
        let ui_bg_widgets = make_ui_bg("ui-bg-widgets", &widgets_view);
        let ui_bg_icons = make_ui_bg("ui-bg-icons", &icons_view);
        let ui_bg_inventory = make_ui_bg("ui-bg-inventory", &inventory_view);
        let ui_bg_generic_54 = make_ui_bg("ui-bg-generic-54", &generic_54_view);
        let ui_bg_item_atlas = make_ui_bg("ui-bg-item-atlas", &item_atlas_view);
        let ui_bg_block_atlas = make_ui_bg("ui-bg-block-atlas", &atlas_view);
        let ui_bg_block_icon_atlas = make_ui_bg("ui-bg-block-icon-atlas", &block_icon_atlas_view);
        let ui_bg_options_bg = make_ui_bg("ui-bg-options-bg", &options_bg_view);
        let ui_bg_title_minecraft = make_ui_bg("ui-bg-title-minecraft", &title_mc_view);
        let valk = upload_rgba_texture(&device, &queue, &valkyria_assets::valk_icon(), "valk");
        let ui_bg_valk = make_ui_bg_with_sampler("ui-bg-valk", &valk, &lightmap_sampler);
        let ui_bg_crafting_table = make_ui_bg("ui-bg-crafting-table", &crafting_table_view);
        let ui_bg_furnace = make_ui_bg("ui-bg-furnace", &furnace_view);
        let ui_bg_creative_items = make_ui_bg("ui-bg-creative-items", &creative_items_view);
        let ui_bg_creative_search = make_ui_bg("ui-bg-creative-search", &creative_search_view);
        let ui_bg_creative_tabs = make_ui_bg("ui-bg-creative-tabs", &creative_tabs_view);
        let ui_bg_creative_inventory = make_ui_bg("ui-bg-creative-inventory", &creative_inventory_view);
        let (paper_doll_cam_buf, paper_doll_cam_bg) = camera_binding("paper-doll-cam-uniform", "paper-doll-cam-bg");
        let (gui_book_cam_buf, gui_book_cam_bg) = camera_binding("gui-book-cam-uniform", "gui-book-cam-bg");
        let ui_bg_anvil = make_ui_bg("ui-bg-anvil", &anvil_view);
        let ui_bg_enchanting_table = make_ui_bg("ui-bg-enchanting-table", &enchanting_view);
        let ui_bg_brewing_stand = make_ui_bg("ui-bg-brewing-stand", &brewing_view);
        let ui_bg_dispenser = make_ui_bg("ui-bg-dispenser", &dispenser_view);
        let ui_bg_hopper = make_ui_bg("ui-bg-hopper", &hopper_view);

        // Additional 14 vanilla 1.8.9 UI & overlay ScreenTexture bindings
        let mut upload_extra_gui_bg = |label: &str, key: &str, path: &str, w: u32, h: u32, tint: [u8; 4]| {
            let tex = resources
                .extra_entity_assets
                .as_ref()
                .and_then(|e| e.extra_gui.get(key))
                .cloned()
                .unwrap_or_else(|| load_archive_or_fallback(&mut vanilla_archive, path, w, h, tint));
            let view = upload_rgba_texture(&device, &queue, &tex, label);
            make_ui_bg(label, &view)
        };
        let ui_bg_villager = upload_extra_gui_bg(
            "ui-bg-villager",
            "villager",
            "assets/minecraft/textures/gui/container/villager.png",
            256,
            256,
            [198, 198, 198, 255],
        );
        let ui_bg_beacon = upload_extra_gui_bg(
            "ui-bg-beacon",
            "beacon",
            "assets/minecraft/textures/gui/container/beacon.png",
            256,
            256,
            [188, 206, 212, 255],
        );
        let ui_bg_horse = upload_extra_gui_bg(
            "ui-bg-horse",
            "horse",
            "assets/minecraft/textures/gui/container/horse.png",
            256,
            256,
            [198, 198, 198, 255],
        );
        let ui_bg_book = upload_extra_gui_bg(
            "ui-bg-book",
            "book",
            "assets/minecraft/textures/gui/book.png",
            256,
            256,
            [232, 218, 186, 255],
        );
        let ui_bg_achievement_bg = upload_extra_gui_bg(
            "ui-bg-achievement-bg",
            "achievement_background",
            "assets/minecraft/textures/gui/achievement/achievement_background.png",
            256,
            256,
            [142, 134, 126, 255],
        );
        let ui_bg_stats_icons = upload_extra_gui_bg(
            "ui-bg-stats-icons",
            "stats_icons",
            "assets/minecraft/textures/gui/container/stats_icons.png",
            128,
            128,
            [210, 210, 210, 255],
        );
        let ui_bg_resource_packs = upload_extra_gui_bg(
            "ui-bg-resource-packs",
            "resource_packs",
            "assets/minecraft/textures/gui/resource_packs.png",
            256,
            256,
            [216, 216, 216, 255],
        );
        let ui_bg_server_selection = upload_extra_gui_bg(
            "ui-bg-server-selection",
            "server_selection",
            "assets/minecraft/textures/gui/server_selection.png",
            256,
            256,
            [216, 216, 216, 255],
        );
        let unknown_server_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.unknown_server.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/misc/unknown_server.png",
                    64,
                    64,
                    [92, 92, 92, 255],
                )
            });
        let unknown_server_view = upload_rgba_texture(&device, &queue, &unknown_server_tex, "mc-189-unknown-server");
        let ui_bg_unknown_server = make_ui_bg("ui-bg-unknown-server", &unknown_server_view);

        let unknown_pack_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.unknown_pack.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/misc/unknown_pack.png",
                    64,
                    64,
                    [92, 92, 92, 255],
                )
            });
        let unknown_pack_view = upload_rgba_texture(&device, &queue, &unknown_pack_tex, "mc-189-unknown-pack");
        let ui_bg_unknown_pack = make_ui_bg("ui-bg-unknown-pack", &unknown_pack_view);
        let ui_icon_cache = DynamicUiIconCache::new(MAX_UI_ICON_CACHE_ENTRIES);

        let spectator_widgets_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.spectator_widgets.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/gui/spectator_widgets.png",
                    256,
                    256,
                    [200, 200, 200, 255],
                )
            });
        let spectator_widgets_view =
            upload_rgba_texture(&device, &queue, &spectator_widgets_tex, "mc-189-spectator-widgets");
        let ui_bg_spectator_widgets = make_ui_bg("ui-bg-spectator-widgets", &spectator_widgets_view);

        let pumpkin_blur_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.pumpkinblur.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/misc/pumpkinblur.png",
                    256,
                    256,
                    [180, 96, 24, 255],
                )
            });
        let pumpkinblur_mcmeta = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.pumpkinblur_mcmeta.clone())
            .unwrap_or_else(|| {
                vanilla_archive
                    .as_mut()
                    .map(|a| load_texture_mcmeta_from_assets(a, "assets/minecraft/textures/misc/pumpkinblur.png"))
                    .unwrap_or(TextureMcmeta {
                        blur: true,
                        clamp: false,
                        mipmaps: Vec::new(),
                    })
            });
        let pumpkin_blur_sampler = select_sampler_for_mcmeta(
            &pumpkinblur_mcmeta,
            &nearest_repeat_sampler,
            &nearest_sampler,
            &repeat_sampler,
            &lightmap_sampler,
        );
        let pumpkin_blur_view = upload_rgba_texture(&device, &queue, &pumpkin_blur_tex, "mc-189-pumpkinblur");
        let ui_bg_pumpkin_blur =
            make_ui_bg_with_sampler("ui-bg-pumpkin-blur", &pumpkin_blur_view, pumpkin_blur_sampler);

        // Vanilla `vignette.png` is black center (0) -> white edges (255) with opaque alpha=255.
        // Convert luminance to alpha `[255, 255, 255, lum]` so `ui_pipeline` alpha blending
        // renders BOTH cave darkness (`[0,0,0,a]`) AND red world-border warning (`[1,0,0,warn]`)!
        let vignette_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| vignette_luminance_to_alpha(&m.vignette))
            .unwrap_or_else(|| {
                let raw = load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/misc/vignette.png",
                    256,
                    256,
                    [0, 0, 0, 255],
                );
                vignette_luminance_to_alpha(&raw)
            });
        let vignette_mcmeta = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.vignette_mcmeta.clone())
            .unwrap_or_else(|| {
                vanilla_archive
                    .as_mut()
                    .map(|a| load_texture_mcmeta_from_assets(a, "assets/minecraft/textures/misc/vignette.png"))
                    .unwrap_or(TextureMcmeta {
                        blur: true,
                        clamp: false,
                        mipmaps: Vec::new(),
                    })
            });
        let vignette_sampler = select_sampler_for_mcmeta(
            &vignette_mcmeta,
            &nearest_repeat_sampler,
            &nearest_sampler,
            &repeat_sampler,
            &lightmap_sampler,
        );
        let vignette_view = upload_rgba_texture(&device, &queue, &vignette_tex, "mc-189-vignette");
        let ui_bg_vignette = make_ui_bg_with_sampler("ui-bg-vignette", &vignette_view, vignette_sampler);
        let ui_bg_underwater = make_ui_bg("ui-bg-underwater", &underwater_view);

        let font_sga_tex = resources
            .misc_hud_textures
            .as_ref()
            .map(|m| m.ascii_sga.clone())
            .unwrap_or_else(|| {
                load_archive_or_fallback(
                    &mut vanilla_archive,
                    "assets/minecraft/textures/font/ascii_sga.png",
                    128,
                    128,
                    [255, 255, 255, 255],
                )
            });
        let font_sga_view = upload_rgba_texture(&device, &queue, &font_sga_tex, "mc-189-font-sga");
        let ui_bg_font_sga = make_ui_bg("ui-bg-font-sga", &font_sga_view);

        let entity_light_uniforms = EntityLightUniformBuffer::new(&device);
        let pipelines = pipelines::build_wgpu_pipelines(
            &device,
            config.format,
            &camera_bgl,
            &texture_bgl,
            &ui_bgl,
            &glint_bgl,
            &entity_light_uniforms.bgl,
        );

        let particle_globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-inst-globals-ubo"),
            size: std::mem::size_of::<ParticleGlobalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let particle_inst_cap: usize = 512;
        let particle_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-inst-ssbo"),
            size: (particle_inst_cap * std::mem::size_of::<GpuParticleInstance>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let particle_inst_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle-inst-bg"),
            layout: &pipelines.particle_inst_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: particle_globals_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: particle_inst_buf.as_entire_binding(),
                },
            ],
        });

        // Greedy-meshed `Texture2DArray` block atlas (`terrain_array.wgsl`)
        let (atlas_array_texture, atlas_array_bg, atlas_array_cutout_bg, atlas_array_lut, atlas_array_mip_levels) =
            build_block_atlas_array_resources(
                &device,
                &queue,
                &resources.block_atlas,
                effective_block_mipmap_cap,
                &pipelines.entity_box_tex_bgl,
                &atlas_array_mipmap_sampler,
            );

        let entity_tex_array = EntityTextureArrayAtlas::new(
            &device,
            &queue,
            &pipelines.entity_box_tex_bgl,
            &nearest_sampler,
            resources,
            &mut vanilla_archive,
            &custom_skin_init,
        );
        let entity_box_cap = 1024usize;
        let entity_box_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("entity-box-instance-buf"),
            size: (entity_box_cap * std::mem::size_of::<GpuEntityBoxInstance>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let entity_box_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("entity-box-storage-bg"),
            layout: &pipelines.entity_box_storage_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: entity_box_buf.as_entire_binding(),
            }],
        });

        let dropped_block_inst_cap = 256usize;
        let dropped_block_uv_cap = 64usize;
        let dropped_block_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dropped-block-inst-buf"),
            size: (dropped_block_inst_cap * std::mem::size_of::<GpuDroppedBlockInstance>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dropped_block_uv_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dropped-block-uv-buf"),
            size: (dropped_block_uv_cap * std::mem::size_of::<GpuDroppedBlockUvSet>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dropped_block_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dropped-block-storage-bg"),
            layout: &pipelines.dropped_block_storage_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dropped_block_inst_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: dropped_block_uv_buf.as_entire_binding(),
                },
            ],
        });

        let extruded_inst_cap = 256usize;
        let extruded_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("extruded-inst-buf"),
            size: (extruded_inst_cap * std::mem::size_of::<GpuExtrudedItemInstance>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let extruded_inst_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("extruded-inst-bg"),
            layout: &pipelines.entity_box_storage_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: extruded_inst_buf.as_entire_binding(),
            }],
        });
        let nametag_globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("nametag-globals-buf"),
            contents: bytemuck::bytes_of(&NametagGlobalsUniform {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                screen_params: [0.0; 4],
                scale_bounds: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let nametag_anchors_cap = 256usize;
        let nametag_anchors_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nametag-anchors-buf"),
            size: (nametag_anchors_cap * std::mem::size_of::<[f32; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let nametag_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nametag-globals-bg"),
            layout: &pipelines.nametag_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: nametag_globals_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: nametag_anchors_buf.as_entire_binding(),
                },
            ],
        });

        let buffers = frame_buffers::FrameBuffers::new(&device);
        let line_vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selection-line-vbuf"),
            size: (24 * std::mem::size_of::<LineVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let (vk_fast, vk_tex_sync) = if want_vk_fast {
            // Release wgpu's VkSurfaceKHR on the Win32 HWND BEFORE creating our zero-overhead
            // raw Vulkan swapchain so there is never a competing VkSwapchainKHR on the same window!
            let had_window = window.is_some();
            if had_window {
                surface = None;
            }
            match vk_fast::VkFastRenderer::try_new(
                &device,
                window.as_ref(),
                config.width,
                config.height,
                config.format,
                false,
                vk_fast::extract_vk_image_view(&glint_view),
                glint_vk_sampler,
                vk_dual_present_queue,
                hardware_profile.vk_initial_arena_bytes(),
            ) {
                Ok(vk) => {
                    if had_window {
                        backend_name = "Vulkan-Fast".to_string();
                        log::info!("Native raw Vulkan (ash) hot-path renderer ENABLED!");
                    }
                    let syncer = VkTexLayoutSyncer::new(&device, &texture_bgl, &pipelines.entity_box_tex_bgl, &ui_bgl);
                    (Some(vk), Some(syncer))
                }
                Err(e) => {
                    log::warn!("VkFastRenderer init skipped ({e}); falling back to wgpu Vulkan");
                    if let Some(ref win) = window {
                        let s = instance.create_surface(win.clone()).expect("recreate wgpu surface");
                        s.configure(&device, &config);
                        surface = Some(s);
                    }
                    (None, None)
                }
            }
        } else {
            (None, None)
        };

        let (shared_quad_ibuf, shared_quad_ibuf_wgpu) = create_shared_quad_index_buffer(&device, &queue);

        let mut state = Self {
            pipelines,
            buffers,
            vk_fast,
            surface,
            _window: window,
            offscreen_color,
            vk_fallback_color: None,
            vk_tex_sync,
            pending_vk_sync_2d: Vec::with_capacity(16),
            pending_vk_sync_array: Vec::with_capacity(4),
            pending_vk_sync_ui: Vec::with_capacity(16),
            pending_vk_wgpu_queue_flush: shared_quad_ibuf_wgpu,
            wgpu_retained_stale: 0,
            vk_slab_refs_scratch: Vec::with_capacity(8),
            vk_quad_slabs_scratch: Vec::with_capacity(4),
            vk_slab_refs_version: u64::MAX,
            vk_nametag_cmds_key: (u64::MAX, 0),
            vk_hud_static_cmds_valid: false,
            vk_lit_cmds_scratch: Vec::with_capacity(32),
            vk_fp_extra_cmds_scratch: Vec::with_capacity(4),
            vk_fp_overlay_cmds_scratch: Vec::with_capacity(4),
            vk_nametag_cmds_scratch: Vec::with_capacity(8),
            vk_pre_hud_cmds_scratch: Vec::with_capacity(4),
            vk_hud_static_cmds_scratch: Vec::with_capacity(16),
            vk_ui_cmds_scratch: Vec::with_capacity(16),
            vk_paper_doll_verts_scratch: Vec::with_capacity(512),
            vk_paper_doll_indices_scratch: Vec::with_capacity(768),
            vk_paper_doll_cmds_scratch: Vec::with_capacity(16),
            vk_post_doll_cmds_scratch: Vec::with_capacity(16),
            vk_tex_copy_staging: Vec::with_capacity(4096),
            vk_tex_copy_ops: Vec::with_capacity(16),
            vk_buf_copy_staging: Vec::with_capacity(4096),
            vk_buf_copy_ops: Vec::with_capacity(16),
            trans_sort_order_scratch: Vec::with_capacity(512),
            trans_sort_reorder_scratch: Vec::with_capacity(512),
            device,
            queue,
            config,
            depth_view,
            particle_globals_buf,
            particle_inst_buf,
            particle_inst_bg,
            particle_inst_cap,
            uploaded_gpu_particles_version: 0,
            uploaded_gpu_particles_count: 0,
            camera_buf,
            last_camera_bytes: None,
            camera_bg,
            atlas_texture,
            atlas_mip_levels,
            requested_block_mips: effective_block_mipmap_cap,
            effective_block_mipmap_cap,
            atlas_array_texture,
            atlas_array_bg,
            atlas_array_cutout_bg,
            atlas_array_lut,
            atlas_array_mip_levels,
            item_atlas_texture,
            atlas_bg,
            atlas_cutout_bg,
            item_atlas_3d_bg,
            particles_sheet_bg,
            explosion_bg,
            footprint_bg,
            shadow_bg,
            underwater_3d_bg,
            lightmap_texture,
            lightmap_bg,
            fullbright_lightmap_bg,
            lightmap_cpu,
            torch_flicker: TorchFlickerState::default(),
            torch_flicker_accum: 0.0,
            last_render_instant: Instant::now(),
            sun_bg,
            moon_bg,
            clouds_bg,
            rain_bg,
            snow_bg,
            end_sky_bg,
            cinematic: None,
            lake_map: None,
            panorama: PanoramaResources {
                bg_custom: None,
                bgs: panorama_bgs,
                cam_buf: panorama_cam_buf,
                cam_bg: panorama_cam_bg,
                vbuf: panorama_vbuf,
                ibuf: panorama_ibuf,
                rt_a_view: panorama_rt_a_view,
                rt_a_bg: panorama_rt_a_bg,
                rt_b_view: panorama_rt_b_view,
                rt_b_bg: panorama_rt_b_bg,
                blur_h_bg: panorama_blur_h_bg,
                blur_v_bg: panorama_blur_v_bg,
                present_buf: panorama_present_buf,
                present_bg: panorama_present_bg,
            },
            forcefield_bg,
            glint_view,
            glint_mcmeta,
            glint_tex_bg,
            glint_uniform_buf,
            glint_uniform_bg,
            glint_world_item_uniform_buf,
            glint_world_item_uniform_bg,
            glint_armor_uniform_buf,
            glint_armor_uniform_bg,
            glint_paper_doll_armor_uniform_buf,
            glint_paper_doll_armor_uniform_bg,
            last_glint_item: None,
            last_glint_world: None,
            last_glint_pd: None,
            last_entity_box_bytes: Vec::new(),
            texture_bgl,
            ui_bgl,
            nearest_sampler,
            nearest_repeat_sampler,
            lightmap_sampler,
            repeat_sampler,
            atlas_mipmap_sampler,
            atlas_array_mipmap_sampler,
            filled_map_tex,
            filled_map_bg,
            blank_map_bg,
            sign_font_bg,
            dynamic_banner_tex,
            dynamic_banner_bg,
            custom_skin_tex,
            custom_skin_bg,
            custom_cape_tex,
            custom_cape_bg,
            skin_cache,
            banner_cache,
            map_cache,
            cape_cache,
            extra_entity_bgs,
            is_christmas_season,
            extra_entity_packed_verts: Vec::with_capacity(512),
            extra_entity_packed_indices: Vec::with_capacity(768),
            extra_entity_draw_cmds: Vec::with_capacity(16),
            wgpu_uploaded_retained_lit_version: 0,
            wgpu_uploaded_retained_lit_vbytes: 0,
            wgpu_uploaded_retained_lit_ibytes: 0,
            vk_uploaded_retained_lit_version: 0,
            lit_entity_packed_verts: Vec::with_capacity(512),
            lit_entity_packed_indices: Vec::with_capacity(768),
            lit_entity_draw_cmds: Vec::with_capacity(32),
            lit_entity_group_map: FastHashMap::with_capacity_and_hasher(64, Default::default()),
            lit_entity_order_scratch: Vec::with_capacity(64),
            vk_lit_stream_plan_scratch: Vec::with_capacity(64),
            entity_light_uniforms,
            last_perf: LiveGpuPerfSample::default(),
            surface_copy_src,
            supports_mdi,
            start_instant: Instant::now(),
            fixed_elapsed_ms: None,
            terrain_arena: TerrainGpuArena::with_capacities(hardware_profile.terrain_slab_capacities()),
            quad_arena: QuadAtomGpuArena::new(262_144, 1_048_576),
            shared_quad_ibuf,
            upload_pack_verts: Vec::with_capacity(8192),
            upload_vert_sy_scratch: Vec::with_capacity(8192),
            chunk_slots: Vec::with_capacity(1024),
            free_chunk_slots: Vec::new(),
            chunk_slot_map: FastHashMap::with_capacity_and_hasher(1024, Default::default()),
            chunks_version: 0,
            chunks_min_cx: 0,
            chunks_max_cx: 0,
            chunks_min_cz: 0,
            chunks_max_cz: 0,
            world_min_section_y: 0,
            world_max_nonempty_sy: 15,
            world_min_nonempty_sy: 0,
            translucent_slots: Vec::with_capacity(256),
            has_unsorted_translucent: false,
            last_trans_sort_cam_pos: None,
            visibility_grid: Default::default(),
            slab_greedy_solid_cmds: Vec::with_capacity(8),
            slab_solid_cmds: Vec::with_capacity(8),
            slab_greedy_cutout_cmds: Vec::with_capacity(8),
            slab_cutout_cmds: Vec::with_capacity(8),
            slab_greedy_solid_bounds: Vec::with_capacity(8),
            slab_solid_bounds: Vec::with_capacity(8),
            slab_greedy_cutout_bounds: Vec::with_capacity(8),
            slab_cutout_bounds: Vec::with_capacity(8),
            indirect_cpu: Vec::with_capacity(2048),
            indirect_bounds_cpu: Vec::with_capacity(2048),
            far_cmds_scratch: Vec::with_capacity(1024),
            far_bounds_scratch: Vec::with_capacity(1024),
            greedy_solid_slab_draws: Vec::with_capacity(8),
            greedy_solid_far_slab_draws: Vec::with_capacity(8),
            solid_slab_draws: Vec::with_capacity(8),
            greedy_cutout_slab_draws: Vec::with_capacity(8),
            greedy_cutout_far_slab_draws: Vec::with_capacity(8),
            cutout_slab_draws: Vec::with_capacity(8),
            greedy_trans_slab_draws: Vec::with_capacity(8),
            trans_slab_draws: Vec::with_capacity(8),
            shadow_indirect_cpu: Vec::new(),
            shadow_solid_slab_draws: Vec::new(),
            shadow_cutout_slab_draws: Vec::new(),
            last_shadow_vis_cache: None,
            indirect_dirty: false,
            visible_trans_chunks: Vec::with_capacity(512),
            visible_greedy_trans_secs: Vec::with_capacity(512),
            last_vis_cache: None,
            last_vis_chunks: 0,
            last_vis_tris: 0,
            last_lightmap_key: None,
            last_selection_key: None,
            last_ui_uniform_bytes: None,
            last_fp_cam_bytes: Vec::new(),
            last_fp_overlay_cam_bytes: Vec::new(),
            last_cloud_cam_bytes: None,
            last_star_cam_bytes: None,
            last_hud_cache_key: None,
            last_hud_version_key: None,
            last_ui_overlay_version: None,
            ui_retained_synced: false,
            ui_overlay_stable_frames: 0,
            last_ui_pack_was_hud_only: false,
            last_ui_has_glint: false,
            fp_overlay_verts_scratch: Vec::with_capacity(16),
            fp_overlay_indices_scratch: Vec::with_capacity(24),
            fp_overlay_cmds_scratch: Vec::with_capacity(4),
            paper_doll_lit_slots_scratch: Vec::with_capacity(16),
            pending_unicode_pages_scratch: Vec::with_capacity(8),
            initially_sorted_scratch: Vec::with_capacity(32),
            uncapped_present_mode,
            live_vsync: None,
            crack_verts: Vec::with_capacity(96),
            crack_indices: Vec::with_capacity(144),
            entity_tex_array,
            entity_box_buf,
            entity_box_bg,
            entity_box_cap,
            entity_box_staging: Vec::with_capacity(1024),
            entity_box_resolved_layers: Vec::with_capacity(256),
            vk_uploaded_retained_boxes_key: (0, 0),
            retained_box_resolved_layers: Vec::with_capacity(256),
            dropped_block_inst_buf,
            dropped_block_uv_buf,
            dropped_block_bg,
            dropped_block_inst_cap,
            dropped_block_uv_cap,
            dropped_block_staging: Vec::with_capacity(256),
            extruded_mesh_epoch: 0,
            extruded_mesh_slices: Vec::new(),
            extruded_mesh_verts_cpu: Vec::new(),
            extruded_mesh_indices_cpu: Vec::new(),
            extruded_inst_buf,
            extruded_inst_bg,
            extruded_inst_cap,
            mob_skin_bgs,
            entity_packed_verts: Vec::with_capacity(1024),
            entity_packed_indices: Vec::with_capacity(1536),
            entity_draw_cmds: Vec::with_capacity(14),
            line_vbuf,
            last_selection_verts: [LineVertex {
                pos: [0.0; 3],
                color: [0.0; 4],
            }; 24],
            cloud_camera_buf,
            cloud_camera_bg,
            uploaded_cloud_version: 0,
            uploaded_cloud_vbytes: 0,
            uploaded_cloud_ibytes: 0,
            uploaded_cloud_index_count: 0,
            star_camera_buf,
            star_camera_bg,
            static_star_vbuf,
            static_star_ibuf,
            static_star_index_count,
            sky_void_line_verts: Vec::with_capacity(64),
            fp_camera_buf,
            fp_camera_bg,
            fp_overlay_cam_buf,
            fp_overlay_cam_bg,
            fp_extra_packed_verts: Vec::with_capacity(128),
            fp_extra_packed_indices: Vec::with_capacity(192),
            fp_extra_draw_cmds: Vec::with_capacity(4),
            world_aa_target: None,
            motion_history: None,
            menu_depth: None,
            nametag_globals_buf,
            nametag_anchors_buf,
            nametag_anchors_cap,
            nametag_bg,
            uploaded_nametag_version: 0,
            uploaded_nametag_vbytes: 0,
            uploaded_nametag_ibytes: 0,
            uploaded_nametag_cmds: Vec::with_capacity(8),
            last_nametag_globals_bytes: None,
            last_nametag_anchors_bytes: Vec::new(),
            ui_uniform_buf,
            ui_textures: screen_textures::UiTextures {
                solid: ui_bg_solid,
                missing: ui_bg_missing,
                entity_sign: ui_bg_entity_sign,
                font: ui_bg_font,
                unicode04: font_unicode04_bg,
                widgets: ui_bg_widgets,
                icons: ui_bg_icons,
                inventory: ui_bg_inventory,
                generic_54: ui_bg_generic_54,
                item_atlas: ui_bg_item_atlas,
                block_atlas: ui_bg_block_atlas,
                block_icon_atlas: ui_bg_block_icon_atlas,
                options_bg: ui_bg_options_bg,
                title_minecraft: ui_bg_title_minecraft,
                valk: ui_bg_valk,
                crafting_table: ui_bg_crafting_table,
                furnace: ui_bg_furnace,
                creative_items: ui_bg_creative_items,
                creative_search: ui_bg_creative_search,
                creative_tabs: ui_bg_creative_tabs,
                creative_inventory: ui_bg_creative_inventory,
                anvil: ui_bg_anvil,
                enchanting_table: ui_bg_enchanting_table,
                brewing_stand: ui_bg_brewing_stand,
                dispenser: ui_bg_dispenser,
                hopper: ui_bg_hopper,
                villager: ui_bg_villager,
                beacon: ui_bg_beacon,
                horse: ui_bg_horse,
                book: ui_bg_book,
                achievement_bg: ui_bg_achievement_bg,
                stats_icons: ui_bg_stats_icons,
                resource_packs: ui_bg_resource_packs,
                server_selection: ui_bg_server_selection,
                unknown_server: ui_bg_unknown_server,
                unknown_pack: ui_bg_unknown_pack,
                spectator_widgets: ui_bg_spectator_widgets,
                pumpkin_blur: ui_bg_pumpkin_blur,
                vignette: ui_bg_vignette,
                underwater: ui_bg_underwater,
                font_sga: ui_bg_font_sga,
            },
            unicode_page_pngs,
            unicode_page_cache: HashMap::new(),
            unicode_page_missing: HashSet::new(),
            block_icon_texture,
            ui_icon_cache,
            paper_doll_cam_buf,
            paper_doll_cam_bg,
            gui_book_cam_buf,
            gui_book_cam_bg,
            pre_hud_verts: Vec::with_capacity(64),
            pre_hud_indices: Vec::with_capacity(96),
            pre_hud_cmds: Vec::with_capacity(4),
            pre_hud_has_glint: false,
            last_pre_hud_verts_bytes: Vec::with_capacity(256),
            last_pre_hud_indices_bytes: Vec::with_capacity(64),
            hud_static_verts: Vec::with_capacity(2048),
            hud_static_indices: Vec::with_capacity(3072),
            hud_static_cmds: Vec::with_capacity(12),
            hud_static_has_glint: false,
            hud_batches: VanillaHudBatches::with_capacity(),
            ui_packed_verts: Vec::with_capacity(2048),
            ui_packed_indices: Vec::with_capacity(3072),
            ui_draw_cmds: Vec::with_capacity(12),
            post_doll_packed_verts: Vec::with_capacity(512),
            post_doll_packed_indices: Vec::with_capacity(768),
            post_doll_draw_cmds: Vec::with_capacity(8),
            adapter_name,
            backend_name,
        };
        if state.vk_tex_sync.is_some() {
            state.sync_all_gpu_textures();
        }
        state
    }
}
