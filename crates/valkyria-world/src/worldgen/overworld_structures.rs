//! Vanilla 1.8.9 Overworld structures: dungeons, desert wells, desert & jungle temples,
//! witch huts, strongholds, mineshafts, ocean monuments, and chest/spawner classification.

use super::biomes::layers::BiomeGenLayers;
use crate::{ChunkColumn, blocks};

use super::biomes::{self, biome_info};
use super::find_in_grid_3x3;
use super::gen_blocks;
use super::nether::NetherGenerator;
use super::noise::WorldGenRng;
use super::overworld::OverworldGenerator;
use super::village::Box3;

pub(super) mod geometry;
pub(super) mod placement;
pub(super) use placement::StructureInventory;
mod stronghold;
#[cfg(test)]
pub(super) use stronghold::StrongholdLayout;
pub(super) use stronghold::StrongholdPieceKind;

mod mineshaft;
mod monument;
mod scattered;
#[cfg(test)]
mod surface_parity;
#[cfg(test)]
pub(super) use mineshaft::{MineshaftLayout, MineshaftPieceKind};

impl OverworldGenerator {
    // Vanilla 1.8.9 Classic Structures (Dungeons, Desert Wells, Temples, Villages)
    // ------------------------------------------------------------------------

    /// Deterministic grid spacing (in chunks) for Desert Temples (`MapGenScatteredFeature`: 32).
    pub(super) const TEMPLE_GRID_SPACING: i32 = 32;

    /// Pure RNG candidate chunk coordinates for a scattered feature (`MapGenScatteredFeature`) in cell `(gx, gz)`.
    #[inline]
    pub(super) fn scattered_feature_chunk_coords(&self, gx: i32, gz: i32) -> (i32, i32) {
        let mut rng = WorldGenRng::new(
            (gx as i64)
                .wrapping_mul(341_873_128_712)
                .wrapping_add((gz as i64).wrapping_mul(132_897_987_541))
                .wrapping_add(self.seed)
                .wrapping_add(14_357_617),
        );
        let cx = gx * Self::TEMPLE_GRID_SPACING + rng.next_int(Self::TEMPLE_GRID_SPACING - 8);
        let cz = gz * Self::TEMPLE_GRID_SPACING + rng.next_int(Self::TEMPLE_GRID_SPACING - 8);
        (cx, cz)
    }

    /// Fast XZ-only check for Desert Temple anchor in cell `(gx, gz)`.
    #[cfg(test)]
    pub(super) fn desert_temple_xz_in_cell(&self, gx: i32, gz: i32) -> Option<(i32, i32)> {
        let (cx, cz) = self.scattered_feature_chunk_coords(gx, gz);
        let center_x = cx * 16 + 8;
        let center_z = cz * 16 + 8;
        let biome_id = self.select_biome(center_x, center_z);
        if matches!(biome_id, biomes::DESERT | biomes::DESERT_HILLS) {
            Some((cx * 16, cz * 16))
        } else {
            None
        }
    }

    /// Returns the deterministic world origin `[wx, wy, wz]` of a Desert Temple if one is anchored
    /// in the grid cell `(gx, gz)`, or `None` if the anchor is not in a Desert biome.
    #[cfg(test)]
    pub(super) fn desert_temple_in_cell(&self, gx: i32, gz: i32) -> Option<[i32; 3]> {
        let (ox, oz) = self.desert_temple_xz_in_cell(gx, gz)?;
        Some([ox, 64, oz])
    }

    /// Deterministically identifies the vanilla 1.8.9 Mob Spawner (`52`) `EntityId` string at
    /// `(wx, wy, wz)` inside the Overworld:
    /// - Stronghold End Portal Room -> `"Silverfish"`
    /// - Abandoned Mineshaft -> `"CaveSpider"`
    /// - Simple Dungeon (`WorldGenDungeons.SPAWNERTYPES`) -> 50% `"Zombie"`, 25% `"Skeleton"`, 25% `"Spider"`
    pub fn spawner_entity_at(&self, wx: i32, wy: i32, wz: i32) -> &'static str {
        // 1. Stronghold End Portal Room -> Silverfish (strictly inside EndPortalRoom piece bounds
        //    so Simple Dungeons near outer stronghold corridors keep their Dungeon spawner type!)
        for (idx, &(ox, oz)) in self.strongholds.iter().enumerate() {
            if (wx - ox).abs() <= 144 && (wz - oz).abs() <= 144 {
                let layout = self.build_stronghold_layout(idx);
                if layout.pieces.iter().any(|p| {
                    p.kind == StrongholdPieceKind::EndPortalRoom && p.bounds.contains(wx, wy, wz)
                }) {
                    return "Silverfish";
                }
            }
        }

