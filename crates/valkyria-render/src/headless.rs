//! Zero-window offscreen `wgpu` visual regression renderer, pixel invariant analyzer,
//! and labeled PNG contact-sheet stitcher for Project Valkyria.
//!
//! Renders through 100% of the exact same 6 GPU passes, shaders, lightmap, mipmaps,
//! paper doll, enchantment glint, and UI pipelines as the live window, without creating
//! a `winit` event loop or visible OS window (~8ms/frame on RTX 5080).

use std::path::Path;
use std::sync::Arc;

use glam::DVec3;
use valkyria_assets::BlockAtlas;
use valkyria_core::ChunkPos;
use valkyria_mesher::BakedBlockCache;
use valkyria_world::ClientWorld;

use crate::client_extras::encode_rgba_png;
use crate::{
    BiomeColormapBuffers, Camera, ChunkMeshData, FrameExtras, GpuState, LightmapParams,
    MesherOptions, RenderResources, RenderStats, biome_colormaps_to_buffers,
    mc_yaw_pitch_to_camera, mesh_chunk_with_colormaps, sync_font_metrics_from_resources,
};

/// Automated visual health metrics extracted from a rendered `RGBA8` framebuffer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameInvariants {
    pub width: u32,
    pub height: u32,
    pub mean_rgb: [f32; 3],
    pub luminance_stddev: f32,
    pub black_pixel_ratio: f32,
    /// Number of 4×4 blocks exhibiting vanilla missing-texture magenta/black checkerboard (`#F800F8`/`#FF00FF` + `#000000`).
    pub missingno_block_count: u32,
}

/// Pairwise pixel comparison metrics between two identically sized `RGBA8` frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameDiffMetrics {
    pub mse: f64,
    pub psnr_db: f64,
    pub max_abs_diff: u8,
    /// Fraction (`0.0..=1.0`) of pixels where any RGB channel differs by `> 2`.
    pub diff_pixel_fraction: f64,
}

/// One labeled frame tile to embed into a visual regression contact sheet.
pub struct ContactSheetTile<'a> {
    pub label: &'a str,
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

/// Zero-window offscreen `wgpu` renderer backed by [`GpuState::new_offscreen`].
pub struct HeadlessRenderer {
    gpu: GpuState,
    block_atlas: Arc<BlockAtlas>,
    baked_models: Option<Arc<BakedBlockCache>>,
    biome_colormaps: Option<Arc<BiomeColormapBuffers>>,
}

impl HeadlessRenderer {
    /// Initialize a headless offscreen GPU renderer on the highest-performance Vulkan/DX12/Metal adapter.
    pub fn new(width: u32, height: u32, mut resources: RenderResources) -> Self {
        let gpu = GpuState::new_offscreen(width, height, &resources);
        sync_font_metrics_from_resources(&resources);
        let biome_colormaps = resources
            .biome_colormaps
            .as_ref()
            .and_then(biome_colormaps_to_buffers)
            .map(Arc::new);
        let baked_models = resources.baked_models.take().map(Arc::new);
        let block_atlas = Arc::new(resources.block_atlas);
        Self {
            gpu,
            block_atlas,
            baked_models,
            biome_colormaps,
        }
    }

    pub fn set_biome_colormaps(&mut self, colormaps: Option<Arc<BiomeColormapBuffers>>) {
        self.biome_colormaps = colormaps;
    }

    /// Configure the world's minimum vertical chunk-section Y coordinate (`0` for 1.8.9 `Y = 0..256`,
    /// `-4` for modern `Y = -64..320` Overworld).
    pub fn set_world_min_section_y(&mut self, min_sy: i32) {
        self.gpu.set_world_min_section_y(min_sy);
    }

    /// Pin the shader/glint/obfuscation clock to a deterministic millisecond timestamp
    /// (defaults to `Some(0)` in `HeadlessRenderer::new` for bit-exact regression diffs).
    pub fn set_fixed_time_ms(&mut self, ms: Option<u64>) {
        self.gpu.fixed_elapsed_ms = ms;
    }

    pub fn adapter_name(&self) -> &str {
        &self.gpu.adapter_name
    }

    pub fn backend_name(&self) -> &str {
        &self.gpu.backend_name
    }

    pub fn width(&self) -> u32 {
        self.gpu.config.width
    }

    pub fn height(&self) -> u32 {
        self.gpu.config.height
    }

