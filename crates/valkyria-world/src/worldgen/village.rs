//! Shared structure geometry (`Box3`) and vanilla 1.8.9 `MapGenVillage` procedural generator.

use crate::ChunkColumn;
mod plan;
#[cfg(test)]
mod tests;
pub use plan::{VillagePiece, VillagePieceKind, VillagePlan};

use super::biomes;
use super::find_in_grid_3x3;
use super::gen_blocks;
use super::noise::WorldGenRng;
use super::overworld::OverworldGenerator;

/// Axis-aligned 3D integer bounding box used for non-overlapping procedural structure assembly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Box3 {
    pub(super) x0: i32,
    pub(super) y0: i32,
    pub(super) z0: i32,
    pub(super) x1: i32,
    pub(super) y1: i32,
    pub(super) z1: i32,
}

impl Box3 {
    #[inline]
    pub(super) const fn new(x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) -> Self {
        Self {
            x0,
            y0,
            z0,
            x1,
            y1,
            z1,
        }
    }

    #[inline]
    pub(super) const fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1 && z >= self.z0 && z <= self.z1
    }

    /// True if two boxes strictly overlap in interior volume (sharing a 1-block boundary wall is allowed).
    #[cfg(test)]
    #[inline]
    pub(super) const fn intersects_interior(&self, other: &Self) -> bool {
        self.x0 < other.x1
            && self.x1 > other.x0
            && self.y0 < other.y1
            && self.y1 > other.y0
            && self.z0 < other.z1
            && self.z1 > other.z0
    }

    #[inline]
    pub(super) const fn overlaps_chunk(&self, chunk_x: i32, chunk_z: i32) -> bool {
        let cx0 = chunk_x * 16;
        let cx1 = cx0 + 15;
        let cz0 = chunk_z * 16;
        let cz1 = cz0 + 15;
        self.x0 <= cx1 && self.x1 >= cx0 && self.z0 <= cz1 && self.z1 >= cz0
    }

    #[inline]
    pub(super) const fn union(&self, other: &Self) -> Self {
        Self {
            x0: if self.x0 < other.x0 {
                self.x0
            } else {
                other.x0
            },
            y0: if self.y0 < other.y0 {
                self.y0
            } else {
                other.y0
            },
            z0: if self.z0 < other.z0 {
                self.z0
            } else {
                other.z0
            },
            x1: if self.x1 > other.x1 {
                self.x1
            } else {
                other.x1
            },
            y1: if self.y1 > other.y1 {
                self.y1
            } else {
                other.y1
            },
            z1: if self.z1 > other.z1 {
                self.z1
            } else {
                other.z1
            },
        }
    }
}

