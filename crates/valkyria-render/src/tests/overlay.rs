use super::*;

#[test]
fn native_pvp_overlay_renders_hud_menu_and_editor_with_zero_vk_fast_drift() {
    use valkyria_ui::modern_font::{ModernFontAtlas, PINNED_MODERN_FONT_ATLAS_KEY};
    use valkyria_ui::overlay_state::{
        ArmorPieceTelemetry, ModId, OverlayRuntime, OverlayStore, OverlayTelemetry,
        PotionTelemetry,
    };
    use valkyria_ui::overlay_ui::{
        OverlayUiState, build_overlay_full_batches, build_overlay_hud_batches,
    };

    let jar_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = resources.block_atlas.clone();

    let (w,h) = if std::env::var_os("VALKYRIA_OVERLAY_QHD").is_some() {
        (2560u32, 1385u32)
    } else {
        (1280u32, 720u32)
    };
    let world = ClientWorld::generate_showcase(2);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        eprintln!("Skipping VkFast overlay parity check: VkFast inactive on this adapter");
        return;
    }
    gpu.fixed_elapsed_ms = Some(42_000);
    let opts = MesherOptions {
        fancy_leaves: true,
        ao_enabled: true,
        block_alternatives: false,
        greedy_enabled: true,
    };
    for &cp in world.chunks.keys() {
        let mesh = mesher::mesh_chunk_with_settings(&world, cp, &atlas, None, opts);
        gpu.upload_chunk(cp, &mesh);
    }

    let mf = ModernFontAtlas::try_load_bundled();
    let mut rt = OverlayRuntime::new(OverlayStore::default());
    rt.sprint_toggled = true;
    rt.record_click(false, 10.0);
    rt.record_click(false, 10.1);
    rt.record_click(false, 10.2);
    rt.record_click(true, 10.15);
    let mut ui = OverlayUiState::default();
    let res = ScaledResolution::new(w, h, 0, false);

    let tel = OverlayTelemetry {
        fps: 14_280.0,
        pos_x: 128.5,
        pos_y: 71.0,
        pos_z: -342.5,
        yaw_deg: 180.0,
        ping_ms: 23,
        server_host: "mc.hypixel.net".to_owned(),
        username: "ValkyriaRust".to_owned(),
        key_w: true,
        key_lmb: true,
        armor: [
            Some(ArmorPieceTelemetry { short_name: "HELM", durability_frac: 0.94, remaining: 341, max_durability: 363 }),
            Some(ArmorPieceTelemetry { short_name: "CHEST", durability_frac: 0.72, remaining: 380, max_durability: 528 }),
            Some(ArmorPieceTelemetry { short_name: "LEGS", durability_frac: 0.38, remaining: 188, max_durability: 495 }),
            Some(ArmorPieceTelemetry { short_name: "BOOTS", durability_frac: 0.14, remaining: 60, max_durability: 429 }),
        ],
        potions: vec![
            PotionTelemetry { id:1, name: "Speed".to_owned(), amplifier: 1, duration_ticks: 2400, color_rgb: [0x7c, 0xaf, 0xc6] },
            PotionTelemetry { id:10, name: "Regeneration".to_owned(), amplifier: 0, duration_ticks: 160, color_rgb: [0xcd, 0x5c, 0xab] },
        ],
        last_reach_blocks: 2.94,
        last_reach_age_secs: 0.4,
        combo_count: 4,
        elapsed_secs: 10.3,
        local_hour: 22,
        local_min: 45,
        local_sec: 12,
        f3_debug_crosshair_active: false,
        ..Default::default()
    };

    let (yaw, pitch) = mc_yaw_pitch_to_camera(35.0, 15.0);
    let cam = Camera {
        pos: DVec3::new(0.0, 74.0, -10.0),
        yaw,
        pitch,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let dump_dir = std::env::var_os("VALKYRIA_DUMP_OVERLAY_DIR").map(std::path::PathBuf::from);
    if let Some(ref d) = dump_dir {
        let _ = std::fs::create_dir_all(d);
    }

    let twilight = dump_dir.as_ref().and_then(|d| image::open(d.join("twilight.png")).ok()).map(|img| img.into_rgba8());
    let mut uploaded_font = false;
    let mut render_and_check = |tag: &str, post_batches: valkyria_ui::ScreenDrawBatches| {
        let mut ex = FrameExtras::default();
        if !uploaded_font && let Some(ref f) = mf {
            let (fw, fh) = f.dimensions();
            ex.keyed_ui_icon_uploads.push((
                PINNED_MODERN_FONT_ATLAS_KEY,
                fw,
                fh,
                f.rgba().to_vec(),
            ));
            uploaded_font = true;
        }
        if tag=="aim_png" {
            let mut pixels=vec![0;32*32*4];
            for i in 0..32 {
                for j in [i,31-i] {pixels[(i*32+j)*4..(i*32+j)*4+4].copy_from_slice(&[80,255,170,255]);}
            }
            ex.keyed_ui_icon_uploads.push((valkyria_ui::details::RETICLE_KEY,32,32,pixels));
        }
        if tag == "skybox" && let Some(img) = &twilight {
            ex.keyed_ui_icon_uploads.push((42,img.width(),img.height(),img.as_raw().to_vec()));
        }
        if tag == "custom_sky" || tag == "twilight" {
            valkyria_particles::sky_mesh::build_end_skybox_mesh(cam.pos.as_vec3().to_array(),
                &mut ex.end_sky_verts, &mut ex.end_sky_indices);
            for v in &mut ex.end_sky_verts { v.color = [1.,0.,1.,2.]; }
            ex.panorama = Some(std::sync::Arc::new(valkyria_assets::RgbaTexture {
                width: 4, height: 2, rgba: [210,34,132,255].repeat(8)
            }));
            if tag=="twilight" && let Some(img)=&twilight {
                ex.panorama=Some(std::sync::Arc::new(valkyria_assets::RgbaTexture {
                    width:img.width(), height:img.height(), rgba:img.as_raw().to_vec()
                }));
            }
            let mut state = valkyria_ui::VanillaHudState::default();
            state.custom_hotbar = Some(valkyria_ui::vanilla_hud::HotbarStyle {
                background: [23,21,35,180], accent: [210,110,255], selector: 400,size:110,gap:2,border:1,edge:[10;3],
            });
            ex.hud = Some(state);
        }
        ex.post_doll_batches = Some(post_batches);
        let (_, vk_rgba) = gpu
            .render_to_rgba_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[])
            .expect("vk_fast overlay frame");
        let (_, wgpu_rgba) = gpu
            .render_to_rgba(&cam, &ex, &atlas, noon, lm_uv, &[])
            .expect("wgpu overlay frame");
        if tag == "custom_sky" {
            assert!(vk_rgba.chunks_exact(4).filter(|p| p[0] > 170 && p[1] < 60 && p[2] > 80).count() > 10000,
                "panorama is not visible");
        }
        let diff = compare_frames(&wgpu_rgba, &vk_rgba);
        eprintln!(
            "OVERLAY_PARITY[{tag}]: mse={:.6} max_abs_diff={} diff_frac={:.6}",
            diff.mse, diff.max_abs_diff, diff.diff_pixel_fraction
        );
        assert!(
            diff.mse < 1e-4 && diff.max_abs_diff <= 2,
            "Overlay {tag} VkFast vs wgpu parity drift: mse={} max_abs_diff={}",
            diff.mse,
            diff.max_abs_diff
        );
        if let Some(ref dir) = dump_dir {
            let p = dir.join(format!("overlay_{tag}.png"));
            let img = image::RgbaImage::from_raw(w, h, vk_rgba.to_vec()).expect("rgba image");
            img.save(&p).expect("save overlay preview png");
        }
    };

    render_and_check("custom_sky", valkyria_ui::ScreenDrawBatches::default());
    if twilight.is_some() {
        render_and_check("twilight", valkyria_ui::ScreenDrawBatches::default());
    }
    {
        use valkyria_ui::screens::{ItemIconAtlas,SlotItem};
        let mut counters = OverlayRuntime::new(OverlayStore::default());
        let cfg = counters.store.profile_mut().get_mut(ModId::ItemCounter);
        cfg.enabled = true;
        cfg.mode = 0;
        cfg.scale = 1.5;
        let mut data = OverlayTelemetry { resource_counts: [256, 57, 8, 0, 3, 0, 0, 0], ..Default::default() };
        data.counter_icons.push(SlotItem::textured(35,1,ItemIconAtlas::BlockIcons,
            snapshot.block_icon_atlas.get(35,0).unwrap(),"Wool"));
        for (id,name) in [(265,"iron_ingot"),(266,"gold_ingot"),(264,"diamond"),(388,"emerald")] {
            let t = resources.item_atlas.tiles[name];
            data.counter_icons.push(SlotItem::textured(id,1,ItemIconAtlas::Items,[t.u0,t.v0,t.u1,t.v1],name));
        }
        let hud = build_overlay_hud_batches(&mut counters,&data,res,mf.as_ref());
        assert!(counters.hud_rects.iter().any(|r| r.0 == ModId::ItemCounter && r.3 > r.4 * 8.));
        render_and_check("counter",hud);
        data.counter_ids = counters.store.profile().get(ModId::ItemCounter).hud.counter_items.clone();
        data.counter_catalog_icons.extend(data.counter_ids.iter().copied().zip(data.counter_icons.iter().cloned()));
        for (id,name) in [(368,"ender_pearl"), (262,"arrow"), (322,"apple_golden"), (332,"snowball"), (344,"egg")] {
            if let Some(t) = resources.item_atlas.tiles.get(name) {
                data.counter_catalog_icons.insert(id,SlotItem::textured(id as u16,1,ItemIconAtlas::Items,[t.u0,t.v0,t.u1,t.v1],name));
            }
        }
        counters.open_menu();
        counters.active_mod_settings = Some(ModId::ItemCounter);
        let mut controls = OverlayUiState::default();
        let panel = build_overlay_full_batches(&mut counters, &mut controls, &data, res, 0., 0., mf.as_ref());
        render_and_check("counter_settings",panel);
    }
    // 1. In-game PvP HUD + Custom Crosshair
    let hud = build_overlay_hud_batches(&mut rt, &tel, res, mf.as_ref());
    render_and_check("01_hud", hud);

    // 2. Right-Shift Glass Mod Menu (Mods Grid with Hypixel Freelook blocked badge)
    rt.open_menu();
    rt.store.prefs.favorites.extend([ModId::Keystrokes, ModId::Fps, ModId::Crosshair]);
    let menu = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 640.0, 360.0, mf.as_ref());
    render_and_check("02_menu_mods", menu);
    {
        let mut classic = rt.clone();
        classic.store.prefs.menu_style = valkyria_ui::overlay_state::MenuStyle::Minecraft;
        let frame = build_overlay_full_batches(&mut classic, &mut OverlayUiState::default(), &tel, res, 640., 360., mf.as_ref());
        render_and_check("menu_minecraft", frame);
    }
    {
        let mut visuals = rt.clone();
        visuals.category = valkyria_ui::overlay_state::ModCategory::Visuals;
        for id in [ModId::BlockHighlight, ModId::HurtCam, ModId::OldAnimations, ModId::GlintCustomizer, ModId::DamageTint] {
            visuals.store.profile_mut().get_mut(id).enabled = true;
        }
        let mut controls = OverlayUiState::default();
        let grid = build_overlay_full_batches(&mut visuals, &mut controls, &tel, res, 0., 0., mf.as_ref());
        render_and_check("visuals", grid);
        for (tag, id) in [
            ("aim", ModId::Crosshair),
            ("aim_png", ModId::Crosshair),
            ("aim_pixels", ModId::Crosshair),
            ("keys", ModId::Keystrokes),
            ("effects", ModId::PotionEffects),
            ("highlight", ModId::BlockHighlight),
            ("classic", ModId::OldAnimations),
            ("glint", ModId::GlintCustomizer),
            ("damage", ModId::DamageTint),
            ("hurt_cam", ModId::HurtCam),
            ("particles", ModId::Particles),
            ("exclusive", ModId::Exclusive),
            ("weather", ModId::WeatherChanger),
            ("chat", ModId::ChatTweaks),
            ("skybox", ModId::Skybox),
            ("viewmodel", ModId::Viewmodel),
            ("colors", ModId::ColorCorrection),
            ("hotbar", ModId::Hotbar),
            ("camera", ModId::CameraTweaks),
            ("nametags", ModId::Nametags),
        ] {
            visuals.active_mod_settings = Some(id);
            if tag=="aim_png" {
                let c=visuals.store.profile_mut().get_mut(id);
                c.reticle.style=valkyria_ui::overlay_state::CrosshairStyle::Png;
                c.reticle.png=valkyria_ui::overlay_state::encode_base64url(&[255;4096]);
                c.reticle.size=32;
            }
            if tag=="aim_pixels" {
                let c=visuals.store.profile_mut().get_mut(id);
                c.reticle.style=valkyria_ui::overlay_state::CrosshairStyle::Pixels;
                c.reticle.pixels=vec![0,0,0,0,0,128,64,32,64,128];
            }
            if id == ModId::Skybox && twilight.is_some() {
                visuals.sky_preview = Some(42);
                visuals.store.profile_mut().get_mut(id).enabled = true;
            }
            let settings = build_overlay_full_batches(&mut visuals, &mut controls, &tel, res, 0., 0., mf.as_ref());
            render_and_check(tag, settings);
        }
    }
    {
        let mut favorites = rt.clone();
        favorites.category = valkyria_ui::overlay_state::ModCategory::Favorites;
        let mut controls = OverlayUiState::default();
        let grid = build_overlay_full_batches(&mut favorites, &mut controls, &tel, res, 0., 0., mf.as_ref());
        render_and_check("14_favorites", grid);
        favorites.store.prefs.favorites.clear();
        let empty = build_overlay_full_batches(&mut favorites, &mut controls, &tel, res, 0., 0., mf.as_ref());
        render_and_check("15_empty_favorites", empty);
        favorites.category = valkyria_ui::overlay_state::ModCategory::Enabled;
        favorites.store.profile_mut().get_mut(ModId::Freelook).enabled = true;
        let enabled = build_overlay_full_batches(&mut favorites, &mut controls, &tel, res, 0., 0., mf.as_ref());
        assert!(!controls.hits.iter().any(|r| matches!(
            r.action, valkyria_ui::overlay_ui::HitAction::ToggleMod(ModId::Freelook)
        )));
        render_and_check("16_enabled", enabled);

    }

    {
        let mut physics = rt.clone();
        physics.active_mod_settings = Some(ModId::ItemPhysics);
        physics.store.profile_mut().get_mut(ModId::ItemPhysics).enabled = true;
        let mut controls = OverlayUiState::default();
        let settings = build_overlay_full_batches(&mut physics, &mut controls, &tel, res, 0., 0., mf.as_ref());
        render_and_check("17_item_physics", settings);
    }

    // 3. Mod Settings Drilldown (Keystrokes)
    rt.active_mod_settings = Some(ModId::Keystrokes);
    rt.store.profile_mut().get_mut(ModId::Keystrokes).scale = 1.25;
    let settings = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 640.0, 360.0, mf.as_ref());
    render_and_check("03_mod_settings", settings);

    // Check both the idle editor and the resize handles on a selected widget.
    rt.enter_editor();
    rt.editing_selected = None;
    let idle = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., mf.as_ref());
    render_and_check("08_editor_idle", idle);

    // Drive the chooser via its actual scaled hit targets and preview a pending drop.
    {
        use valkyria_ui::overlay_ui::{HitAction, LibraryAction, OverlayInput, handle_overlay_input};
        let mut editor = rt.clone();
        let mut controls = ui.clone();
        let press = |editor: &mut OverlayRuntime, ui: &OverlayUiState, pick: fn(&HitAction) -> bool| {
            let hit = ui.hits.iter().find(|r| pick(&r.action)).unwrap();
            let input = OverlayInput {
                display_width: w, display_height: h,
                mouse_x: hit.x + hit.w * 0.5, mouse_y: hit.y + hit.h * 0.5,
                left_pressed: true, left_down: true, now_secs: 10.,
                ..Default::default()
            };
            handle_overlay_input(editor, ui, &input, "");
        };
        press(&mut editor, &controls, |a| matches!(a, HitAction::AddHud));
        let library = build_overlay_full_batches(&mut editor, &mut controls, &tel, res, 0., 0., mf.as_ref());
        render_and_check("11_library", library);

        // A selected widget at the top moves both the toolbar and the flyout to the bottom.
        let mut lower = editor.clone();
        let mut lower_ui = controls.clone();
        lower.editing_selected = Some(ModId::Keystrokes);
        let keys = lower.store.profile_mut().get_mut(ModId::Keystrokes);
        keys.x = 0.45;
        keys.y = 0.01;
        let lower_frame = build_overlay_full_batches(&mut lower, &mut lower_ui, &tel, res, 0., 0., mf.as_ref());
        render_and_check("13_library_above", lower_frame);

        press(&mut editor, &controls, |a| matches!(a, HitAction::Library(LibraryAction::Widget(ModId::ArmorStatus))));
        let drag = OverlayInput {
            display_width: w, display_height: h, mouse_x: w as f32 * 0.72, mouse_y: h as f32 * 0.61,
            left_down: true, now_secs: 10.3, ..Default::default()
        };
        handle_overlay_input(&mut editor, &controls, &drag, "");
        let ghost = build_overlay_full_batches(&mut editor, &mut controls, &tel, res, drag.mouse_x, drag.mouse_y, mf.as_ref());
        render_and_check("12_placement", ghost);
    }

    rt.editing_selected = Some(ModId::Keystrokes);
    let editor = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 640.0, 360.0, mf.as_ref());
    render_and_check("04_hud_editor", editor);

    // Check custom widget transforms, gradient vertices and the color dialog on both backends.
    {
        use valkyria_ui::overlay_ui::{ColorField, ColorTarget, HitAction, OverlayInput, handle_overlay_input};
        let cfg = rt.store.profile_mut().get_mut(ModId::Keystrokes);
        cfg.stretch = [1.32, 1.0];
        cfg.x = 0.18;
        cfg.y = 0.28;
        cfg.keystrokes.press_color = [0x59, 0xD6, 0xFF];
        cfg.style.bg_color = [0x18, 0x12, 0x38];
        cfg.style.bg_opacity = 76;
        let resized = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., mf.as_ref());
        render_and_check("06_resized", resized);
        let hit = ui.hits.iter().find(|r| matches!(r.action,
            HitAction::OpenColor(ColorTarget::Widget(ModId::Keystrokes, ColorField::PressColor))
        )).unwrap();
        let click = OverlayInput {
            mouse_x: hit.x + hit.w * 0.5,
            mouse_y: hit.y + hit.h * 0.5,
            left_pressed: true,
            ..Default::default()
        };
        handle_overlay_input(&mut rt, &ui, &click, "");
        assert!(rt.color_picker.is_some());
        let picker = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., mf.as_ref());
        render_and_check("07_color", picker);
    }

    rt.open_menu();
    rt.active_mod_settings = None;
    rt.page = valkyria_ui::overlay_state::OverlayPage::Preferences;
    let prefs = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0.0, 0.0, mf.as_ref());
    render_and_check("05_preferences", prefs);

    // Check the picker overlay and the committed theme on the mod grid.
    {
        use valkyria_ui::overlay_ui::{ColorTarget, HitAction, OverlayInput, handle_overlay_input};
        let hit = ui.hits.iter().find(|r| matches!(r.action,
            HitAction::OpenColor(ColorTarget::MenuBackground)
        )).unwrap();
        let click = OverlayInput {
            mouse_x: hit.x + hit.w * 0.5,
            mouse_y: hit.y + hit.h * 0.5,
            left_pressed: true,
            ..Default::default()
        };
        handle_overlay_input(&mut rt, &ui, &click, "");
        let paste = OverlayInput { paste_text: Some("#20132F"), ..Default::default() };
        handle_overlay_input(&mut rt, &ui, &paste, "");
        let live = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., mf.as_ref());
        render_and_check("09_menu_picker", live);
        assert!(rt.color_picker.is_some());
        handle_overlay_input(&mut rt, &ui, &OverlayInput { enter_pressed: true, ..Default::default() }, "");
        assert_eq!(rt.store.prefs.menu_background, [32, 19, 47]);
        rt.store.prefs.card_background = [51, 34, 72];
        rt.page = valkyria_ui::overlay_state::OverlayPage::Mods;
        let themed = build_overlay_full_batches(&mut rt, &mut ui, &tel, res, 0., 0., mf.as_ref());
        render_and_check("10_custom_menu", themed);
    }
}