    /// Upload a pre-meshed chunk column to the offscreen GPU.
    pub fn upload_chunk(&mut self, chunk_pos: ChunkPos, mesh: ChunkMeshData) {
        self.gpu.upload_chunk(chunk_pos, &mesh);
    }

    /// Mesh and upload all chunks currently loaded in `world` using the active atlas & baked models.
    pub fn mesh_and_upload_world(&mut self, world: &ClientWorld, mesh_options: MesherOptions) {
        self.gpu.clear_chunks();
        self.gpu.last_trans_sort_cam_pos = None;
        let coords: Vec<ChunkPos> = world.chunks.keys().copied().collect();
        for chunk_pos in coords {
            let mesh = mesh_chunk_with_colormaps(
                world,
                chunk_pos,
                &self.block_atlas,
                self.baked_models.as_deref(),
                mesh_options,
                self.biome_colormaps.as_deref(),
            );
            self.gpu.upload_chunk(chunk_pos, &mesh);
        }
    }

    /// Remove one unloaded chunk column from the offscreen GPU.
    pub fn remove_chunk(&mut self, chunk_pos: ChunkPos) {
        if self.gpu.remove_chunk(chunk_pos) {
            self.gpu.last_trans_sort_cam_pos = None;
        }
    }

    /// Incrementally sync unloaded and dirty chunks from `world` onto the offscreen GPU.
    ///
    /// Returns the number of chunks uploaded this call.
    pub fn sync_world_chunks(&mut self, world: &mut ClientWorld, mesh_options: MesherOptions) -> usize {
        for unloaded in world.take_unloaded_chunks() {
            if self.gpu.remove_chunk(unloaded) {
                self.gpu.last_trans_sort_cam_pos = None;
            }
        }
        let dirty = world.take_dirty_chunks();
        let mut uploaded = 0usize;
        for chunk_pos in dirty {
            if world.chunks.contains_key(&chunk_pos) {
                let mesh = mesh_chunk_with_colormaps(
                    world,
                    chunk_pos,
                    &self.block_atlas,
                    self.baked_models.as_deref(),
                    mesh_options,
                    self.biome_colormaps.as_deref(),
                );
                self.gpu.upload_chunk(chunk_pos, &mesh);
                uploaded += 1;
            } else if self.gpu.remove_chunk(chunk_pos) {
                self.gpu.last_trans_sort_cam_pos = None;
            }
        }
        uploaded
    }

    /// Remove all uploaded chunk GPU buffers.
    pub fn clear_chunks(&mut self) {
        self.gpu.clear_chunks();
        self.gpu.last_trans_sort_cam_pos = None;
    }

    /// Hot-reload ALL GPU textures (atlases, icons, 37 GUI screens, fonts, 32 mob skins,
    /// 100 extra entity textures incl. armor, environment, particles, glint) mid-run on the same GPU device!
    pub fn reload_all_resources(&mut self, mut resources: RenderResources) {
        self.gpu.reload_all_resources(&resources);
        if let Some(cm) = resources
            .biome_colormaps
            .as_ref()
            .and_then(biome_colormaps_to_buffers)
        {
            self.biome_colormaps = Some(Arc::new(cm));
        }
        if let Some(bm) = resources.baked_models.take() {
            self.baked_models = Some(Arc::new(bm));
        }
        self.block_atlas = Arc::new(resources.block_atlas);
    }

    /// Render one full frame through all 6 vanilla 1.8.9 passes and return tightly packed `RGBA8` bytes.
    #[allow(clippy::too_many_arguments)]
    pub fn render_rgba(
        &mut self,
        camera_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
        fov_deg: f32,
        frame_extras: &FrameExtras,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
    ) -> Result<(RenderStats, Vec<u8>), String> {
        let (yaw_rad, pitch_rad) = mc_yaw_pitch_to_camera(yaw_deg, pitch_deg);
        let camera = Camera {
            pos: DVec3::new(camera_pos[0], camera_pos[1], camera_pos[2]),
            yaw: yaw_rad,
            pitch: pitch_rad,
            fov_deg,
        };
        let atlas = Arc::clone(&self.block_atlas);
        self.gpu.render_to_rgba(
            &camera,
            frame_extras,
            &atlas,
            lightmap_override,
            entity_light_uv,
            crack_bounds,
        )
    }

