//! MapGenScatteredFeature. All three features share candidate placement,
//! orientation, transform, clipping and container/spawn coordinates.
use super::StructureInventory;
use super::geometry::{MapSeed, intersects, world_pos};
use super::placement::{Placement, roll_book};
use super::{Box3, ChunkColumn, OverworldGenerator, WorldGenRng, biomes, gen_blocks::*};
use crate::loot_tables::LootTableKind;
use FeatureKind::*;

mod desert;
mod jungle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FeatureKind {
    Desert,
    Jungle,
    Hut,
}

#[derive(Clone, Copy)]
pub(super) struct Feature {
    kind: FeatureKind,
    bounds: Box3,
    dir: u8,
}

impl Feature {
    pub(super) fn new(seed: i64, cx: i32, cz: i32, biome: u8) -> Option<Self> {
        let (kind, w, h, d) = match biome {
            biomes::DESERT | biomes::DESERT_HILLS => (Desert, 21, 15, 21),
            biomes::JUNGLE | biomes::JUNGLE_HILLS => (Jungle, 12, 10, 15),
            biomes::SWAMPLAND => (Hut, 7, 7, 9),
            _ => return None,
        };
        let dir = MapSeed::new(seed).start(cx, cz).next_int(4) as u8;
        let (w, d) = if dir & 1 == 0 { (w, d) } else { (d, w) };
        let (x, z) = (cx * 16, cz * 16);
        Some(Self {
            kind,
            dir,
            bounds: Box3::new(x, 64, z, x + w - 1, 64 + h - 1, z + d - 1),
        })
    }

    fn pos(self, u: i32, v: i32, w: i32) -> [i32; 3] {
        world_pos(self.bounds, self.dir, u, v, w)
    }

    pub(super) fn witch_spawn(self) -> Option<[i32; 3]> {
        (self.kind == Hut).then(|| self.pos(2, 2, 5))
    }

    pub(super) fn align(mut self, ov: &OverworldGenerator) -> Self {
        if self.kind == Desert {
            return self;
        }
        // Feature.func_74935_a caches the average on its first population
        // pass. Use the north-west (+8 shifted) region consistently so chunk
        // requests in reverse order cannot produce a seam through the room.
        let b = self.bounds;
        let raw = ov.generate_raw_chunk(b.x0 >> 4, b.z0 >> 4);
        let width = (b.x1 - b.x0 + 1).min(8) as usize;
        let depth = (b.z1 - b.z0 + 1).min(8) as usize;
        let min = ov.settings.sea_level as i32 + 1;
        let top = raw
            .sections
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| (i + 1) * 16);
        let mut sum = 0;
        for z in 0..depth {
            for x in 0..width {
                let ground=(0..top).rev().find(|&y| {
                    !matches!(raw.get_block(x,y,z)>>4,0|8..=11|18|31|32|37..=40|50|51|59|78|83|104..=106|111|141|142|161|175)
                }).map_or(-1,|y| y as i32+1);
                sum += ground.max(min);
            }
        }
        let base = sum / (width * depth) as i32;
        self.bounds.y1 += base - b.y0;
        self.bounds.y0 = base;
        self
    }

    pub(super) fn draw(self, p: &mut Placement<'_>) {
        if !p.begin(self.bounds, self.dir) {
            return;
        }
        match self.kind {
            Desert => p.desert_pyramid(),
            Jungle => p.jungle_pyramid(),
            Hut => p.swamp_hut(),
        }
    }
}

impl OverworldGenerator {
    fn feature_at(&self, cx: i32, cz: i32) -> Option<Feature> {
        Feature::new(
            self.seed,
            cx,
            cz,
            self.select_biome(cx * 16 + 8, cz * 16 + 8),
        )
    }

    fn feature_near(&self, cx: i32, cz: i32, padding: i32) -> Option<Feature> {
        let area = Box3::new(
            cx * 16 - padding,
            1,
            cz * 16 - padding,
            cx * 16 + 15 + padding,
            255,
            cz * 16 + 15 + padding,
        );
        // Spacing is 32 chunks, separation 8. At most one feature can intersect.
        let reach = i32::from(padding != 0);
        for gx in (cx - 1) >> 5..=(cx + reach) >> 5 {
            for gz in (cz - 1) >> 5..=(cz + reach) >> 5 {
                let (sx, sz) = self.scattered_feature_chunk_coords(gx, gz);
                if (cx - 1..=cx + reach).contains(&sx)
                    && (cz - 1..=cz + reach).contains(&sz)
                    && let Some(f) = self.feature_at(sx, sz)
                    && intersects(f.bounds, area)
                {
                    return Some(f);
                }
            }
        }
        None
    }