#[test]
#[ignore = "RTX 5080 visual + 1440p FPS verification of Mega Taiga 16x AF, CUTOUT_MIPPED, Smart Leaves, and RD-clamped horizon fog"]
fn gpu_mega_taiga_aniso_cutout_mipped_smart_leaves_and_fog_verify() {
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = resources.block_atlas.clone();

    // Build a dense 17×17 chunk (RD 8) rolling Mega Taiga spruce forest with giant 2×2 spruce
    // canopies, podzol/grass hills, and distant stone/snow peaks!
    let mut world = ClientWorld::new();
    for cz in -8..=8i32 {
        for cx in -8..=8i32 {
            let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            col.biomes.fill(32); // Mega Taiga
            for z in 0..16 {
                for x in 0..16 {
                    let wx = cx * 16 + x as i32;
                    let wz = cz * 16 + z as i32;
                    let dist = ((wx * wx + wz * wz) as f32).sqrt();
                    let hill = (wx as f32 * 0.045).sin() * 6.0
                        + (wz as f32 * 0.038).cos() * 6.0
                        + if dist > 90.0 { (dist - 90.0) * 0.45 } else { 0.0 };
                    let top_y = (64.0 + hill).clamp(58.0, 108.0) as usize;
                    for y in (top_y.saturating_sub(3))..top_y {
                        col.set_block(x, y, z, 3 << 4); // Dirt
                    }
                    let surf = if top_y >= 88 {
                        80 << 4 // Snow block peak
                    } else if top_y >= 80 {
                        1 << 4 // Stone mountain
                    } else if ((wx * 7 ^ wz * 13) & 3) == 0 {
                        (3 << 4) | 2 // Podzol
                    } else {
                        2 << 4 // Grass
                    };
                    col.set_block(x, top_y, z, surf);
                }
            }
            // Plant dense giant 2×2 spruce trees across forest hills
            for &(tx, tz) in &[(3usize, 3usize), (10, 4), (5, 11), (12, 11)] {
                let wx = cx * 16 + tx as i32;
                let wz = cz * 16 + tz as i32;
                let dist = ((wx * wx + wz * wz) as f32).sqrt();
                if dist > 86.0 {
                    continue;
                }
                let mut base_y = 64usize;
                for y in (58..90).rev() {
                    if col.get_block(tx, y, tz) != 0 {
                        base_y = y + 1;
                        break;
                    }
                }
                let trunk_h = 12usize;
                for dy in 0..trunk_h {
                    for dx in 0..2 {
                        for dz in 0..2 {
                            col.set_block(tx + dx, base_y + dy, tz + dz, (17 << 4) | 1);
                        }
                    }
                }
                // Thick 5×5×8 Fancy Spruce canopy (18:1)
                for dy in 4..=(trunk_h + 2) {
                    let rad: isize = if dy >= trunk_h + 1 { 1 } else { 2 };
                    for dz in -rad..=(rad + 1) {
                        for dx in -rad..=(rad + 1) {
                            let lx = tx as isize + dx;
                            let lz = tz as isize + dz;
                            if (0..16).contains(&lx)
                                && (0..16).contains(&lz)
                                && col.get_block(lx as usize, base_y + dy, lz as usize) == 0
                            {
                                col.set_block(
                                    lx as usize,
                                    base_y + dy,
                                    lz as usize,
                                    (18 << 4) | 1,
                                );
                            }
                        }
                    }
                }
            }
            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }

    let opts = MesherOptions {
        fancy_leaves: true,
        ao_enabled: false,
        block_alternatives: true,
        greedy_enabled: true,
    };
    let mut meshes = Vec::with_capacity(world.chunks.len());
    let mut solid_tris = 0usize;
    let mut cutout_tris = 0usize;
    for &cp in world.chunks.keys() {
        let m = mesher::mesh_chunk_with_settings(&world, cp, &atlas, None, opts);
        solid_tris += m.opaque_indices.len() / 3 + m.greedy_opaque_quads.len() * 2;
        cutout_tris += m.cutout_indices.len() / 3 + m.greedy_cutout_quads.len() * 2;
        meshes.push((cp, m));
    }

    let (w, h) = (2560u32, 1440u32);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(42_000);
    for (cp, m) in &meshes {
        gpu.upload_chunk(*cp, m);
    }
    let cam = Camera {
        pos: DVec3::new(0.0, 96.0, 0.0),
        yaw: 0.45,
        pitch: -0.32,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];
    let mut ex = FrameExtras::default();
    // Exact RD-8 clamped horizon fog (96..128 blocks) blending distant mountains into sky!
    ex.fog_override = Some(([0.75, 0.85, 1.0], 96.0, 128.0));

    let (_, vk_rgba) = gpu
        .render_to_rgba_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[])
        .expect("VkFast forest render");
    let (_, wgpu_rgba) = gpu
        .render_to_rgba(&cam, &ex, &atlas, noon, lm_uv, &[])
        .expect("wgpu forest render");
    let diff = compare_frames(&wgpu_rgba, &vk_rgba);
    assert_eq!(
        diff.max_abs_diff, 0,
        "Mega Taiga 16× AF + CUTOUT_MIPPED must match bit-for-bit between VkFast and wgpu!"
    );

    // Warmup + measure 1440p offscreen GPU throughput!
    for _ in 0..16 {
        let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
    }
    gpu.vk_fast.as_ref().unwrap().wait_idle();
    let t0 = Instant::now();
    let iters = 200usize;
    for _ in 0..iters {
        let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
    }
    gpu.vk_fast.as_ref().unwrap().wait_idle();
    let avg_us = t0.elapsed().as_secs_f64() * 1e6 / iters as f64;
    // Also measure 1440p with Color Correction ON (single-pass zero-copy inline affine grade)!
    ex.world_blur = crate::post_process::color_grade(8, 3, 4);
    ex.set_world_fxaa(false);
    assert!(ex.can_inline_grade() && !ex.needs_world_aa_pass());
    for _ in 0..16 {
        let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
    }
    gpu.vk_fast.as_ref().unwrap().wait_idle();
    let t_cc = Instant::now();
    for _ in 0..iters {
        let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
    }
    gpu.vk_fast.as_ref().unwrap().wait_idle();
    let cc_us = t_cc.elapsed().as_secs_f64() * 1e6 / iters as f64;
    // Also measure 1440p with World-Only FXAA ON!
    ex.world_blur = 0;
    ex.set_world_fxaa(true);
    for _ in 0..16 {
        let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
    }
    gpu.vk_fast.as_ref().unwrap().wait_idle();
    let t_aa = Instant::now();
    for _ in 0..iters {
        let _ = gpu.render_offscreen_vk_fast(&cam, &ex, &atlas, noon, lm_uv, &[]);
    }
    gpu.vk_fast.as_ref().unwrap().wait_idle();
    let aa_us = t_aa.elapsed().as_secs_f64() * 1e6 / iters as f64;
    eprintln!(
        "MEGA_TAIGA_1440P_VERIFY: chunks={} solid_tris={} cutout_tris={} | vk_vs_wgpu max_diff={} | AA=off: {:.1}us ({:.0} FPS) | CC-inline: {:.1}us ({:.0} FPS) [delta={:+.1}us] | AA=on: {:.1}us ({:.0} FPS) [delta={:+.1}us]",
        meshes.len(),
        solid_tris,
        cutout_tris,
        diff.max_abs_diff,
        avg_us,
        1e6 / avg_us,
        cc_us,
        1e6 / cc_us,
        cc_us - avg_us,
        aa_us,
        1e6 / aa_us,
        aa_us - avg_us
    );

    if let Ok(dir) = std::env::var("VALKYRIA_FOREST_DUMP_DIR") {
        let p = std::path::PathBuf::from(dir).join("mega_taiga_aniso_fog_1440p.png");
        let img = image::RgbaImage::from_raw(w, h, vk_rgba.to_vec()).expect("rgba image");
        img.save(&p).expect("save forest verify png");
    }
}

