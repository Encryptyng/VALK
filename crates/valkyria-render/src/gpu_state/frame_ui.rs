//! Pre-HUD, vanilla HUD, overlays, screens and above-player tooltips in draw order.

use super::GpuState;
use crate::types::{FrameExtras, SpectatorVisionMode, hud_state_has_obfuscation, hud_state_needs_update_counter};
use crate::ui_batcher::{append_screen_batches, build_spectator_vision_batches, pack_ui_batches_full};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches, ScreenTexture, UiUniforms, build_vanilla_hud_into};

const WGPU_STALE_PRE_HUD: u8 = 1 << 2;
const WGPU_STALE_HUD_STATIC: u8 = 1 << 3;
const WGPU_STALE_UI: u8 = 1 << 4;

pub(super) struct UiFrame {
    pub(super) draw_pre_hud: bool,
    pub(super) draw_hud_static: bool,
    pub(super) hud_rebuilt: bool,
    pub(super) ui_stream_dynamic_arena: bool,
    pub(super) vk_ui_uniforms: UiUniforms,
}

struct StaticHud {
    visible: bool,
    rebuilt: bool,
    dirty: bool,
}

struct LayerChanges {
    pre_hud: bool,
    hud: bool,
    overlay: bool,
}

impl GpuState {
    /// Retain the three layers independently. Moving the cursor must not invalidate the vanilla HUD.
    pub(super) fn prepare_ui(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool, obf_tick: u32) -> UiFrame {
        let pre_hud = self.prepare_pre_hud(frame_extras, use_vk_fast);
        let StaticHud {
            visible: draw_hud_static,
            rebuilt: hud_rebuilt,
            dirty: hud,
        } = self.prepare_static_hud(frame_extras, use_vk_fast, obf_tick);
        let (overlay, ui_stream_dynamic_arena) = self.pack_overlay_and_screen(frame_extras);
        self.ensure_frame_glyphs(LayerChanges { pre_hud, hud, overlay });
        let draw_pre_hud = !self.pre_hud_cmds.is_empty();
        let vk_ui_uniforms = self.prepare_ui_uniforms(frame_extras, use_vk_fast, draw_pre_hud, draw_hud_static);
        self.upload_screen_batches(use_vk_fast, overlay, ui_stream_dynamic_arena);
        UiFrame {
            draw_pre_hud,
            draw_hud_static,
            hud_rebuilt,
            ui_stream_dynamic_arena,
            vk_ui_uniforms,
        }
    }

    /// Spectator vision, vignette and other tints below all HUD text.
    fn prepare_pre_hud(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool) -> bool {
        let spectator_batches = build_spectator_vision_batches(
            frame_extras.spectator_vision,
            self.config.width as f32,
            self.config.height as f32,
        );
        let mut pre_hud_dirty = false;
        if spectator_batches.is_none() && frame_extras.pre_hud_batches.is_none() {
            self.pre_hud_cmds.clear();
            self.pre_hud_has_glint = false;
        } else {
            pack_ui_batches_full(
                spectator_batches.as_ref(),
                frame_extras.spectator_vision == SpectatorVisionMode::EndermanInvert,
                frame_extras.pre_hud_batches.as_ref(),
                None,
                None,
                None,
                &mut self.pre_hud_verts,
                &mut self.pre_hud_indices,
                &mut self.pre_hud_cmds,
            );
            self.pre_hud_has_glint = self.pre_hud_verts.iter().any(|v| v.color[3] < 0.0);
            if !self.pre_hud_cmds.is_empty() {
                if use_vk_fast {
                    // Stream tiny 1-2 quad Pre-HUD (Vignette/Portal/Sleep = ~168 bytes) straight
                    // into VkFast's per-frame linear arena — ZERO VkRetainedBuf fence waits or
                    // Thread-3 drains even as vignette brightness smoothly interpolates every frame!
                    self.wgpu_retained_stale |= WGPU_STALE_PRE_HUD;
                    pre_hud_dirty = true;
                } else {
                    let v_bytes: &[u8] = bytemuck::cast_slice(&self.pre_hud_verts);
                    let i_bytes: &[u8] = bytemuck::cast_slice(&self.pre_hud_indices);
                    if self.last_pre_hud_verts_bytes.as_slice() != v_bytes
                        || self.last_pre_hud_indices_bytes.as_slice() != i_bytes
                        || (self.wgpu_retained_stale & WGPU_STALE_PRE_HUD) != 0
                    {
                        self.buffers.pre_hud.vertices.write(&self.device, &self.queue, v_bytes);
                        self.buffers.pre_hud.indices.write(&self.device, &self.queue, i_bytes);
                        self.wgpu_retained_stale &= !WGPU_STALE_PRE_HUD;
                        self.last_pre_hud_verts_bytes.clear();
                        self.last_pre_hud_verts_bytes.extend_from_slice(v_bytes);
                        self.last_pre_hud_indices_bytes.clear();
                        self.last_pre_hud_indices_bytes.extend_from_slice(i_bytes);
                        pre_hud_dirty = true;
                    }
                }
            }
        }
        pre_hud_dirty
    }

