//! F3 diagnostics and debug overlay geometry.

use crate::session::GameSession;
use crate::session::f3_snbt::{decode_blockstate_properties_189, detect_ram_usage_mb};
use valkyria_mesher::smooth_light::SmoothLightSource;
use valkyria_nbt::item_name;
use valkyria_ui::debug_and_widgets::{
    DEBUG_LINE_HEIGHT, DebugOverlayState, F3_LINE_BG_COLOR, F3_TEXT_COLOR, TargetedBlockInfo, format_debug_left_lines,
    format_debug_left_lines_reduced, format_debug_right_lines, format_debug_right_lines_reduced,
};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches, ScreenTexture, UiDrawList, measure_text};
use valkyria_world::{BlockHit, ClientWorld, blocks};
use std::sync::Arc;

impl GameSession {
    #[allow(clippy::too_many_arguments)]
    pub fn format_f3_debug_lines(
        &self,
        world: &ClientWorld,
        resolution: ScaledResolution,
        fps: f32,
        yaw_deg: f32,
        pitch_deg: f32,
        block_hit: Option<&BlockHit>,
        options_reduced_debug: bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut debug_overlay = DebugOverlayState::default();
        // Exact `GuiOverlayDebug.java:95, 125` + `ClientBrandRetriever.java:5`: `"vanilla"` brand
        debug_overlay.version = "Minecraft 1.8.9 (1.8.9/Muninn)".to_owned();
        debug_overlay.reduced_debug = self.server_reduced_debug || options_reduced_debug;
        debug_overlay.display_width = resolution.display_width;
        debug_overlay.display_height = resolution.display_height;
        debug_overlay.fps = fps.round().max(0.0) as u32;
        // Exact `Minecraft.java:911-915`: live clouds (`off` / `fast-clouds` / `fancy-clouds`) + VBO
        let cloud_label = if !self.clouds_enabled {
            ""
        } else if self.fancy_clouds {
            " fancy-clouds"
        } else {
            " fast-clouds"
        };
        debug_overlay.fps_limit_label = format!("inf{cloud_label} vbo");
        debug_overlay.render_distance = self.last_render_distance;
        debug_overlay.visible_chunks = world.chunks.len() as u32;
        debug_overlay.total_chunks = world.chunks.len() as u32;
        debug_overlay.rendered_entities = self.entities.len() as u32;
        debug_overlay.total_entities = self.entities.len() as u32;
        debug_overlay.set_player_position(self.physics.pos_x, self.physics.pos_y, self.physics.pos_z);
        debug_overlay.yaw = yaw_deg;
        debug_overlay.pitch = pitch_deg;
        let block_x = self.physics.pos_x.floor() as i32;
        let block_y = self.physics.pos_y.floor().clamp(0.0, 255.0) as i32;
        let block_z = self.physics.pos_z.floor() as i32;
        let (block_light, sky_light) = world.get_light(block_x, block_y, block_z);
        debug_overlay.light_sky = sky_light;
        debug_overlay.light_block = block_light;
        debug_overlay.light_total = sky_light.max(block_light);
        debug_overlay.day_count = (self.time_of_day.max(0) as u64) / 24_000;
        // Exact vanilla 1.8.9 `DifficultyInstance.calculateAdditionalDifficulty` (`DifficultyInstance.java:29-55`,
        // `GuiOverlayDebug.java:163-171`): Peaceful -> 0.0; otherwise difficulty_id * (0.75 + worldFactor + moonFactor).
        debug_overlay.local_difficulty = if self.difficulty == 0 {
            0.0
        } else {
            const MOON_PHASE_FACTORS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
            let world_time = self.time_of_day.max(0) as f32;
            let world_factor = ((world_time - 72_000.0) / 1_440_000.0).clamp(0.0, 1.0) * 0.25;
            let moon_factor = MOON_PHASE_FACTORS[(debug_overlay.day_count % 8) as usize];
            let mut local = (moon_factor * 0.25).clamp(0.0, world_factor);
            if self.difficulty == 1 {
                local *= 0.5;
            }
            (self.difficulty.min(3) as f32) * (0.75 + world_factor + local)
        };
        debug_overlay.biome = valkyria_world::biomes::biome_info(world.get_biome_id(block_x, block_z))
            .name
            .to_owned();
        let (adapter, backend) = valkyria_render::hardware::window_gpu().unwrap_or(("Unknown GPU", "wgpu"));
        debug_overlay.gpu_adapter = adapter.to_owned();
        debug_overlay.gpu_backend = backend.to_owned();
        let platform = match std::env::consts::OS {
            "macos" => "macOS",
            "linux" => "Linux",
            "windows" => "Windows",
            other => other,
        };
        debug_overlay.os_info = format!("{platform} {} (Rust native)", std::env::consts::ARCH);
        debug_overlay.cpu_info = self.cpu_brand.clone();
        let (ram_used, ram_total) = detect_ram_usage_mb();
        debug_overlay.ram_used_mb = ram_used;
        debug_overlay.ram_total_mb = ram_total;
        #[cfg(windows)]
        {
            debug_overlay.ram_limit_mb = valkyria_launcher::ram::active_limit_mib();
        }
        if let Some(hit) = block_hit {
            let st = world.get_block(hit.pos.x, hit.pos.y, hit.pos.z);
            let block_id = blocks::block_id(st);
            let meta = blocks::meta(st);
            let props = decode_blockstate_properties_189(world, hit.pos.x, hit.pos.y, hit.pos.z, block_id, meta);
            debug_overlay.targeted_block = Some(TargetedBlockInfo::new(
                [hit.pos.x, hit.pos.y, hit.pos.z],
                format!("minecraft:{}", item_name(block_id as i16)),
                props,
            ));
        }

        let mut left_lines = if debug_overlay.reduced_debug {
            format_debug_left_lines_reduced(&debug_overlay)
        } else {
            format_debug_left_lines(&debug_overlay)
        };
        let right_lines = if debug_overlay.reduced_debug {
            format_debug_right_lines_reduced(&debug_overlay, resolution)
        } else {
            format_debug_right_lines(&debug_overlay, resolution)
        };

        // Exact `GuiOverlayDebug.java:99-100, 129-130`:
        // Line 4: `"P: <active_particles>. T: All: <loaded_entities>"`
        // Line 5: `"MultiplayerChunkCache: <chunks>, <chunks>"`
        let active_particles = self.particles.len() + self.vanilla_particles.len();
        let p_line = format!("P: {active_particles}. T: All: {}", debug_overlay.total_entities);
        let cache_line = format!("MultiplayerChunkCache: {}, {}", world.chunks.len(), world.chunks.len());
        let insert_at = 4.min(left_lines.len());
        left_lines.insert(insert_at, cache_line);
        left_lines.insert(insert_at, p_line);

        (left_lines, right_lines)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_f3_overlay_cached(
        &self,
        world: &ClientWorld,
        resolution: ScaledResolution,
        fps: f32,
        yaw_deg: f32,
        pitch_deg: f32,
        block_hit: Option<&BlockHit>,
        options_reduced_debug: bool,
    ) -> (u64, Arc<ScreenDrawBatches>) {
        if resolution.scale_factor == 0 || resolution.scaled_width == 0 || resolution.scaled_height == 0 {
            return (0, Arc::new(ScreenDrawBatches::new()));
        }
        let key = (
            resolution.display_width,
            resolution.display_height,
            resolution.scale_factor,
            block_hit.map(|b| b.pos),
            options_reduced_debug,
            valkyria_ui::quad::force_unicode_font(),
        );
        {
            let cache = self.caches.f3_overlay.borrow();
            if cache.key == Some(key)
                && cache.version != 0
                && cache
                    .last_built
                    .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(50))
            {
                return (cache.version, Arc::clone(&cache.batches));
            }
        }
        let mut out = ScreenDrawBatches::new();
        let (left_lines, right_lines) =
            self.format_f3_debug_lines(world, resolution, fps, yaw_deg, pitch_deg, block_hit, options_reduced_debug);
        let gui_width = resolution.scaled_width as i32;
        let gui_scale = resolution.scale_factor as f32;
        let mut solid_bars = UiDrawList::with_capacity(left_lines.len() + right_lines.len());
        let mut font_glyphs = UiDrawList::with_capacity(512);

        for (idx, line) in left_lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let text_w = measure_text(1.0, line).ceil() as i32;
            let line_y = 2 + DEBUG_LINE_HEIGHT * (idx as i32);
            solid_bars.push_rect(
                gui_scale,
                ((line_y - 1) as f32) * gui_scale,
                ((text_w + 2) as f32) * gui_scale,
                (DEBUG_LINE_HEIGHT as f32) * gui_scale,
                F3_LINE_BG_COLOR,
            );
            font_glyphs.push_text(2.0 * gui_scale, (line_y as f32) * gui_scale, gui_scale, line, F3_TEXT_COLOR, false);
        }

        for (idx, line) in right_lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let text_w = measure_text(1.0, line).ceil() as i32;
            let text_x = gui_width - 2 - text_w;
            let line_y = 2 + DEBUG_LINE_HEIGHT * (idx as i32);
            solid_bars.push_rect(
                ((text_x - 1) as f32) * gui_scale,
                ((line_y - 1) as f32) * gui_scale,
                ((text_w + 2) as f32) * gui_scale,
                (DEBUG_LINE_HEIGHT as f32) * gui_scale,
                F3_LINE_BG_COLOR,
            );
            font_glyphs.push_text((text_x as f32) * gui_scale, (line_y as f32) * gui_scale, gui_scale, line, F3_TEXT_COLOR, false);
        }

        out.push(ScreenTexture::Solid, solid_bars);
        out.push(ScreenTexture::FontAscii, font_glyphs);
        out.prune_empty();
        let arc = Arc::new(out);
        let ver = {
            let mut cache = self.caches.f3_overlay.borrow_mut();
            cache.last_built = Some(std::time::Instant::now());
            cache.key = Some(key);
            cache.version = cache.version.wrapping_add(1).max(1);
            cache.batches = Arc::clone(&arc);
            cache.version
        };
        (ver, arc)
    }
}