#[test]
fn gpu_world_only_fxaa_and_composited_grass_side_parity() {
    let jar_path =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../client.zip"));
    if !jar_path.exists() {
        return;
    }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        jar_path,
        &[],
        None,
        "en_US",
        4,
    )
    .expect("load vanilla snapshot");
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = resources.block_atlas.clone();

    // Terraced pure grass/dirt/stone hillside (no flowers/leaves) so we verify:
    // 1) Composited single-pass `grass_side` emits ZERO cutout overlay triangles (no Z-fighting!).
    // 2) World-Only FXAA 3.11 matches bit-for-bit (`max_abs_diff == 0`) between VkFast and wgpu.
    // 3) FXAA visibly smooths jagged diagonal world edges while keeping Pass 6 2D HUD 100% pixel-exact.
    let mut world = ClientWorld::new();
    for cz in -1..=1i32 {
        for cx in -1..=1i32 {
            let mut col = valkyria_world::ChunkColumn::new(ChunkPos::new(cx, cz));
            col.biomes.fill(1); // Plains
            for z in 0..16 {
                for x in 0..16 {
                    let wx = cx * 16 + x as i32;
                    let wz = cz * 16 + z as i32;
                    let h = (64 + ((wx + wz) / 3).clamp(-4, 8)) as usize;
                    for y in (h.saturating_sub(3))..h {
                        col.set_block(x, y, z, 3 << 4);
                    }
                    col.set_block(x, h, z, 2 << 4);
                }
            }
            world.chunks.insert(ChunkPos::new(cx, cz), col);
        }
    }

    let opts = MesherOptions {
        fancy_leaves: true,
        ao_enabled: false,
        block_alternatives: true,
        greedy_enabled: true,
    };
    let mut cutout_tris = 0usize;
    let mut meshes = Vec::with_capacity(world.chunks.len());
    for &cp in world.chunks.keys() {
        let m = mesher::mesh_chunk_with_settings(&world, cp, &atlas, None, opts);
        cutout_tris += m.cutout_indices.len() / 3 + m.greedy_cutout_quads.len() * 2;
        meshes.push((cp, m));
    }
    assert_eq!(
        cutout_tris, 0,
        "Single-pass composited grass_side must emit ZERO cutout overlay triangles!"
    );

    let (w, h) = (1280u32, 720u32);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    if gpu.vk_fast.is_none() {
        return;
    }
    gpu.fixed_elapsed_ms = Some(10_000);
    for (cp, m) in &meshes {
        gpu.upload_chunk(*cp, m);
    }

    let cam = Camera {
        pos: DVec3::new(-6.5, 73.5, -6.5),
        yaw: 0.72,
        pitch: -0.42,
        fov_deg: 70.0,
    };
    let noon = Some(LightmapParams::overworld_noon(0.5));
    let lm_uv = [0.5 / 16.0, 15.5 / 16.0];

    // Build an opaque high-contrast 1px-striped HUD badge in top-left corner `(24..224, 24..64)`
    // rendered in Pass 6 (`overlay_batches`): if FXAA ever leaked onto HUD, these 1px stripes blur!
    let mut hud_list = valkyria_ui::UiDrawList::new();
    hud_list.push_rect(24.0, 24.0, 200.0, 40.0, [0.05, 0.05, 0.08, 1.0]);
    for sx in (28..220).step_by(4) {
        hud_list.push_rect(sx as f32, 28.0, 2.0, 32.0, [1.0, 1.0, 1.0, 1.0]);
    }
    let mut overlay = valkyria_ui::ScreenDrawBatches::new();
    overlay.push(valkyria_ui::ScreenTexture::GuiWidgets, hud_list);

    let mut ex_off = FrameExtras::default();
    ex_off.anti_aliasing = false;
    ex_off.overlay_batches = Some(overlay.clone());
    ex_off.hud = Some(VanillaHudState::default());

    let mut ex_on = FrameExtras::default();
    ex_on.anti_aliasing = true;
    ex_on.overlay_batches = Some(overlay);
    ex_on.hud = Some(VanillaHudState::default());

    let (_, vk_off) = gpu
        .render_to_rgba_vk_fast(&cam, &ex_off, &atlas, noon, lm_uv, &[])
        .expect("VkFast AA=off");
    let (_, wgpu_off) = gpu
        .render_to_rgba(&cam, &ex_off, &atlas, noon, lm_uv, &[])
        .expect("wgpu AA=off");
    assert_eq!(
        compare_frames(&wgpu_off, &vk_off).max_abs_diff,
        0,
        "AA=off VkFast must match wgpu bit-for-bit!"
    );

    let (_, vk_on) = gpu
        .render_to_rgba_vk_fast(&cam, &ex_on, &atlas, noon, lm_uv, &[])
        .expect("VkFast AA=on");
    let (_, wgpu_on) = gpu
        .render_to_rgba(&cam, &ex_on, &atlas, noon, lm_uv, &[])
        .expect("wgpu AA=on");
    let aa_parity = compare_frames(&wgpu_on, &vk_on);
    assert_eq!(
        aa_parity.max_abs_diff, 0,
        "World-Only FXAA (AA=on) must match bit-for-bit between VkFast and wgpu! max_diff={}",
        aa_parity.max_abs_diff
    );

    // Verify single-pass inline affine color grade matches the offscreen world_aa fxaa.wgsl
    // reference to <= 1 LSB across all pixels while keeping Pass 6 HUD bit-exact!
    ex_off.world_blur = crate::post_process::color_grade(8, 3, 4);
    ex_off.set_world_fxaa(false);
    assert!(ex_off.can_inline_grade() && !ex_off.needs_world_aa_pass());
    let (_, vk_inline) = gpu.render_to_rgba_vk_fast(&cam, &ex_off, &atlas, noon, lm_uv, &[]).expect("VkFast inline CC");
    let (_, wgpu_inline) = gpu.render_to_rgba(&cam, &ex_off, &atlas, noon, lm_uv, &[]).expect("wgpu inline CC");
    assert_eq!(compare_frames(&vk_inline, &wgpu_inline).max_abs_diff, 0, "inline CC VkFast vs wgpu must match bit-for-bit!");
    // Force world_aa resolve with a 1x1 radius-0 hud_blur at (0,0) so fxaa.wgsl runs grade() on the whole frame.
    ex_off.hud_blurs.push([0, 0, 1, 1, 0]);
    assert!(ex_off.needs_world_aa_pass());
    let (_, vk_offscreen_ref) = gpu.render_to_rgba_vk_fast(&cam, &ex_off, &atlas, noon, lm_uv, &[]).expect("VkFast offscreen CC ref");
    let inline_vs_ref = compare_frames(&vk_inline, &vk_offscreen_ref);
    // Single-pass inline grading runs in FP32 without the intermediate 8-bit world_aa quantization
    // round-trip (amplified ~2.17x by sat=1.8 * contrast=1.15 -> <= 2 LSB max, < 0.6 LSB RMS).
    assert!(
        inline_vs_ref.max_abs_diff <= 2 && inline_vs_ref.mse < 1.0,
        "Single-pass inline affine color grade drifted from offscreen world_aa fxaa.wgsl (max_abs_diff={}, mse={})",
        inline_vs_ref.max_abs_diff,
        inline_vs_ref.mse
    );
    for y in 24..64 {
        let from = ((y * w + 24) * 4) as usize;
        assert_eq!(vk_inline[from..from + 800], vk_off[from..from + 800], "inline CC leaked onto HUD");
    }
    ex_off.hud_blurs.clear();
    ex_off.world_blur = 0;

    // Check both optional blur kernels without requiring FXAA to be enabled.
    let grade = (15 | 18 << 5 | 20 << 10) << 17;
    for filter in [65536 | 8, 148 | (128 << 8), grade, grade | 65536, grade | 65542, grade | 148 | (128 << 8)] {
        ex_off.world_blur = filter;
        let (_, vk) = gpu.render_to_rgba_vk_fast(&cam, &ex_off, &atlas, noon, lm_uv, &[]).expect("VkFast blur");
        let (_, fallback) = gpu.render_to_rgba(&cam, &ex_off, &atlas, noon, lm_uv, &[]).expect("wgpu blur");
        assert!(compare_frames(&vk, &fallback).max_abs_diff <= 1, "blur drift {filter}");
        assert!(compare_frames(&vk, &vk_off).max_abs_diff > 5, "invisible blur {filter}");
        for y in 24..64 {
            let from = ((y * w + 24) * 4) as usize;
            assert_eq!(vk[from..from+800], vk_off[from..from+800], "blur leaked onto HUD");
        }
    }
    ex_off.world_blur = 65536;
    ex_off.hud_blurs.push([320,180,640,360,7]);
    for tone in [0,12 | (15<<5) | (9<<10) | (8<<15) | (14<<20)] {
        ex_off.grade_extra=tone;
        let (_,vk)=gpu.render_to_rgba_vk_fast(&cam,&ex_off,&atlas,noon,lm_uv,&[]).unwrap();
        let (_,wg)=gpu.render_to_rgba(&cam,&ex_off,&atlas,noon,lm_uv,&[]).unwrap();
        assert!(compare_frames(&vk,&wg).max_abs_diff<=1,"tone or local blur mismatch");
        assert!(compare_frames(&vk,&vk_off).max_abs_diff>5);
        let badge=((30*w+24)*4) as usize;
        assert_eq!(vk[badge..badge+800],vk_off[badge..badge+800]);
        if tone==0 {assert_eq!(vk[..(w*170*4) as usize],vk_off[..(w*170*4) as usize]);}
        else {assert_ne!(vk[..(w*170*4) as usize],vk_off[..(w*170*4) as usize]);}
    }
    ex_off.hud_blurs.clear();
    ex_off.grade_extra=0;
    ex_off.world_blur = 0;

    // Verify FXAA visibly smoothed world edges while leaving the opaque Pass 6 HUD badge 100% untouched.
    let mut world_changed = 0usize;
    let mut hud_max_diff = 0u8;
    for py in 0..h {
        for px in 0..w {
            let idx = ((py * w + px) * 4) as usize;
            let dr = vk_on[idx].abs_diff(vk_off[idx]);
            let dg = vk_on[idx + 1].abs_diff(vk_off[idx + 1]);
            let db = vk_on[idx + 2].abs_diff(vk_off[idx + 2]);
            let dmax = dr.max(dg).max(db);
            if (24..224).contains(&px) && (24..64).contains(&py) {
                hud_max_diff = hud_max_diff.max(dmax);
            } else if dmax >= 2 {
                world_changed += 1;
            }
        }
    }
    assert_eq!(
        hud_max_diff, 0,
        "World-Only FXAA must NOT blur Pass 6 2D HUD pixels (hud_max_diff={hud_max_diff})"
    );
    assert!(
        world_changed > 500,
        "World-Only FXAA must smooth diagonal terrain edges (world_changed={world_changed})"
    );
    eprintln!(
        "WORLD_ONLY_FXAA_PARITY: cutout_tris={} | vk_vs_wgpu_aa_on_max_diff={} | world_changed_px={} | hud_max_diff={}",
        cutout_tris, aa_parity.max_abs_diff, world_changed, hud_max_diff
    );

    if let Ok(dir) = std::env::var("VALKYRIA_FXAA_DUMP_DIR") {
        let p_off = std::path::PathBuf::from(&dir).join("fxaa_off_1280x720.png");
        let p_on = std::path::PathBuf::from(&dir).join("fxaa_on_1280x720.png");
        image::RgbaImage::from_raw(w, h, vk_off)
            .expect("rgba off")
            .save(&p_off)
            .expect("save fxaa off");
        image::RgbaImage::from_raw(w, h, vk_on)
            .expect("rgba on")
            .save(&p_on)
            .expect("save fxaa on");
    }
}