    fn surface_feature(&self, cx: i32, cz: i32, kind: FeatureKind) -> Option<Feature> {
        self.feature_near(cx, cz, 0)
            .filter(|f| f.kind == kind)
            .map(|f| f.align(self))
    }

    pub fn desert_temple_origin(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.surface_feature(cx, cz, Desert)
            .map(|f| [f.bounds.x0, f.bounds.y0, f.bounds.z0])
    }

    pub fn jungle_pyramid_origin(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.surface_feature(cx, cz, Jungle)
            .map(|f| [f.bounds.x0, f.bounds.y0, f.bounds.z0])
    }

    /// Main chest, hidden chest, first dispenser, second dispenser.
    pub fn jungle_pyramid_containers(&self, cx: i32, cz: i32) -> Option<[[i32; 3]; 4]> {
        let f = self.surface_feature(cx, cz, Jungle)?;
        Some([
            f.pos(8, -3, 3),
            f.pos(9, -3, 10),
            f.pos(3, -2, 1),
            f.pos(9, -2, 3),
        ])
    }

    pub fn witch_hut_origin(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.surface_feature(cx, cz, Hut)
            .map(|f| [f.bounds.x0, f.bounds.y0, f.bounds.z0])
    }

    pub fn witch_hut_spawn(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.surface_feature(cx, cz, Hut)
            .and_then(Feature::witch_spawn)
    }

    pub fn witch_hut_flower_pot(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        self.surface_feature(cx, cz, Hut).map(|f| f.pos(1, 3, 5))
    }

    pub fn witch_hut_flower_pot_at(&self, x: i32, y: i32, z: i32) -> bool {
        self.witch_hut_flower_pot(x >> 4, z >> 4) == Some([x, y, z])
    }

