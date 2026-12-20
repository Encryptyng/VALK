//! StructureComponent placement in the four Java population regions intersecting
//! a chunk. A region begins at (chunkX*16+8, chunkZ*16+8). Rendering complete
//! regions keeps the random stream and clipping independent of chunk load order.
use super::geometry::{intersects, world_pos};
use super::{Box3, ChunkColumn, WorldGenRng, blocks, gen_blocks::*};

use crate::loot_tables::{LootItem, LootTableKind, roll_structure_inventory};

/// Container data from the same population stream that placed the blocks.
/// Keep the book seed so the server can build StoredEnchantments lazily.
#[derive(Clone, Debug)]
pub(in crate::worldgen) struct StructureInventory {
    pub(in crate::worldgen) position: [i32; 3],
    pub(in crate::worldgen) kind: LootTableKind,
    pub(in crate::worldgen) items: Vec<LootItem>,
    pub(in crate::worldgen) book_seed: i64,
}

pub(in crate::worldgen) struct Placement<'a> {
    chunk: &'a mut ChunkColumn,
    // East, south, south-east of the primary column during direct population.
    window: Option<&'a mut [ChunkColumn]>,
    first: Option<(i32, i32)>,
    neighbors: Vec<ChunkColumn>,
    containers: Vec<StructureInventory>,
    load: &'a mut dyn FnMut(i32, i32) -> ChunkColumn,
    pub(in crate::worldgen) clip: Box3,
    pub(in crate::worldgen) bounds: Box3,
    pub(in crate::worldgen) dir: u8,
    pub(in crate::worldgen) rng: WorldGenRng,
}

impl<'a> Placement<'a> {
    pub(in crate::worldgen) fn render(
        rngs: &mut [WorldGenRng; 4],
        chunk: &'a mut ChunkColumn,
        bounds: Box3,
        load: &'a mut dyn FnMut(i32, i32) -> ChunkColumn,
        mut draw: impl FnMut(&mut Self),
    ) -> Vec<StructureInventory> {
        let (cx, cz) = (chunk.pos.x, chunk.pos.z);

        let mut p = Self {
            chunk,
            window: None,
            first: None,
            load,
            neighbors: Vec::new(),
            containers: Vec::new(),
            clip: bounds,
            bounds,
            dir: 0,
            rng: WorldGenRng::new(0),
        };
        for z in cz - 1..=cz {
            for x in cx - 1..=cx {
                let (x0, z0) = (x * 16 + 8, z * 16 + 8);
                p.clip = Box3::new(x0, 1, z0, x0 + 15, 255, z0 + 15);
                if intersects(p.clip, bounds) {
                    let i = (x - cx + 1 + 2 * (z - cz + 1)) as usize;
                    p.rng = rngs[i];
                    draw(&mut p);
                    rngs[i] = p.rng;
                }
            }
        }
        p.containers.retain(|c| {
            let [x, y, z] = c.position;
            if (x >> 4, z >> 4) != (cx, cz) {
                return false;
            }
            let expected = match c.kind {
                LootTableKind::Mineshaft => 66,
                LootTableKind::JungleTempleDispenser => 23,
                _ => 54,
            };
            p.chunk
                .get_block((x & 15) as usize, y as usize, (z & 15) as usize)
                >> 4
                == expected
        });
        p.containers
    }

    /// One actual Java population pass. The four live columns are NW, NE,
    /// SW, SE, with edits from earlier passes already present. The fallback
    /// loader is used only for history checks outside these columns.
    pub(in crate::worldgen) fn render_window(
        px: i32,
        pz: i32,
        columns: &'a mut [ChunkColumn; 4],
        rng: &mut WorldGenRng,
        first: Option<(i32, i32)>,
        load: &'a mut dyn FnMut(i32, i32) -> ChunkColumn,
        draw: impl FnOnce(&mut Self),
    ) -> Vec<StructureInventory> {
        let (chunk, others) = columns.split_first_mut().unwrap();
        let (x, z) = (px * 16 + 8, pz * 16 + 8);
        let clip = Box3::new(x, 1, z, x + 15, 255, z + 15);
        let mut p = Self {
            chunk,
            window: Some(others),
            first,
            load,
            neighbors: Vec::new(),
            containers: Vec::new(),
            clip,
            bounds: clip,
            dir: 0,
            rng: *rng,
        };
        draw(&mut p);
        *rng = p.rng;
        let mut inventories = std::mem::take(&mut p.containers);
        inventories.retain(|c| {
            let [x, y, z] = c.position;
            let block = match c.kind {
                LootTableKind::Mineshaft => 66,
                LootTableKind::JungleTempleDispenser => 23,
                _ => 54,
            };
            p.read(x, y, z) >> 4 == block
        });
        inventories
    }

