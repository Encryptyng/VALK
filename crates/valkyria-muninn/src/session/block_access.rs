//! Block interactions, crack overlays, biome tints and block model UVs.

use super::GameSession;
use super::render_world_fx::block_particle_texture_override;
use crate::item_icons::{LILY_PAD_WORLD_TINT_RGB, active_foliage_tint_rgb, active_grass_tint_rgb};
use valkyria_core::{BlockPos, ChunkPos, Face};
use valkyria_models::held_item_3d::HeldBlockFaceUvs;
use valkyria_render::mesher::{biome_tint_rgb_189, compute_biome_tint_189_at};
use valkyria_world::{ClientWorld, TintKind, blocks, face_texture_and_tint};

impl GameSession {
    /// Exact vanilla `PlayerControllerMP.clickBlock` / `onPlayerDestroyBlock` Adventure check
    /// (`PlayerControllerMP.java:77-93, 127-143`): respects `capabilities.allow_edit` & `CanDestroy` NBT.
    #[inline]
    pub fn can_destroy_block_in_gamemode(&self, world: &ClientWorld, pos: BlockPos) -> bool {
        if self.gamemode == 3 {
            return false;
        }
        if self.gamemode == 2 && !self.capabilities.allow_edit {
            let block_id = blocks::block_id(world.get_block(pos.x, pos.y, pos.z));
            return self.inventory.held_item().is_some_and(|st| st.can_destroy_block(block_id));
        }
        true
    }

    /// Exact vanilla 1.8.9 `EntityRenderer.isDrawBlockOutline()` (`EntityRenderer.java:963-984`):
    /// - When `capabilities.allow_edit` is `true` (Survival/Creative): draw outline.
    /// - When Spectator (`gamemode == 3`): draw outline ONLY on `IInventory` TileEntity blocks
    ///   (Chest, Trapped Chest, Furnace, Dispenser, Dropper, Hopper, Brewing Stand, Beacon).
    /// - When Adventure (`!allow_edit`): draw outline ONLY if held item `CanDestroy` or `CanPlaceOn`
    ///   matches the targeted block.
    #[inline]
    pub fn should_draw_block_outline(&self, world: &ClientWorld, pos: BlockPos) -> bool {
        if self.capabilities.allow_edit {
            return true;
        }
        let block_id = blocks::block_id(world.get_block(pos.x, pos.y, pos.z));
        if self.gamemode == 3 {
            matches!(block_id, 23 | 54 | 61 | 62 | 117 | 138 | 146 | 154 | 158)
        } else {
            self.inventory
                .held_item()
                .is_some_and(|st| st.can_destroy_block(block_id) || st.can_place_on_block(block_id))
        }
    }

    /// Remove all tracked End Portal (`119`) tile positions inside chunk `(chunk_x, chunk_z)`.
    pub(super) fn remove_end_portals_in_chunk(&mut self, chunk_x: i32, chunk_z: i32) {
        let before = self.end_portals.len();
        self.end_portals
            .retain(|p| p.x.div_euclid(16) != chunk_x || p.z.div_euclid(16) != chunk_z);
        if self.end_portals.len() != before {
            self.end_portals_version = self.end_portals_version.wrapping_add(1);
        }
    }

    /// Scan chunk `(chunk_x, chunk_z)` in `world` and synchronize `self.end_portals` with every
    /// End Portal block (`119`) present (handles `S21 ChunkData` and `S26 MapChunkBulk`).
    pub(super) fn sync_end_portals_in_chunk(&mut self, world: &ClientWorld, chunk_x: i32, chunk_z: i32) {
        self.remove_end_portals_in_chunk(chunk_x, chunk_z);
        let Some(col) = world.chunks.get(&ChunkPos::new(chunk_x, chunk_z)) else {
            return;
        };
        let base_x = chunk_x * 16;
        let base_z = chunk_z * 16;
        for (sy, sec_opt) in col.sections.iter().enumerate() {
            let Some(sec) = sec_opt else { continue };
            if sec.non_air_count == 0 {
                continue;
            }
            let base_y = (sy as i32) * 16;
            for (idx, &state) in sec.states.iter().enumerate() {
                if blocks::block_id(state) == 119 {
                    let local_x = (idx & 0x0F) as i32;
                    let local_z = ((idx >> 4) & 0x0F) as i32;
                    let local_y = ((idx >> 8) & 0x0F) as i32;
                    if self.end_portals
                        .insert(BlockPos::new(base_x + local_x, base_y + local_y, base_z + local_z))
                    {
                        self.end_portals_version = self.end_portals_version.wrapping_add(1);
                    }
                }
            }
        }
    }