    pub(in crate::worldgen) fn draw_scattered_window(
        &self,
        px: i32,
        pz: i32,
        columns: &mut [ChunkColumn; 4],
        rng: &mut WorldGenRng,
        inventories: &mut Vec<StructureInventory>,
        first: Option<(i32, i32)>,
    ) {
        let Some(f) = self.feature_near(px, pz, 8) else {
            return;
        };
        let area = Box3::new(px * 16 + 8, 1, pz * 16 + 8, px * 16 + 23, 255, pz * 16 + 23);
        if !intersects(f.bounds, area) {
            return;
        }
        let f = f.align(self);
        inventories.extend(Placement::render_window(
            px,
            pz,
            columns,
            rng,
            first,
            &mut |x, z| self.generate_raw_chunk(x, z),
            |p| f.draw(p),
        ));
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn generate_scattered_with_rng(
        &self,
        cx: i32,
        cz: i32,
        col: &mut ChunkColumn,
        rngs: &mut [WorldGenRng; 4],
        containers: &mut Vec<StructureInventory>,
    ) -> bool {
        let Some(f) = self.feature_near(cx, cz, 8) else {
            return false;
        };
        let f = f.align(self);
        containers.extend(Placement::render(
            rngs,
            col,
            f.bounds,
            &mut |x, z| self.generate_raw_chunk(x, z),
            |p| f.draw(p),
        ));
        if f.kind == Hut {
            let [x, y, z] = f.pos(1, 3, 5);
            if x >> 4 == cx && z >> 4 == cz && (0..256).contains(&y) {
                col.flower_pots
                    .insert([(x & 15) as u8, y as u8, (z & 15) as u8], (40, 0));
            }
        }
        f.bounds.overlaps_chunk(cx, cz)
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn jungle_pyramid_in_cell(&self, gx: i32, gz: i32) -> Option<[i32; 3]> {
        let (cx, cz) = self.scattered_feature_chunk_coords(gx, gz);
        self.jungle_pyramid_origin(cx, cz)
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn witch_hut_in_cell(&self, gx: i32, gz: i32) -> Option<[i32; 3]> {
        let (cx, cz) = self.scattered_feature_chunk_coords(gx, gz);
        self.witch_hut_origin(cx, cz)
    }

    #[cfg(test)]
    pub(in crate::worldgen) fn scattered_position(
        &self,
        cx: i32,
        cz: i32,
        u: i32,
        v: i32,
        w: i32,
    ) -> [i32; 3] {
        self.feature_near(cx, cz, 0)
            .unwrap()
            .align(self)
            .pos(u, v, w)
    }

    #[cfg(test)]
    fn draw_feature(&self, cx: i32, cz: i32, col: &mut ChunkColumn, kind: FeatureKind) -> bool {
        if !self.feature_near(cx, cz, 0).is_some_and(|f| f.kind == kind) {
            return false;
        }
        self.generate_scattered_with_rng(
            cx,
            cz,
            col,
            &mut MapSeed::new(self.seed).windows(cx, cz),
            &mut Vec::new(),
        )
    }
    #[cfg(test)]
    pub(in crate::worldgen) fn generate_desert_temples(
        &self,
        cx: i32,
        cz: i32,
        col: &mut ChunkColumn,
    ) -> bool {
        self.draw_feature(cx, cz, col, Desert)
    }
    #[cfg(test)]
    pub(in crate::worldgen) fn generate_jungle_pyramids(
        &self,
        cx: i32,
        cz: i32,
        col: &mut ChunkColumn,
    ) -> bool {
        self.draw_feature(cx, cz, col, Jungle)
    }
    #[cfg(test)]
    pub(in crate::worldgen) fn generate_witch_huts(
        &self,
        cx: i32,
        cz: i32,
        col: &mut ChunkColumn,
    ) -> bool {
        self.draw_feature(cx, cz, col, Hut)
    }
}

impl Placement<'_> {
    fn temple_chest(&mut self, x: i32, y: i32, z: i32, kind: LootTableKind) {
        let [wx, _, wz] = self.world(x, y, z);
        // hasPlacedChest is set only when the target falls inside a region.
        if ((wx - 8) >> 4, (wz - 8) >> 4) < ((self.clip.x0 - 8) >> 4, (self.clip.z0 - 8) >> 4) {
            return;
        }
        let book_seed = (self.rng.raw_state() ^ 0x5deece66d) as i64;
        roll_book(&mut self.rng);
        let rolls = 2 + self.rng.next_int(5);
        if self.chest(x, y, z) {
            self.record_inventory(self.world(x, y, z), kind, rolls, book_seed);
        }
    }

    fn swamp_hut(&mut self) {
        for b in [
            [1, 1, 1, 5, 1, 7],
            [1, 4, 2, 5, 4, 7],
            [2, 1, 0, 4, 1, 0],
            [2, 2, 2, 3, 3, 2],
            [1, 2, 3, 1, 3, 6],
            [5, 2, 3, 5, 3, 6],
            [2, 2, 7, 4, 3, 7],
        ] {
            self.fill(b, SPRUCE_PLANKS);
        }
        for x in [1, 5] {
            for z in [2, 7] {
                self.fill([x, 0, z, x, 3, z], OAK_LOG);
                self.down(x, -1, z, OAK_LOG);
            }
            self.set(x, 2, 1, OAK_FENCE);
            self.set(x, 3, 4, AIR);
        }
        self.set(2, 3, 2, OAK_FENCE);
        self.set(3, 3, 7, OAK_FENCE);
        self.set(5, 3, 5, AIR);
        self.set(1, 3, 5, FLOWER_POT);
        self.set(3, 2, 6, CRAFTING_TABLE);
        self.set(4, 2, 6, CAULDRON);
        for (box_, meta) in [
            ([0, 4, 1, 6, 4, 1], 3),
            ([0, 4, 2, 0, 4, 7], 0),
            ([6, 4, 2, 6, 4, 7], 1),
            ([0, 4, 8, 6, 4, 8], 2),
        ] {
            self.fill(box_, SPRUCE_STAIRS_EAST | self.stairs(meta));
        }
    }
}

#[cfg(test)]
impl Feature {
    pub(super) fn descriptor(&self) -> (&'static str, Box3, u8) {
        (
            match self.kind {
                Desert => "DesertPyramid",
                Jungle => "JunglePyramid",
                Hut => "SwampHut",
            },
            self.bounds,
            self.dir,
        )
    }
}