mod blocks;
use crate::loot_tables::{LootItem, LootTableKind, roll_structure_inventory};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VillageBuildingKind {
    WoodHut,
    SmallHouse,
    LargeHouse,
    LHouse,
    Library,
    Church,
    Blacksmith,
    Field1,
    Field2,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct VillageBuilding {
    pub(super) kind: VillageBuildingKind,
    pub(super) x0: i32,
    pub(super) z0: i32,
    pub(super) x1: i32,
    pub(super) z1: i32,
    pub(super) floor_y: i32,
    pub(super) door_dir: u8,
    pub(super) has_terrace: bool,
    pub(super) tall: bool,
    pub(super) table: u8,
    pub(super) crops: [u16; 4],
    pub(super) age_seed: [i64; 4],
    pub(super) church_support: bool,
}

/// StructureComponent.getXWithOffset/getZWithOffset mirror two of the
/// facings. These are not four proper rotations of the north-facing plan.
fn oriented(x0: i32, z0: i32, x1: i32, z1: i32, dir: u8, x: i32, z: i32) -> (i32, i32) {
    match dir {
        0 => (x0 + x, z0 + z),
        1 => (x1 - z, z0 + x),
        2 => (x0 + x, z1 - z),
        _ => (x0 + z, z0 + x),
    }
}
impl VillageBuilding {
    pub(super) fn local_to_world(&self, x: i32, y: i32, z: i32) -> [i32; 3] {
        let (x, z) = oriented(self.x0, self.z0, self.x1, self.z1, self.door_dir ^ 2, x, z);
        [x, self.floor_y + y, z]
    }
}

#[derive(Debug, Clone)]
enum Plot {
    Well(i32),
    Road,
    Torch(i32),
    Building(usize),
}

#[derive(Debug, Clone)]
pub(super) struct VillageLayout {
    pub(super) buildings: Vec<VillageBuilding>,
    pub(super) blacksmith_chest: Option<[i32; 3]>,
    plots: Vec<Plot>,
    origin: [i32; 3],
}
#[derive(Debug)]
struct Village {
    plan: VillagePlan,
    bounds: [i32; 4],
    layout: OnceLock<VillageLayout>,
}

// Cache negative starts as well as accepted plans. Several meshing/region
// workers can ask for separate parts of the same village at once. Do not
// hold the map mutex while sampling the biome or reconstructing terrain.
type Cell = Arc<OnceLock<Option<Village>>>;
#[derive(Default, Debug)]
pub(super) struct VillageCache {
    entries: HashMap<(i32, i32), Cell>,
    fifo: VecDeque<(i32, i32)>,
}
impl VillageCache {
    fn slot(&mut self, key: (i32, i32)) -> Cell {
        if let Some(slot) = self.entries.get(&key) {
            return slot.clone();
        }
        if self.fifo.len() >= 256
            && let Some(old) = self.fifo.pop_front()
        {
            self.entries.remove(&old);
        }
        self.fifo.push_back(key);
        self.entries.entry(key).or_default().clone()
    }
}
pub(super) type SharedVillages = Arc<Mutex<VillageCache>>;

fn top_solid(col: &ChunkColumn, x: usize, z: usize) -> i32 {
    // World.getTopSolidOrLiquidBlock actually tests Material.blocksMovement()
    // and excludes leaves. No water, lava or snow layer is a road surface.
    let top = col
        .sections
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |i| (i + 1) * 16);
    for y in (0..top).rev() {
        let id = col.get_block(x, y, z) >> 4;
        if !matches!(id,0|8..=11|18|31|32|37..=40|50|51|59|78|83|104..=106|111|141|142|161|175) {
            return y as i32 + 1;
        }
    }
    -1
}

