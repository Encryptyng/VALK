//! Population is aligned to (chunk * 16 + 8), not to storage boundaries.
//! Keep terrain snapshots immutable. Neighbours may be requested in any order
//! by workers, and a feature must make the same decision on both sides of a seam.
use super::biomes::{self, biome_info};
use super::gen_blocks;
use super::noise::WorldGenRng;
use super::overworld::OverworldGenerator;
use super::overworld_structures::StructureInventory;
use crate::loot_tables::{LootItem, LootTableKind};
use crate::{ChunkColumn, ChunkSection, block_props, blocks};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

mod canopy;
mod cold;
mod dungeon;
mod extras;
mod flora;
mod lake;
mod plants;
mod post;
mod region;
mod structures;
#[cfg(test)]
mod tests;
mod trees;
mod veins;

/// Block.isFullBlock is evaluated at construction, before leaf graphics are set.
fn full_block(state: u16) -> bool {
    matches!(blocks::block_id(state), 18 | 161) || block_props(state).opaque
}

const HISTORY_DEPTH: usize = 2;
const QUEUE_LIMIT: usize = 128;

type Key = (i32, i32);
type Pending<T> = Arc<OnceLock<Arc<T>>>;

struct Queue<T> {
    entries: HashMap<Key, Pending<T>>,
    order: VecDeque<Key>,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}

impl<T> Queue<T> {
    fn load(cache: &Mutex<Self>, key: Key, build: impl FnOnce() -> T) -> Arc<T> {
        // Never sample terrain or wait for another worker while holding the map lock.
        let slot = {
            let mut queue = cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = queue.entries.get(&key) {
                slot.clone()
            } else {
                if queue.order.len() >= QUEUE_LIMIT
                    && let Some(old) = queue.order.pop_front()
                {
                    queue.entries.remove(&old);
                }
                queue.order.push_back(key);
                queue.entries.entry(key).or_default().clone()
            }
        };
        slot.get_or_init(|| Arc::new(build())).clone()
    }
}

#[derive(Default)]
pub(super) struct Cache {
    base: Mutex<Queue<BaseColumn>>,
    veins: Mutex<Queue<veins::Veins>>,
    features: [Mutex<Queue<Features>>; HISTORY_DEPTH + 1],
}
impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PopulationCache").finish_non_exhaustive()
    }
}

pub(super) struct BaseColumn {
    pub(super) chunk: ChunkColumn,
    pub(super) start: WorldGenRng,
}
impl BaseColumn {
    pub(in crate::worldgen) fn copy_without_light(&self) -> ChunkColumn {
        let c = &self.chunk;
        let mut out = ChunkColumn::new(c.pos);
        out.biomes = c.biomes;
        out.flower_pots.clone_from(&c.flower_pots);
        out.sections = std::array::from_fn(|i| {
            c.sections[i].as_ref().map(|s| ChunkSection {
                states: s.states.clone(),
                non_air_count: s.non_air_count,
                dirty: true,
                block_light: Box::new([0; crate::NIBBLE_LEN]),
                sky_light: Box::new([0; crate::NIBBLE_LEN]),
            })
        });
        out
    }
}

type Chest = ([i32; 3], Vec<LootItem>, i64);
type Spawner = ([i32; 3], &'static str);

/// BiomeGenBase holds these two reusable generators per biome. Their
/// chosen parameters persist when the next window visits the same biome.
#[derive(Clone, Copy, Default)]
struct DecoratorState {
    oak_height: i32,
    brown_mushroom: Option<bool>,
}

// X and Z in a Patch are local to the 32x32 footprint, Y is absolute.
struct Patch<'a> {
    g: &'a OverworldGenerator,
    input: [Arc<BaseColumn>; 4],
    edits: HashMap<u32, u16>,
    // One bit per vertical section per (x,z) column. Avoid a hash lookup
    // for the many reads in unmodified sections.
    touched: Box<[u16; 1024]>,
    sky_history: flora::SkyHistory,
    first: Option<(i32, i32)>,
    containers: Vec<StructureInventory>,
    loaded: [i32; 4],
    decorator: DecoratorState,
    after_ores: Option<Box<[ChunkColumn; 4]>>,
    ore_changes: [Vec<(u16, u16)>; 4],
    ceiling: i32,
    streaming: bool,
    chests: Vec<Chest>,
    spawners: Vec<Spawner>,
}

