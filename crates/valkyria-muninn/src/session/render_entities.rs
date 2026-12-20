//! Pass 3 entity batch builder: local third-person player, remote players, dropped items, and entity loop.






/// Vanilla 1.8.9 `RendererLivingEntity.rotateCorpse` (`Dinnerbone` / `Grumm`):
/// translates `(0, height + 0.1, 0)` and rotates 180° around the entity's local Z (forward) axis,
/// preserving determinant `+1` and outward CCW triangle winding.


use crate::item_icons::stack_has_glint;
use valkyria_assets::skins::is_slim_default_skin as is_slim_skin;
use valkyria_chat::strip_formatting;
use valkyria_core::ChunkPos;
use valkyria_entities::EntityKind;
use valkyria_models::{
    EntityVertex, GpuExtrudedItemInstance, MobTextureKey, PLAYER_RENDER_SCALE, PlayerAnimState,
    pack_rgba8_unorm,
};
use valkyria_models::armor_layers::{
    ArmorLayerSlot, ArmorPieceSpec, ArmorTier, ArmorWearerKind, CapePhysicsState,
    append_armor_layer_box_instances, append_player_armor_box_instances_from_limbs,
    append_player_armor_static_from_mats, append_player_chestplate_arms_from_mats, build_wavy_cape_mesh,
};
use valkyria_models::held_item_3d::{
    HeldBlockFaceUvs, ThirdPersonHolder, builtin_tile_entity_for_item,
};
use valkyria_models::mob_layers::build_stuck_arrow_mesh;
use valkyria_nbt::{ItemStack, is_sword};
use valkyria_physics::projectiles_and_items::ItemUseAction;
use valkyria_render::{EntityBatchTexture, ExtraEntityTexture, LitEntityBatch, entity_box_layers};
use valkyria_world::{ClientWorld, blocks};
use valkyria_world::wave6_mechanics::is_name_tag_upside_down;
use std::sync::Arc;
use super::GameSession;
use valkyria_physics::vehicles::wrap_angle_to_180_float as wrap_deg_180;

use super::caches::*;
use super::render_items::*;

pub(super) fn apply_upside_down_transform(
    verts: &mut [EntityVertex],
    pos: [f32; 3],
    height: f32,
    body_yaw_deg: f32,
) {
    let theta = (180.0 - body_yaw_deg).to_radians();
    let ux = theta.sin();
    let uz = theta.cos();
    let y_lift = height + 0.1;
    for v in verts.iter_mut() {
        let rx = v.pos[0] - pos[0];
        let ry = v.pos[1] - pos[1];
        let rz = v.pos[2] - pos[2];
        let dot_p = rx * ux + rz * uz;
        v.pos[0] = pos[0] + 2.0 * dot_p * ux - rx;
        v.pos[1] = pos[1] - ry + y_lift;
        v.pos[2] = pos[2] + 2.0 * dot_p * uz - rz;

        let dot_n = v.normal[0] * ux + v.normal[2] * uz;
        v.normal[0] = 2.0 * dot_n * ux - v.normal[0];
        v.normal[1] = -v.normal[1];
        v.normal[2] = 2.0 * dot_n * uz - v.normal[2];
    }
}

/// Strips Minecraft 1.8.9 legacy `§` formatting codes (`EnumChatFormatting.getTextWithoutFormattingCodes`)
/// with a zero-allocation fast path when no `§` is present, before checking Easter-egg names
/// (`Dinnerbone`, `Grumm`, `Toast`, `jeb_`).
#[inline]
pub(super) fn strip_name_formatting(name: &str) -> std::borrow::Cow<'_, str> {
    if name.contains('\u{00A7}') {
        std::borrow::Cow::Owned(strip_formatting(name))
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}


/// Exact vanilla `EntityPlayer.func_175139_a` (`EntityPlayer.java:1151-1167`) +
/// `EntityPlayer.getBedOrientationInDegrees` (`EntityPlayer.java:1212-1228`):
/// returns `(render_offset_xyz, bed_orientation_deg)` for `RenderPlayer.renderLivingAt` / `rotateCorpse`.
pub(super) fn sleeping_bed_render_pose(world: &ClientWorld, bed_pos: [i32; 3]) -> ([f32; 3], f32) {
    let state = world.get_block(bed_pos[0], bed_pos[1], bed_pos[2]);
    if blocks::block_id(state) == 26 {
        match state & 3 {
            0 => ([0.0, 0.0, -1.8], 90.0),  // SOUTH
            1 => ([1.8, 0.0, 0.0], 0.0),    // WEST
            2 => ([0.0, 0.0, 1.8], 270.0),  // NORTH
            3 => ([-1.8, 0.0, 0.0], 180.0), // EAST
            _ => ([0.0, 0.0, 0.0], 0.0),
        }
    } else {
        ([0.0, 0.0, 0.0], 0.0)
    }
}


/// Appends a crisp camera-facing billboarded sprite quad (front & back faces for safe culling)
/// matching vanilla 1.8.9 `RenderSnowball.doRender` / `RenderFireball.doRender` / `RenderFish.doRender`.
#[allow(clippy::too_many_arguments)]
pub(super) fn append_billboard_sprite_quad(
    center: [f32; 3],
    cam_right: [f32; 3],
    cam_up: [f32; 3],
    width: f32,
    height: f32,
    uv: [f32; 4],
    color: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut rx = cam_right[0];
    let mut ry = cam_right[1];
    let mut rz = cam_right[2];
    let r_len = (rx * rx + ry * ry + rz * rz).sqrt();
    if r_len > 1e-5 {
        rx /= r_len;
        ry /= r_len;
        rz /= r_len;
    } else {
        rx = 1.0;
        ry = 0.0;
        rz = 0.0;
    }

    let mut ux = cam_up[0];
    let mut uy = cam_up[1];
    let mut uz = cam_up[2];
    let u_len = (ux * ux + uy * uy + uz * uz).sqrt();
    if u_len > 1e-5 {
        ux /= u_len;
        uy /= u_len;
        uz /= u_len;
    } else {
        ux = 0.0;
        uy = 1.0;
        uz = 0.0;
    }

    // Camera-facing normal: cross(cam_right, cam_up)
    let mut nx = ry * uz - rz * uy;
    let mut ny = rz * ux - rx * uz;
    let mut nz = rx * uy - ry * ux;
    let n_len = (nx * nx + ny * ny + nz * nz).sqrt();
    if n_len > 1e-5 {
        nx /= n_len;
        ny /= n_len;
        nz /= n_len;
    } else {
        nx = 0.0;
        ny = 1.0;
        nz = 0.0;
    }

    let hw = width * 0.5;
    let hh = height * 0.5;
    let dx = [rx * hw, ry * hw, rz * hw];
    let dy = [ux * hh, uy * hh, uz * hh];

    let bl = [
        center[0] - dx[0] - dy[0],
        center[1] - dx[1] - dy[1],
        center[2] - dx[2] - dy[2],
    ];
    let br = [
        center[0] + dx[0] - dy[0],
        center[1] + dx[1] - dy[1],
        center[2] + dx[2] - dy[2],
    ];
    let tr = [
        center[0] + dx[0] + dy[0],
        center[1] + dx[1] + dy[1],
        center[2] + dx[2] + dy[2],
    ];
    let tl = [
        center[0] - dx[0] + dy[0],
        center[1] - dx[1] + dy[1],
        center[2] - dx[2] + dy[2],
    ];

    let [u0, v0, u1, v1] = uv;
    let base = verts.len() as u32;
    verts.push(EntityVertex {
        pos: bl,
        uv: [u0, v1],
        normal: [nx, ny, nz],
        color,
    });
    verts.push(EntityVertex {
        pos: br,
        uv: [u1, v1],
        normal: [nx, ny, nz],
        color,
    });
    verts.push(EntityVertex {
        pos: tr,
        uv: [u1, v0],
        normal: [nx, ny, nz],
        color,
    });
    verts.push(EntityVertex {
        pos: tl,
        uv: [u0, v0],
        normal: [nx, ny, nz],
        color,
    });
    // Emit both windings so camera-facing sprites remain visible regardless of cull mode
    indices.extend_from_slice(&[
        base,
        base + 1,
        base + 2,
        base,
        base + 2,
        base + 3,
        base,
        base + 2,
        base + 1,
        base,
        base + 3,
        base + 2,
    ]);
}


/// Exact vanilla 1.8.9 `Render.renderEntityOnFire` (`Render.java:78-125`):
/// emits stacked camera-facing billboarded `fire_layer_0` / `fire_layer_1` flame quads
/// wrapped around a burning entity's `(width, height)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn append_entity_fire_overlay(
    pos: [f32; 3],
    width: f32,
    height: f32,
    cam_right: [f32; 3],
    fire0_uv: [f32; 4],
    fire1_uv: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut rx = cam_right[0];
    let mut rz = cam_right[2];
    let r_len = (rx * rx + rz * rz).sqrt();
    if r_len > 1e-5 {
        rx /= r_len;
        rz /= r_len;
    } else {
        rx = 1.0;
        rz = 0.0;
    }
    // Horizontal camera-toward vector perpendicular to horizontal right (`R × Up`).
    let fx = -rz;
    let fz = rx;

    let scale = width * 1.4;
    if scale <= 1e-4 {
        return;
    }
    let mut remaining_h = height / scale;
    let mut half_w = 0.5 * scale;
    let layer_h = 1.4 * scale;
    let mut y_off = 0.0_f32;
    // Exact vanilla `Render.renderEntityOnFire`: offset POSITIVE along camera-toward `(fx, fz)`
    // so all flame sheets render IN FRONT OF Steve & burning mobs, stepping back per layer.
    let mut z_off = (0.3 - remaining_h.floor() * 0.02) * scale;
    let mut layer = 0usize;
    let normal = [fx, 0.0, fz];
    let white = [1.0, 1.0, 1.0, 1.0];

    while remaining_h > 0.0 && layer < 16 {
        let [mut u0, v0, mut u1, v1] = if layer.is_multiple_of(2) {
            fire0_uv
        } else {
            fire1_uv
        };
        if (layer / 2).is_multiple_of(2) {
            std::mem::swap(&mut u0, &mut u1);
        }
        let cx = pos[0] + fx * z_off;
        let cz = pos[2] + fz * z_off;
        let y0 = pos[1] + y_off;
        let y1 = y0 + layer_h;
        let base = verts.len() as u32;
        // Exact CCW camera-facing winding: (-R, y0) -> (+R, y0) -> (+R, y1) -> (-R, y1)
        verts.push(EntityVertex {
            pos: [cx - rx * half_w, y0, cz - rz * half_w],
            uv: [u0, v1],
            normal,
            color: white,
        });
        verts.push(EntityVertex {
            pos: [cx + rx * half_w, y0, cz + rz * half_w],
            uv: [u1, v1],
            normal,
            color: white,
        });
        verts.push(EntityVertex {
            pos: [cx + rx * half_w, y1, cz + rz * half_w],
            uv: [u1, v0],
            normal,
            color: white,
        });
        verts.push(EntityVertex {
            pos: [cx - rx * half_w, y1, cz - rz * half_w],
            uv: [u0, v0],
            normal,
            color: white,
        });
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

        remaining_h -= 0.45;
        y_off += 0.45 * scale;
        half_w *= 0.9;
        z_off -= 0.03 * scale;
        layer += 1;
    }
}