    /// Render one frame through native raw Vulkan (`VkFastRenderer`) with pixel readback
    /// (for 1:1 `wgpu` vs `VkFast` pixel-parity tests).
    #[allow(clippy::too_many_arguments)]
    pub fn render_vk_fast_rgba(
        &mut self,
        camera_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
        fov_deg: f32,
        frame_extras: &FrameExtras,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
    ) -> Result<(RenderStats, Vec<u8>), String> {
        let (yaw_rad, pitch_rad) = mc_yaw_pitch_to_camera(yaw_deg, pitch_deg);
        let camera = Camera {
            pos: DVec3::new(camera_pos[0], camera_pos[1], camera_pos[2]),
            yaw: yaw_rad,
            pitch: pitch_rad,
            fov_deg,
        };
        let atlas = Arc::clone(&self.block_atlas);
        self.gpu.render_to_rgba_vk_fast(
            &camera,
            frame_extras,
            &atlas,
            lightmap_override,
            entity_light_uv,
            crack_bounds,
        )
    }

    /// Render one frame through native raw Vulkan (`VkFastRenderer`) WITHOUT CPU readback
    /// (for realistic RTX 5080 throughput & sub-phase benchmarking).
    #[allow(clippy::too_many_arguments)]
    pub fn render_vk_fast_bench(
        &mut self,
        camera_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
        fov_deg: f32,
        frame_extras: &FrameExtras,
        lightmap_override: Option<LightmapParams>,
        entity_light_uv: [f32; 2],
        crack_bounds: &[([f32; 6], u8)],
    ) -> RenderStats {
        let (yaw_rad, pitch_rad) = mc_yaw_pitch_to_camera(yaw_deg, pitch_deg);
        let camera = Camera {
            pos: DVec3::new(camera_pos[0], camera_pos[1], camera_pos[2]),
            yaw: yaw_rad,
            pitch: pitch_rad,
            fov_deg,
        };
        let atlas = Arc::clone(&self.block_atlas);
        self.gpu.render_offscreen_vk_fast(
            &camera,
            frame_extras,
            &atlas,
            lightmap_override,
            entity_light_uv,
            crack_bounds,
        )
    }

    pub fn has_vk_fast(&self) -> bool {
        self.gpu.vk_fast.is_some()
    }

    /// Resize the offscreen headless framebuffer (and active Vulkan shaderpack targets on next render).
    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(winit::dpi::PhysicalSize::new(width, height));
    }

    /// Install, hot-reload, or disable an OptiFine / Iris shaderpack on the headless Vulkan backend.
    pub fn set_shader_pack(
        &mut self,
        pack: Option<crate::shaderpack::CompiledShaderPack>,
    ) -> Result<(), String> {
        self.gpu.set_shader_pack(pack)
    }

    /// Returns `true` when an OptiFine / Iris shaderpack is actively loaded.
    pub fn has_shader_pack(&self) -> bool {
        self.gpu.has_shader_pack()
    }

    /// Returns the active OptiFine / Iris shaderpack name, or `None` when `Shaders: OFF`.
    pub fn active_shader_pack_name(&self) -> Option<&str> {
        self.gpu.active_shader_pack_name()
    }

    pub fn wait_vk_idle(&self) {
        if let Some(ref vk) = self.gpu.vk_fast {
            vk.wait_idle();
        }
    }

    /// Returns `(upload_us, cull_us, sync_us, wait_us, enc_sub_us, lit_draws, lit_tris, gpu_boxes)` from the last frame.
    pub fn last_gpu_perf_us(&self) -> (f64, f64, f64, f64, f64, u32, u32, u32) {
        let p = self.gpu.last_perf;
        (
            p.upload_ns as f64 / 1000.0,
            p.cull_ns as f64 / 1000.0,
            p.sync_ns as f64 / 1000.0,
            p.wait_ns as f64 / 1000.0,
            p.encode_submit_ns as f64 / 1000.0,
            p.lit_draws,
            p.lit_tris,
            p.gpu_boxes,
        )
    }
}