impl Village {
    fn new(plan: VillagePlan) -> Option<Self> {
        if !plan.sizeable() {
            return None;
        }
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for p in &plan.pieces {
            bounds[0] = bounds[0].min(p.x0);
            bounds[1] = bounds[1].min(p.z0);
            bounds[2] = bounds[2].max(p.x1);
            bounds[3] = bounds[3].max(p.z1);
        }
        Some(Self {
            plan,
            bounds,
            layout: OnceLock::new(),
        })
    }
    fn touches(&self, x: i32, z: i32, side: i32) -> bool {
        let [a, b, c, d] = self.bounds;
        a <= x + side && b <= z + side && c >= x && d >= z
    }
    fn layout(&self, g: &OverworldGenerator) -> &VillageLayout {
        self.layout.get_or_init(|| {
            let mut columns = HashMap::<(i32, i32), (ChunkColumn, usize)>::new();
            // The first intersecting population window determines HPos once.
            // Use stable Z-major traversal for a stateless, parallel generator.
            let mut ground = |p: &VillagePiece, built: &[VillageBuilding]| {
                let mut count = 0;
                let mut sum = 0;
                let min_ground = g.settings.sea_level as i32 + 1;
                for z in p.z0..=p.z1.min(((p.z0 - 8) >> 4) * 16 + 23) {
                    for x in p.x0..=p.x1.min(((p.x0 - 8) >> 4) * 16 + 23) {
                        let (cx, cz) = (x >> 4, z >> 4);
                        let (col, applied) = columns
                            .entry((cx, cz))
                            .or_insert_with(|| (g.generate_raw_chunk(cx, cz), 0));
                        // Steps and eaves can reach one block outside an earlier
                        // component. The roof of a library can change the next
                        // component's average even though their boxes are disjoint.
                        for b in &built[*applied..] {
                            if b.x0 <= cx * 16 + 16
                                && b.z0 <= cz * 16 + 16
                                && b.x1 >= cx * 16 - 1
                                && b.z1 >= cz * 16 - 1
                            {
                                blocks::render(col, cx, cz, b, self.plan.desert);
                            }
                        }
                        *applied = built.len();
                        sum += top_solid(col, (x & 15) as usize, (z & 15) as usize).max(min_ground);
                        count += 1;
                    }
                }
                sum / count
            };
            let mut buildings = Vec::new();
            let mut plots = Vec::new();
            let mut blacksmith_chest = None;
            let mut origin = [0; 3];
            use VillageBuildingKind as B;
            use VillagePieceKind as K;
            for p in &self.plan.pieces {
                let kind = match p.kind {
                    K::Start => {
                        let y = ground(p, &buildings);
                        origin = [p.x0 + 2, y, p.z0 + 2];
                        plots.push(Plot::Well(y));
                        continue;
                    }
                    K::Path => {
                        plots.push(Plot::Road);
                        continue;
                    }
                    K::Torch => {
                        plots.push(Plot::Torch(ground(p, &buildings)));
                        continue;
                    }
                    K::House4Garden => B::SmallHouse,
                    K::WoodHut => B::WoodHut,
                    K::Church => B::Church,
                    K::House1 => B::Library,
                    K::House2 => B::Blacksmith,
                    K::House3 => B::LHouse,
                    K::Field1 => B::Field1,
                    K::Field2 => B::Field2,
                    K::Hall => B::LargeHouse,
                };
                let mut b = VillageBuilding {
                    kind,
                    x0: p.x0,
                    z0: p.z0,
                    x1: p.x1,
                    z1: p.z1,
                    floor_y: ground(p, &buildings),
                    door_dir: p.facing ^ 2,
                    has_terrace: p.terrace,
                    tall: p.tall,
                    table: p.table,
                    crops: p.crops,
                    age_seed: [0; 4],
                    church_support: false,
                };
                if kind == B::Church {
                    b.church_support = blocks::church_support(&b, g);
                }
                if kind == B::Blacksmith {
                    blacksmith_chest = Some(b.local_to_world(5, 1, 5));
                }
                plots.push(Plot::Building(buildings.len()));
                buildings.push(b);
            }
            VillageLayout {
                buildings,
                plots,
                blacksmith_chest,
                origin,
            }
        })
    }
}

impl OverworldGenerator {
    pub(super) const VILLAGE_GRID_SPACING: i32 = 32;
    /// Pure LCG candidate XZ for a Village anchor in grid cell `(gx, gz)` for `seed` (no biome sampling).
    #[inline]
    fn village_candidate_xz_for_seed(seed: i64, gx: i32, gz: i32) -> (i32, i32) {
        let mut rng = WorldGenRng::new(
            (gx as i64)
                .wrapping_mul(341_873_128_712)
                .wrapping_add((gz as i64).wrapping_mul(132_897_987_541))
                .wrapping_add(seed)
                .wrapping_add(10_387_312),
        );
        let cx = gx * Self::VILLAGE_GRID_SPACING + rng.next_int(Self::VILLAGE_GRID_SPACING - 8);
        let cz = gz * Self::VILLAGE_GRID_SPACING + rng.next_int(Self::VILLAGE_GRID_SPACING - 8);
        (cx * 16 + 4, cz * 16 + 4)
    }

