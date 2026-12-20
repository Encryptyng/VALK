use super::*;

#[test]
fn moving_panorama_survives_dimension_changes_skin_and_head_uploads() {
    use valkyria_assets::block_icons::{bake_player_head, head_tile_origin, BLOCK_ICON_TILE_SIZE};
    use std::sync::Arc;
    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    if !jar.exists() { return; }
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let atlas = &resources.block_atlas;
    let icons = &snapshot.block_icon_atlas;
    let (w,h) = (icons.texture.width,icons.texture.height);
    let (x,y) = head_tile_origin(w,h,0).unwrap();
    assert!(icons.uvs.values().all(|uv| uv[3] <= y as f32 / h as f32));
    let mut gpu = GpuState::new_offscreen(320,180,&resources);
    if gpu.vk_fast.is_none() { return; }
    let mut ex = FrameExtras::default();
    let mut sky = Arc::new(valkyria_assets::RgbaTexture {
        width:64, height:32, rgba:[230,17,121,255].repeat(64*32),
    });
    let lm = [0.03125,0.96875];
    // Turning the camera enables the world resolve pass. Its cached descriptor sets
    // must still point at the same color/depth targets after dynamic texture eviction.

    for frame in 0..96 {
        ex.clear_for_reuse();
        if frame%8 == 0 { gpu.begin_world(); }
        if frame%8 == 4 {
            let glint = gpu.glint_tex_bg.vk_handle();
            gpu.vk_fast.as_mut().unwrap().invalidate_texture_descriptors(glint.view,glint.sampler);
        }
        if frame%8 < 6 { ex.world_blur = 148 | (128 << 8); }
        let cam = Camera { pos: DVec3::new(frame as f64 * 2.5, 76., -54.), yaw:frame as f32*0.19,
            pitch:(frame as f32 * 0.1).sin(), fov_deg:85. };
        let skin = [14,220,25,255].repeat(64*64);
        ex.keyed_skin_uploads.push((frame,skin.clone()));
        ex.head_tile_uploads.push((0,bake_player_head(&skin).unwrap()));
        let mut batch = valkyria_ui::ScreenDrawBatches::default();
        let uv = [x as f32/w as f32,y as f32/h as f32,(x+BLOCK_ICON_TILE_SIZE) as f32/w as f32,
            (y+BLOCK_ICON_TILE_SIZE) as f32/h as f32];
        batch.batch_mut(valkyria_ui::ScreenTexture::BlockIconAtlas)
            .push_textured_rect(0.,0.,48.,48.,uv,[1.;4]);
        ex.post_doll_batches=Some(batch);
        if frame%8 != 6 {
            valkyria_particles::sky_mesh::build_end_skybox_mesh(cam.pos.as_vec3().to_array(),
                &mut ex.end_sky_verts,&mut ex.end_sky_indices);
        }
        let custom = frame%8 < 6;
        if custom {
            if frame%16 == 0 {
                let red = if frame%32 == 0 { 230 } else { 190 };
                sky = Arc::new(valkyria_assets::RgbaTexture {
                    width: 64, height: 32, rgba: [red,17,121,255].repeat(64*32),
                });
            }
            for v in &mut ex.end_sky_verts { v.color = [1.,0.,1.,2.]; }
            ex.panorama = Some(sky.clone());
        }
        let (_,img) = gpu.render_to_rgba_vk_fast(&cam,&ex,atlas,None,lm,&[]).unwrap();
        let center=&img[(90*320+160)*4..][..4];
        assert_eq!(center[0]>180 && center[1]<40 && center[2]>85,custom,"frame {frame}: {center:?}");
        if custom {
            assert!(center[0].abs_diff(sky.rgba[0]) <= 1, "stale sky at {frame}: {center:?}");
        }
        assert!(img.chunks_exact(4).take(320*48).any(|p| p[1]>75 && p[0]<35),"head tile missing");
        if frame%4==0 || !custom {
            let (_,reference)=gpu.render_to_rgba(&cam,&ex,atlas,None,lm,&[]).unwrap();
            assert!(compare_frames(&img,&reference).max_abs_diff<=2,"frame {frame}");
        }
    }
}

// Exercise actual presentation and in-flight descriptors without serializing every frame
// for readback. The pixel test above covers the displayed colors.
#[cfg(windows)]
#[test]
#[ignore = "Requires client.zip and a Windows Vulkan desktop"]
fn windowed_panorama_motion_blur_world_transfers() {
    use std::sync::Arc;
    use winit::{event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows, window::Window};

    let jar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client.zip");
    let snapshot = valkyria_assets::reload_snapshot::build_resource_reload_snapshot(
        &jar, &[], None, "en_US", 4,
    ).unwrap();
    let resources = RenderResources::from_reload_snapshot(&snapshot, None);
    let events = EventLoop::builder().with_any_thread(true).build().unwrap();
    #[allow(deprecated)]
    let window = events.create_window(Window::default_attributes()
        .with_visible(false)
        .with_inner_size(winit::dpi::PhysicalSize::new(1280, 720))).unwrap();
    let mut gpu = GpuState::new(Arc::new(window), &resources);
    let vk = gpu.vk_fast.as_ref().expect("requires Vulkan Fast");
    assert!(vk.has_swapchain());
    eprintln!("Testing {}", vk.present_mode_label());

    let skies = [230, 190].map(|red| Arc::new(valkyria_assets::RgbaTexture {
        width: 2048, height: 1024, rgba: [red,17,121,255].repeat(2048*1024),
    }));
    let mut ex = FrameExtras::default();
    for frame in 0..2048 {
        ex.clear_for_reuse();
        let phase = frame % 64;
        if phase == 0 { gpu.begin_world(); }
        let camera = Camera {
            pos: DVec3::new(frame as f64 * 0.25, 76., -54.),
            yaw: frame as f32 * 0.05, pitch: (frame as f32 * 0.01).sin(), fov_deg: 85.,
        };
        if phase >= 2 {
            ex.panorama = Some(skies[(frame / 128) % 2].clone());
            valkyria_particles::sky_mesh::build_end_skybox_mesh(camera.pos.as_vec3().to_array(),
                &mut ex.end_sky_verts, &mut ex.end_sky_indices);
            for v in &mut ex.end_sky_verts { v.color = [1.,0.,1.,2.]; }
            if phase % 7 != 0 { ex.world_blur = 148 | (128 << 8); }
        }
        if phase < 16 {
            ex.keyed_skin_uploads.push((frame as u64, [14,220,25,255].repeat(64*64)));
        }
        if phase == 32 {
            let glint = gpu.glint_tex_bg.vk_handle();
            gpu.vk_fast.as_mut().unwrap().invalidate_texture_descriptors(glint.view,glint.sampler);
        }
        gpu.render(&camera, &ex, &resources.block_atlas, None, [0.03125,0.96875], &[], None);
        assert!(!gpu.lost_device(), "device lost at frame {frame}");
    }
    gpu.vk_fast.as_ref().unwrap().wait_idle();
    assert!(!gpu.lost_device());
}