#[test]
fn f2_offscreen_png_and_reply_share_the_game_directory() {
    // GamePaths is process-global. Keep this fixture out of the user's real screenshot folder.
    const CHILD: &str = "VALK_F2_RENDER_TEST_DIR";
    let Some(dir) = std::env::var_os(CHILD) else {
        let root = std::env::temp_dir().join(format!("valk-f2-render-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["f2_offscreen_png_and_reply_share_the_game_directory", "--nocapture"])
            .env(CHILD, &root).status().unwrap();
        assert!(status.success());
        std::fs::remove_dir_all(root).unwrap();
        return;
    };
    let root = std::path::PathBuf::from(dir);
    valkyria_core::game_paths::install(valkyria_core::game_paths::GamePaths::new(root.clone()));
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar.is_file() { return; }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 0).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut gpu = GpuState::new_offscreen(321, 180, &resources);
    let cam = Camera { pos: DVec3::new(0., 64., 0.), yaw: 0., pitch: 0., fov_deg: 70. };
    let mut paths = Vec::new();
    for _ in 0..2 {
        let (reply,rx) = std::sync::mpsc::channel();
        let mut frame = FrameExtras {take_screenshot:true, screenshot_reply:Some(reply), ..Default::default()};
        let (_,pixels) = gpu.render_to_rgba(&cam,&frame,&resources.block_atlas,None,[1.,1.],&[]).unwrap();
        let path = rx.try_recv().unwrap().unwrap();
        assert_eq!(path.parent(), Some(root.join("screenshots").as_path()));
        let png = image::open(&path).unwrap().to_rgba8();
        assert_eq!(png.dimensions(),(321,180));
        assert!(png.as_raw() == &pixels);
        paths.push(path);
        frame.clear_for_reuse();
        assert!(frame.screenshot_reply.is_none());
        assert!(!frame.take_screenshot);
    }
    assert_ne!(paths[0], paths[1]);
    // A real write failure returns the underlying I/O error, even with no writable parent.
    let (reply,rx) = std::sync::mpsc::channel();
    let frame = FrameExtras {take_screenshot:true, screenshot_reply:Some(reply),
        screenshot_path:Some(paths[0].join("invalid.png")), ..Default::default()};
    crate::client_extras::write_frame_screenshot(&frame,1,1,&[255;4]);
    assert!(rx.try_recv().unwrap().unwrap_err().contains("I/O"));
}

#[test]
fn motion_trails_accumulate_world_and_leave_hud_sharp() {
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar.exists() || crate::hardware::weak_gpu_mode_env() { return; }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut gpu = GpuState::new_offscreen(320, 180, &resources);
    let camera = Camera { pos: DVec3::ZERO, yaw: 0., pitch: 0., fov_deg: 70. };
    for native in [false, true] {
        if native && gpu.vk_fast.is_none() { continue; }
        eprintln!("Testing trails, Vulkan fast path = {native}");
        let mut frame = |value: f32, weight: Option<f32>, hud: bool| {
            let mut extras = FrameExtras::default();
            extras.fog_override = Some(([value; 3], 5., 20.));
            extras.motion_retention = weight;
            extras.set_world_fxaa(false);
            if hud {
                let mut list = valkyria_ui::UiDrawList::new();
                list.push_rect(0., 0., 32., 32., [1., 0., 0., 1.]);
                let mut overlay = valkyria_ui::ScreenDrawBatches::new();
                overlay.push(valkyria_ui::ScreenTexture::GuiWidgets, list);
                extras.overlay_batches = Some(overlay);
                extras.hud = Some(VanillaHudState::default());
            }
            let (_, rgba) = if native {
                gpu.render_to_rgba_vk_fast(&camera, &extras, &resources.block_atlas, None, [1., 1.], &[])
            } else {
                gpu.render_to_rgba(&camera, &extras, &resources.block_atlas, None, [1., 1.], &[])
            }.unwrap();
            let center = rgba[(90 * 320 + 160) * 4];
            let corner: [u8; 3] = rgba[4 * 321..4 * 321 + 3].try_into().unwrap();
            (center, corner)
        };
        let (white, _) = frame(1., Some(0.5), false);
        let (mid, hud) = frame(0., Some(0.5), true);
        let (dim, corner) = frame(0., Some(0.5), false);
        let (black, _) = frame(0., None, false);
        assert!(white > mid && mid > dim && dim > black, "{white} {mid} {dim} {black}");
        assert_eq!(hud, [255, 0, 0]);
        assert_eq!(corner, [dim; 3]);
        assert_eq!(frame(1., Some(0.5), false).0, white);
        assert_eq!(frame(0., Some(0.), false).0, black);
        // A bright pixel must appear at full intensity immediately. Each
        // following frame takes the brighter of the live and faded colors.
        for level in 1..=7 {
            let weight = (69 + 3 * level) as f32 / 100.;
            frame(0., Some(0.), false);
            assert_eq!(frame(1., Some(weight), false).0, white);
            let mut reference = 255_f32;
            for live in [0., 0.1, 0.95, 0.3, 0.1] {
                let current = (live * 255_f32).round();
                reference = current.max((reference * weight).round());
                let (actual, _) = frame(live, Some(weight), false);
                assert!((actual as f32 - reference).abs() <= 1.,
                    "native={native}, level={level}, expected={reference}, actual={actual}");
            }
        }
        // Check the actual accumulated pixel before any idle reset.
        frame(1., Some(0.), false);
        let mut residual = white;
        for _ in 0..80 {
            residual = frame(0., Some(0.90), false).0;
        }
        assert_eq!(residual, black);
        assert_eq!(frame(0., None, false).0, black);
        assert_eq!(frame(0., Some(0.90), false).0, black);
        if native {
            assert!(gpu.vk_fast.as_ref().unwrap().trail_slot.is_some());
            gpu.resize(winit::dpi::PhysicalSize::new(512, 288));
            let mut extras = FrameExtras::default();
            extras.fog_override = Some(([1.; 3], 5., 20.));
            extras.motion_retention = Some(0.9);
            extras.set_world_fxaa(true);
            let (_, image) = gpu.render_to_rgba_vk_fast(&camera, &extras, &resources.block_atlas,
                None, [1., 1.], &[]).unwrap();
            assert_eq!(image.len(), 512 * 288 * 4);
            assert_eq!(image[0], white);
        }
    }
}

#[test]
fn phosphor_fades_by_wall_time_at_uncapped_frame_rates() {
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar.exists() || crate::hardware::weak_gpu_mode_env() { return; }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let mut gpu = GpuState::new_offscreen(64, 64, &resources);
    if gpu.vk_fast.is_none() { return; }
    let cam = Camera { pos: DVec3::ZERO, yaw: 0., pitch: 0., fov_deg: 70. };
    let atlas = &resources.block_atlas;
    for fps in [60, 240, 1000, 10000] {
        let mut clock = crate::post_process::PhosphorClock::default();
        let mut frame = FrameExtras::default();
        frame.motion_retention = Some(0.);
        frame.set_world_fxaa(false);
        frame.fog_override = Some(([1.; 3], 5., 20.));
        gpu.render_offscreen_vk_fast(&cam, &frame, atlas, None, [1.; 2], &[]);
        frame.fog_override = Some(([0.; 3], 5., 20.));
        for i in 1..=fps * 35 / 100 {
            frame.motion_retention = Some(clock.advance(0.90, 1. / fps as f32));
            if i == fps / 20 || i == fps * 35 / 100 {
                let (_, rgba) = gpu.render_to_rgba_vk_fast(&cam, &frame, atlas, None, [1.; 2], &[]).unwrap();
                let value = rgba[0];
                eprintln!("{fps} FPS at {} ms: {value}/255", i * 1000 / fps);
                if i == fps / 20 {
                    // 255 * 0.9^(0.05 * 144) is about 119. Allow the last
                    // fractional fade step and 8-bit rounding.
                    assert!((115..=128).contains(&value));
                } else {
                    assert_eq!(value, 0);
                }
            } else {
                gpu.render_offscreen_vk_fast(&cam, &frame, atlas, None, [1.; 2], &[]);
            }
        }
    }
}

/// Compare a real camera pan with an independent channel-by-channel reference.
/// Optional output contains raw rendered frames for checking the motion visually.
#[test]
#[ignore = "requires client.zip and a Vulkan GPU"]
fn phosphor_pan_matches_reference_and_settles() {
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = &resources.block_atlas;
    let world = ClientWorld::generate_showcase(2);
    let (w, h) = (960, 540);
    let mut gpu = GpuState::new_offscreen(w, h, &resources);
    gpu.fixed_elapsed_ms = Some(42_000);
    let opts = MesherOptions {
        fancy_leaves: true, ao_enabled: true, block_alternatives: false, greedy_enabled: true,
    };
    for &cp in world.chunks.keys() {
        let mesh = mesher::mesh_chunk_with_settings(&world, cp, atlas, None, opts);
        gpu.upload_chunk(cp, &mesh);
    }
    let output = std::env::var_os("VALK_PHOSPHOR_FRAMES").map(std::path::PathBuf::from);
    let render = |gpu: &mut GpuState, index: usize, retention: Option<f32>| {
        let t = (index as f32 / 60.).min(1.);
        let camera = Camera {
            pos: DVec3::new(0., 74., -10.),
            yaw: 1.57 - 0.65 * (t * std::f32::consts::PI).cos(),
            pitch: -0.32, fov_deg: 70.,
        };
        let mut frame = FrameExtras::default();
        frame.motion_retention = retention;
        frame.set_world_fxaa(false);
        gpu.render_to_rgba_vk_fast(&camera, &frame, atlas,
            Some(LightmapParams::overworld_noon(0.5)), [1., 1.], &[]).unwrap().1
    };
    let mut previous = render(&mut gpu, 0, None);
    let live = render(&mut gpu, 1, None);
    let still = render(&mut gpu, 60, None);
    let mut visible_trail = false;
    for i in 0..120 {
        let image = render(&mut gpu, i, Some(0.81));
        if i == 1 {
            for ((pixel, current), old) in image.chunks_exact(4).zip(live.chunks_exact(4)).zip(previous.chunks_exact(4)) {
                for channel in 0..3 {
                    let expected = (old[channel] as f32 * 0.81).round().max(current[channel] as f32);
                    assert!((expected - pixel[channel] as f32).abs() <= 1.);
                    visible_trail |= pixel[channel].saturating_sub(current[channel]) > 10;
                }
            }
        }
        if let Some(dir) = &output {
            image::save_buffer(dir.join(format!("frame-{i:03}.png")), &image, w, h, image::ColorType::Rgba8).unwrap();
        }
        previous = image;
    }
    assert!(visible_trail);
    assert_eq!(compare_frames(&previous, &still).max_abs_diff, 0);

    // Simulate a 100 ms turn followed by a stop, with the same motion and
    // level 7 coefficient at 10,000 FPS. Only read back the comparison frames.
    let mut before = None;
    for timed in [false, true] {
        let mut clock = crate::post_process::PhosphorClock::default();
        let mut frame = FrameExtras::default();
        frame.motion_retention = Some(0.);
        frame.set_world_fxaa(false);
        let noon = Some(LightmapParams::overworld_noon(0.5));
        for i in 0..=4500 {
            let camera = Camera {
                pos: DVec3::new(0., 74., -10.),
                yaw: 1.32 + 0.25 * (i.min(1000) as f32 / 1000.),
                pitch: -0.32, fov_deg: 70.,
            };
            if i > 0 {
                frame.motion_retention = Some(if timed { clock.advance(0.90, 0.0001) } else { 0.90 });
            }
            if i == 1000 || i == 4500 {
                let image = gpu.render_to_rgba_vk_fast(&camera, &frame, atlas, noon, [1., 1.], &[]).unwrap().1;
                let label = match (timed, i) {
                    (false, _) => "uncapped-before",
                    (true, 1000) => "uncapped-after",
                    _ => "uncapped-stopped",
                };
                if let Some(dir) = &output {
                    image::save_buffer(dir.join(format!("{label}.png")), &image, w, h, image::ColorType::Rgba8).unwrap();
                }
                if !timed {
                    before = Some(image);
                    break;
                }
                if i == 1000 {
                    assert!(compare_frames(&image, before.as_ref().unwrap()).max_abs_diff > 30);
                } else {
                    let clean = render(&mut gpu, 30, None);
                    assert_eq!(compare_frames(&image, &clean).max_abs_diff, 0);
                }
            } else {
                gpu.render_offscreen_vk_fast(&camera, &frame, atlas, noon, [1., 1.], &[]);
            }
        }
    }
}

/// Render the shipped guest skin from two angles, optionally dumping a sequence
/// for inspection without logging into a server.
#[test]
#[ignore = "requires client.zip and a GPU"]
fn preview_player_cosmetics() {
    use valkyria_models::{armor_layers, biped, cosmetics, mobs::player};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &root.join("client.zip"), &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let skin = image::open(root.join("branding/guest.png")).unwrap().into_rgba8().into_raw();
    let (width, height) = (960,720);
    let mut gpu = GpuState::new_offscreen(width,height,&resources);
    let cam = Camera { pos: DVec3::new(0.,1.14,3.55), yaw: -std::f32::consts::FRAC_PI_2,
        pitch: -0.056, fov_deg: 39. };
    let dir = std::env::var_os("VALK_COSMETIC_FRAMES").map(std::path::PathBuf::from);
    for frame in 0..if dir.is_some() {90} else {1} {
        let mut extras = FrameExtras::default();
        extras.fog_override = Some(([0.025,0.022,0.05], 16., 40.));
        if frame == 0 {
            extras.custom_skin_rgba = Some(skin.clone());
            extras.custom_cape_rgba = Some(cosmetics::valk_cape());
        }
        let time = frame as f32 / 30.;
        for (x,yaw) in [(0.66,-28.),(-0.66,139.)] {
            let pos = [x,0.,0.];
            let anim = biped::PlayerAnimState { age_in_ticks: time*20., body_yaw_deg: yaw,
                head_yaw_deg: yaw, ..Default::default() };
            let (mut v,mut ix) = (vec![],vec![]);
            player::build_player_mesh(pos,&player::PlayerAnimState::from(anim),&mut v,&mut ix);
            cosmetics::extrude_skin(&mut v,&mut ix,144,&skin,0.7);
            assert!(v.len()>288);
            extras.lit_entity_batches.push(LitEntityBatch::opaque(
                EntityBatchTexture::Extra(ExtraEntityTexture::CustomPlayerSkin),v,ix,15,15));
            let (mut v,mut ix) = (vec![],vec![]);
            let state=armor_layers::CapePhysicsState::at_position([x as f64,0.,0.],yaw);
            armor_layers::build_wavy_cape_mesh(pos,&anim,&state,1.,0.6,&mut v,&mut ix);
            extras.lit_entity_batches.push(LitEntityBatch::opaque(
                EntityBatchTexture::Extra(ExtraEntityTexture::CustomCape),v,ix,15,15));
        }
        let (_, rgba) = gpu.render_to_rgba(&cam,&extras,&resources.block_atlas,
            Some(LightmapParams::overworld_noon(0.5)), [1.,1.], &[]).unwrap();
        assert!(rgba.chunks_exact(4).any(|p| p[0]>160));
        if let Some(output) = &dir {
            image::save_buffer(output.join(format!("frame-{frame:03}.png")),
                &rgba,width,height,image::ColorType::Rgba8).unwrap();
        }
    }
}

#[test]
#[ignore = "offscreen comparison, requires Vulkan and client.zip"]
fn benchmark_motion_trails() {
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = &resources.block_atlas;
    let world = ClientWorld::generate_showcase(2);
    let mut gpu = GpuState::new_offscreen(1920, 1080, &resources);
    let opts = MesherOptions {
        fancy_leaves: true, ao_enabled: true, block_alternatives: false, greedy_enabled: true,
    };
    for &cp in world.chunks.keys() {
        let mesh = mesher::mesh_chunk_with_settings(&world, cp, atlas, None, opts);
        gpu.upload_chunk(cp, &mesh);
    }
    let mut cam = Camera {
        pos: DVec3::new(0., 74., -10.), yaw: 1.57, pitch: -0.32, fov_deg: 70.,
    };
    for (native, weight) in [(true, None), (false, Some(0.85)), (true, Some(0.85))] {
        let mut frame = FrameExtras::default();
        frame.motion_retention = weight;
        frame.set_world_fxaa(false);
        let mut runs = Vec::new();
        for _ in 0..6 {
            let start = Instant::now();
            for i in 0..120 {
                cam.yaw = 1.57 + 0.4 * (i as f32 * 0.05236).sin();
                if native {
                    gpu.render_offscreen_vk_fast(&cam, &frame, atlas, None, [1.;2], &[]);
                } else {
                    gpu.render(&cam, &frame, atlas, None, [1.;2], &[], None);
                }
            }
            if native {
                gpu.vk_fast.as_ref().unwrap().wait_idle();
            } else {
                let _ = gpu.device.poll(wgpu::Maintain::Wait);
            }
            runs.push(start.elapsed().as_secs_f64() * 1e6 / 120.);
        }
        runs[1..].sort_by(f64::total_cmp);
        eprintln!("1080p native={native} retention={weight:?}: median {:.1} us/frame", runs[3]);
    }
}

#[test]
#[ignore = "local animated player CPU benchmark"]
fn benchmark_cosmetic_geometry() {
    use valkyria_models::{armor_layers, biped, cosmetics, mobs::player};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let skin = image::open(root.join("branding/guest.png")).unwrap().into_rgba8().into_raw();
    let mask = cosmetics::SkinMask::from_rgba(&skin).unwrap();
    let state = armor_layers::CapePhysicsState::at_position([0.;3], 0.);
    for mode in ["skin", "cape"] {
        let (mut v,mut ix) = (Vec::new(),Vec::new());
        let mut runs=Vec::new();
        for _ in 0..6 {
            let start=Instant::now();
            for i in 0..1200 {
                v.clear();
                ix.clear();
                let anim=biped::PlayerAnimState{ age_in_ticks: i as f32 * 0.3, ..Default::default() };
                if mode=="skin" {
                    player::build_player_mesh([0.;3],&player::PlayerAnimState::from(anim),&mut v,&mut ix);
                    cosmetics::extrude_mask(&mut v,&mut ix,144,&mask,0.7);
                } else {
                    armor_layers::build_wavy_cape_mesh([0.;3],&anim,&state,1.,0.6,&mut v,&mut ix);
                }
                std::hint::black_box((&v,&ix));
            }
            runs.push(start.elapsed().as_secs_f64()*1e6/1200.);
        }
        runs[1..].sort_by(f64::total_cmp);
        eprintln!("{mode} {:.2} us/player ({} vertices)",runs[3],v.len());
    }
}