    /// The clip excludes blocks in the previous region. Spawner and liquid
    /// history may still inspect those positions in the live population area.
    pub(super) fn previous_block(&mut self, pos: [i32; 3]) -> Option<u16> {
        let [x, y, z] = pos;
        let (dx, dz) = ((x >> 4) - self.chunk.pos.x, (z >> 4) - self.chunk.pos.z);
        (self.window.is_some() && (0..=1).contains(&dx) && (0..=1).contains(&dz))
            .then(|| self.read(x, y, z))
    }

    pub(in crate::worldgen) fn record_inventory(
        &mut self,
        position: [i32; 3],
        kind: LootTableKind,
        rolls: i32,
        book_seed: i64,
    ) {
        let mut slots: [Option<LootItem>; 27] = std::array::from_fn(|_| None);
        roll_structure_inventory(kind, &mut self.rng, rolls, |item| {
            let slot = usize::from(item.slot);
            slots[slot] = Some(item);
        });
        self.containers.push(StructureInventory {
            position,
            kind,
            items: slots.into_iter().flatten().collect(),
            book_seed,
        });
    }

    pub(in crate::worldgen) fn begin(&mut self, bounds: Box3, dir: u8) -> bool {
        self.bounds = bounds;
        self.dir = dir;
        intersects(bounds, self.clip)
    }

    fn column(&mut self, x: i32, z: i32) -> &mut ChunkColumn {
        let (cx, cz) = (x >> 4, z >> 4);
        if self.chunk.pos.x == cx && self.chunk.pos.z == cz {
            return self.chunk;
        }
        let (dx, dz) = (cx - self.chunk.pos.x, cz - self.chunk.pos.z);
        if (0..=1).contains(&dx) && (0..=1).contains(&dz) && self.window.is_some() {
            return &mut self.window.as_deref_mut().unwrap()[(dx + 2 * dz - 1) as usize];
        }
        self.loaded_column(cx, cz)
    }

    /// During a live pass these snapshots are distinct from the four
    /// working columns. A prior clip's terrain predates its decoration.
    fn loaded_column(&mut self, cx: i32, cz: i32) -> &mut ChunkColumn {
        if let Some(i) = self
            .neighbors
            .iter()
            .position(|c| c.pos.x == cx && c.pos.z == cz)
        {
            return &mut self.neighbors[i];
        }
        self.neighbors.push((self.load)(cx, cz));
        self.neighbors.last_mut().unwrap()
    }

    pub(in crate::worldgen) fn world(&self, u: i32, v: i32, w: i32) -> [i32; 3] {
        world_pos(self.bounds, self.dir, u, v, w)
    }

    pub(in crate::worldgen) fn contains(&self, u: i32, v: i32, w: i32) -> bool {
        let [x, y, z] = self.world(u, v, w);
        self.clip.contains(x, y, z)
    }

    fn read(&mut self, x: i32, y: i32, z: i32) -> u16 {
        self.column(x, z)
            .get_block((x & 15) as usize, y as usize, (z & 15) as usize)
    }

    pub(in crate::worldgen) fn get(&mut self, u: i32, v: i32, w: i32) -> u16 {
        let [x, y, z] = self.world(u, v, w);
        if self.clip.contains(x, y, z) {
            self.read(x, y, z)
        } else {
            AIR
        }
    }

    pub(in crate::worldgen) fn set(&mut self, u: i32, v: i32, w: i32, state: u16) {
        let [x, y, z] = self.world(u, v, w);
        if self.clip.contains(x, y, z) {
            self.column(x, z)
                .set_block((x & 15) as usize, y as usize, (z & 15) as usize, state);
        }
    }

    /// BlockTorch.onBlockAdded checks the support immediately. The 1.8
    /// mine template supplies metadata 1 (east), so the support lies west
    /// in world coordinates irrespective of the corridor's direction.
    pub(super) fn mine_torch(&mut self, u: i32, v: i32, w: i32) {
        let [x, y, z] = self.world(u, v, w);
        if !self.clip.contains(x, y, z) {
            return;
        }
        let supported =
            self.window.is_none() || crate::interactions::is_normal_cube(self.read(x - 1, y, z));
        self.set(u, v, w, if supported { TORCH_EAST } else { AIR });
    }