/// Analyze a rendered `RGBA8` frame for black screens, contrast, and vanilla MissingNo checkerboard blocks.
pub fn analyze_frame_invariants(rgba: &[u8], width: u32, height: u32) -> FrameInvariants {
    let px_count = (width as usize).saturating_mul(height as usize);
    if px_count == 0 || rgba.len() < px_count * 4 {
        return FrameInvariants {
            width,
            height,
            mean_rgb: [0.0; 3],
            luminance_stddev: 0.0,
            black_pixel_ratio: 1.0,
            missingno_block_count: 0,
        };
    }

    let mut sum_rgb = [0.0f64; 3];
    let mut sum_lum = 0.0f64;
    let mut sum_lum_sq = 0.0f64;
    let mut black_px = 0usize;

    for chunk in rgba[..px_count * 4].chunks_exact(4) {
        let r = f64::from(chunk[0]);
        let g = f64::from(chunk[1]);
        let b = f64::from(chunk[2]);
        sum_rgb[0] += r;
        sum_rgb[1] += g;
        sum_rgb[2] += b;
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        sum_lum += lum;
        sum_lum_sq += lum * lum;
        if chunk[0] <= 2 && chunk[1] <= 2 && chunk[2] <= 2 {
            black_px += 1;
        }
    }

    let n = px_count as f64;
    let mean_lum = sum_lum / n;
    let var_lum = (sum_lum_sq / n - mean_lum * mean_lum).max(0.0);

    // Scan non-overlapping 4x4 blocks for vanilla missing-texture signature:
    // high magenta (#F800F8 / #FF00FF -> R>=235, G<=20, B>=235) adjacent to pure black (R<=10, G<=10, B<=10).
    let mut missingno_block_count = 0u32;
    let w = width as usize;
    let h = height as usize;
    let mut by = 0usize;
    while by + 4 <= h {
        let mut bx = 0usize;
        while bx + 4 <= w {
            let mut mag = 0u32;
            let mut blk = 0u32;
            for dy in 0..4 {
                for dx in 0..4 {
                    let off = ((by + dy) * w + (bx + dx)) * 4;
                    let r = rgba[off];
                    let g = rgba[off + 1];
                    let b = rgba[off + 2];
                    if r >= 235 && g <= 20 && b >= 235 {
                        mag += 1;
                    } else if r <= 10 && g <= 10 && b <= 10 {
                        blk += 1;
                    }
                }
            }
            if mag >= 4 && blk >= 4 && (mag + blk) >= 12 {
                missingno_block_count += 1;
            }
            bx += 4;
        }
        by += 4;
    }

    FrameInvariants {
        width,
        height,
        mean_rgb: [
            (sum_rgb[0] / n) as f32,
            (sum_rgb[1] / n) as f32,
            (sum_rgb[2] / n) as f32,
        ],
        luminance_stddev: var_lum.sqrt() as f32,
        black_pixel_ratio: (black_px as f32) / (px_count as f32),
        missingno_block_count,
    }
}

/// Compute MSE, PSNR (dB), max channel delta, and >2/255 differing pixel fraction between two RGBA frames.
pub fn compare_frames(a: &[u8], b: &[u8]) -> FrameDiffMetrics {
    let len = a.len().min(b.len());
    let px_count = len / 4;
    if px_count == 0 {
        return FrameDiffMetrics {
            mse: 0.0,
            psnr_db: f64::INFINITY,
            max_abs_diff: 0,
            diff_pixel_fraction: 0.0,
        };
    }

    let mut sq_sum = 0.0f64;
    let mut max_diff = 0u8;
    let mut diff_px = 0usize;
    for (pa, pb) in a[..px_count * 4]
        .chunks_exact(4)
        .zip(b[..px_count * 4].chunks_exact(4))
    {
        let dr = pa[0].abs_diff(pb[0]);
        let dg = pa[1].abs_diff(pb[1]);
        let db = pa[2].abs_diff(pb[2]);
        let m = dr.max(dg).max(db);
        if m > max_diff {
            max_diff = m;
        }
        if m > 2 {
            diff_px += 1;
        }
        sq_sum += f64::from(dr) * f64::from(dr)
            + f64::from(dg) * f64::from(dg)
            + f64::from(db) * f64::from(db);
    }

    let mse = sq_sum / (px_count as f64 * 3.0);
    let psnr_db = if mse <= 1e-12 {
        f64::INFINITY
    } else {
        10.0 * ((255.0 * 255.0) / mse).log10()
    };
    FrameDiffMetrics {
        mse,
        psnr_db,
        max_abs_diff: max_diff,
        diff_pixel_fraction: (diff_px as f64) / (px_count as f64),
    }
}