    /// Returns visibility, CPU rebuild and buffer change separately. When changing
    /// backends, cached UI data can need uploading even without a CPU rebuild.
    fn prepare_static_hud(&mut self, frame_extras: &FrameExtras, use_vk_fast: bool, obf_tick: u32) -> StaticHud {
        let mut hud_rebuilt = false;
        let gui_scale_u8 = frame_extras.gui_scale.unwrap_or(0);
        let force_uni = valkyria_ui::quad::force_unicode_font();
        let hud_ref = if let Some((hud_ver, hud_arc)) = &frame_extras.hud_cached {
            let eff_obf = if hud_state_has_obfuscation(hud_arc.as_ref()) {
                obf_tick
            } else {
                0
            };
            let ver_key = (
                self.config.width,
                self.config.height,
                gui_scale_u8,
                force_uni,
                eff_obf,
                *hud_ver,
            );
            let cache_hit = *hud_ver != 0 && self.last_hud_version_key == Some(ver_key);
            if !cache_hit {
                let res = ScaledResolution::new(self.config.width, self.config.height, gui_scale_u8.into(), force_uni);
                build_vanilla_hud_into(&mut self.hud_batches, res, hud_arc.as_ref());
                self.last_hud_version_key = Some(ver_key);
                self.last_hud_cache_key = None;
                hud_rebuilt = true;
            }
            Some(&self.hud_batches)
        } else if let Some(hud_state) = &frame_extras.hud {
            let eff_obf = if hud_state_has_obfuscation(hud_state) {
                obf_tick
            } else {
                0
            };
            let needs_uc = hud_state_needs_update_counter(hud_state);
            let cache_hit = self.last_hud_cache_key.as_ref().is_some_and(|k| {
                k.0 == self.config.width
                    && k.1 == self.config.height
                    && k.2 == gui_scale_u8
                    && k.3 == force_uni
                    && k.4 == eff_obf
                    && (if needs_uc {
                        &k.5 == hud_state
                    } else {
                        k.5.update_counter == hud_state.update_counter && &k.5 == hud_state || {
                            let mut norm = hud_state.clone();
                            norm.update_counter = k.5.update_counter;
                            k.5 == norm
                        }
                    })
            });
            if !cache_hit {
                let res = ScaledResolution::new(self.config.width, self.config.height, gui_scale_u8.into(), force_uni);
                build_vanilla_hud_into(&mut self.hud_batches, res, hud_state);
                self.last_hud_cache_key = Some((
                    self.config.width,
                    self.config.height,
                    gui_scale_u8,
                    force_uni,
                    eff_obf,
                    hud_state.clone(),
                ));
                self.last_hud_version_key = None;
                hud_rebuilt = true;
            }
            Some(&self.hud_batches)
        } else {
            if self.last_hud_cache_key.is_some() || self.last_hud_version_key.is_some() {
                self.last_hud_cache_key = None;
                self.last_hud_version_key = None;
                hud_rebuilt = true;
            }
            None
        };

        let mut hud_static_dirty = false;
        if hud_ref.is_some() {
            if hud_rebuilt || self.hud_static_cmds.is_empty() {
                pack_ui_batches_full(
                    None,
                    false,
                    None,
                    hud_ref,
                    None,
                    None,
                    &mut self.hud_static_verts,
                    &mut self.hud_static_indices,
                    &mut self.hud_static_cmds,
                );
                self.vk_hud_static_cmds_valid = false;
                self.hud_static_has_glint = self.hud_static_verts.iter().any(|v| v.color[3] < 0.0);
                if !self.hud_static_cmds.is_empty() {
                    if let Some(ref mut vk) = self.vk_fast {
                        vk.update_retained_hud_static(&self.hud_static_verts, &self.hud_static_indices);
                    }
                    if !use_vk_fast {
                        self.buffers.hud_static.write(
                            &self.device,
                            &self.queue,
                            &self.hud_static_verts,
                            &self.hud_static_indices,
                        );
                        self.wgpu_retained_stale &= !WGPU_STALE_HUD_STATIC;
                    } else {
                        self.wgpu_retained_stale |= WGPU_STALE_HUD_STATIC;
                    }
                }
                hud_static_dirty = true;
            } else if !use_vk_fast
                && (self.wgpu_retained_stale & WGPU_STALE_HUD_STATIC) != 0
                && !self.hud_static_cmds.is_empty()
            {
                self.buffers.hud_static.write(
                    &self.device,
                    &self.queue,
                    &self.hud_static_verts,
                    &self.hud_static_indices,
                );
                self.wgpu_retained_stale &= !WGPU_STALE_HUD_STATIC;
            }
        }
        let draw_hud_static = hud_ref.is_some() && !self.hud_static_cmds.is_empty();
        StaticHud {
            visible: draw_hud_static,
            rebuilt: hud_rebuilt,
            dirty: hud_static_dirty,
        }
    }

