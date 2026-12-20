//! Run one layer of the generation graph. Pointwise rules reuse their
//! parent's output buffer. Neighbor rules request one extra cell per side.

use super::{Area, BiomeGenLayers, BufferPool, EdgeMode, LayerKind, rng::LayerRng, rules};
use valkyria_core::biomes::layer_ids::{DEEP_OCEAN, MUSHROOM_ISLAND, PLAINS, SUNFLOWER_PLAINS};

enum Neighbors {
    Sides,
    Corners,
}

/// A row of centers and the rows immediately above and below it.
/// The parent supplies a one-cell margin, so x indexes the western neighbor.
struct Rows<'a> {
    north: &'a [i32],
    middle: &'a [i32],
    south: &'a [i32],
}

impl<'a> Rows<'a> {
    #[inline]
    fn new(cells: &'a [i32], z: usize, stride: usize) -> Self {
        let rows = &cells[z * stride..(z + 3) * stride];
        let (north, rem) = rows.split_at(stride);
        let (middle, south) = rem.split_at(stride);
        Self { north, middle, south }
    }

    #[inline]
    fn neighbors(&self, x: usize, kind: &Neighbors) -> [i32; 4] {
        match kind {
            Neighbors::Sides => [self.north[x + 1], self.middle[x + 2], self.middle[x], self.south[x + 1]],
            Neighbors::Corners => [self.north[x], self.north[x + 2], self.south[x], self.south[x + 2]],
        }
    }
}

impl BiomeGenLayers {
    pub(super) fn eval(&self, idx: usize, area: Area, pool: &mut BufferPool) -> Vec<i32> {
        use LayerKind::*;
        use Neighbors::{Corners, Sides};

        let node = self.nodes[idx];
        let mut rng = LayerRng::new(node.world_gen_seed);
        match node.kind {
            Island => initial_islands(area, pool, &mut rng),
            FuzzyZoom { parent } => self.eval_zoom(parent, true, &mut rng, area, pool),
            Zoom { parent } => self.eval_zoom(parent, false, &mut rng, area, pool),
            VoronoiZoom { parent } => self.eval_voronoi(parent, &mut rng, area, pool),
            AddIsland { parent } => self.neighbors(parent, area, pool, Corners, |center, diagonal, x, z| {
                rules::add_island_lazy(center, diagonal, x, z, &mut rng)
            }),
            RemoveTooMuchOcean { parent } => self.neighbors(parent, area, pool, Sides, |center, sides, x, z| {
                if center == 0 && sides == [0; 4] {
                    rng.init_chunk_seed(x, z);
                    if rng.next_int_pow2_mask(1) == 0 { 1 } else { 0 }
                } else {
                    center
                }
            }),
            AddSnow { parent } => self.cells_lazy(parent, area, pool, |id, x, z| {
                if id == 0 {
                    return 0;
                }
                rng.init_chunk_seed(x, z);
                match rng.next_int(6) {
                    0 => 4,
                    1 => 3,
                    _ => 1,
                }
            }),
            Edge {
                parent,
                mode: EdgeMode::CoolWarm,
            } => self.neighbors(parent, area, pool, Sides, |id, sides, _, _| {
                if id == 1 && (sides.contains(&3) || sides.contains(&4)) {
                    2
                } else {
                    id
                }
            }),
            Edge {
                parent,
                mode: EdgeMode::HeatIce,
            } => self.neighbors(parent, area, pool, Sides, |id, sides, _, _| {
                if id == 4 && (sides.contains(&1) || sides.contains(&2)) {
                    3
                } else {
                    id
                }
            }),
            Edge {
                parent,
                mode: EdgeMode::Special,
            } => self.cells_lazy(parent, area, pool, |id, x, z| {
                if id == 0 {
                    return 0;
                }
                rng.init_chunk_seed(x, z);
                if rng.next_int(13) == 0 {
                    id | (((1 + rng.next_int(15)) << 8) & 0xF00)
                } else {
                    id
                }
            }),
            AddMushroomIsland { parent } => self.neighbors(parent, area, pool, Corners, |center, cells, x, z| {
                if center == 0 && cells == [0; 4] {
                    rng.init_chunk_seed(x, z);
                    if rng.next_int(100) == 0 {
                        MUSHROOM_ISLAND
                    } else {
                        0
                    }
                } else {
                    center
                }
            }),
            DeepOcean { parent } => {
                if idx == self.deep_ocean_idx {
                    if let Some(cached) = self.eval_coarse_cached(idx, area, pool, |this, a, p| {
                        this.neighbors(parent, a, p, Sides, |center, cells, _, _| {
                            if center == 0 && cells == [0; 4] {
                                DEEP_OCEAN
                            } else {
                                center
                            }
                        })
                    }) {
                        return cached;
                    }
                }
                self.neighbors(parent, area, pool, Sides, |center, cells, _, _| {
                    if center == 0 && cells == [0; 4] {
                        DEEP_OCEAN
                    } else {
                        center
                    }
                })
            }
            Biome {
                parent,
                fixed_biome,
                default_1_1,
            } => self.cells_lazy(parent, area, pool, |value, x, z| {
                rules::select_biome_lazy(value, fixed_biome, default_1_1, x, z, &mut rng)
            }),
            BiomeEdge { parent } => self.neighbors(parent, area, pool, Sides, |id, sides, _, _| rules::edge(id, sides)),
            RiverInit { parent } => {
                if idx == self.river_init_idx {
                    if let Some(cached) = self.eval_coarse_cached(idx, area, pool, |this, a, p| {
                        let mut r = LayerRng::new(node.world_gen_seed);
                        this.cells_lazy(parent, a, p, |id, x, z| {
                            if id > 0 {
                                r.init_chunk_seed(x, z);
                                r.next_int(299_999) + 2
                            } else {
                                0
                            }
                        })
                    }) {
                        return cached;
                    }
                }
                self.cells_lazy(parent, area, pool, |id, x, z| {
                    if id > 0 {
                        rng.init_chunk_seed(x, z);
                        rng.next_int(299_999) + 2
                    } else {
                        0
                    }
                })
            }
            Hills { parent, river } => self.hills(parent, river, area, pool, &mut rng),
            RareBiome { parent } => self.cells_lazy(parent, area, pool, |id, x, z| {
                if id == PLAINS {
                    rng.init_chunk_seed(x, z);
                    if rng.next_int(57) == 0 {
                        return SUNFLOWER_PLAINS;
                    }
                }
                id
            }),
            Shore { parent } => self.neighbors(parent, area, pool, Sides, |id, sides, _, _| rules::shore(id, sides)),
            Smooth { parent } => self.neighbors(parent, area, pool, Sides, |center, [n, e, w, s], x, z| {
                match (w == e, n == s) {
                    (true, true) => {
                        rng.init_chunk_seed(x, z);
                        rng.select_random_2(w, n)
                    }
                    (true, false) => w,
                    (false, true) => n,
                    (false, false) => center,
                }
            }),
            River { parent } => self.neighbors(parent, area, pool, Sides, |id, sides, _, _| rules::river(id, sides)),
            RiverMix { biome, river } => {
                let mut biomes = self.eval(biome, area, pool);
                let rivers = self.eval(river, area, pool);
                for (id, &river_id) in biomes.iter_mut().zip(&rivers) {
                    *id = rules::mix_river(*id, river_id);
                }
                pool.release(rivers);
                biomes
            }
        }
    }