        // 2. Abandoned Mineshaft -> CaveSpider
        if self.mine_piece_at(wx, wy, wz, true) {
            return "CaveSpider";
        }

        if let Some(mob) = self.generated_dungeon_spawner(wx, wy, wz) {
            return mob;
        }

        // Custom or imported spawners may have no corresponding generation record.
        // 3. Simple Dungeon (`WorldGenDungeons.SPAWNERTYPES = ["Skeleton", "Zombie", "Zombie", "Spider"]`)
        match Self::pos_hash(self.seed ^ 0x5350_4157, wx, wy, wz) & 3 {
            0 => "Skeleton",
            1 | 2 => "Zombie",
            _ => "Spider",
        }
    }

    /// Return a final container inventory and the enchanted-book seed from
    /// the pre-decoration plan. Mineshaft minecarts are separate entities.
    pub fn structure_container_loot(
        &self,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<(Vec<crate::loot_tables::LootItem>, i64)> {
        if !self.map_features || !(0..256).contains(&y) {
            return None;
        }
        self.structure_containers(x >> 4, z >> 4)
            .iter()
            .rev()
            .find(|c| {
                c.position == [x, y, z] && c.kind != crate::loot_tables::LootTableKind::Mineshaft
            })
            .map(|c| (c.items.clone(), c.book_seed))
    }

    /// Deterministically classifies the exact vanilla 1.8.9 [`crate::loot_tables::LootTableKind`]
    /// for a structure chest at `(dim, wx, wy, wz)` by inspecting the actual procedural layouts
    /// of Villages, Strongholds, Mineshafts, Desert Temples, Jungle Pyramids, and Nether Fortresses.
    pub fn classify_structure_chest(
        &self,
        dim: i8,
        wx: i32,
        wy: i32,
        wz: i32,
    ) -> Option<crate::loot_tables::LootTableKind> {
        use crate::loot_tables::LootTableKind;
        if dim == -1 {
            let ng = NetherGenerator::new(self.seed);
            if ng.is_in_nether_fortress(wx, wy, wz) {
                return Some(LootTableKind::NetherFortress);
            }
            return None;
        }
        if dim != 0 {
            return None;
        }
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);

        // 1. Procedural Strongholds (exact chest kind per room)
        for (idx, &(ox, oz)) in self.strongholds.iter().enumerate() {
            if (wx - ox).abs() <= 144 && (wz - oz).abs() <= 144 {
                let layout = self.build_stronghold_layout(idx);
                if layout.bounds.contains(wx, wy, wz) {
                    for &([chx, chy, chz], kind) in &layout.chests {
                        if chx == wx && chy == wy && chz == wz {
                            return Some(kind);
                        }
                    }
                }
            }
        }

        // Containers are at fixed piece-local positions even when a template is mirrored.
        if let Some([ox, oy, oz]) = self.desert_temple_origin(cx, cz)
            && wy == oy - 11
            && matches!((wx - ox, wz - oz), (8 | 12, 10) | (10, 8 | 12))
        {
            return Some(LootTableKind::DesertTemple);
        }
        if let Some(containers) = self.jungle_pyramid_containers(cx, cz)
            && let Some(i) = containers
                .iter()
                .position(|&position| position == [wx, wy, wz])
        {
            return Some(if i < 2 {
                LootTableKind::JungleTemple
            } else {
                LootTableKind::JungleTempleDispenser
            });
        }

        // 4. Procedural Village Blacksmith
        if self.village_chest(cx, cz) == Some([wx, wy, wz]) {
            return Some(LootTableKind::VillageBlacksmith);
        }

        // 5. Procedural Mineshaft
        if self.mine_piece_at(wx, wy, wz, false) {
            return Some(LootTableKind::Mineshaft);
        }

        None
    }

    // ------------------------------------------------------------------------
    // Wave 4 World Structures: Stronghold + End Portal Room, Mineshaft,
    // Ocean Monument, Jungle Pyramid, and Witch Hut
    // ------------------------------------------------------------------------

    /// Deterministic grid spacing (in chunks) for Ocean Monuments (`StructureOceanMonument`).
    pub(super) const MONUMENT_GRID_SPACING: i32 = 32;

    /// Fallback seed for custom spawners without a vanilla generation record.
    #[inline]
    pub(super) fn pos_hash(seed: i64, wx: i32, wy: i32, wz: i32) -> u64 {
        let mut h = (seed as u64)
            ^ ((wx as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ ((wy as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
            ^ ((wz as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB));
        h ^= h >> 30;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 27;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^ (h >> 31)
    }

    /// Vanilla 1.8.9 `StructureStrongholdPieces.Stones` (`StructureStrongholdPieces.java:1243-1254`):
    /// 20% Cracked Stone Brick (`98:2`), 30% Mossy Stone Brick (`98:1`), 5% Silverfish Stone Brick
    /// (`monster_egg:2`, `97:2`), 45% Stone Brick (`98:0`).
    #[inline]
    pub(super) fn stronghold_brick(rng: &mut WorldGenRng) -> u16 {
        let f = rng.next_f32();
        if f < 0.2 {
            gen_blocks::CRACKED_STONEBRICK
        } else if f < 0.5 {
            gen_blocks::MOSSY_STONEBRICK
        } else if f < 0.55 {
            gen_blocks::MONSTER_EGG_STONEBRICK
        } else {
            gen_blocks::STONEBRICK
        }
    }

    /// Exact Java `Math.round(double)` (ties round toward `+∞`) for structure coordinate parity.
    #[inline]
    pub(super) fn java_round_f64_to_i32(value: f64) -> i32 {
        if value < 0.0 && (value - value.floor()) == 0.5 {
            value.ceil() as i32
        } else {
            value.round() as i32
        }
    }

    /// Vanilla 1.8.9 `MapGenStronghold` valid land biome filter (`MapGenStronghold.java:25-29`:
    /// `biome != null && biome.minHeight > 0.0F`).
    #[inline]
    pub(super) fn is_valid_stronghold_biome(biome_id: u8) -> bool {
        let info = biome_info(biome_id);
        // Unknown IDs resolve to Plains but cannot host strongholds.
        info.id == biome_id && info.min_height > 0.0
    }

    /// Vanilla 1.8.9 `StructureOceanMonument.field_175802_d`: allowed water biomes for the
    /// radius-29 `areBiomesViable` check (`{OCEAN, DEEP_OCEAN, RIVER, FROZEN_OCEAN, FROZEN_RIVER}`).
    #[inline]
    pub(super) fn is_ocean_monument_water_biome(biome_id: u8) -> bool {
        matches!(
            biome_id,
            biomes::OCEAN
                | biomes::DEEP_OCEAN
                | biomes::RIVER
                | biomes::FROZEN_OCEAN
                | biomes::FROZEN_RIVER
        )
    }

    /// Exact vanilla 1.8.9 `WorldChunkManager.findBiomePosition(x, z, radius, allowed, rng)`
    /// (`WorldChunkManager.java:171-194`), sampling the 1:4 `genBiomes` layer and matching the
    /// vanilla reservoir-update RNG sequence (`var14++` only on replacement).
    pub(super) fn find_biome_position<F>(
        biome_layers: &BiomeGenLayers,
        center_x: i32,
        center_z: i32,
        radius: i32,
        mut allowed: F,
        rng: &mut WorldGenRng,
    ) -> Option<(i32, i32)>
    where
        F: FnMut(u8) -> bool,
    {
        let x0 = (center_x - radius) >> 2;
        let z0 = (center_z - radius) >> 2;
        let x1 = (center_x + radius) >> 2;
        let z1 = (center_z + radius) >> 2;
        let w = (x1 - x0 + 1) as usize;
        let h = (z1 - z0 + 1) as usize;
        let biomes = biome_layers.get_biomes_for_generation(x0, z0, w, h);
        let mut found: Option<(i32, i32)> = None;
        let mut count: i32 = 0;

        for (idx, &biome) in biomes.iter().enumerate() {
            let bx = (x0 + (idx % w) as i32) << 2;
            let bz = (z0 + (idx / w) as i32) << 2;
            if allowed(biome) && (found.is_none() || rng.next_int(count + 1) == 0) {
                found = Some((bx, bz));
                count += 1;
            }
        }

        found
    }

    /// Exact vanilla 1.8.9 `WorldChunkManager.areBiomesViable(x, z, radius, allowed)`
    /// (`WorldChunkManager.java:140-169`), checking every 1:4 `genBiomes` sample in
    /// `[(x - radius) >> 2 ..= (x + radius) >> 2] × [(z - radius) >> 2 ..= (z + radius) >> 2]`.
    pub(super) fn are_biomes_viable<F>(
        &self,
        center_x: i32,
        center_z: i32,
        radius: i32,
        mut allowed: F,
    ) -> bool
    where
        F: FnMut(u8) -> bool,
    {
        let x0 = (center_x - radius) >> 2;
        let z0 = (center_z - radius) >> 2;
        let x1 = (center_x + radius) >> 2;
        let z1 = (center_z + radius) >> 2;
        let w = (x1 - x0 + 1) as usize;
        let h = (z1 - z0 + 1) as usize;
        let biomes = self.biome_layers.get_biomes_for_generation(x0, z0, w, h);
        biomes.into_iter().all(&mut allowed)
    }

    /// Returns the 3 deterministic vanilla 1.8.9 Stronghold ring origins `(world_x, world_z)`
    /// (`MapGenStronghold`, 120° apart with 112-block `findBiomePosition` land-biome snapping).
    #[inline]
    pub fn stronghold_origins(&self) -> [(i32, i32); 3] {
        self.strongholds
    }

    /// Returns the nearest Stronghold `(world_x, world_z)` to world coordinates `(x, z)`
    /// (used by Eye of Ender targeting / `/locate` parity).
    pub fn find_nearest_stronghold(&self, x: i32, z: i32) -> (i32, i32) {
        let mut best = self.strongholds[0];
        let mut best_d2 = i64::MAX;
        for &(sx, sz) in &self.strongholds {
            let dx = sx as i64 - x as i64;
            let dz = sz as i64 - z as i64;
            let distance_sq = dx * dx + dz * dz;
            if distance_sq < best_d2 {
                best_d2 = distance_sq;
                best = (sx, sz);
            }
        }
        best
    }

    /// Pure RNG candidate world `(wx, wz)` for an Ocean Monument in cell `(gx, gz)`.
    #[inline]
    pub(super) fn ocean_monument_candidate_xz(&self, gx: i32, gz: i32) -> (i32, i32) {
        let mut rng = WorldGenRng::new(
            (gx as i64)
                .wrapping_mul(341_873_128_712)
                .wrapping_add((gz as i64).wrapping_mul(132_897_987_541))
                .wrapping_add(self.seed)
                .wrapping_add(10_387_313),
        );
        let span = Self::MONUMENT_GRID_SPACING - 5;
        let cx = gx * Self::MONUMENT_GRID_SPACING + (rng.next_int(span) + rng.next_int(span)) / 2;
        let cz = gz * Self::MONUMENT_GRID_SPACING + (rng.next_int(span) + rng.next_int(span)) / 2;
        (cx * 16 + 8, cz * 16 + 8)
    }

    /// Returns the deterministic world center `[wx, wy, wz]` of an Ocean Monument anchored
    /// in the 32-chunk grid cell `(gx, gz)`, matching `StructureOceanMonument.java:24-26, 69-76`:
    /// center block `(cx * 16 + 8, cz * 16 + 8)` must be Deep Ocean (`24`), and the radius-29
    /// `areBiomesViable` check must contain only `{OCEAN, DEEP_OCEAN, RIVER, FROZEN_OCEAN, FROZEN_RIVER}`.
    pub(super) fn ocean_monument_in_cell(&self, gx: i32, gz: i32) -> Option<[i32; 3]> {
        let (wx, wz) = self.ocean_monument_candidate_xz(gx, gz);
        if self.select_biome(wx, wz) != biomes::DEEP_OCEAN {
            return None;
        }
        if !self.are_biomes_viable(wx, wz, 29, Self::is_ocean_monument_water_biome) {
            return None;
        }
        Some([wx, 39, wz])
    }
}