    fn pack_overlay_and_screen(&mut self, frame_extras: &FrameExtras) -> (bool, bool) {
        // Layer 3 (`ui_vbuf/ibuf`): Overlays (Actionbar, Titles, Tab, F3) + Interactive GUI Screen.
        // Fast path: when both overlays and screens use non-zero version-cached `Arc`s and neither
        // version changed, keep `ui_vbuf/ibuf` resident on GPU (0 CPU repacking, 0 PCIe uploads!).
        let mut ui_layer_dirty = false;
        let mut ui_stream_dynamic_arena = false;
        let overlay_ref: Option<&ScreenDrawBatches> = frame_extras
            .overlay_batches
            .as_ref()
            .or_else(|| frame_extras.overlay_cached.as_ref().map(|(_, b)| b.as_ref()));
        let screen_ref: Option<&ScreenDrawBatches> = frame_extras
            .screen_batches
            .as_ref()
            .or_else(|| frame_extras.screen_batches_cached.as_ref().map(|(_, b)| b.as_ref()));
        let ov_ver = frame_extras.overlay_cached.as_ref().map_or(0, |(v, _)| *v);
        let sc_ver = frame_extras.screen_batches_cached.as_ref().map_or(0, |(v, _)| *v);
        if overlay_ref.is_none() && screen_ref.is_none() {
            self.ui_draw_cmds.clear();
            self.last_ui_has_glint = false;
            self.last_ui_pack_was_hud_only = true;
            self.last_ui_overlay_version = None;
            self.ui_retained_synced = false;
            self.ui_overlay_stable_frames = 0;
        } else if frame_extras.overlay_batches.is_none()
            && frame_extras.screen_batches.is_none()
            && (ov_ver != 0 || sc_ver != 0)
            && (frame_extras.overlay_cached.is_none() || ov_ver != 0)
            && (frame_extras.screen_batches_cached.is_none() || sc_ver != 0)
        {
            let layer3_key = (self.config.width, self.config.height, ov_ver, sc_ver);
            if self.last_ui_overlay_version != Some(layer3_key) {
                pack_ui_batches_full(
                    None,
                    false,
                    None,
                    None,
                    overlay_ref,
                    screen_ref,
                    &mut self.ui_packed_verts,
                    &mut self.ui_packed_indices,
                    &mut self.ui_draw_cmds,
                );
                self.last_ui_has_glint = self.ui_packed_verts.iter().any(|v| v.color[3] < 0.0);
                self.last_ui_pack_was_hud_only = false;
                self.last_ui_overlay_version = Some(layer3_key);
                self.ui_retained_synced = false;
                self.ui_overlay_stable_frames = 0;
                ui_layer_dirty = true;
                // Stream changing overlays/screens (e.g. moving F3 XYZ or hovering tooltips) through
                // lock-free FrameLinearArena instead of stalling on VkRetainedBuf fences every frame!
                ui_stream_dynamic_arena = true;
            } else if !self.ui_retained_synced {
                self.ui_overlay_stable_frames = self.ui_overlay_stable_frames.saturating_add(1);
                if self.ui_overlay_stable_frames >= 4 {
                    // Layer 3 stayed unchanged for 4 consecutive frames -> promote once to GPU-resident
                    // VkRetainedBuf (slot fence is already signaled -> 0us wait!) for 0-upload steady state.
                    ui_layer_dirty = true;
                    ui_stream_dynamic_arena = false;
                    self.ui_retained_synced = true;
                } else {
                    ui_stream_dynamic_arena = true;
                }
            }
        } else {
            pack_ui_batches_full(
                None,
                false,
                None,
                None,
                overlay_ref,
                screen_ref,
                &mut self.ui_packed_verts,
                &mut self.ui_packed_indices,
                &mut self.ui_draw_cmds,
            );
            self.last_ui_has_glint = self.ui_packed_verts.iter().any(|v| v.color[3] < 0.0);
            self.last_ui_pack_was_hud_only = false;
            self.last_ui_overlay_version = None;
            self.ui_retained_synced = false;
            self.ui_overlay_stable_frames = 0;
            ui_layer_dirty = true;
            ui_stream_dynamic_arena = true;
        }
        self.post_doll_packed_verts.clear();
        self.post_doll_packed_indices.clear();
        self.post_doll_draw_cmds.clear();
        if let Some(post_doll) = frame_extras.post_doll_batches.as_ref() {
            append_screen_batches(
                post_doll,
                &mut self.post_doll_packed_verts,
                &mut self.post_doll_packed_indices,
                &mut self.post_doll_draw_cmds,
            );
        }
        (ui_layer_dirty, ui_stream_dynamic_arena)
    }