/// Zero-overhead per-frame L1 entity light sampler wrapping the persistent 1,024-entry
/// block-light cache and 16-entry chunk column cache.
pub(super) struct EntityLightSampler<'a> {
    world: &'a ClientWorld,
    light_chunk_cache: [(ChunkPos, Option<&'a valkyria_world::ChunkColumn>); 16],
    light_block_cache: &'a mut [([i32; 3], u32, u8, u8); 1024],
    light_gen_id: u32,
}

impl<'a> EntityLightSampler<'a> {
    #[inline]
    pub(super) fn new(
        world: &'a ClientWorld,
        guard: &'a mut CachedEntityLightBlocks,
    ) -> Self {
        let light_world_key = (
            world as *const ClientWorld as usize,
            world.content_version,
            world.chunks.len(),
            world.has_sky,
        );
        if guard.last_key != light_world_key || guard.gen_id == 0 {
            guard.last_key = light_world_key;
            guard.gen_id = guard.gen_id.wrapping_add(1);
            if guard.gen_id == 0 {
                guard.gen_id = 1;
                guard.entries.fill(([i32::MIN; 3], 0, 0, 15));
            }
        }
        Self {
            world,
            light_chunk_cache: [(ChunkPos::new(i32::MIN, i32::MIN), None); 16],
            light_gen_id: guard.gen_id,
            light_block_cache: &mut guard.entries,
        }
    }

    #[cold]
    #[inline(never)]
    fn sample_miss(&mut self, bslot: usize, bkey: [i32; 3]) -> (u8, u8) {
        let [block_x, by_i, block_z] = bkey;
        let cx = block_x >> 4;
        let cz = block_z >> 4;
        let cpos = ChunkPos::new(cx, cz);
        let slot = (((cx.wrapping_mul(7)) ^ cz) & 15) as usize;
        let ch_opt = if self.light_chunk_cache[slot].0 == cpos {
            self.light_chunk_cache[slot].1
        } else {
            let fetched = self.world.chunks.get(&cpos);
            self.light_chunk_cache[slot] = (cpos, fetched);
            fetched
        };
        let res = if let Some(ch) = ch_opt {
            let local_x = (block_x & 15) as usize;
            let local_z = (block_z & 15) as usize;
            let by_u = by_i as usize;
            let state = ch.get_block(local_x, by_u, local_z);
            let block_id = blocks::block_id(state);
            let is_opaque = blocks::is_opaque(state);
            if is_opaque || valkyria_mesher::smooth_light::uses_neighbor_brightness(block_id) {
                let nb = self.world.get_light_from_neighbors(block_x, by_i, block_z);
                if is_opaque && nb == (0, 0) && by_i < 255 {
                    self.world.get_light_from_neighbors(block_x, by_i + 1, block_z)
                } else {
                    nb
                }
            } else {
                let sky = if self.world.has_sky {
                    ch.get_sky_light(local_x, by_u, local_z)
                } else {
                    0
                };
                (ch.get_block_light(local_x, by_u, local_z), sky)
            }
        } else {
            (0, if self.world.has_sky { 15 } else { 0 })
        };
        self.light_block_cache[bslot] = (bkey, self.light_gen_id, res.0, res.1);
        res
    }

    #[inline]
    pub(super) fn sample(&mut self, pos: [f32; 3], height: f32, burning: bool) -> (u8, u8) {
        if burning {
            return (15, 15);
        }
        let block_x = pos[0].floor() as i32;
        let by_i = (pos[1] + height * 0.5).floor().clamp(0.0, 255.0) as i32;
        let block_z = pos[2].floor() as i32;
        let bkey = [block_x, by_i, block_z];
        let bslot =
            ((((block_x & 31) | ((block_z & 31) << 5)) ^ by_i.wrapping_mul(37)) & 1023) as usize;
        let entry = &self.light_block_cache[bslot];
        if entry.1 == self.light_gen_id && entry.0 == bkey {
            return (entry.2, entry.3);
        }
        self.sample_miss(bslot, bkey)
    }
}

impl GameSession {
    /// Unified per-entity-lit 3D world geometry builder for Pass 3 (`FrameExtras::lit_entity_batches`):
    /// - Per-entity `(block_light, sky_light)` sampled at each entity/TileEntity position (forced to
    ///   `(15, 15)` on burning entities matching `RenderManager.java:287`)
    /// - Authentic `overlay_color = [1.0, 0.0, 0.0, 0.3]` hurt/death red flash
    /// - Fullbright unshaded 3D burning fire overlays (`append_entity_fire_overlay`)
    /// - Separate additive / overlay mob passes (Sheep wool, Charged Creeper armor, Wolf collar,
    ///   Spider/Enderman/Dragon eyes, Wither aura, Wither Skeleton 1.2×, Armor Stand, Villager
    ///   professions, Cat/Rabbit/Wolf/Ghast/Guardian skins, Minecart display blocks, Fishing Hook)
    /// - Built-in 3D TileEntity items (`54`, `146`, `130`, `397`, `425`) for held, dropped & framed items
    /// - Placed TileEntities reading exact block ID & metadata from `world.get_block(pos)`
    /// Computes the exact active world-space camera position (`ActiveRenderInfo.getPosition()`
    /// in world coordinates), honoring 1st-person eye height (`1.62` standing / `1.54` sneaking),
    /// F5 3rd-person back/front wall-clipped offset (`orient_camera_third_person_world`), and
    /// `S43` spectator `camera_entity_id` attachment.
    pub(super) fn active_render_camera_pos(
        &self,
        world: &ClientWorld,
        partial_ticks: f32,
        self_yaw_deg: f32,
        self_pitch_deg: f32,
        third_person: bool,
    ) -> [f32; 3] {
        let eye_h = if self.physics.is_sneaking() { 1.54 } else { 1.62 };
        let sp = self.self_interpolated_render_pos(partial_ticks);
        let active_eye = [sp[0], sp[1] + eye_h, sp[2]];
        let (cam_base_eye, cam_base_yaw, cam_base_pitch) =
            if let Some(cam_eid) = self.camera_entity_id
                && cam_eid != self.self_entity_id
                && let Some(ent) = self.entities.get(cam_eid)
            {
                let ep = ent.interpolated_pos(partial_ticks);
                (
                    [ep[0], ep[1] + (ent.height as f64) * 0.85, ep[2]],
                    ent.interpolated_head_yaw(partial_ticks),
                    ent.interpolated_pitch(partial_ticks),
                )
            } else {
                (active_eye, self_yaw_deg, self_pitch_deg)
            };
        let cam_pos_f64 = if third_person {
            let mode = if self.camera_fx.third_person_mode != 0 {
                self.camera_fx.third_person_mode
            } else {
                1
            };
            valkyria_render::camera_fx::orient_camera_third_person_world(
                world,
                cam_base_eye,
                cam_base_yaw,
                cam_base_pitch,
                mode,
            )
            .0
        } else {
            cam_base_eye
        };
        [
            cam_pos_f64[0] as f32,
            cam_pos_f64[1] as f32,
            cam_pos_f64[2] as f32,
        ]
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_lit_entity_batches(
        &self,
        world: &ClientWorld,
        partial_ticks: f32,
        include_self: bool,
        self_yaw_deg: f32,
        self_pitch_deg: f32,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
    ) -> Vec<LitEntityBatch> {
        self.build_lit_entity_batches_culled(
            world,
            partial_ticks,
            include_self,
            self_yaw_deg,
            self_pitch_deg,
            cam_right,
            cam_up,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_lit_entity_batches_culled(
        &self,
        world: &ClientWorld,
        partial_ticks: f32,
        include_self: bool,
        self_yaw_deg: f32,
        self_pitch_deg: f32,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        view_frustum: Option<&EntityCullFrustum>,
    ) -> Vec<LitEntityBatch> {
        self.build_lit_entity_batches_culled_with_gpu_boxes(
            world,
            partial_ticks,
            include_self,
            self_yaw_deg,
            self_pitch_deg,
            cam_right,
            cam_up,
            view_frustum,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_lit_entity_batches_culled_with_gpu_boxes(
        &self,
        world: &ClientWorld,
        partial_ticks: f32,
        include_self: bool,
        self_yaw_deg: f32,
        self_pitch_deg: f32,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        view_frustum: Option<&EntityCullFrustum>,
        gpu_boxes: Option<&mut GpuEntityBoxOut<'_>>,
    ) -> Vec<LitEntityBatch> {
        let mut entity_batches = Vec::with_capacity(64);
        self.build_lit_entity_batches_into(
            world,
            partial_ticks,
            include_self,
            self_yaw_deg,
            self_pitch_deg,
            cam_right,
            cam_up,
            view_frustum,
            gpu_boxes,
            &mut entity_batches,
            None,
        );
        entity_batches
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_lit_entity_batches_into(
        &self,
        world: &ClientWorld,
        partial_ticks: f32,
        include_self: bool,
        self_yaw_deg: f32,
        self_pitch_deg: f32,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        view_frustum: Option<&EntityCullFrustum>,
        mut gpu_boxes: Option<&mut GpuEntityBoxOut<'_>>,
        out_batches: &mut Vec<LitEntityBatch>,
        mut recycled_bufs: Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
    ) {
        out_batches.clear();
        let mut entity_batches = std::mem::take(&mut *self.caches.scratch_unmerged_entity_batches.borrow_mut());
        entity_batches.clear();
        let time_ticks = self.tick_count as f32 + partial_ticks;
        let third_person = include_self || self.camera_fx.third_person_mode != 0;
        let active_cam_pos = self.active_render_camera_pos(
            world,
            partial_ticks,
            self_yaw_deg,
            self_pitch_deg,
            third_person,
        );

        let has_gpu_boxes = gpu_boxes.is_some();
        let mut dropped_uv_map = self.caches.scratch_dropped_uv_palette_map.borrow_mut();
        let mut dropped_fast_guard = self.caches.scratch_dropped_fast.borrow_mut();
        if !dropped_uv_map.is_empty() {
            dropped_uv_map.clear();
            dropped_fast_guard.reset_uv();
        }
        let DroppedFastScratch {
            uv_fast: dropped_uv_fast,
            flat_fast: dropped_flat_fast,
        } = &mut *dropped_fast_guard;
        let mut dropped_flat_gpu_cache = self.caches.dropped_flat_gpu.borrow_mut();
        let mut tp_extruded_gpu_cache = self.caches.tp_extruded_gpu.borrow_mut();
        let mut skin_key_to_slot = self.caches.scratch_skin_key_to_slot.borrow_mut();
        if !skin_key_to_slot.is_empty() {
            skin_key_to_slot.clear();
        }
        let mut extruded_buckets =
            std::mem::take(&mut *self.caches.scratch_extruded_buckets.borrow_mut());
        extruded_buckets.clear_instances();
        let mut light_cache_guard = self.caches.entity_light_blocks.borrow_mut();
        let mut light_sampler = EntityLightSampler::new(world, &mut light_cache_guard);
        let hurt_overlay = |flashing: bool| -> [f32; 4] {
            if flashing {
                self.visuals.damage.unwrap_or([1.0, 0.0, 0.0, 0.3])
            } else {
                [0.0; 4]
            }
        };
        let mut fire_uvs_cache: Option<([f32; 4], [f32; 4])> = None;
        let mut get_fire_uvs = || -> ([f32; 4], [f32; 4]) {
            *fire_uvs_cache.get_or_insert_with(|| {
                let fire0_tile = self.block_atlas.get("fire_layer_0");
                let fire1_tile = self.block_atlas.get("fire_layer_1");
                (
                    [fire0_tile.u0, fire0_tile.v0, fire0_tile.u1, fire0_tile.v1],
                    [fire1_tile.u0, fire1_tile.v0, fire1_tile.u1, fire1_tile.v1],
                )
            })
        };
        let mut fire_verts: Vec<EntityVertex> = Vec::new();
        let mut fire_indices: Vec<u32> = Vec::new();

        // 1. Local player in F5 third-person, sleeping, or spectator camera-attach
        // (`RenderGlobal.java:668-671` + `RenderPlayer.java:57-60, 139-155`).
        if include_self && self.spawned {
            let sp = self.self_interpolated_render_pos(partial_ticks);
            let is_self_spectator = self.gamemode == 3;
            let self_sleep_pose = if self.sleeping && !is_self_spectator {
                self.sleep_bed_pos
                    .map(|bed_pos| sleeping_bed_render_pose(world, [bed_pos.x, bed_pos.y, bed_pos.z]))
            } else {
                None
            };
            let p_base = [sp[0] as f32, sp[1] as f32, sp[2] as f32];
            let p = if let Some((off, _)) = self_sleep_pose {
                [p_base[0] + off[0], p_base[1] + off[1], p_base[2] + off[2]]
            } else {
                p_base
            };
            let self_h = if self.sleeping {
                0.2
            } else if self.physics.is_sneaking() {
                1.5
            } else {
                1.8
            };
            let self_burning = !is_self_spectator && self.is_local_burning();
            let (bl, sl) = light_sampler.sample(p_base, self_h, self_burning);
            let overlay = hurt_overlay(self.camera_fx.hurt_time > 0.0);
            let anim = self.self_interpolated_anim(partial_ticks, self_yaw_deg, self_pitch_deg);
            let self_riding = !is_self_spectator && self.riding.is_riding();

            let self_invisible = is_self_spectator || self.is_self_invisible();
            // Exact vanilla `EntityPlayer.isInvisibleToPlayer(this)` (`EntityPlayer.java:1602-1611`):
            // Spectators and players on a `seeFriendlyInvisibles` team see themselves at `0.15` alpha!
            let see_self_translucent = self_invisible
                && (is_self_spectator
                    || self
                        .scoreboard
                        .can_viewer_see_invisible_teammate(&self.username, &self.username));
            let self_upside_down = !is_self_spectator
                && self_sleep_pose.is_none()
                && (self.self_skin_parts & 0x01) != 0
                && is_name_tag_upside_down(&strip_name_formatting(&self.username));
            let self_batch_start = entity_batches.len();

            let mut self_limbs = None;
            if !self_invisible || see_self_translucent {
                let mut p_anim = valkyria_models::mobs::player::PlayerAnimState::from(anim);
                p_anim.is_riding = self_riding;
                p_anim.aiming_bow = anim.aimed_bow;
                p_anim.slim_arms = self.self_slim_arms;
                p_anim.hidden_skin_parts = (!self.self_skin_parts) & 0x7F;
                p_anim.head_only = is_self_spectator;
                p_anim.sleeping_bed_yaw_deg = self_sleep_pose.map(|(_, yaw)| yaw);
                let layers = self.extras.local_mask.as_ref().filter(|_| self.extras.skin_depth > 0.);
                if let Some(gb) = gpu_boxes.as_deref_mut().filter(|_| layers.is_none()) {
                    let layer = if self.self_has_custom_skin {
                        entity_box_layers::CUSTOM_SELF_SKIN
                    } else if self.self_slim_arms {
                        entity_box_layers::ALEX
                    } else {
                        entity_box_layers::STEVE
                    };
                    let ud_h = if self_upside_down { Some(self_h) } else { None };
                    let (color, dst) = if see_self_translucent {
                        ([1.0, 1.0, 1.0, 0.15], &mut *gb.translucent)
                    } else {
                        ([1.0, 1.0, 1.0, 1.0], &mut *gb.opaque)
                    };
                    let limbs = valkyria_models::mobs::player::append_player_box_instances(
                        p, &p_anim, ud_h, color, overlay, bl, sl, layer, dst,
                    );
                    if self_sleep_pose.is_none() {
                        self_limbs = Some(limbs);
                    }
                } else {
                    let mut body_v = Vec::new();
                    let mut body_i = Vec::new();
                    valkyria_models::mobs::player::build_player_mesh(
                        p,
                        &p_anim,
                        &mut body_v,
                        &mut body_i,
                    );
                    if let Some(skin) = layers {
                        valkyria_models::cosmetics::extrude_mask(&mut body_v, &mut body_i,
                            if p_anim.head_only {24} else {144}, skin, self.extras.skin_depth);
                    }
                    if !body_v.is_empty() {
                        let tex = if self.self_has_custom_skin {
                            EntityBatchTexture::Extra(ExtraEntityTexture::CustomPlayerSkin)
                        } else if self.self_slim_arms {
                            EntityBatchTexture::Extra(ExtraEntityTexture::Alex)
                        } else {
                            EntityBatchTexture::Mob(MobTextureKey::Steve)
                        };
                        if see_self_translucent {
                            for v in &mut body_v {
                                v.color[3] = 0.15;
                            }
                            entity_batches.push(
                                LitEntityBatch::translucent(tex, body_v, body_i, bl, sl, false)
                                    .with_overlay_color(overlay),
                            );
                        } else {
                            entity_batches.push(
                                LitEntityBatch::opaque(tex, body_v, body_i, bl, sl)
                                    .with_overlay_color(overlay),
                            );
                        }
                    }
                }
            }

            if !is_self_spectator {
                // 3D entity fire overlay on local player
                if self_burning {
                    let (fire0_uv, fire1_uv) = get_fire_uvs();
                    append_entity_fire_overlay(
                        p_base,
                        0.6,
                        self_h,
                        cam_right,
                        fire0_uv,
                        fire1_uv,
                        &mut fire_verts,
                        &mut fire_indices,
                    );
                }

                // Local player worn armor (`slots[5..=8]`)
                for slot_idx in 5..=8 {
                    if let Some(Some(st)) = self.inventory.slots.get(slot_idx)
                        && let Some(spec) = ArmorPieceSpec::from_item_id(
                            st.item_id.max(0) as u16,
                            leather_dye_rgb(st),
                            stack_has_glint(st),
                        )
                    {
                        if let Some(gb) = gpu_boxes.as_deref_mut() {
                            let (tex_layer, ov_layer) =
                                Self::armor_box_layers_for(spec.tier, spec.slot.layer_index());
                            let (base_dst, base_ov) = if spec.has_glint {
                                (&mut *gb.glint_armor, None)
                            } else {
                                (&mut *gb.opaque, ov_layer)
                            };
                            if let Some(ref limbs) = self_limbs {
                                append_player_armor_box_instances_from_limbs(
                                    limbs, &spec, overlay, bl, sl, tex_layer, base_ov, 64, base_dst,
                                );
                                if spec.has_glint
                                    && spec.tier == ArmorTier::Leather
                                    && let Some(ov_tex) = ov_layer
                                {
                                    let ov_spec = ArmorPieceSpec {
                                        tier: ArmorTier::Leather,
                                        slot: spec.slot,
                                        leather_dye_rgb: Some(0x00FF_FFFF),
                                        has_glint: false,
                                    };
                                    append_player_armor_box_instances_from_limbs(
                                        limbs, &ov_spec, overlay, bl, sl, ov_tex, None, 64,
                                        gb.opaque,
                                    );
                                }
                            } else {
                                let ud_h = if self_upside_down { Some(self_h) } else { None };
                                append_armor_layer_box_instances(
                                    p,
                                    &anim,
                                    &spec,
                                    ArmorWearerKind::Player,
                                    self_riding,
                                    0.0,
                                    ud_h,
                                    overlay,
                                    bl,
                                    sl,
                                    tex_layer,
                                    base_ov,
                                    64,
                                    base_dst,
                                );
                                if spec.has_glint
                                    && spec.tier == ArmorTier::Leather
                                    && let Some(ov_tex) = ov_layer
                                {
                                    let ov_spec = ArmorPieceSpec {
                                        tier: ArmorTier::Leather,
                                        slot: spec.slot,
                                        leather_dye_rgb: Some(0x00FF_FFFF),
                                        has_glint: false,
                                    };
                                    append_armor_layer_box_instances(
                                        p,
                                        &anim,
                                        &ov_spec,
                                        ArmorWearerKind::Player,
                                        self_riding,
                                        0.0,
                                        ud_h,
                                        overlay,
                                        bl,
                                        sl,
                                        ov_tex,
                                        None,
                                        64,
                                        gb.opaque,
                                    );
                                }
                            }
                        } else {
                            Self::push_armor_piece_batch(
                                p,
                                &anim,
                                &spec,
                                ArmorWearerKind::Player,
                                self_riding,
                                0.0,
                                bl,
                                sl,
                                overlay,
                                !self_upside_down,
                                &mut recycled_bufs,
                                &mut entity_batches,
                            );
                        }
                    }
                }
                // Local player worn Pumpkin (`86`), Blocks (`1..=255`), or Skulls (`397:0..4`) on head!
                // Suppress sneak crouch shift while seated (`is_riding`) to match `ModelPlayer::world_transform`.
                let mut head_anim = anim;
                if self_riding {
                    head_anim.is_sneaking = false;
                }
                if let Some(Some(helm)) = self.inventory.slots.get(5) {
                    self.append_worn_head_item(p, &head_anim, helm, bl, sl, overlay, &mut entity_batches);
                }

                // Local player cape (`LayerCape`) in F5 third-person when visible & Cape bit (`0x01`) is enabled
                if !self_invisible && (self.self_skin_parts & 0x01) != 0 && (self.self_has_cape || self.extras.cape_fallback) {
                    let mut cv = Vec::new();
                    let mut ci = Vec::new();
                    build_wavy_cape_mesh(
                        p,
                        &anim,
                        &self.self_cape_state,
                        partial_ticks, self.extras.cape_wave,
                        &mut cv,
                        &mut ci,
                    );
                    if !cv.is_empty() {
                        // Exact vanilla `LayerCape.shouldCombineTextures() == false`: cape does not flash red on hurt.
                        entity_batches.push(LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::CustomCape),
                            cv,
                            ci,
                            bl,
                            sl,
                        ));
                    }
                }

                // Local player stuck arrows (`LayerArrow`, DW index 9) in F5 third-person
                let self_stuck_arrows =
                    self.extended_entities.stuck_arrow_count(self.self_entity_id) as u32;
                if self_stuck_arrows > 0 {
                    let mut sv = Vec::new();
                    let mut si = Vec::new();
                    build_stuck_arrow_mesh(
                        p,
                        &anim,
                        self.self_entity_id,
                        self_stuck_arrows,
                        &mut sv,
                        &mut si,
                    );
                    if !sv.is_empty() {
                        entity_batches.push(LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::Arrow),
                            sv,
                            si,
                            bl,
                            sl,
                        ));
                    }
                }

                // Local player third-person held item (`LayerHeldItem` + built-in 3D TileEntity items!)
                if let Some(held_st) = self.inventory.held_item() {
                    let variant = if held_st.item_id == 261
                        && self.usable_items.active_action() == ItemUseAction::Bow
                    {
                        let bow_ticks = self.usable_items.ticks_used();
                        let stage = if bow_ticks >= 18 {
                            2
                        } else if bow_ticks > 13 {
                            1
                        } else {
                            0
                        };
                        ThirdPersonItemVariant::BowPulling(stage)
                    } else if held_st.item_id == 346
                        && self.has_active_fishing_bobber(self.self_entity_id)
                    {
                        ThirdPersonItemVariant::FishingRodCast
                    } else {
                        ThirdPersonItemVariant::Default
                    };
                    self.append_third_person_held_item_lit(
                        ThirdPersonHolder::Player,
                        p,
                        &anim,
                        held_st,
                        variant,
                        self.self_slim_arms,
                        false,
                        self_riding,
                        bl,
                        sl,
                        None,
                        if !self_upside_down {
                            self_limbs.as_ref()
                        } else {
                            None
                        },
                        Some(&mut tp_extruded_gpu_cache),
                        if gpu_boxes.is_some() && !self_upside_down {
                            Some(&mut extruded_buckets)
                        } else {
                            None
                        },
                        recycled_bufs.as_deref_mut(),
                        &mut entity_batches,
                    );
                }
                if self_upside_down {
                    for batch in &mut entity_batches[self_batch_start..] {
                        apply_upside_down_transform(
                            &mut batch.verts,
                            p,
                            self_h,
                            anim.body_yaw_deg,
                        );
                    }
                }
            }
        }

        // 2. Remote entities (players, mobs, objects, dropped items, item frames, paintings, etc.)
        let has_riding = self.extended_entities.riding().riding_count() > 0;
        let has_creeper_swell = !self.creeper_swell_ticks.is_empty();
        let has_golem_rose = !self.golem_rose_ticks.is_empty();
        let has_saddled_pigs = !self.saddled_pigs.is_empty();
        let uploaded_skins_len = self.uploaded_skin_keys.len() as u32;
        let uploaded_capes_len = self.uploaded_cape_keys.len() as u32;
        let mut frame_cache = self.caches.item_frame_meshes.borrow_mut();
        let mut armor_stand_cache = self.caches.armor_stand_gpu.borrow_mut();
        let mut player_cache = self.caches.player_gpu.borrow_mut();
        let mut mob_cache = self.caches.mob_gpu.borrow_mut();
        let mut last_worn_block_uv: Option<(u16, HeldBlockFaceUvs)> = None;
        let mut last_worn_block_gpu: Option<(u16, u32)> = None;
        let mut items_handled_by_cache = false;
        if gpu_boxes.is_some()
            && !self.item_physics.is_enabled()
            && self.entities.item_count() >= 8
        {
            let dkey = CachedDroppedItemsKey {
                world_ptr: world as *const ClientWorld as usize,
                content_version: world.content_version,
                chunks_len: world.chunks.len(),
                has_sky: self.has_sky,
                entities_pos_ver: self.entities.pos_version(),
                entities_tick_ver: self.entities.tick_version(),
                meta_ver: self.extended_entities.metadata_version(),
            };
            let mut dcache = self.caches.dropped_items.borrow_mut();
            let cdx = active_cam_pos[0] - dcache.built_cam_pos[0];
            let cdy = active_cam_pos[1] - dcache.built_cam_pos[1];
            let cdz = active_cam_pos[2] - dcache.built_cam_pos[2];
            let cam_move_sq = cdx * cdx + cdy * cdy + cdz * cdz;
            let hit = dcache.key == Some(dkey) && cam_move_sq <= dcache.valid_radius_sq;
            if !hit {
                let c = &mut *dcache;
                c.uvs.clear();
                c.blocks.clear();
                c.glint.clear();
                c.uv_map.clear();
                c.flat_scratch.clear_instances();
                c.flat_scratch.active_order.clear();
                c.dynamic_item_ids.clear();
                c.blocks.reserve(self.entities.item_count());
                let mut cache_uv_fast: [(u16, (u16, u32, u32)); 64] = [(u16::MAX, (0, 0, 0)); 64];
                let mut min_margin = f32::INFINITY;
                for (_, ent) in self.entities.iter() {
                    if !matches!(ent.kind, EntityKind::Item) || ent.id == self.self_entity_id {
                        continue;
                    }
                    let p = [ent.x as f32, ent.y as f32, ent.z as f32];
                    let dx = p[0] - active_cam_pos[0];
                    let dy = p[1] - active_cam_pos[1];
                    let dz = p[2] - active_cam_pos[2];
                    let dist_sq = dx * dx + dy * dy + dz * dz;
                    let stationary =
                        ent.x == ent.prev_x && ent.y == ent.prev_y && ent.z == ent.prev_z;
                    if !stationary || ent.burning {
                        min_margin = min_margin.min((dist_sq.sqrt() - 68.0).abs());
                        if dist_sq <= 68.0_f32 * 68.0_f32 {
                            c.dynamic_item_ids.push(ent.id);
                        }
                        continue;
                    }
                    min_margin = min_margin.min((dist_sq.sqrt() - 64.0).abs());
                    if dist_sq > 64.0_f32 * 64.0_f32 {
                        continue;
                    }
                    let (bl, sl) = light_sampler.sample(p, 0.4, false);
                    let (stack_opt, fast_item, pre_glint) =
                        if let Some(fi) = self.extended_entities.dropped_item_fast(ent.id) {
                            if !fi.has_visual_nbt {
                                (
                                    None,
                                    Some((fi.item_id, fi.count, fi.damage, fi.has_glint)),
                                    Some(fi.has_glint),
                                )
                            } else {
                                let ext_opt = self.extended_entities.state(ent.id);
                                (
                                    ext_opt.and_then(|s| s.dropped_item.as_ref()),
                                    None,
                                    Some(fi.has_glint),
                                )
                            }
                        } else {
                            (None, Some((1, 1, 0, false)), Some(false))
                        };
                    let hx = (ent.id as f32) * 0.73;
                    let hover_start = hx
                        - (hx * (1.0 / std::f32::consts::TAU)).floor() * std::f32::consts::TAU;
                    let handled = self.try_append_dropped_item_gpu(
                        p,
                        stack_opt,
                        fast_item,
                        ent.age_ticks as f32,
                        partial_ticks,
                        hover_start,
                        None,
                        true,
                        bl,
                        sl,
                        pre_glint,
                        &mut c.uvs,
                        &mut c.blocks,
                        &mut c.glint,
                        &mut cache_uv_fast,
                        &mut c.uv_map,
                        dropped_flat_fast,
                        &mut dropped_flat_gpu_cache,
                        Some(&mut c.flat_scratch),
                    );
                    if !handled {
                        c.dynamic_item_ids.push(ent.id);
                    }
                }
                for (i, (_, insts)) in c.flat_scratch.buckets.iter().enumerate() {
                    if !insts.is_empty() {
                        c.flat_scratch.active_order.push(i as u16);
                    }
                }
                c.key = Some(dkey);
                c.built_cam_pos = active_cam_pos;
                c.valid_radius_sq = if min_margin.is_finite() {
                    min_margin * min_margin
                } else {
                    f32::INFINITY
                };
            }
            if let Some(gb) = gpu_boxes.as_deref_mut() {
                gb.dropped_block_uvs.extend_from_slice(&dcache.uvs);
                gb.dropped_blocks.extend_from_slice(&dcache.blocks);
                gb.dropped_block_glint.extend_from_slice(&dcache.glint);
            }
            for &idx in &dcache.flat_scratch.active_order {
                let (bkey, ref insts) = dcache.flat_scratch.buckets[idx as usize];
                extruded_buckets.bucket_vec_mut(bkey).extend_from_slice(insts);
            }
            for &eid in &dcache.dynamic_item_ids {
                let Some(ent) = self.entities.get(eid) else {
                    continue;
                };
                let p = if ent.x == ent.prev_x && ent.y == ent.prev_y && ent.z == ent.prev_z {
                    [ent.x as f32, ent.y as f32, ent.z as f32]
                } else {
                    let pos = ent.interpolated_pos(partial_ticks);
                    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
                };
                let dx = p[0] - active_cam_pos[0];
                let dy = p[1] - active_cam_pos[1];
                let dz = p[2] - active_cam_pos[2];
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if dist_sq > 64.0_f32 * 64.0_f32 {
                    continue;
                }
                if let Some(frustum) = view_frustum
                    && dist_sq > 16.0
                    && !frustum.intersects_sphere([p[0], p[1] + 0.425, p[2]], 1.92)
                {
                    continue;
                }
                let (bl, sl) = light_sampler.sample(p, 0.4, ent.burning);
                if ent.burning {
                    let (fire0_uv, fire1_uv) = get_fire_uvs();
                    append_entity_fire_overlay(
                        p,
                        ent.width.max(0.3),
                        0.4,
                        cam_right,
                        fire0_uv,
                        fire1_uv,
                        &mut fire_verts,
                        &mut fire_indices,
                    );
                }
                let (stack_opt, fast_item, pre_glint) =
                    if let Some(fi) = self.extended_entities.dropped_item_fast(ent.id) {
                        if !fi.has_visual_nbt {
                            (
                                None,
                                Some((fi.item_id, fi.count, fi.damage, fi.has_glint)),
                                Some(fi.has_glint),
                            )
                        } else {
                            let ext_opt = self.extended_entities.state(ent.id);
                            (
                                ext_opt.and_then(|s| s.dropped_item.as_ref()),
                                None,
                                Some(fi.has_glint),
                            )
                        }
                    } else {
                        (None, Some((1, 1, 0, false)), Some(false))
                    };
                let hx = (ent.id as f32) * 0.73;
                let hover_start = hx
                    - (hx * (1.0 / std::f32::consts::TAU)).floor() * std::f32::consts::TAU;
                self.append_dropped_item_lit(
                    p,
                    stack_opt,
                    fast_item,
                    ent.age_ticks as f32,
                    partial_ticks,
                    hover_start,
                    None,
                    bl,
                    sl,
                    pre_glint,
                    gpu_boxes.as_deref_mut(),
                    dropped_uv_fast,
                    &mut dropped_uv_map,
                    dropped_flat_fast,
                    &mut dropped_flat_gpu_cache,
                    has_gpu_boxes.then_some(&mut extruded_buckets),
                    &mut recycled_bufs,
                    &mut entity_batches,
                );
            }
            items_handled_by_cache = true;
        } else if let Some(gb) = gpu_boxes.as_deref_mut()
            && self.entities.item_count() >= 8
        {
            gb.dropped_blocks.reserve(self.entities.item_count());
        }
        let mut steady_retained_boxes: Option<valkyria_render::RetainedEntityBoxPack> = None;
        let mut steady_retained_lit: Option<valkyria_render::RetainedLitEntityPack> = None;
        let mut steady_active = false;
        let mut steady_scache_guard = if gpu_boxes.is_some() && self.entities.non_item_count() >= 8 {
            Some(self.caches.steady_entities.borrow_mut())
        } else {
            None
        };
        if let Some(ref mut scache) = steady_scache_guard
            && let Some(gb) = gpu_boxes.as_deref_mut()
        {
            let skey = CachedSteadyEntitiesKey {
                world_ptr: world as *const ClientWorld as usize,
                content_version: world.content_version,
                chunks_len: world.chunks.len(),
                has_sky: self.has_sky,
                entities_pos_ver: self.entities.pos_version(),
                entities_tick_ver: self.entities.tick_version(),
                meta_ver: self.extended_entities.metadata_version(),
                equip_ver: self.extended_entities.equipment_version(),
                uploaded_skins_len,
                uploaded_capes_len,
                uploaded_maps_len: self.uploaded_map_ids.len() as u32,
                gamemode: self.gamemode,
                self_entity_id: self.self_entity_id,
                has_riding,
                has_creeper_swell,
                has_golem_rose,
                has_saddled_pigs,
                items_handled_by_cache,
            };
            let cdx = active_cam_pos[0] - scache.built_cam_pos[0];
            let cdy = active_cam_pos[1] - scache.built_cam_pos[1];
            let cdz = active_cam_pos[2] - scache.built_cam_pos[2];
            let cam_move_sq = cdx * cdx + cdy * cdy + cdz * cdz;
            let hit = scache.key == Some(skey) && cam_move_sq <= scache.valid_radius_sq;
            if hit {
                steady_active = true;
            } else if scache.last_seen_key == Some(skey) {
                self.build_steady_entities_snapshot(
                    scache,
                    skey,
                    active_cam_pos,
                    has_riding,
                    has_creeper_swell,
                    has_golem_rose,
                    has_saddled_pigs,
                    uploaded_skins_len,
                    uploaded_capes_len,
                    &mut light_sampler,
                    &armor_stand_cache,
                    &frame_cache,
                    &mob_cache,
                    &player_cache,
                );
                steady_active = true;
            } else {
                scache.last_seen_key = Some(skey);
            }
            if steady_active {
                steady_retained_boxes = scache.static_box_pack.clone();
                steady_retained_lit = scache.static_lit_pack.clone();
                Self::replay_steady_entities_snapshot(
                    scache,
                    partial_ticks,
                    gb,
                    &mut skin_key_to_slot,
                    &mut extruded_buckets,
                    &mut recycled_bufs,
                    &mut entity_batches,
                );
            }
        }

        let skip_entity_loop = (items_handled_by_cache && self.entities.non_item_count() == 0)
            || (steady_active
                && steady_scache_guard
                    .as_ref()
                    .is_some_and(|g| g.dynamic_ids.is_empty()));
        if !skip_entity_loop {
        let mut full_iter = if !steady_active {
            Some(self.entities.iter())
        } else {
            None
        };
        let mut dyn_idx = 0usize;
        while let Some(ent) = if let Some(ref mut it) = full_iter {
            it.next().map(|(_, e)| e)
        } else {
            let ids = &steady_scache_guard.as_ref().unwrap().dynamic_ids;
            let mut found = None;
            while dyn_idx < ids.len() {
                let eid = ids[dyn_idx];
                dyn_idx += 1;
                if let Some(e) = self.entities.get(eid) {
                    found = Some(e);
                    break;
                }
            }
            found
        } {
            if ent.id == self.self_entity_id {
                continue;
            }
            // Ultra-fast direct path for dropped `EntityKind::Item` (skips all multi-branch
            // kind/frustum/blaze/death/hurt checks and touches only the 8-byte L2-resident
            // `dropped_items_fast` map on 1,750-item TNT craters!).
            if matches!(ent.kind, EntityKind::Item) {
                if items_handled_by_cache {
                    continue;
                }
                let p = if ent.x == ent.prev_x && ent.y == ent.prev_y && ent.z == ent.prev_z {
                    [ent.x as f32, ent.y as f32, ent.z as f32]
                } else {
                    let pos = ent.interpolated_pos(partial_ticks);
                    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
                };
                let dx = p[0] - active_cam_pos[0];
                let dy = p[1] - active_cam_pos[1];
                let dz = p[2] - active_cam_pos[2];
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if dist_sq > 64.0_f32 * 64.0_f32 {
                    continue;
                }
                if let Some(frustum) = view_frustum
                    && dist_sq > 16.0
                    && !frustum.intersects_sphere([p[0], p[1] + 0.425, p[2]], 1.92)
                {
                    continue;
                }
                let (bl, sl) = light_sampler.sample(p, 0.4, ent.burning);
                if ent.burning {
                    let (fire0_uv, fire1_uv) = get_fire_uvs();
                    append_entity_fire_overlay(
                        p,
                        ent.width.max(0.3),
                        0.4,
                        cam_right,
                        fire0_uv,
                        fire1_uv,
                        &mut fire_verts,
                        &mut fire_indices,
                    );
                }
                let (stack_opt, fast_item, pre_glint) =
                    if let Some(fi) = self.extended_entities.dropped_item_fast(ent.id) {
                        if !fi.has_visual_nbt {
                            (None, Some((fi.item_id, fi.count, fi.damage, fi.has_glint)), Some(fi.has_glint))
                        } else {
                            let ext_opt = self.extended_entities.state(ent.id);
                            (
                                ext_opt.and_then(|s| s.dropped_item.as_ref()),
                                None,
                                Some(fi.has_glint),
                            )
                        }
                    } else {
                        (None, Some((1, 1, 0, false)), Some(false))
                    };
                let hx = (ent.id as f32) * 0.73;
                let hover_start = hx
                    - (hx * (1.0 / std::f32::consts::TAU)).floor() * std::f32::consts::TAU;
                self.append_dropped_item_lit(
                    p,
                    stack_opt,
                    fast_item,
                    ent.age_ticks as f32,
                    partial_ticks,
                    hover_start,
                    self.item_physics.pose(ent, partial_ticks, hover_start),
                    bl,
                    sl,
                    pre_glint,
                    gpu_boxes.as_deref_mut(),
                    dropped_uv_fast,
                    &mut dropped_uv_map,
                    dropped_flat_fast,
                    &mut dropped_flat_gpu_cache,
                    has_gpu_boxes.then_some(&mut extruded_buckets),
                    &mut recycled_bufs,
                    &mut entity_batches,
                );
                continue;
            }
            // Fast skip for multiplayer lobby hologram ArmorStands (`Object(78)` with `invisible`
            // and no equipment): saves frustum tests, light lookups, and pose setup on 200+ holograms!
            if matches!(ent.kind, EntityKind::Object(78))
                && ent.invisible
                && !ent.burning
                && self.extended_entities.equipment(ent.id).is_none()
            {
                continue;
            }
            let p = if ent.x == ent.prev_x && ent.y == ent.prev_y && ent.z == ent.prev_z {
                [ent.x as f32, ent.y as f32, ent.z as f32]
            } else {
                let pos = ent.interpolated_pos(partial_ticks);
                [pos[0] as f32, pos[1] as f32, pos[2] as f32]
            };
            // Vanilla 1.8.9 `Entity.isInRangeToRenderDist` distance culling + live frustum culling
            // (exempting large/boss/beam `ignoreFrustumCheck` entities & immediate camera neighbors).
            let dx = p[0] - active_cam_pos[0];
            let dy = p[1] - active_cam_pos[1];
            let dz = p[2] - active_cam_pos[2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            let ignore_frustum = matches!(
                ent.kind,
                EntityKind::Mob(53 | 63 | 64) | EntityKind::Object(200) | EntityKind::Lightning
            );
            let max_render_dist_sq = if ignore_frustum || matches!(ent.kind, EntityKind::Mob(56)) {
                256.0_f32 * 256.0_f32
            } else if matches!(ent.kind, EntityKind::Player { .. }) {
                128.0_f32 * 128.0_f32
            } else {
                let avg_edge = ((ent.width * 2.0 + ent.height) * (1.0 / 3.0)).max(1.0);
                let d = (avg_edge * 64.0).clamp(64.0, 192.0);
                d * d
            };
            if dist_sq > max_render_dist_sq {
                continue;
            }
            if let Some(frustum) = view_frustum
                && !ignore_frustum
                && dist_sq > 16.0
            {
                let pad_xz = ent.width.max(0.6) * 0.5 + 0.85;
                let pad_y = ent.height.max(0.6) + 0.85;
                let aabb_min = [p[0] - pad_xz, p[1] - 0.6, p[2] - pad_xz];
                let aabb_max = [p[0] + pad_xz, p[1] + pad_y, p[2] + pad_xz];
                if !frustum.intersects_aabb(aabb_min, aabb_max) {
                    continue;
                }
            }
            let ext_opt = if matches!(ent.kind, EntityKind::Object(78)) {
                None
            } else {
                self.extended_entities.state(ent.id)
            };
            // Vanilla `EntityBlaze.isBurning()` (`EntityBlaze.java:128`) renders fire when DW 16 bit 0 is set,
            // and `EntityBlaze.getBrightnessForRender` (`EntityBlaze.java:69`) + `EntityMagmaCube.getBrightnessForRender`
            // (`EntityMagmaCube.java:40`) always return fullbright `(15, 15)` (`15728880`).
            let is_blaze_burning = matches!(ent.kind, EntityKind::Mob(61))
                && ext_opt
                    .and_then(|e| e.blaze())
                    .is_some_and(|b| b.on_fire_attack);
            // Exact vanilla `Render.doRenderShadowAndFire` (`Render.java:250`):
            // Spectators NEVER render 3D burning fire flames!
            let ent_burning = !ent.is_spectator && (ent.burning || is_blaze_burning);
            let fullbright_mob = matches!(ent.kind, EntityKind::Mob(61 | 62));
            let (bl, sl) = if fullbright_mob {
                (15, 15)
            } else {
                light_sampler.sample(p, ent.height.max(0.4), ent_burning)
            };
            if ent_burning {
                let (fire0_uv, fire1_uv) = get_fire_uvs();
                append_entity_fire_overlay(
                    p,
                    ent.width.max(0.3),
                    ent.height.max(0.4),
                    cam_right,
                    fire0_uv,
                    fire1_uv,
                    &mut fire_verts,
                    &mut fire_indices,
                );
            }
            // Vanilla `RendererLivingEntity.renderModel`: do NOT skip invisible living entities early!
            // Invisible players & mobs hide ONLY their base body/cape (or render 0.15 alpha for
            // same-team `seeFriendlyInvisibles` / Spectator viewers), while keeping armor, held items,
            // worn heads, stuck arrows, and Spider/Enderman glowing eyes visible!
            let ent_death = ext_opt
                .map(|s| {
                    if s.death_ticks > 0 {
                        s.death_ticks as f32 + partial_ticks
                    } else {
                        0.0
                    }
                })
                .unwrap_or(0.0);
            let overlay = hurt_overlay(ent.hurt_time > 0 || ent_death > 0.0);

            match &ent.kind {
                EntityKind::Item => {}
                EntityKind::Player { uuid, name } => {
                    // Exact vanilla `RenderPlayer`: Spectators are hidden for non-spectators!
                    if ent.is_spectator && self.gamemode != 3 {
                        continue;
                    }
                    // Level-2 steady-pose remote Player cache: reuses all 8 static body/head/leg boxes +
                    // static helmet/chest-torso/leggings/boots boxes + resolved held item, while recomputing
                    // ONLY the 2 breathing arms + chestplate sleeves + held item transform bit-for-bit!
                    let detail = self.extras.skin_depth > 0. && !self.extras.local_layers_only &&
                        dist_sq <= 14. * 14. && self.uploaded_skin_keys.contains(&skin_key_from_uuid(*uuid));
                    let can_cache_player_pre = gpu_boxes.is_some() && !detail
                        && !self.uploaded_cape_keys.contains(&skin_key_from_uuid(*uuid))
                        && !ent.invisible
                        && !ent.is_spectator
                        && ent_death <= 0.0
                        && ent.sleeping_bed_pos.is_none()
                        && !ent.using_item
                        && ent.swing_progress == 0.0
                        && ent.prev_swing_progress == 0.0
                        && (!has_riding || self.extended_entities.riding().vehicle_of(ent.id).is_none())
                        && ext_opt.is_none_or(|s| s.stuck_arrow_count == 0);
                    let player_cache_key = if can_cache_player_pre {
                        let p_eff = if ent.sneaking {
                            [p[0], p[1] - 0.125, p[2]]
                        } else {
                            p
                        };
                        let body_yaw_deg = ent.interpolated_render_yaw_offset(partial_ticks);
                        let head_yaw_deg = ent.interpolated_head_yaw(partial_ticks);
                        let head_pitch_deg = ent.interpolated_pitch(partial_ticks);
                        let limb_swing = ent.interpolated_limb_swing(partial_ticks);
                        let limb_swing_amt = ent.interpolated_limb_swing_amount(partial_ticks);
                        let p_key = CachedPlayerKey {
                            flash: pack_rgba8_unorm(overlay),
                            pos: [p_eff[0].to_bits(), p_eff[1].to_bits(), p_eff[2].to_bits()],
                            body_yaw: body_yaw_deg.to_bits(),
                            head_yaw: head_yaw_deg.to_bits(),
                            head_pitch: head_pitch_deg.to_bits(),
                            limb_swing: limb_swing.to_bits(),
                            limb_swing_amt: limb_swing_amt.to_bits(),
                            flags: (ent.sneaking as u8) | (((ent.hurt_time > 0) as u8) << 1),
                            bl,
                            sl,
                            ent_gen: ent.meta_gen,
                            meta_rev: ext_opt.map_or(0, |s| s.rev()),
                            equip_rev: self.extended_entities.entity_equip_rev(ent.id),
                            uploaded_skins_len,
                            uploaded_capes_len,
                        };
                        if let Some(entry) = player_cache.get(&ent.id)
                            && entry.key == p_key
                            && let Some(gb) = gpu_boxes.as_deref_mut()
                        {
                            let age_in_ticks = ent.age_ticks as f32 + partial_ticks;
                            let mut arm_pose = entry.arm_pose;
                            let start_idx = gb.opaque.len();
                            gb.opaque.extend_from_slice(&entry.static_opaque);
                            if let Some((sk, slim)) = entry.remote_skin {
                                let idx = *skin_key_to_slot.entry(sk).or_insert_with(|| {
                                    let i = gb.skin_keys.len() as u32;
                                    gb.skin_keys.push(sk);
                                    i
                                });
                                let layer = entity_box_layers::encode_remote_skin(idx, slim);
                                for inst in &mut gb.opaque
                                    [start_idx..start_idx + entry.static_body_box_count as usize]
                                {
                                    inst.set_tex_layer(layer);
                                }
                                arm_pose.tex_layer = layer;
                            }
                            if !entry.custom_head_boxes.is_empty() {
                                gb.opaque.reserve(entry.custom_head_boxes.len());
                                for &(skin_key, fallback_alex, mut skin_box) in
                                    &entry.custom_head_boxes
                                {
                                    let idx = *skin_key_to_slot.entry(skin_key).or_insert_with(
                                        || {
                                            let i = gb.skin_keys.len() as u32;
                                            gb.skin_keys.push(skin_key);
                                            i
                                        },
                                    );
                                    skin_box.set_tex_layer(entity_box_layers::encode_remote_skin(
                                        idx,
                                        fallback_alex,
                                    ));
                                    gb.opaque.push(skin_box);
                                }
                            }
                            if !entry.static_glint.is_empty() {
                                gb.glint_armor.extend_from_slice(&entry.static_glint);
                            }
                            let (right_arm, armor_rarm, armor_larm) =
                                arm_pose.append_dynamic_arms(age_in_ticks, gb.opaque);
                            if let Some(ca) = entry.chestplate_arms {
                                if ca.has_glint {
                                    append_player_chestplate_arms_from_mats(
                                        armor_rarm,
                                        armor_larm,
                                        ca.color_u32,
                                        ca.overlay_u32,
                                        bl,
                                        sl,
                                        ca.tex_layer,
                                        None,
                                        64,
                                        gb.glint_armor,
                                    );
                                    if let Some(ov_tex) = ca.leather_overlay_layer {
                                        append_player_chestplate_arms_from_mats(
                                            armor_rarm,
                                            armor_larm,
                                            pack_rgba8_unorm([1.0; 4]),
                                            ca.overlay_u32,
                                            bl,
                                            sl,
                                            ov_tex,
                                            None,
                                            64,
                                            gb.opaque,
                                        );
                                    }
                                } else {
                                    append_player_chestplate_arms_from_mats(
                                        armor_rarm,
                                        armor_larm,
                                        ca.color_u32,
                                        ca.overlay_u32,
                                        bl,
                                        sl,
                                        ca.tex_layer,
                                        ca.leather_overlay_layer,
                                        64,
                                        gb.opaque,
                                    );
                                }
                            }
                            if let Some(held) = entry.held_item {
                                let full_mat =
                                    arm_pose.held_item_layer_matrix(right_arm) * held.local_mat;
                                extruded_buckets.push_instance(
                                    held.bucket_key,
                                    GpuExtrudedItemInstance::from_transform(
                                        full_mat,
                                        held.base_color,
                                        held.overlay_color,
                                        bl,
                                        sl,
                                    ),
                                );
                            }
                            continue;
                        }
                        Some(p_key)
                    } else {
                        None
                    };
                    let equip = self.extended_entities.equipment(ent.id);
                    let effective_held: Option<&ItemStack> = if ent.is_spectator {
                        None
                    } else {
                        equip.and_then(|eq| eq.slots[0].as_ref()).filter(|st| st.item_id > 0)
                    };
                    let held_id = effective_held.map(|st| st.item_id).unwrap_or(0);
                    let held_right = if held_id <= 0 {
                        0
                    } else if ent.using_item && is_sword(held_id) {
                        3
                    } else {
                        1
                    };
                    let aimed_bow = ent.using_item && held_id == 261;
                    let vehicle_id = if has_riding {
                        self.extended_entities.riding().vehicle_of(ent.id)
                    } else {
                        None
                    };
                    let ent_riding = vehicle_id.is_some();
                    let remote_sleep_pose = if !ent.is_spectator && ent_death <= 0.0 {
                        ent.sleeping_bed_pos
                            .map(|bed_pos| sleeping_bed_render_pose(world, bed_pos))
                    } else {
                        None
                    };
                    // Exact vanilla `RenderPlayer.doRender` (`RenderPlayer.java:46-48`) + `renderLivingAt` (`:139-145`):
                    // sneaking lowers remote player by `0.125`; sleeping shifts by `renderOffsetX/Z` (`±1.8`)!
                    let p = if let Some((off, _)) = remote_sleep_pose {
                        [p[0] + off[0], p[1] + off[1], p[2] + off[2]]
                    } else if ent.sneaking && !ent_riding {
                        [p[0], p[1] - 0.125, p[2]]
                    } else {
                        p
                    };
                    let raw_head_yaw = ent.interpolated_head_yaw(partial_ticks);
                    let (body_yaw_deg, head_yaw_deg) = if let Some(mount_id) = vehicle_id
                        && let Some(mount) = self.entities.get(mount_id)
                        && matches!(mount.kind, EntityKind::Mob(_) | EntityKind::Player { .. })
                    {
                        let vy = mount.interpolated_render_yaw_offset(partial_ticks);
                        let clamped = wrap_deg_180(raw_head_yaw - vy).clamp(-85.0, 85.0);
                        let mut body = raw_head_yaw - clamped;
                        if clamped * clamped > 2500.0 {
                            body += clamped * 0.2;
                        }
                        (body, raw_head_yaw)
                    } else {
                        (ent.interpolated_render_yaw_offset(partial_ticks), raw_head_yaw)
                    };
                    let resolved_opt = self.skin_cache.get(*uuid);
                    let anim = PlayerAnimState {
                        limb_swing: ent.interpolated_limb_swing(partial_ticks),
                        limb_swing_amount: ent.interpolated_limb_swing_amount(partial_ticks),
                        age_in_ticks: ent.age_ticks as f32 + partial_ticks,
                        head_yaw_deg,
                        head_pitch_deg: ent.interpolated_pitch(partial_ticks),
                        body_yaw_deg,
                        swing_progress: ent.interpolated_swing_progress(partial_ticks),
                        is_sneaking: ent.sneaking,
                        held_item_right: held_right,
                        aimed_bow,
                        hurt_flash: false, // Exact vanilla GL_INTERPOLATE [1, 0, 0, 0.3] is applied via LitEntityBatch::overlay_color
                    };
                    let mut p_anim = valkyria_models::mobs::player::PlayerAnimState::from(anim);
                    p_anim.is_riding = ent_riding;
                    p_anim.aiming_bow = aimed_bow;
                    p_anim.death_time = ent_death;
                    p_anim.slim_arms = resolved_opt
                        .map(|r| r.is_slim_alex)
                        .unwrap_or_else(|| is_slim_skin(*uuid));
                    let remote_skin_parts = ext_opt
                        .and_then(|s| s.player())
                        .map(|pm| pm.skin_parts)
                        .unwrap_or(0x7F);
                    p_anim.hidden_skin_parts = (!remote_skin_parts) & 0x7F;
                    p_anim.head_only = ent.is_spectator;
                    p_anim.sleeping_bed_yaw_deg = remote_sleep_pose.map(|(_, yaw)| yaw);
                    let see_invis_translucent = (ent.invisible || ent.is_spectator)
                        && (self.gamemode == 3
                            || self
                                .scoreboard
                                .can_viewer_see_invisible_teammate(&self.username, name));
                    // Exact vanilla `RendererLivingEntity.rotateCorpse` (`RendererLivingEntity.java:340-356`):
                    // `Dinnerbone`/`Grumm` applies ONLY when alive (`deathTime == 0`), NOT sleeping,
                    // AND for players ONLY when `EnumPlayerModelParts.CAPE` (`0x01`) is enabled!
                    let player_upside_down = ent_death <= 0.0
                        && remote_sleep_pose.is_none()
                        && !ent.is_spectator
                        && (remote_skin_parts & 0x01) != 0
                        && matches!(name.as_bytes().first(), Some(b'D' | b'G' | 0xC2))
                        && is_name_tag_upside_down(&strip_name_formatting(name));
                    let skin_key = skin_key_from_uuid(*uuid);
                    let has_remote_cape = !ent.invisible
                        && !ent.is_spectator
                        && (remote_skin_parts & 0x01) != 0
                        && !self.uploaded_cape_keys.is_empty()
                        && resolved_opt.is_some_and(|r| r.cape_rgba.is_some())
                        && self.uploaded_cape_keys.contains(&skin_key);
                    if let Some(p_key) = player_cache_key
                        && !player_upside_down
                        && !has_remote_cape
                        && let Some(gb) = gpu_boxes.as_deref_mut()
                    {
                        let (layer, remote_skin) = if !self.uploaded_skin_keys.is_empty()
                            && resolved_opt.is_some()
                            && self.uploaded_skin_keys.contains(&skin_key)
                        {
                            let idx = *skin_key_to_slot.entry(skin_key).or_insert_with(|| {
                                let i = gb.skin_keys.len() as u32;
                                gb.skin_keys.push(skin_key);
                                i
                            });
                            (
                                entity_box_layers::encode_remote_skin(idx, p_anim.slim_arms),
                                Some((skin_key, p_anim.slim_arms)),
                            )
                        } else if p_anim.slim_arms {
                            (entity_box_layers::ALEX, None)
                        } else {
                            (entity_box_layers::STEVE, None)
                        };
                        let opaque_start = gb.opaque.len();
                        let glint_start = gb.glint_armor.len();
                        let out_start = entity_batches.len();
                        let (static_mats, arm_pose) =
                            valkyria_models::mobs::player::append_player_static_boxes_and_arm_pose(
                                p,
                                &p_anim,
                                [1.0, 1.0, 1.0, 1.0],
                                overlay,
                                bl,
                                sl,
                                layer,
                                gb.opaque,
                            );
                        let static_body_box_count = (gb.opaque.len() - opaque_start) as u8;
                        let mut chestplate_arms: Option<CachedChestplateArms> = None;
                        let mut worn_head_ok = true;
                        let mut worn_head_start = gb.opaque.len();
                        if let Some(equip) = equip {
                            let overlay_u32 = pack_rgba8_unorm(overlay);
                            for slot_idx in 1..=4 {
                                if let Some(st) = &equip.slots[slot_idx]
                                    && let Some(spec) = ArmorPieceSpec::from_item_id(
                                        st.item_id.max(0) as u16,
                                        equip.slot_leather_dye(slot_idx),
                                        equip.slot_glint(slot_idx),
                                    )
                                {
                                    let (tex_layer, ov_layer) = Self::armor_box_layers_for(
                                        spec.tier,
                                        spec.slot.layer_index(),
                                    );
                                    let (base_dst, base_ov) = if spec.has_glint {
                                        (&mut *gb.glint_armor, None)
                                    } else {
                                        (&mut *gb.opaque, ov_layer)
                                    };
                                    append_player_armor_static_from_mats(
                                        static_mats,
                                        &spec,
                                        overlay,
                                        bl,
                                        sl,
                                        tex_layer,
                                        base_ov,
                                        64,
                                        base_dst,
                                    );
                                    if spec.has_glint
                                        && spec.tier == ArmorTier::Leather
                                        && let Some(ov_tex) = ov_layer
                                    {
                                        let ov_spec = ArmorPieceSpec {
                                            tier: ArmorTier::Leather,
                                            slot: spec.slot,
                                            leather_dye_rgb: Some(0x00FF_FFFF),
                                            has_glint: false,
                                        };
                                        append_player_armor_static_from_mats(
                                            static_mats,
                                            &ov_spec,
                                            overlay,
                                            bl,
                                            sl,
                                            ov_tex,
                                            None,
                                            64,
                                            gb.opaque,
                                        );
                                    }
                                    if spec.slot == ArmorLayerSlot::Chestplate {
                                        chestplate_arms = Some(CachedChestplateArms {
                                            color_u32: pack_rgba8_unorm(spec.resolve_color()),
                                            overlay_u32,
                                            tex_layer,
                                            leather_overlay_layer: if spec.tier == ArmorTier::Leather {
                                                ov_layer
                                            } else {
                                                None
                                            },
                                            has_glint: spec.has_glint,
                                        });
                                    }
                                }
                            }
                            worn_head_start = gb.opaque.len();
                            if let Some(helm) = &equip.slots[4]
                                && !matches!(helm.item_id, 298..=317)
                            {
                                self.append_worn_head_item_ex(
                                    p,
                                    &anim,
                                    helm,
                                    PLAYER_RENDER_SCALE,
                                    false,
                                    false,
                                    0.0,
                                    bl,
                                    sl,
                                    overlay,
                                    Some(gb),
                                    Some(&mut skin_key_to_slot),
                                    &mut entity_batches,
                                );
                                if entity_batches.len() != out_start {
                                    worn_head_ok = false;
                                }
                            }
                        }
                        let mut static_opaque = gb.opaque[opaque_start..worn_head_start].to_vec();
                        let mut custom_head_boxes = Vec::new();
                        for &b in &gb.opaque[worn_head_start..] {
                            let raw = b.tex_layer();
                            if (raw & entity_box_layers::SKIN_KEY_FLAG) != 0 {
                                let idx = (raw & entity_box_layers::SKIN_INDEX_MASK) as usize;
                                if let Some(&sk) = gb.skin_keys.get(idx) {
                                    let fallback_alex =
                                        (raw & entity_box_layers::SKIN_FALLBACK_ALEX_FLAG) != 0;
                                    custom_head_boxes.push((sk, fallback_alex, b));
                                } else {
                                    worn_head_ok = false;
                                    break;
                                }
                            } else {
                                static_opaque.push(b);
                            }
                        }
                        let static_glint = gb.glint_armor[glint_start..].to_vec();
                        let (right_arm, armor_rarm, armor_larm) =
                            arm_pose.append_dynamic_arms(anim.age_in_ticks, gb.opaque);
                        if let Some(ca) = chestplate_arms {
                            if ca.has_glint {
                                append_player_chestplate_arms_from_mats(
                                    armor_rarm,
                                    armor_larm,
                                    ca.color_u32,
                                    ca.overlay_u32,
                                    bl,
                                    sl,
                                    ca.tex_layer,
                                    None,
                                    64,
                                    gb.glint_armor,
                                );
                                if let Some(ov_tex) = ca.leather_overlay_layer {
                                    append_player_chestplate_arms_from_mats(
                                        armor_rarm,
                                        armor_larm,
                                        pack_rgba8_unorm([1.0; 4]),
                                        ca.overlay_u32,
                                        bl,
                                        sl,
                                        ov_tex,
                                        None,
                                        64,
                                        gb.opaque,
                                    );
                                }
                            } else {
                                append_player_chestplate_arms_from_mats(
                                    armor_rarm,
                                    armor_larm,
                                    ca.color_u32,
                                    ca.overlay_u32,
                                    bl,
                                    sl,
                                    ca.tex_layer,
                                    ca.leather_overlay_layer,
                                    64,
                                    gb.opaque,
                                );
                            }
                        }
                        let mut cached_held: Option<CachedPlayerHeldGpu> = None;
                        let mut held_ok = true;
                        if let Some(held_st) = effective_held {
                            let held_glint = equip.map(|eq| eq.slot_glint(0));
                            let variant = if held_st.item_id == 346
                                && self.has_active_fishing_bobber(ent.id)
                            {
                                ThirdPersonItemVariant::FishingRodCast
                            } else {
                                ThirdPersonItemVariant::Default
                            };
                            let out_before_held = entity_batches.len();
                            self.append_third_person_held_item_at_matrix_lit(
                                || arm_pose.held_item_layer_matrix(right_arm),
                                held_st,
                                variant,
                                bl,
                                sl,
                                held_glint,
                                Some(&mut tp_extruded_gpu_cache),
                                Some(&mut extruded_buckets),
                                recycled_bufs.as_deref_mut(),
                                &mut entity_batches,
                            );
                            let tp_can_fast_cache =
                                !matches!(held_st.item_id, 298..=301 | 373 | 401 | 402)
                                    || held_st.nbt.is_none();
                            if entity_batches.len() == out_before_held
                                && tp_can_fast_cache
                                && builtin_tile_entity_for_item(held_st.item_id).is_none()
                            {
                                let has_glint =
                                    held_glint.unwrap_or_else(|| stack_has_glint(held_st));
                                if valkyria_models::held_item_3d::third_person_extruded_atlas_kind(
                                    held_st.item_id,
                                )
                                .is_some()
                                {
                                    let var_tag: u8 = match variant {
                                        ThirdPersonItemVariant::FishingRodCast => 4,
                                        _ => 0,
                                    };
                                    if let Some(&(mesh_id, is_block, base_color, overlay_color)) =
                                        tp_extruded_gpu_cache.get(&(
                                            held_st.item_id,
                                            held_st.damage,
                                            var_tag,
                                        ))
                                    {
                                        cached_held = Some(CachedPlayerHeldGpu {
                                            bucket_key: (mesh_id, is_block, has_glint),
                                            local_mat: valkyria_models::held_item_3d::third_person_flat_item_local_matrix(held_st.item_id),
                                            base_color,
                                            overlay_color,
                                        });
                                    } else {
                                        held_ok = false;
                                    }
                                } else if valkyria_models::held_item_3d::is_block_item(
                                    held_st.item_id,
                                ) {
                                    if let Some(&(mesh_id, is_block, base_color, overlay_color)) =
                                        tp_extruded_gpu_cache.get(&(
                                            held_st.item_id,
                                            held_st.damage,
                                            5u8,
                                        ))
                                    {
                                        cached_held = Some(CachedPlayerHeldGpu {
                                            bucket_key: (mesh_id, is_block, has_glint),
                                            local_mat: valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::third_person_held_block_local_matrix(),
                                            base_color,
                                            overlay_color,
                                        });
                                    } else {
                                        held_ok = false;
                                    }
                                } else {
                                    held_ok = false;
                                }
                            } else {
                                held_ok = false;
                            }
                        }
                        if worn_head_ok && held_ok && entity_batches.len() == out_start {
                            if player_cache.len() >= 1024 {
                                player_cache.clear();
                            }
                            player_cache.insert(
                                ent.id,
                                CachedPlayerGpu {
                                    key: p_key,
                                    static_opaque,
                                    custom_head_boxes,
                                    static_glint,
                                    static_body_box_count,
                                    remote_skin,
                                    arm_pose,
                                    chestplate_arms,
                                    held_item: cached_held,
                                },
                            );
                        }
                        continue;
                    }
                    let player_batch_start = entity_batches.len();
                    let mut remote_limbs = None;
                    if (!ent.invisible && !ent.is_spectator) || see_invis_translucent {
                        let layers = resolved_opt.filter(|_|detail);
                        let has_body = if let Some(gb) = gpu_boxes.as_deref_mut().filter(|_|layers.is_none()) {
                            let layer = if !self.uploaded_skin_keys.is_empty()
                                && resolved_opt.is_some()
                                && self.uploaded_skin_keys.contains(&skin_key)
                            {
                                let idx = *skin_key_to_slot.entry(skin_key).or_insert_with(|| {
                                    let i = gb.skin_keys.len() as u32;
                                    gb.skin_keys.push(skin_key);
                                    i
                                });
                                entity_box_layers::encode_remote_skin(idx, p_anim.slim_arms)
                            } else if p_anim.slim_arms {
                                entity_box_layers::ALEX
                            } else {
                                entity_box_layers::STEVE
                            };
                            let ud_h = if player_upside_down {
                                Some(ent.height)
                            } else {
                                None
                            };
                            let (color, dst) = if see_invis_translucent {
                                ([1.0, 1.0, 1.0, 0.15], &mut *gb.translucent)
                            } else {
                                ([1.0, 1.0, 1.0, 1.0], &mut *gb.opaque)
                            };
                            let limbs = valkyria_models::mobs::player::append_player_box_instances(
                                p, &p_anim, ud_h, color, overlay, bl, sl, layer, dst,
                            );
                            if remote_sleep_pose.is_none() {
                                remote_limbs = Some(limbs);
                            }
                            true
                        } else {
                            let (mut body_v, mut body_i) = recycled_bufs
                                .as_deref_mut()
                                .and_then(|pool| pool.pop())
                                .unwrap_or_else(|| {
                                    (Vec::with_capacity(288), Vec::with_capacity(432))
                                });
                            body_v.clear();
                            body_i.clear();
                            valkyria_models::mobs::player::build_player_mesh(
                                p,
                                &p_anim,
                                &mut body_v,
                                &mut body_i,
                            );
                            if let Some(skin) = layers {
                                let start = if p_anim.head_only {24} else {144};
                                if let Some(mask) = self.extras.skin_masks.get(&skin_key) {
                                    valkyria_models::cosmetics::extrude_mask(&mut body_v, &mut body_i,
                                        start, mask, self.extras.skin_depth);
                                } else {
                                    valkyria_models::cosmetics::extrude_skin(&mut body_v, &mut body_i,
                                        start, &skin.skin_rgba, self.extras.skin_depth);
                                }
                            }
                            if !body_v.is_empty() {
                                let tex = if resolved_opt.is_some()
                                    && self.uploaded_skin_keys.contains(&skin_key)
                                {
                                    EntityBatchTexture::CachedPlayerSkin(skin_key)
                                } else if p_anim.slim_arms {
                                    EntityBatchTexture::Extra(ExtraEntityTexture::Alex)
                                } else {
                                    EntityBatchTexture::Mob(MobTextureKey::Steve)
                                };
                                if see_invis_translucent {
                                    for v in &mut body_v {
                                        v.color[3] = 0.15;
                                    }
                                    entity_batches.push(
                                        LitEntityBatch::translucent(
                                            tex, body_v, body_i, bl, sl, false,
                                        )
                                        .with_overlay_color(overlay),
                                    );
                                } else if !player_upside_down && overlay == [0.0; 4] {
                                    append_cached_opaque_lit_slice(
                                        &mut entity_batches,
                                        &mut recycled_bufs,
                                        tex,
                                        &body_v,
                                        &body_i,
                                        bl,
                                        sl,
                                        false,
                                        false,
                                        None,
                                    );
                                    if let Some(pool) = recycled_bufs.as_deref_mut()
                                        && pool.len() < 128
                                    {
                                        pool.push((body_v, body_i));
                                    }
                                } else {
                                    entity_batches.push(
                                        LitEntityBatch::opaque(tex, body_v, body_i, bl, sl)
                                            .with_overlay_color(overlay),
                                    );
                                }
                                true
                            } else {
                                if let Some(pool) = recycled_bufs.as_deref_mut()
                                    && pool.len() < 128
                                {
                                    pool.push((body_v, body_i));
                                }
                                false
                            }
                        };
                        if has_body
                            && !ent.invisible
                            && !ent.is_spectator
                            && (remote_skin_parts & 0x01) != 0
                            && !self.uploaded_cape_keys.is_empty()
                            && resolved_opt.is_some_and(|r| r.cape_rgba.is_some())
                            && self.uploaded_cape_keys.contains(&skin_key)
                        {
                            let fallback_cape = CapePhysicsState::at_position(
                                [p[0] as f64, p[1] as f64, p[2] as f64],
                                anim.body_yaw_deg,
                            );
                            let cape_state = self
                                .remote_cape_states
                                .get(&ent.id)
                                .unwrap_or(&fallback_cape);
                            let mut cv = Vec::new();
                            let mut ci = Vec::new();
                            build_wavy_cape_mesh(
                                p,
                                &anim,
                                cape_state,
                                partial_ticks, self.extras.cape_wave,
                                &mut cv,
                                &mut ci,
                            );
                            if !cv.is_empty() {
                                // Exact vanilla `LayerCape.shouldCombineTextures() == false`.
                                entity_batches.push(LitEntityBatch::opaque(
                                    EntityBatchTexture::CachedPlayerCape(skin_key),
                                    cv,
                                    ci,
                                    bl,
                                    sl,
                                ));
                            }
                        }
                    }
                    if !ent.is_spectator
                        && let Some(equip) = equip
                    {
                        for slot_idx in 1..=4 {
                            if let Some(st) = &equip.slots[slot_idx]
                                && let Some(spec) = ArmorPieceSpec::from_item_id(
                                    st.item_id.max(0) as u16,
                                    equip.slot_leather_dye(slot_idx),
                                    equip.slot_glint(slot_idx),
                                )
                            {
                                if let Some(gb) = gpu_boxes.as_deref_mut() {
                                    let (tex_layer, ov_layer) = Self::armor_box_layers_for(
                                        spec.tier,
                                        spec.slot.layer_index(),
                                    );
                                    let (base_dst, base_ov) = if spec.has_glint {
                                        (&mut *gb.glint_armor, None)
                                    } else {
                                        (&mut *gb.opaque, ov_layer)
                                    };
                                    if let Some(ref limbs) = remote_limbs {
                                        append_player_armor_box_instances_from_limbs(
                                            limbs, &spec, overlay, bl, sl, tex_layer, base_ov, 64,
                                            base_dst,
                                        );
                                        if spec.has_glint
                                            && spec.tier == ArmorTier::Leather
                                            && let Some(ov_tex) = ov_layer
                                        {
                                            let ov_spec = ArmorPieceSpec {
                                                tier: ArmorTier::Leather,
                                                slot: spec.slot,
                                                leather_dye_rgb: Some(0x00FF_FFFF),
                                                has_glint: false,
                                            };
                                            append_player_armor_box_instances_from_limbs(
                                                limbs, &ov_spec, overlay, bl, sl, ov_tex, None, 64,
                                                gb.opaque,
                                            );
                                        }
                                    } else {
                                        let ud_h = if player_upside_down {
                                            Some(ent.height)
                                        } else {
                                            None
                                        };
                                        append_armor_layer_box_instances(
                                            p,
                                            &anim,
                                            &spec,
                                            ArmorWearerKind::Player,
                                            ent_riding,
                                            ent_death,
                                            ud_h,
                                            overlay,
                                            bl,
                                            sl,
                                            tex_layer,
                                            base_ov,
                                            64,
                                            base_dst,
                                        );
                                        if spec.has_glint
                                            && spec.tier == ArmorTier::Leather
                                            && let Some(ov_tex) = ov_layer
                                        {
                                            let ov_spec = ArmorPieceSpec {
                                                tier: ArmorTier::Leather,
                                                slot: spec.slot,
                                                leather_dye_rgb: Some(0x00FF_FFFF),
                                                has_glint: false,
                                            };
                                            append_armor_layer_box_instances(
                                                p,
                                                &anim,
                                                &ov_spec,
                                                ArmorWearerKind::Player,
                                                ent_riding,
                                                ent_death,
                                                ud_h,
                                                overlay,
                                                bl,
                                                sl,
                                                ov_tex,
                                                None,
                                                64,
                                                gb.opaque,
                                            );
                                        }
                                    }
                                } else {
                                    Self::push_armor_piece_batch(
                                        p,
                                        &anim,
                                        &spec,
                                        ArmorWearerKind::Player,
                                        ent_riding,
                                        ent_death,
                                        bl,
                                        sl,
                                        overlay,
                                        !player_upside_down,
                                        &mut recycled_bufs,
                                        &mut entity_batches,
                                    );
                                }
                            }
                        }
                        if let Some(helm) = &equip.slots[4]
                            && !matches!(helm.item_id, 298..=317)
                        {
                            let mut head_anim = anim;
                            if ent_riding {
                                head_anim.is_sneaking = false;
                            }
                            self.append_worn_head_item_ex(
                                p,
                                &head_anim,
                                helm,
                                PLAYER_RENDER_SCALE,
                                false,
                                false,
                                ent_death,
                                bl,
                                sl,
                                overlay,
                                if !player_upside_down {
                                    gpu_boxes.as_deref_mut()
                                } else {
                                    None
                                },
                                Some(&mut skin_key_to_slot),
                                &mut entity_batches,
                            );
                        }
                    }
                    // Vanilla `LayerArrow`: render stuck arrows regardless of whether `S04` equipment arrived!
                    if !ent.is_spectator {
                        let stuck_arrows = ext_opt.map_or(0, |s| s.stuck_arrow_count) as u32;
                        if stuck_arrows > 0 {
                            let mut sv = Vec::new();
                            let mut si = Vec::new();
                            build_stuck_arrow_mesh(p, &anim, ent.id, stuck_arrows, &mut sv, &mut si);
                            if !sv.is_empty() {
                                entity_batches.push(LitEntityBatch::opaque(
                                    EntityBatchTexture::Extra(ExtraEntityTexture::Arrow),
                                    sv,
                                    si,
                                    bl,
                                    sl,
                                ));
                            }
                        }
                    }
                    if let Some(held_st) = effective_held {
                        let held_glint = equip.map(|eq| eq.slot_glint(0));
                        let variant = if held_st.item_id == 261 && ent.using_item {
                            ThirdPersonItemVariant::BowPulling(2)
                        } else if held_st.item_id == 346 && self.has_active_fishing_bobber(ent.id) {
                            ThirdPersonItemVariant::FishingRodCast
                        } else {
                            ThirdPersonItemVariant::Default
                        };
                        if player_upside_down {
                            let mut ud_tmp = Vec::new();
                            self.append_third_person_held_item_lit(
                                ThirdPersonHolder::Player,
                                p,
                                &anim,
                                held_st,
                                variant,
                                p_anim.slim_arms,
                                false,
                                ent_riding,
                                bl,
                                sl,
                                held_glint,
                                None,
                                Some(&mut tp_extruded_gpu_cache),
                                None,
                                recycled_bufs.as_deref_mut(),
                                &mut ud_tmp,
                            );
                            entity_batches.extend(ud_tmp);
                        } else {
                            self.append_third_person_held_item_lit(
                                ThirdPersonHolder::Player,
                                p,
                                &anim,
                                held_st,
                                variant,
                                p_anim.slim_arms,
                                false,
                                ent_riding,
                                bl,
                                sl,
                                held_glint,
                                if ent_death <= 0.0 {
                                    remote_limbs.as_ref()
                                } else {
                                    None
                                },
                                Some(&mut tp_extruded_gpu_cache),
                                gpu_boxes.as_ref().map(|_| &mut extruded_buckets),
                                recycled_bufs.as_deref_mut(),
                                &mut entity_batches,
                            );
                        }
                    }
                    if player_upside_down {
                        for batch in &mut entity_batches[player_batch_start..] {
                            apply_upside_down_transform(&mut batch.verts, p, ent.height, body_yaw_deg);
                        }
                    }
                }
                EntityKind::Mob(mob_type) => {
                    self.append_remote_mob_entity(
                        ent,
                        mob_type,
                        p,
                        ext_opt,
                        partial_ticks,
                        time_ticks,
                        bl,
                        sl,
                        ent_death,
                        overlay,
                        has_riding,
                        has_creeper_swell,
                        has_golem_rose,
                        has_saddled_pigs,
                        &mut gpu_boxes,
                        &mut mob_cache,
                        &mut tp_extruded_gpu_cache,
                        &mut skin_key_to_slot,
                        &mut extruded_buckets,
                        &mut recycled_bufs,
                        &mut entity_batches,
                    );
                }
                _ => {
                    self.append_remote_object_entity(
                        world,
                        ent,
                        p,
                        ext_opt,
                        partial_ticks,
                        time_ticks,
                        self_yaw_deg,
                        self_pitch_deg,
                        cam_right,
                        cam_up,
                        active_cam_pos,
                        third_person,
                        has_gpu_boxes,
                        bl,
                        sl,
                        uploaded_skins_len,
                        &mut gpu_boxes,
                        &mut frame_cache,
                        &mut armor_stand_cache,
                        &mut last_worn_block_uv,
                        &mut last_worn_block_gpu,
                        &mut tp_extruded_gpu_cache,
                        &mut skin_key_to_slot,
                        &mut extruded_buckets,
                        &mut recycled_bufs,
                        &mut entity_batches,
                    );
                }
            }
        }
        }

        drop(steady_scache_guard);
        drop(frame_cache);

        // Emit all burning entity 3D fire overlays as one fullbright unshaded batch!
        if !fire_verts.is_empty() && !fire_indices.is_empty() {
            let mut fire_batch = LitEntityBatch::opaque(
                EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                fire_verts,
                fire_indices,
                15,
                15,
            )
            .with_unshaded(true);
            fire_batch.fullbright = true;
            entity_batches.push(fire_batch);
        }

        self.append_tile_entities_and_world_extras(
            world,
            partial_ticks,
            time_ticks,
            self_yaw_deg,
            self_pitch_deg,
            cam_right,
            cam_up,
            active_cam_pos,
            view_frustum,
            has_gpu_boxes,
            &mut gpu_boxes,
            &mut light_sampler,
            dropped_uv_fast,
            &mut dropped_uv_map,
            dropped_flat_fast,
            &mut dropped_flat_gpu_cache,
            &mut skin_key_to_slot,
            &mut extruded_buckets,
            &mut recycled_bufs,
            &mut entity_batches,
        );

        if let Some(gb) = gpu_boxes {
            if let Some(steady_pack) = steady_retained_boxes {
                self.merge_or_expand_steady_retained_boxes(steady_pack, gb, &mut skin_key_to_slot);
            }
            if let Some(steady_lit) = steady_retained_lit {
                self.merge_or_expand_steady_retained_lit(
                    steady_lit,
                    gb,
                    &mut recycled_bufs,
                    &mut entity_batches,
                );
            }
            extruded_buckets.active_order.clear();
            for (i, (_, insts)) in extruded_buckets.buckets.iter().enumerate() {
                if !insts.is_empty() {
                    extruded_buckets.active_order.push(i as u16);
                }
            }
            // Sort active draw indices by (is_block_atlas, enchanted, mesh_id) without invalidating `lut`!
            let buckets_ref = &extruded_buckets.buckets;
            extruded_buckets.active_order.sort_unstable_by_key(|&idx| {
                let (mesh_id, is_block, ench) = buckets_ref[idx as usize].0;
                (is_block, ench, mesh_id)
            });
            let any_extruded = !extruded_buckets.active_order.is_empty();
            for &idx in &extruded_buckets.active_order {
                let ((mesh_id, is_block_atlas, enchanted), ref insts) =
                    extruded_buckets.buckets[idx as usize];
                let first_instance = gb.extruded_instances.len() as u32;
                gb.extruded_instances.extend_from_slice(insts);
                gb.extruded_draws.push(valkyria_render::GpuExtrudedItemDraw {
                    mesh_id,
                    is_block_atlas,
                    enchanted,
                    first_instance,
                    instance_count: insts.len() as u32,
                });
            }
            if any_extruded {
                *gb.extruded_mesh_snapshot =
                    Some(Arc::clone(&self.caches.extruded_items.borrow().gpu_snapshot));
            }
        }
        *self.caches.scratch_extruded_buckets.borrow_mut() = extruded_buckets;

        let mut slots = self.caches.scratch_entity_batch_slots.borrow_mut();
        coalesce_lit_entity_batches_into(&mut entity_batches, &mut slots, out_batches, recycled_bufs);
        *self.caches.scratch_unmerged_entity_batches.borrow_mut() = entity_batches;
    }

}