    fn village_cell(&self, gx: i32, gz: i32) -> Cell {
        let slot = self
            .villages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .slot((gx, gz));
        slot.get_or_init(|| self.village_plan(gx, gz).and_then(Village::new));
        slot
    }
    // A component may start 112 blocks out and a path can be 35 long.
    // Test the whole population footprint before asking for the cached plan.
    pub fn village_candidate_overlaps_chunk(seed: i64, cx: i32, cz: i32) -> bool {
        find_in_grid_3x3(cx, cz, 32, |gx, gz, x0, x1, z0, z1| {
            let (x, z) = Self::village_candidate_xz_for_seed(seed, gx, gz);
            (x >= x0 - 156 && x <= x1 + 156 && z >= z0 - 156 && z <= z1 + 156).then_some(())
        })
        .is_some()
    }
    fn villages_near(&self, cx: i32, cz: i32, mut f: impl FnMut(&Village)) {
        if !self.map_features || !self.settings.use_villages {
            return;
        }
        let x0 = cx * 16 - 8;
        let z0 = cz * 16 - 8;
        for gx in (cx >> 5) - 1..=(cx >> 5) + 1 {
            for gz in (cz >> 5) - 1..=(cz >> 5) + 1 {
                let (x, z) = Self::village_candidate_xz_for_seed(self.seed, gx, gz);
                if x < x0 - 149 || x > x0 + 180 || z < z0 - 149 || z > z0 + 180 {
                    continue;
                }
                let cell = self.village_cell(gx, gz);
                if let Some(Some(v)) = cell.get()
                    && v.touches(x0, z0, 31)
                {
                    f(v);
                }
            }
        }
    }
    /// Northwest water block of the well at the top of its shaft.
    pub fn village_origin(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        let mut result = None;
        self.villages_near(cx, cz, |v| {
            if result.is_none() {
                result = Some(v.layout(self).origin)
            }
        });
        result
    }
    pub fn village_blacksmith_chest_pos(&self, wx: i32, wz: i32) -> bool {
        let mut found = false;
        self.villages_near(wx >> 4, wz >> 4, |v| {
            found |= v
                .layout(self)
                .blacksmith_chest
                .is_some_and(|[x, _, z]| x == wx && z == wz);
        });
        found
    }
    pub fn village_chest(&self, cx: i32, cz: i32) -> Option<[i32; 3]> {
        let mut chest = None;
        self.villages_near(cx, cz, |v| {
            chest = chest.or(v.layout(self).blacksmith_chest)
        });
        chest
    }
    pub fn village_initial_villagers(&self, cx: i32, cz: i32) -> Vec<([i32; 3], u8)> {
        let mut out = Vec::new();
        self.villages_near(cx, cz, |v| {
            use VillageBuildingKind::*;
            for b in &v.layout(self).buildings {
                // StructureVillagePieces.Village.spawnVillagers. Only the
                // designated first villagers get an explicit profession.
                let (x, z, count, job) = match b.kind {
                    Church => (2, 2, 1, Some(2)),
                    Library => (2, 2, 1, Some(1)),
                    Blacksmith => (7, 1, 1, Some(3)),
                    LargeHouse => (4, 2, 2, Some(4)),
                    LHouse => (4, 2, 2, None),
                    SmallHouse | WoodHut => (1, 2, 1, None),
                    Field1 | Field2 => continue,
                };
                for i in 0..count {
                    let p = b.local_to_world(x + i, 1, z);
                    if p[0] >> 4 != cx || p[2] >> 4 != cz {
                        continue;
                    }
                    let prof = job.filter(|_| i == 0).unwrap_or_else(|| {
                        (Self::pos_hash(self.seed ^ 0x56494C50, p[0], p[1], p[2]) % 5) as u8
                    });
                    out.push((p, prof));
                }
            }
        });
        out
    }

    #[cfg(test)]
    pub(super) fn generate_villages(&self, cx: i32, cz: i32, chunk: &mut ChunkColumn) -> bool {
        let mut streams =
            super::overworld_structures::geometry::MapSeed::new(self.seed).windows(cx, cz);
        self.generate_villages_with_rng(cx, cz, chunk, &mut streams)
    }

    #[cfg(test)]
    pub(super) fn generate_villages_with_rng(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
        streams: &mut [WorldGenRng; 4],
    ) -> bool {
        self.draw_villages(cx, cz, Some(chunk), streams, |_, _| {})
    }

    /// Reuse the rolls produced in the same window as House2.
    pub fn village_blacksmith_loot(&self, x: i32, y: i32, z: i32) -> Option<Vec<LootItem>> {
        if self.village_chest(x >> 4, z >> 4) != Some([x, y, z]) {
            return None;
        }
        self.structure_container_loot(x, y, z)
            .map(|(items, _)| items)
    }