    fn cells_lazy(
        &self,
        parent: usize,
        area: Area,
        pool: &mut BufferPool,
        mut rule: impl FnMut(i32, i64, i64) -> i32,
    ) -> Vec<i32> {
        let mut cells = self.eval(parent, area, pool);
        for z in 0..area.h {
            let wz = (area.z + z as i32) as i64;
            let row = &mut cells[z * area.w..(z + 1) * area.w];
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = rule(*cell, (area.x + x as i32) as i64, wz);
            }
        }
        cells
    }

    fn neighbors(
        &self,
        parent: usize,
        area: Area,
        pool: &mut BufferPool,
        kind: Neighbors,
        mut rule: impl FnMut(i32, [i32; 4], i64, i64) -> i32,
    ) -> Vec<i32> {
        let padded = area.padded();
        let cells = self.eval(parent, padded, pool);
        let mut out = pool.acquire(area.w * area.h);
        for z in 0..area.h {
            let wz = (area.z + z as i32) as i64;
            let rows = Rows::new(&cells, z, padded.w);
            let dst = &mut out[z * area.w..(z + 1) * area.w];
            for x in 0..area.w {
                dst[x] = rule(
                    rows.middle[x + 1],
                    rows.neighbors(x, &kind),
                    (area.x + x as i32) as i64,
                    wz,
                );
            }
        }
        pool.release(cells);
        out
    }

    fn hills(&self, parent: usize, river: usize, area: Area, pool: &mut BufferPool, rng: &mut LayerRng) -> Vec<i32> {
        let padded = area.padded();
        let cells = self.eval(parent, padded, pool);
        let rivers = self.eval(river, padded, pool);
        let mut out = pool.acquire(area.w * area.h);
        for z in 0..area.h {
            let wz = (area.z + z as i32) as i64;
            let rows = Rows::new(&cells, z, padded.w);
            let river_row = &rivers[(z + 1) * padded.w + 1..];
            let dst = &mut out[z * area.w..(z + 1) * area.w];
            for x in 0..area.w {
                dst[x] = rules::hills_lazy(
                    rows.middle[x + 1],
                    river_row[x],
                    || rows.neighbors(x, &Neighbors::Sides),
                    (area.x + x as i32) as i64,
                    wz,
                    rng,
                );
            }
        }
        pool.release(rivers);
        pool.release(cells);
        out
    }
}

fn initial_islands(area: Area, pool: &mut BufferPool, rng: &mut LayerRng) -> Vec<i32> {
    let Area {
        x: area_x,
        z: area_z,
        w,
        h,
    } = area;
    let mut out = pool.acquire(w * h);
    for lz in 0..h {
        let wz = (area_z + lz as i32) as i64;
        let row = lz * w;
        for lx in 0..w {
            rng.init_chunk_seed((area_x + lx as i32) as i64, wz);
            out[row + lx] = if rng.next_int(10) == 0 { 1 } else { 0 };
        }
    }
    if area_x > -(w as i32) && area_x <= 0 && area_z > -(h as i32) && area_z <= 0 {
        out[(-area_x) as usize + (-area_z) as usize * w] = 1;
    }
    out
}