impl<'a> Patch<'a> {
    fn new(g: &'a OverworldGenerator, input: [Arc<BaseColumn>; 4]) -> Self {
        let ceiling = input
            .iter()
            .map(|b| {
                b.chunk
                    .sections
                    .iter()
                    .rposition(Option::is_some)
                    .map_or(0, |i| (i as i32 + 1) * 16)
            })
            .max()
            .unwrap_or(0);
        Self {
            g,
            ceiling,
            streaming: false,
            input,
            edits: HashMap::new(),
            touched: Box::new([0; 1024]),
            sky_history: Default::default(),
            first: None,
            containers: Vec::new(),
            loaded: [0, 0, 31, 31],
            decorator: DecoratorState::default(),
            after_ores: None,
            ore_changes: Default::default(),
            chests: vec![],
            spawners: vec![],
        }
    }

    #[cfg(test)]
    fn empty(g: &'a OverworldGenerator) -> Self {
        Self::new(
            g,
            std::array::from_fn(|i| {
                Arc::new(BaseColumn {
                    chunk: ChunkColumn::new(valkyria_core::ChunkPos::new(
                        (i & 1) as i32,
                        (i >> 1) as i32,
                    )),
                    start: WorldGenRng::new(0),
                })
            }),
        )
    }

    #[inline]
    fn col(&self, x: i32, z: i32) -> &ChunkColumn {
        let i = ((x >> 4) + 2 * (z >> 4)) as usize;
        if let Some(cols) = self.after_ores.as_ref() {
            &cols[i]
        } else {
            &self.input[i].chunk
        }
    }