    fn ensure_frame_glyphs(&mut self, changes: LayerChanges) {
        let LayerChanges {
            pre_hud: pre_hud_dirty,
            hud: hud_static_dirty,
            overlay: ui_layer_dirty,
        } = changes;
        // Lazy-decode and upload any requested BMP Unicode font pages (`unicode_page_XX.png`)
        // before Pass 6 / Pass 6c bind them via `screen_bind_group`.
        if pre_hud_dirty || hud_static_dirty || ui_layer_dirty || !self.post_doll_draw_cmds.is_empty() {
            self.pending_unicode_pages_scratch.clear();
            let pre_iter = if pre_hud_dirty {
                self.pre_hud_cmds.iter()
            } else {
                [].iter()
            };
            let hud_iter = if hud_static_dirty {
                self.hud_static_cmds.iter()
            } else {
                [].iter()
            };
            let ui_iter = if ui_layer_dirty {
                self.ui_draw_cmds.iter()
            } else {
                [].iter()
            };
            for cmd in pre_iter
                .chain(hud_iter)
                .chain(ui_iter)
                .chain(self.post_doll_draw_cmds.iter())
            {
                if let ScreenTexture::FontUnicodePage(page) = cmd.texture
                    && page != 0x04
                    && !self.unicode_page_cache.contains_key(&page)
                    && !self.unicode_page_missing.contains(&page)
                    && !self.pending_unicode_pages_scratch.contains(&page)
                {
                    self.pending_unicode_pages_scratch.push(page);
                }
            }
            if !self.pending_unicode_pages_scratch.is_empty() {
                let pages = std::mem::take(&mut self.pending_unicode_pages_scratch);
                for &page in &pages {
                    self.ensure_unicode_page_loaded(page);
                }
                self.pending_unicode_pages_scratch = pages;
                self.pending_unicode_pages_scratch.clear();
            }
        }
    }