    /// The template writes an initial rail direction. A live Java world
    /// immediately invokes BlockRailBase.onBlockAdded, rotating both this
    /// rail and connected neighbors. The raw piece writer has no callbacks.
    pub(super) fn mine_rail(&mut self, u: i32, v: i32, w: i32, initial: u16) {
        let [x, y, z] = self.world(u, v, w);
        if !self.clip.contains(x, y, z) {
            return;
        }
        if self.window.is_none() || self.read(x, y, z) >> 4 == 66 {
            self.set(u, v, w, initial);
            return;
        }
        let lookup = |a: i32, b: i32, c: i32| {
            let dx = (a >> 4) - self.chunk.pos.x;
            let dz = (c >> 4) - self.chunk.pos.z;
            // All probes for this +8 window stay within the four columns.
            let i = (dx + dz * 2) as usize;
            let col = if i == 0 {
                &*self.chunk
            } else {
                &self.window.as_ref().unwrap()[i - 1]
            };
            col.get_block((a & 15) as usize, b as usize, (c & 15) as usize)
        };
        let (shape, neighbors) = crate::interactions::compute_rail_shape_and_neighbor_updates(
            lookup,
            valkyria_core::BlockPos::new(x, y, z),
            66,
        );
        self.set(u, v, w, RAIL_NS | u16::from(shape));
        for (pos, state) in neighbors {
            self.column(pos.x, pos.z).set_block(
                (pos.x & 15) as usize,
                pos.y as usize,
                (pos.z & 15) as usize,
                state,
            );
        }
    }

    pub(in crate::worldgen) fn fill(&mut self, area: [i32; 6], state: u16) {
        let b = super::geometry::world_box(self.bounds, self.dir, area);
        let c = self.clip;
        if !intersects(b, c) {
            return;
        }
        for x in b.x0.max(c.x0)..=b.x1.min(c.x1) {
            for z in b.z0.max(c.z0)..=b.z1.min(c.z1) {
                let col = self.column(x, z);
                for y in b.y0.max(c.y0)..=b.y1.min(c.y1) {
                    col.set_block((x & 15) as usize, y as usize, (z & 15) as usize, state);
                }
            }
        }
    }

    pub(in crate::worldgen) fn chance_fill(
        &mut self,
        [x0, y0, z0, x1, y1, z1]: [i32; 6],
        chance: f32,
        state: u16,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if self.rng.next_f32() <= chance {
                        self.set(x, y, z, state);
                    }
                }
            }
        }
    }

    /// StructureStart removes a rejected component from all later calls.
    /// The live provider populates rows in Z, X order. Isolated component
    /// checks can also run X first, as in StructureBlocksOracle.
    pub(super) fn liquid(&mut self) -> bool {
        self.liquid_with_prior(&[])
    }

    pub(super) fn liquid_with_prior(&mut self, sources: &[Box3]) -> bool {
        if self.liquid_in(self.clip, &[]) {
            return true;
        }
        let b = self.bounds;
        let current = ((self.clip.x0 - 8) >> 4, (self.clip.z0 - 8) >> 4);
        for cx in (b.x0 - 8) >> 4..=(b.x1 - 8) >> 4 {
            for cz in (b.z0 - 8) >> 4..=(b.z1 - 8) >> 4 {
                if self.first.is_some_and(|(x, z)| cx < x || cz < z) {
                    continue;
                }
                let earlier = if self.window.is_some() {
                    (cz, cx) < (current.1, current.0)
                } else {
                    (cx, cz) < current
                };
                if !earlier {
                    continue;
                }
                let (x, z) = (cx * 16 + 8, cz * 16 + 8);
                if self.liquid_in(Box3::new(x, 1, z, x + 15, 255, z + 15), sources) {
                    return true;
                }
            }
        }
        false
    }

    /// Check just the six outer faces, clipped before iterating like the server.
    fn liquid_in(&mut self, c: Box3, sources: &[Box3]) -> bool {
        let b = self.bounds;
        let x0 = (b.x0 - 1).max(c.x0);
        let y0 = (b.y0 - 1).max(c.y0);
        let z0 = (b.z0 - 1).max(c.z0);
        let x1 = (b.x1 + 1).min(c.x1);
        let y1 = (b.y1 + 1).min(c.y1);
        let z1 = (b.z1 + 1).min(c.z1);
        let shell = Box3::new(x0, y0, z0, x1, y1, z1);
        for &water in sources {
            if intersects(water, shell)
                && (water.x0 <= x0
                    || water.x1 >= x1
                    || water.y0 <= y0
                    || water.y1 >= y1
                    || water.z0 <= z0
                    || water.z1 >= z1)
            {
                return true;
            }
        }
        // A spring placed in an already populated window cannot retroactively
        // reject its structure. For that clip reconstruct the original check
        // from the immutable terrain, plus any earlier room pools above.
        // Liquid that flowed INTO the current clip is already there when the
        // new component is attempted and must still cancel that component.
        let prior = self.window.is_some() && c != self.clip;
        let mut test = |x: i32, y: i32, z: i32| {
            let state = if prior {
                self.loaded_column(x >> 4, z >> 4).get_block(
                    (x & 15) as usize,
                    y as usize,
                    (z & 15) as usize,
                )
            } else {
                self.read(x, y, z)
            };
            matches!(blocks::block_id(state), 8..=11)
        };
        for x in x0..=x1 {
            for z in z0..=z1 {
                if test(x, y0, z) || test(x, y1, z) {
                    return true;
                }
            }
            for y in y0..=y1 {
                if test(x, y, z0) || test(x, y, z1) {
                    return true;
                }
            }
        }
        for y in y0..=y1 {
            for z in z0..=z1 {
                if test(x0, y, z) || test(x1, y, z) {
                    return true;
                }
            }
        }
        false
    }

    pub(in crate::worldgen) fn stairs(&self, meta: usize) -> u16 {
        [[0, 1, 2, 3], [2, 3, 1, 0], [0, 1, 3, 2], [2, 3, 0, 1]][self.dir as usize][meta]
    }

    pub(in crate::worldgen) fn facing(&self, meta: usize) -> u16 {
        [[2, 3, 4, 5], [5, 4, 2, 3], [3, 2, 4, 5], [4, 5, 2, 3]][self.dir as usize][meta - 2]
    }

    pub(in crate::worldgen) fn chest(&mut self, u: i32, v: i32, w: i32) -> bool {
        let [x, y, z] = self.world(u, v, w);
        if !self.clip.contains(x, y, z) || blocks::block_id(self.read(x, y, z)) == 54 {
            return false;
        }
        // BlockChest.correctFacing reads adjacent blocks even outside this region.
        let mut walls = [false; 4];
        let mut adjacent = false;
        for (i, (dx, dz)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate() {
            let neighbor = self.read(x + dx, y, z + dz);
            adjacent |= blocks::block_id(neighbor) == 54;
            walls[i] = blocks::is_opaque(neighbor);
        }
        let mut dir = 0;
        if !adjacent {
            if walls.iter().filter(|&&solid| solid).count() == 1 {
                dir = walls.iter().position(|&solid| solid).unwrap() ^ 2;
            } else {
                if walls[dir] {
                    dir ^= 2;
                }
                if walls[dir] {
                    dir = (dir + 1) & 3;
                }
                if walls[dir] {
                    dir ^= 2;
                }
            }
        }
        self.set(
            u,
            v,
            w,
            [CHEST_NORTH, CHEST_EAST, CHEST_SOUTH, CHEST_WEST][dir],
        );
        true
    }
}