    #[inline]
    fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..256).contains(&y) || !(0..32).contains(&x) || !(0..32).contains(&z) {
            return 0;
        }
        let key = ((y << 10) | (z << 5) | x) as u32;
        if self.touched[(key & 1023) as usize] & (1 << (y >> 4)) != 0
            && let Some(&state) = self.edits.get(&key)
        {
            return state;
        }
        self.col(x, z)
            .get_block((x & 15) as usize, y as usize, (z & 15) as usize)
    }

    #[inline]
    fn set(&mut self, x: i32, y: i32, z: i32, state: u16) {
        if (0..256).contains(&y) && (0..32).contains(&x) && (0..32).contains(&z) {
            self.ceiling = self.ceiling.max(y + 1);
            self.record_light_edit(x, y, z, state);
            self.touched[((z << 5) | x) as usize] |= 1 << (y >> 4);
            self.edits.insert(((y << 10) | (z << 5) | x) as u32, state);
        }
    }

    fn area_loaded(&self, x: i32, z: i32, r: i32) -> bool {
        let [xmin, zmin, xmax, zmax] = self.loaded;
        x - r >= xmin && z - r >= zmin && x + r <= xmax && z + r <= zmax
    }

    fn max_height(&self) -> i32 {
        self.ceiling
    }

    /// World.getHeight returns one above the highest light-obstructing block.
    fn height(&self, x: i32, z: i32) -> i32 {
        (0..self.ceiling)
            .rev()
            .find(|&y| block_props(self.get(x, y, z)).light_opacity != 0)
            .map_or(0, |y| y + 1)
    }

    fn populate(mut self, pass: Pass) -> Features {
        let mut rng = self.input[0].start;
        let village = self.structures(&mut rng);
        #[cfg(test)]
        let before_decor = (rng, village);
        let biome = self.input[3].chunk.biomes[0];
        let s = &self.g.settings;
        if !village
            && s.use_water_lakes
            && !matches!(biome, biomes::DESERT | biomes::DESERT_HILLS)
            && rng.next_int(s.water_lake_chance.max(1)) == 0
        {
            let x = rng.next_int(16);
            let y = rng.next_int(256);
            let z = rng.next_int(16);
            self.lake(&mut rng, x, y, z, gen_blocks::WATER);
        }
        // Vanilla consumes this draw even when lava lakes are disabled.
        if !village && rng.next_int((s.lava_lake_chance / 10).max(1)) == 0 && s.use_lava_lakes {
            let x = rng.next_int(16);
            let height = rng.next_int(248) + 8;
            let y = rng.next_int(height);
            let z = rng.next_int(16);
            if y < s.sea_level as i32 || rng.next_int((s.lava_lake_chance / 8).max(1)) == 0 {
                self.lake(&mut rng, x, y, z, gen_blocks::LAVA);
            }
        }
        if s.use_dungeons {
            for _ in 0..s.dungeon_chance {
                let x = rng.next_int(16) + 8;
                let y = rng.next_int(256);
                let z = rng.next_int(16) + 8;
                self.dungeon(&mut rng, x, y, z);
            }
        }
        if pass != Pass::Common {
            self.biome_features(&mut rng, biome);
        }
        self.ore_pass(&mut rng, false);
        if pass >= Pass::Decorated {
            self.post_ores(&mut rng, biome);
        }
        if pass == Pass::Complete {
            self.extras(&mut rng, biome);
        }
        let result = self.finish(rng);
        #[cfg(test)]
        let result = Features {
            before_decor,
            ..result
        };
        result
    }

    fn finish(mut self, _rng: WorldGenRng) -> Features {
        // A later feature can cover an entire room. Never leave orphaned
        // container or spawner metadata when the block has been replaced.
        let final_id = |[x, y, z]: [i32; 3]| {
            self.edits
                .get(&(((y << 10) | (z << 5) | x) as u32))
                .map(|&s| s >> 4)
        };
        self.chests.retain(|(pos, _, _)| final_id(*pos) == Some(54));
        self.spawners.retain(|(pos, _)| final_id(*pos) == Some(52));
        let mut pieces: [Vec<(u16, u16)>; 4] = Default::default();
        for (index, state) in self.edits {
            let x = index & 31;
            let z = (index >> 5) & 31;
            let y = index >> 10;
            let i = (x >> 4) + 2 * (z >> 4);
            pieces[i as usize].push((((y << 8) | ((z & 15) << 4) | (x & 15)) as u16, state));
        }
        // Deterministic writes also keep the column revision independent of HashMap order.
        for part in &mut pieces {
            part.sort_unstable_by_key(|v| v.0);
        }
        Features {
            light_edits: self.sky_history.into_edits(),
            ore_changes: self.ore_changes,
            pieces,
            containers: self.containers,
            #[cfg(test)]
            before_decor: (_rng, false),
            #[cfg(test)]
            rng: _rng,
            decorator: self.decorator,
            biome: self.input[3].chunk.biomes[0],
            chests: self.chests,
            spawners: self.spawners,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    Common,
    #[cfg(test)]
    Natural,
    Decorated,
    Complete,
}

struct Features {
    light_edits: flora::LightEdits,
    containers: Vec<StructureInventory>,
    #[cfg(test)]
    before_decor: (WorldGenRng, bool),
    ore_changes: [Vec<(u16, u16)>; 4],
    pieces: [Vec<(u16, u16)>; 4],
    #[cfg(test)]
    rng: WorldGenRng,
    decorator: DecoratorState,
    biome: u8,
    chests: Vec<Chest>,
    spawners: Vec<Spawner>,
}

impl Features {
    fn apply(&self, c: &mut ChunkColumn, part: usize) {
        // Later windows cannot replace an ore or an earlier structure
        // except when the originating feature made an unconditional write.
        for &(i, state) in &self.ore_changes[part] {
            let (x, y, z) = (
                (i & 15) as usize,
                (i >> 8) as usize,
                ((i >> 4) & 15) as usize,
            );
            if c.get_block(x, y, z) >> 4 == 1 {
                c.set_block(x, y, z, state);
            }
        }
        for &(i, state) in &self.pieces[part] {
            if state >> 4 == 140 {
                c.flower_pots.insert(
                    [(i & 15) as u8, (i >> 8) as u8, ((i >> 4) & 15) as u8],
                    (40, 0),
                );
            }
            c.set_block(
                (i & 15) as usize,
                (i >> 8) as usize,
                ((i >> 4) & 15) as usize,
                state,
            );
        }
    }
}

impl OverworldGenerator {
    pub(super) fn before_population(&self, cx: i32, cz: i32) -> Arc<BaseColumn> {
        Queue::load(&self.population.base, (cx, cz), || {
            self.initial_column(cx, cz)
        })
    }

    fn feature_window(&self, px: i32, pz: i32) -> Arc<Features> {
        self.window_at(px, pz, HISTORY_DEPTH)
    }

    /// Random access has no known first population window. Reconstruct the
    /// two preceding layers so neighbouring features see the same inputs
    /// regardless of worker order. With closely spaced canopies, walk earlier
    /// windows within a 16x16 tile at full depth. Every same-level dependency
    /// precedes (pz,px) lexicographically, so parallel requests cannot cycle.
    fn window_at(&self, px: i32, pz: i32, level: usize) -> Arc<Features> {
        Queue::load(&self.population.features[level], (px, pz), || {
            let parts = std::array::from_fn(|i| {
                self.before_population(px + (i & 1) as i32, pz + (i >> 1) as i32)
            });
            let mut predecessors = None;
            let parts = if level == 0 {
                parts
            } else {
                let dense = matches!(
                    parts[3].chunk.biomes[0],
                    biomes::ROOFED_FOREST
                        | biomes::ROOFED_FOREST_M
                        | biomes::JUNGLE
                        | biomes::JUNGLE_HILLS
                        | biomes::JUNGLE_M
                        | biomes::JUNGLE_EDGE
                        | biomes::JUNGLE_EDGE_M
                        | biomes::MUSHROOM_ISLAND
                        | biomes::MUSHROOM_ISLAND_SHORE
                );
                let prev = |x: i32, z: i32| {
                    let same_tile = (x >> 4, z >> 4) == (px >> 4, pz >> 4);
                    let depth = if dense && level == HISTORY_DEPTH && same_tile {
                        level
                    } else {
                        level - 1
                    };
                    self.window_at(x, z, depth)
                };
                let nw = prev(px - 1, pz - 1);
                let n = prev(px, pz - 1);
                let ne = prev(px + 1, pz - 1);
                let w = prev(px - 1, pz);
                let mut history = parts;
                for (i, column) in history.iter_mut().enumerate().take(3) {
                    let mut chunk = column.copy_without_light();
                    match i {
                        0 => {
                            nw.apply(&mut chunk, 3);
                            n.apply(&mut chunk, 2);
                            w.apply(&mut chunk, 1);
                        }
                        1 => {
                            n.apply(&mut chunk, 3);
                            ne.apply(&mut chunk, 2);
                        }
                        _ => {
                            w.apply(&mut chunk, 3);
                        }
                    }
                    *column = Arc::new(BaseColumn {
                        chunk,
                        start: column.start,
                    });
                }
                predecessors = Some([nw, n, ne, w]);
                history
            };
            let mut patch = Patch::new(self, parts);
            if let Some(prior) = predecessors.as_ref() {
                patch.sky_history.previous = std::array::from_fn(|i| prior[i].light_edits.clone());
                let biome = patch.input[3].chunk.biomes[0];
                if let Some(state) = prior.iter().rev().find(|p| p.biome == biome) {
                    patch.decorator = state.decorator;
                }
            }
            patch.streaming = true;
            // The final pass can observe prior windows around this footprint.
            patch.loaded = [-16, -16, 47, 47];
            patch.populate(Pass::Complete)
        })
    }

    pub(super) fn populate_column(&self, cx: i32, cz: i32) -> ChunkColumn {
        let input = self.before_population(cx, cz);
        let mut out = input.copy_without_light();
        for pz in cz - 1..=cz {
            for px in cx - 1..=cx {
                let plan = self.feature_window(px, pz);
                let part = ((cx - px) + 2 * (cz - pz)) as usize;
                plan.apply(&mut out, part);
            }
        }
        out
    }

    /// The centre lies inside a single +8 window, even at negative positions.
    pub(super) fn generated_dungeon_spawner(&self, x: i32, y: i32, z: i32) -> Option<&'static str> {
        if !self.settings.use_dungeons || !(0..256).contains(&y) {
            return None;
        }
        let (px, pz) = ((x - 8) >> 4, (z - 8) >> 4);
        let p = [x - px * 16, y, z - pz * 16];
        self.feature_window(px, pz)
            .spawners
            .iter()
            .find(|(pos, _)| *pos == p)
            .map(|(_, mob)| *mob)
    }

    /// Dungeon chests can be placed outside the window containing their spawner.
    pub fn dungeon_chest_loot(&self, x: i32, y: i32, z: i32) -> Option<(Vec<LootItem>, i64)> {
        if !self.settings.use_dungeons || !(0..256).contains(&y) {
            return None;
        }
        for pz in ((z - 26) >> 4..=(z - 5) >> 4).rev() {
            for px in ((x - 26) >> 4..=(x - 5) >> 4).rev() {
                let p = [x - px * 16, y, z - pz * 16];
                if let Some((_, items, seed)) = self
                    .feature_window(px, pz)
                    .chests
                    .iter()
                    .find(|(pos, _, _)| *pos == p)
                {
                    return Some((items.clone(), *seed));
                }
            }
        }
        None
    }
}