    fn prepare_ui_uniforms(
        &mut self,
        frame_extras: &FrameExtras,
        use_vk_fast: bool,
        draw_pre_hud: bool,
        draw_hud_static: bool,
    ) -> UiUniforms {
        let mut vk_ui_uniforms = UiUniforms::new(self.config.width as f32, self.config.height as f32);
        if draw_pre_hud || draw_hud_static || !self.ui_draw_cmds.is_empty() || !self.post_doll_draw_cmds.is_empty() {
            // Only animate `ui_uniforms._pad[0]` (glint scroll time) when any UI quad actually
            // renders an enchanted glint (`color[3] < 0.0`); otherwise skip redundant uniform writes!
            let has_ui_glint = (draw_pre_hud && self.pre_hud_has_glint)
                || (draw_hud_static && self.hud_static_has_glint)
                || self.last_ui_has_glint
                || self.post_doll_packed_verts.iter().any(|v| v.color[3] < 0.0);
            if has_ui_glint {
                vk_ui_uniforms._pad[0] = self.elapsed_secs_f32();
                if let Some(style) = frame_extras.glint_style {
                    vk_ui_uniforms._pad[0] *= style.speed;
                    vk_ui_uniforms._pad[1] = style.ui_tint();
                }
            }
            if !use_vk_fast {
                let bytes = bytemuck::bytes_of(&vk_ui_uniforms);
                let mut arr = [0u8; 16];
                arr.copy_from_slice(bytes);
                if self.last_ui_uniform_bytes != Some(arr) {
                    self.queue.write_buffer(&self.ui_uniform_buf, 0, bytes);
                    self.last_ui_uniform_bytes = Some(arr);
                }
            }
        }
        vk_ui_uniforms
    }

    fn upload_screen_batches(&mut self, use_vk_fast: bool, ui_layer_dirty: bool, ui_stream_dynamic_arena: bool) {
        if ui_layer_dirty && !self.ui_draw_cmds.is_empty() {
            // Only update `VkRetainedBuf` for version-cached static overlays; per-frame dynamic
            // screens/overlays stream straight into `FrameLinearArena` with ZERO fence waits!
            if !ui_stream_dynamic_arena && let Some(ref mut vk) = self.vk_fast {
                vk.update_retained_ui(&self.ui_packed_verts, &self.ui_packed_indices);
            }
            if !use_vk_fast {
                self.buffers.ui.write(
                    &self.device,
                    &self.queue,
                    &self.ui_packed_verts,
                    &self.ui_packed_indices,
                );
                self.wgpu_retained_stale &= !WGPU_STALE_UI;
            } else {
                self.wgpu_retained_stale |= WGPU_STALE_UI;
            }
        } else if !use_vk_fast && (self.wgpu_retained_stale & WGPU_STALE_UI) != 0 && !self.ui_draw_cmds.is_empty() {
            self.buffers.ui.write(
                &self.device,
                &self.queue,
                &self.ui_packed_verts,
                &self.ui_packed_indices,
            );
            self.wgpu_retained_stale &= !WGPU_STALE_UI;
        }
        if !use_vk_fast && !self.post_doll_draw_cmds.is_empty() {
            self.buffers.post_doll.write(
                &self.device,
                &self.queue,
                &self.post_doll_packed_verts,
                &self.post_doll_packed_indices,
            );
        }
    }
}