    pub fn active_block_cracks(&self) -> Vec<(BlockPos, u8)> {
        let local = self.mining.active_crack();
        let mut out: Vec<(BlockPos, u8)> = self
            .remote_cracks
            .values()
            .filter_map(|&(pos, stage, _)| {
                if local.is_some_and(|(lp, _)| lp == pos) {
                    None
                } else {
                    Some((pos, stage))
                }
            })
            .collect();
        if let Some(loc) = local {
            out.push(loc);
        }
        out
    }

    /// Resolves block RGB tint from the live world biome at `(wx, wy, wz)` using the active
    /// resource pack's `BiomeColormaps`, falling back to plains colormap `(0.5, 1.0)` when the
    /// chunk is unloaded or no world position is provided.
    pub(super) fn resolve_block_tint(
        &self,
        world: Option<&ClientWorld>,
        pos: Option<(i32, i32, i32)>,
        state: u16,
        tint_kind: TintKind,
        is_world_particle: bool,
    ) -> [f32; 3] {
        let block_id = blocks::block_id(state);
        let meta = blocks::meta(state);
        if block_id == 111 {
            return if is_world_particle {
                LILY_PAD_WORLD_TINT_RGB
            } else {
                [0x71 as f32 / 255.0, 0xC3 as f32 / 255.0, 0x5C as f32 / 255.0]
            };
        }
        if block_id == 18 && (meta & 3) == 1 {
            return [0x61 as f32 / 255.0, 0x99 as f32 / 255.0, 0x61 as f32 / 255.0];
        }
        if block_id == 18 && (meta & 3) == 2 {
            return [0x80 as f32 / 255.0, 0xA7 as f32 / 255.0, 0x55 as f32 / 255.0];
        }
        if matches!(tint_kind, TintKind::None) {
            return [1.0, 1.0, 1.0];
        }
        if let (Some(w), Some((world_x, world_y, world_z))) = (world, pos)
            && w.chunks.contains_key(&ChunkPos::new(world_x >> 4, world_z >> 4))
        {
            return compute_biome_tint_189_at(w, world_x, world_y, world_z, tint_kind, self.biome_colormap_buffers.as_ref());
        }
        match tint_kind {
            TintKind::Grass => self
                .biome_colormaps
                .as_ref()
                .map(|cm| cm.sample_grass(0.5, 1.0))
                .unwrap_or_else(active_grass_tint_rgb),
            TintKind::Foliage => self
                .biome_colormaps
                .as_ref()
                .map(|cm| cm.sample_foliage(0.5, 1.0))
                .unwrap_or_else(active_foliage_tint_rgb),
            TintKind::Water => biome_tint_rgb_189(1, TintKind::Water),
            TintKind::None => [1.0, 1.0, 1.0],
        }
    }

    /// Exact vanilla 1.8.9 block break/hit/sprint particle UV & tint (`Block.getParticleIcon` +
    /// `EntityDiggingFX.setBlockPos`): Grass/Mycelium/Podzol/Farmland break into untinted `"dirt"`,
    /// Chests/Signs/Banners into `"planks_oak"`, Ender Chest into `"obsidian"`, Skulls into
    /// `"soul_sand"`, and foliage/tall-grass/water blocks sample the live world biome colormap
    /// at `(wx, wy, wz)` (falling back to plains colormap `0.5, 1.0`).
    pub(crate) fn block_particle_uv_and_tint_at(
        &self,
        world: Option<&ClientWorld>,
        pos: Option<(i32, i32, i32)>,
        state: u16,
        face: Face,
    ) -> ([f32; 4], [f32; 3]) {
        if let Some(tex_name) = block_particle_texture_override(blocks::block_id(state), blocks::meta(state)) {
            let tile = self.block_atlas.get(tex_name);
            return ([tile.u0, tile.v0, tile.u1, tile.v1], [1.0, 1.0, 1.0]);
        }
        let (name, tint_kind) = face_texture_and_tint(state, face);
        let tile = self.block_atlas.get(name);
        let tint = self.resolve_block_tint(world, pos, state, tint_kind, true);
        ([tile.u0, tile.v0, tile.u1, tile.v1], tint)
    }