    pub(super) fn draw_villages(
        &self,
        cx: i32,
        cz: i32,
        mut chunk: Option<&mut ChunkColumn>,
        streams: &mut [WorldGenRng; 4],
        mut on_item: impl FnMut([i32; 3], LootItem),
    ) -> bool {
        let x = cx * 16;
        let z = cz * 16;
        let mut hit = false;
        self.villages_near(cx, cz, |v| {
            hit |= v.touches(x + 8, z + 8, 15);
            let layout = v.layout(self);
            for (p, plot) in v.plan.pieces.iter().zip(&layout.plots) {
                if !p.overlaps(x - 8, z - 8, x + 23, z + 23) {
                    continue;
                }
                match *plot {
                    Plot::Road => {
                        if let Some(chunk) = chunk.as_deref_mut() {
                            place_road(chunk, p, x, z, v.plan.desert)
                        }
                    }
                    Plot::Well(y) => {
                        if let Some(chunk) = chunk.as_deref_mut() {
                            place_well(chunk, p, x, z, y, v.plan.desert)
                        }
                    }
                    Plot::Torch(y) => {
                        if let Some(chunk) = chunk.as_deref_mut() {
                            place_lamp(chunk, p, x, z, y)
                        }
                    }
                    Plot::Building(index) => {
                        let mut b = layout.buildings[index];
                        for (i, r) in streams.iter_mut().enumerate() {
                            let px = cx - 1 + (i & 1) as i32;
                            let pz = cz - 1 + (i >> 1) as i32;
                            let u = px * 16 + 8;
                            let w = pz * 16 + 8;
                            if !p.overlaps(u, w, u + 15, w + 15) {
                                continue;
                            }
                            use VillageBuildingKind::*;
                            match b.kind {
                                Field1 | Field2 => {
                                    let slot =
                                        (px - ((p.x0 - 8) >> 4)) + 2 * (pz - ((p.z0 - 8) >> 4));
                                    b.age_seed[slot as usize] =
                                        (r.raw_state() ^ 0x5deece66d) as i64;
                                    for _ in 0..if b.kind == Field1 { 56 } else { 28 } {
                                        r.next_int(6);
                                    }
                                }
                                Blacksmith => {
                                    let pos @ [a, _, c] = b.local_to_world(5, 1, 5);
                                    if (u..u + 16).contains(&a) && (w..w + 16).contains(&c) {
                                        let rolls = 3 + r.next_int(6);
                                        roll_structure_inventory(
                                            LootTableKind::VillageBlacksmith,
                                            r,
                                            rolls,
                                            |item| {
                                                if a >> 4 == cx && c >> 4 == cz {
                                                    on_item(pos, item);
                                                }
                                            },
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                        if p.overlaps(x - 1, z - 1, x + 16, z + 16)
                            && let Some(chunk) = chunk.as_deref_mut()
                        {
                            blocks::render(chunk, cx, cz, &b, v.plan.desert);
                        }
                    }
                }
            }
        });
        hit
    }
}

fn place_road(chunk: &mut ChunkColumn, p: &VillagePiece, x: i32, z: i32, desert: bool) {
    let (surface, base) = if desert {
        (gen_blocks::SANDSTONE, gen_blocks::SANDSTONE)
    } else {
        (gen_blocks::GRAVEL, gen_blocks::COBBLESTONE)
    };
    for wx in x.max(p.x0)..=(x + 15).min(p.x1) {
        for wz in z.max(p.z0)..=(z + 15).min(p.z1) {
            let i = (wx - x) as usize;
            let k = (wz - z) as usize;
            let y = top_solid(chunk, i, k) - 1;
            if y >= 1 {
                chunk.set_block(i, y as usize, k, surface);
                chunk.set_block(i, y as usize - 1, k, base);
            }
        }
    }
}

fn place_well(chunk: &mut ChunkColumn, p: &VillagePiece, x: i32, z: i32, y: i32, desert: bool) {
    let wall = if desert {
        gen_blocks::SANDSTONE
    } else {
        gen_blocks::COBBLESTONE
    };
    let rim = if desert {
        gen_blocks::SANDSTONE
    } else {
        gen_blocks::GRAVEL
    };
    for wx in x.max(p.x0)..=(x + 15).min(p.x1) {
        for wz in z.max(p.z0)..=(z + 15).min(p.z1) {
            let (dx, dz) = (wx - p.x0, wz - p.z0);
            let (i, k) = ((wx - x) as usize, (wz - z) as usize);
            if dx == 0 || dx == 5 || dz == 0 || dz == 5 {
                chunk.set_block(i, y as usize, k, rim);
                for a in y + 1..255 {
                    if chunk.get_block(i, a as usize, k) == 0 {
                        break;
                    }
                    chunk.set_block(i, a as usize, k, 0);
                }
            } else {
                let edge_x = dx == 1 || dx == 4;
                let edge_z = dz == 1 || dz == 4;
                for a in -11..=1 {
                    let state = if edge_x || edge_z || a == -11 {
                        wall
                    } else if a == 1 {
                        0
                    } else {
                        8 << 4
                    };
                    if (0..256).contains(&(y + a)) {
                        chunk.set_block(i, (y + a) as usize, k, state);
                    }
                }
                if edge_x && edge_z {
                    for a in [2, 3] {
                        if y + a < 256 {
                            chunk.set_block(i, (y + a) as usize, k, 85 << 4);
                        }
                    }
                }
                if y + 4 < 256 {
                    chunk.set_block(i, (y + 4) as usize, k, wall);
                }
            }
        }
    }
}
fn place_lamp(chunk: &mut ChunkColumn, p: &VillagePiece, x: i32, z: i32, y: i32) {
    let (sx, sz) = oriented(p.x0, p.z0, p.x1, p.z1, p.facing, 1, 0);
    let original_wall = (0..256).contains(&(y + 3))
        && crate::block_props(chunk.get_block(
            (sx & 15) as usize,
            (y + 3) as usize,
            (sz & 15) as usize,
        ))
        .opaque;
    let mut set = |a, b, c, mut state: u16| {
        let (u, w) = oriented(p.x0, p.z0, p.x1, p.z1, p.facing, a, c);
        let px = ((u - 8) >> 4) * 16 + 8;
        let pz = ((w - 8) >> 4) * 16 + 8;
        if (x..x + 16).contains(&u)
            && (z..z + 16).contains(&w)
            && p.overlaps(px, pz, px + 15, pz + 15)
            && (0..256).contains(&(y + b))
        {
            // BlockTorch.onBlockAdded drops a torch whose wool support
            // has not yet been placed. Earlier windows see only terrain.
            // A window boundary bisects a storage chunk, so the support
            // can be sampled here without generating a neighbouring column.
            if state >> 4 == 50 && (sx >= px + 16 || sz >= pz + 16) && !original_wall {
                state = 0;
            }
            chunk.set_block((u - x) as usize, (y + b) as usize, (w - z) as usize, state);
        }
    };
    for i in 0..3 {
        for k in 0..2 {
            for j in 0..4 {
                set(i, j, k, 0);
            }
        }
    }
    for j in 0..3 {
        set(1, j, 0, 85 << 4);
    }
    set(1, 3, 0, (35 << 4) | 15);
    let torch = |f: u8| (50 << 4) | [3, 2, 4, 1][(f & 3) as usize];
    let right = matches!(p.facing, 2 | 3);
    set(if right { 2 } else { 0 }, 3, 0, torch(p.facing + 1));
    set(1, 3, 1, torch(p.facing));
    set(if right { 0 } else { 2 }, 3, 0, torch(p.facing + 3));
    set(1, 3, -1, torch(p.facing + 2));
}

#[cfg(test)]
impl OverworldGenerator {
    pub(super) fn village_in_cell(&self, gx: i32, gz: i32) -> Option<([i32; 3], u8)> {
        let slot = self.village_cell(gx, gz);
        let v = slot.get()?.as_ref()?;
        let p = v.layout(self).origin;
        let b = self.select_biome(p[0] - 2, p[2] - 2);
        Some((p, b))
    }
    pub(super) fn layout_in_cell(&self, gx: i32, gz: i32) -> Option<VillageLayout> {
        Some(
            self.village_cell(gx, gz)
                .get()?
                .as_ref()?
                .layout(self)
                .clone(),
        )
    }
}