/// ItemEnchantedBook.getRandom builds a level-30 book before choosing loot.
/// Use the same candidate weights and bounded draws as the server inventory.
/// A weighted selection can consume another RNG step on rejection.
pub(in crate::worldgen) fn roll_book(rng: &mut WorldGenRng) {
    use valkyria_inventory::advanced_containers::{
        ITEM_ID_BOOK, JavaRandom, build_enchantment_list,
    };

    // Both constructors XOR the external seed with Java Random's multiplier.
    const SCRAMBLE: u64 = 0x5deece66d;
    let mut random = JavaRandom::new((rng.raw_state() ^ SCRAMBLE) as i64);
    let _ = build_enchantment_list(&mut random, ITEM_ID_BOOK, 30);
    rng.set_seed((random.raw_seed() ^ SCRAMBLE) as i64);
}

#[test]
fn roll_book_preserves_java_rng_after_weighted_rejection() {
    // Items.enchanted_book.getRandom(new Random(seed)), followed by nextInt().
    for (seed, next) in [
        (58_598_413, 2_090_346_224),
        (82_347_364, 1_402_011_643),
        (144_369_119, 663_919_459),
    ] {
        let mut rng = WorldGenRng::new(seed);
        roll_book(&mut rng);
        assert_eq!(rng.next_i32(), next, "book seed {seed}");
    }
}

#[cfg(test)]
mod parity;

impl Placement<'_> {
    pub(in crate::worldgen) fn down(&mut self, x: i32, mut y: i32, z: i32, state: u16) {
        while self.contains(x, y, z)
            && self.world(x, y, z)[1] > 1
            && matches!(blocks::block_id(self.get(x, y, z)), 0 | 8..=11)
        {
            self.set(x, y, z, state);
            y -= 1;
        }
    }

    pub(in crate::worldgen) fn horizontal(&self, meta: usize) -> u16 {
        [[0, 1, 2, 3], [1, 2, 3, 0], [2, 1, 0, 3], [3, 2, 1, 0]][self.dir as usize][meta]
    }
}