    /// Non-positional fallback for block break/hit/sprint particle UV & tint (uses active pack
    /// plains colormap `(0.5, 1.0)` when no world position is available).
    pub(crate) fn block_particle_uv_and_tint(&self, state: u16, face: Face) -> ([f32; 4], [f32; 3]) {
        self.block_particle_uv_and_tint_at(None, None, state, face)
    }

    pub(super) fn block_tile_uv_and_tint(&self, state: u16, face: Face) -> ([f32; 4], [f32; 3]) {
        let (name, tint_kind) = face_texture_and_tint(state, face);
        let tile = self.block_atlas.get(name);
        let tint = self.resolve_block_tint(None, None, state, tint_kind, false);
        ([tile.u0, tile.v0, tile.u1, tile.v1], tint)
    }

    /// Returns `true` if a non-critical/ambient particle should spawn under the current
    /// `particle_setting` (`0 = All`, `1 = Decreased` 2/3 via `world_event_rng`, `2 = Minimal` off),
    /// matching exact vanilla `RenderGlobal.spawnEntityFX` (`RenderGlobal.java:1854-1857`:
    /// `if (particleSetting == 1 && rand.nextInt(3) == 0) particleSetting = 2;`).
    #[inline]
    pub(super) fn should_spawn_ambient_particle(&mut self) -> bool {
        match self.particle_setting {
            0 => true,
            1 => self.world_event_rng.next_float() >= (1.0 / 3.0),
            _ => false,
        }
    }

    /// Convert inventory metadata to the texture slots expected by held-item meshes.
    /// Placed blocks and falling blocks keep their packed world state.
    pub(super) fn item_block_face_uvs(&self, packed: u16) -> (HeldBlockFaceUvs, [f32; 4], [f32; 4]) {
        let id = packed >> 4;
        let damage = packed & 15;
        if id == 175 {
            let (_, name, tint) = crate::item_icons::resolve_icon_spec(175, damage as i16);
            let tile = self.block_atlas.get(name);
            let uv = [tile.u0, tile.v0, tile.u1, tile.v1];
            return (HeldBlockFaceUvs::all(uv), tint, tint);
        }
        let state = match id {
            23 | 158 => (id << 4) | 2, // Inventory front faces north.
            99 | 100 => (id << 4) | 14, // Cap skin on all six sides.
            145 => (id << 4) | ((damage & 3) << 2),
            _ => packed,
        };
        let (mut uvs, top, side) = self.all_six_block_face_uvs(state);
        if id == 138 {
            // The beacon mesh reads glass from top, obsidian from bottom and core from south.
            uvs.top = self.block_tile_uv_and_tint(20 << 4, Face::Up).0;
            uvs.bottom = self.block_tile_uv_and_tint(49 << 4, Face::Down).0;
        }
        (uvs, top, side)
    }

    /// Samples all 6 faces (`Up/Down/North/South/West/East`) for a 3D block item so directional
    /// blocks (Furnaces, Crafting Tables, Pumpkins, Dispensers, Grass, Logs, etc.) render accurately.
    pub(super) fn all_six_block_face_uvs(&self, block_state: u16) -> (HeldBlockFaceUvs, [f32; 4], [f32; 4]) {
        if let Some(&cached) = self.caches.all_six_block_face_uvs.borrow().get(&block_state) {
            return cached;
        }
        let (uv_top, tint_top) = self.block_tile_uv_and_tint(block_state, Face::Up);
        let (uv_bot, _) = self.block_tile_uv_and_tint(block_state, Face::Down);
        let (uv_n, tint_side) = self.block_tile_uv_and_tint(block_state, Face::North);
        let (uv_s, _) = self.block_tile_uv_and_tint(block_state, Face::South);
        let (uv_w, _) = self.block_tile_uv_and_tint(block_state, Face::West);
        let (uv_e, _) = self.block_tile_uv_and_tint(block_state, Face::East);
        let uvs = HeldBlockFaceUvs {
            top: uv_top,
            bottom: uv_bot,
            north: uv_n,
            south: uv_s,
            west: uv_w,
            east: uv_e,
        };
        let res = (
            uvs,
            [tint_top[0], tint_top[1], tint_top[2], 1.0],
            [tint_side[0], tint_side[1], tint_side[2], 1.0],
        );
        let mut cache = self.caches.all_six_block_face_uvs.borrow_mut();
        if cache.len() >= 2048 {
            cache.clear();
        }
        cache.insert(block_state, res);
        res
    }
}