/// Stitch multiple RGBA8 frames into one labeled PNG contact sheet (`cols` columns wide).
pub fn stitch_contact_sheet_png(
    tiles: &[ContactSheetTile<'_>],
    cols: u32,
    out_path: &Path,
) -> Result<(), String> {
    if tiles.is_empty() {
        return Err("cannot stitch empty contact sheet".to_string());
    }
    let cols = cols.max(1).min(tiles.len() as u32);
    let rows = (tiles.len() as u32).div_ceil(cols);
    let tile_w = tiles.iter().map(|t| t.width).max().unwrap_or(1);
    let tile_h = tiles.iter().map(|t| t.height).max().unwrap_or(1);
    let header_h = 22u32;
    let pad = 4u32;
    let cell_w = tile_w + pad * 2;
    let cell_h = tile_h + header_h + pad * 2;
    let sheet_w = cell_w * cols;
    let sheet_h = cell_h * rows;

    let mut out = vec![24u8; (sheet_w as usize) * (sheet_h as usize) * 4];
    for p in out.chunks_exact_mut(4) {
        p[0] = 24;
        p[1] = 26;
        p[2] = 32;
        p[3] = 255;
    }

    for (idx, tile) in tiles.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let ox = col * cell_w + pad;
        let oy = row * cell_h + pad;

        // Draw dark title bar above tile
        for y in oy..(oy + header_h) {
            for x in ox..(ox + tile_w) {
                let off = ((y * sheet_w + x) * 4) as usize;
                out[off..off + 4].copy_from_slice(&[14, 16, 22, 255]);
            }
        }
        draw_mini_label(&mut out, sheet_w, sheet_h, ox + 6, oy + 6, tile.label);

        // Blit tile RGBA below header bar
        let dst_y0 = oy + header_h;
        let copy_w = tile.width.min(tile_w) as usize;
        let copy_h = tile.height.min(tile_h) as usize;
        for y in 0..copy_h {
            let src_off = y * (tile.width as usize) * 4;
            let dst_off = (((dst_y0 as usize + y) * (sheet_w as usize)) + ox as usize) * 4;
            let row_bytes = copy_w * 4;
            if src_off + row_bytes <= tile.rgba.len() && dst_off + row_bytes <= out.len() {
                out[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&tile.rgba[src_off..src_off + row_bytes]);
            }
        }
    }

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }
    let png_bytes = encode_rgba_png(sheet_w, sheet_h, &out)
        .map_err(|e| format!("encode contact sheet PNG: {e}"))?;
    std::fs::write(out_path, png_bytes)
        .map_err(|e| format!("save contact sheet {:?}: {e}", out_path))
}

/// Minimal 5×7 uppercase bitmap font renderer for crisp contact-sheet headers without external fonts.
fn draw_mini_label(buf: &mut [u8], w: u32, h: u32, x0: u32, y0: u32, text: &str) {
    let mut cx = x0;
    for ch in text.chars() {
        let rows = mini_glyph_5x7(ch.to_ascii_uppercase());
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if (bits & (1 << (4 - rx))) != 0 {
                    let px = cx + rx;
                    let py = y0 + ry as u32;
                    if px < w && py < h {
                        let off = ((py * w + px) * 4) as usize;
                        buf[off..off + 4].copy_from_slice(&[240, 244, 250, 255]);
                    }
                }
            }
        }
        cx += 6;
    }
}

fn mini_glyph_5x7(c: char) -> [u8; 7] {
    match c {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_invariants_detects_missingno_and_psnr_matches_exact() {
        let w = 16u32;
        let h = 16u32;
        let mut img = vec![0u8; (w * h * 4) as usize];
        // Paint a 16x16 vanilla MissingNo checkerboard (2x2 quadrants of 8x8 magenta & black)
        for y in 0..h {
            for x in 0..w {
                let mag = ((x / 8) + (y / 8)) % 2 == 0;
                let off = ((y * w + x) * 4) as usize;
                let px = if mag {
                    [248, 0, 248, 255]
                } else {
                    [0, 0, 0, 255]
                };
                img[off..off + 4].copy_from_slice(&px);
            }
        }
        // Create 4x4 fine checkerboard in top-left 8x8 to trigger 4x4 detector
        for y in 0..8 {
            for x in 0..8 {
                let mag = ((x / 2) + (y / 2)) % 2 == 0;
                let off = ((y * w + x) * 4) as usize;
                let px = if mag {
                    [248, 0, 248, 255]
                } else {
                    [0, 0, 0, 255]
                };
                img[off..off + 4].copy_from_slice(&px);
            }
        }
        let inv = analyze_frame_invariants(&img, w, h);
        assert!(inv.missingno_block_count >= 4);
        assert!(inv.luminance_stddev > 20.0);

        let same = compare_frames(&img, &img);
        assert_eq!(same.mse, 0.0);
        assert_eq!(same.max_abs_diff, 0);
        assert!(same.psnr_db.is_infinite());
    }
}
