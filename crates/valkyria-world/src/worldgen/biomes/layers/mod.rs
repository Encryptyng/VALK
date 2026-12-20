//! Exact 1-to-1 Rust port of Minecraft 1.8.9's `net.minecraft.world.gen.layer.GenLayer` pipeline
//! (`WorldType.DEFAULT`, `biomeSize = 4`, `riverSize = 4`).
//!
//! Uses Java's exact 64-bit LCG (`6364136223846793005`, `1442695040888963407`), signed arithmetic
//! right shifts, exact layer topology, and thread-local scratch buffer recycling (matching
//! `IntCache.java`) for fast, zero-allocation chunk biome queries.

use std::cell::RefCell;

mod eval;
mod rng;
mod rules;
#[cfg(test)]
mod tests;
mod zoom;

use rng::{LayerRng, compute_base_seed, compute_world_gen_seed};

/// A rectangular region in the current layer's coordinate system.
#[derive(Clone, Copy)]
struct Area {
    x: i32,
    z: i32,
    w: usize,
    h: usize,
}

impl Area {
    fn padded(self) -> Self {
        Self {
            x: self.x - 1,
            z: self.z - 1,
            w: self.w + 2,
            h: self.h + 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LayerConfigKey {
    seed: i64,
    biome_size: i32,
    river_size: i32,
    fixed_biome: i32,
    default_1_1: bool,
}

const RIVER_MIX_TILE_SHIFT: i32 = 5;
const RIVER_MIX_TILE_SIZE: usize = 1 << RIVER_MIX_TILE_SHIFT; // 32 (8x8 chunks per tile)
const RIVER_MIX_TILE_MASK: i32 = (RIVER_MIX_TILE_SIZE as i32) - 1;
const RIVER_MIX_TILE_LEN: usize = RIVER_MIX_TILE_SIZE * RIVER_MIX_TILE_SIZE;

struct RiverMixTileSlot {
    valid: bool,
    config: LayerConfigKey,
    tile_x: i32,
    tile_z: i32,
    data: [u8; RIVER_MIX_TILE_LEN],
}

impl RiverMixTileSlot {
    fn empty() -> Self {
        Self {
            valid: false,
            config: LayerConfigKey {
                seed: 0,
                biome_size: 0,
                river_size: 0,
                fixed_biome: -1,
                default_1_1: false,
            },
            tile_x: 0,
            tile_z: 0,
            data: [0; RIVER_MIX_TILE_LEN],
        }
    }
}

const COARSE_TILE_SHIFT: i32 = 4;
const COARSE_TILE_SIZE: usize = 1 << COARSE_TILE_SHIFT; // 16
const COARSE_TILE_LEN: usize = COARSE_TILE_SIZE * COARSE_TILE_SIZE;

struct CoarseTileSlot {
    valid: bool,
    config: LayerConfigKey,
    layer_idx: usize,
    tile_x: i32,
    tile_z: i32,
    data: [i32; COARSE_TILE_LEN],
}

impl CoarseTileSlot {
    fn empty() -> Self {
        Self {
            valid: false,
            config: LayerConfigKey {
                seed: 0,
                biome_size: 0,
                river_size: 0,
                fixed_biome: -1,
                default_1_1: false,
            },
            layer_idx: usize::MAX,
            tile_x: 0,
            tile_z: 0,
            data: [0; COARSE_TILE_LEN],
        }
    }
}

/// Thread-local recycled `Vec<i32>` pool mirroring Minecraft's `IntCache` plus
/// exact pure spatial tile caches for `RiverMix` (32x32, 16 slots = 4x4 spatial grid
/// covering 1,024 chunks with zero self-eviction) and shared DAG roots `deep_ocean`
/// / `river_init` (16x16, 4 slots each). Every layer in `GenLayer` is strictly shift-
/// invariant, so tiled evaluation is 100% bit-identical to untiled evaluation.
struct BufferPool {
    free: Vec<Vec<i32>>,
    river_mix_tiles: Box<[RiverMixTileSlot; 16]>,
    coarse_tiles: Box<[CoarseTileSlot; 8]>,
}

impl BufferPool {
    fn new() -> Self {
        Self {
            free: Vec::new(),
            river_mix_tiles: Box::new(std::array::from_fn(|_| RiverMixTileSlot::empty())),
            coarse_tiles: Box::new(std::array::from_fn(|_| CoarseTileSlot::empty())),
        }
    }

    #[inline]
    fn acquire(&mut self, len: usize) -> Vec<i32> {
        let mut buf = self.free.pop().unwrap_or_default();
        buf.resize(len, 0);
        buf
    }

    #[inline]
    fn release(&mut self, buf: Vec<i32>) {
        if self.free.len() < 32 && buf.capacity() <= 65_536 {
            self.free.push(buf);
        }
    }
}

#[inline(always)]
fn safe_tile_area(area: Area) -> bool {
    const MARGIN: i32 = 4096;
    area.w > 0
        && area.h > 0
        && area.w <= 1024
        && area.h <= 1024
        && area.x >= i32::MIN + MARGIN
        && area.z >= i32::MIN + MARGIN
        && area.x <= i32::MAX - MARGIN - area.w as i32
        && area.z <= i32::MAX - MARGIN - area.h as i32
}

thread_local! {
    static POOL: RefCell<BufferPool> = RefCell::new(BufferPool::new());
}

#[derive(Debug, Clone, Copy)]
enum EdgeMode {
    CoolWarm,
    HeatIce,
    Special,
}

#[derive(Debug, Clone, Copy)]
enum LayerKind {
    Island,
    FuzzyZoom {
        parent: usize,
    },
    Zoom {
        parent: usize,
    },
    AddIsland {
        parent: usize,
    },
    RemoveTooMuchOcean {
        parent: usize,
    },
    AddSnow {
        parent: usize,
    },
    Edge {
        parent: usize,
        mode: EdgeMode,
    },
    AddMushroomIsland {
        parent: usize,
    },
    DeepOcean {
        parent: usize,
    },
    Biome {
        parent: usize,
        fixed_biome: i32,
        default_1_1: bool,
    },
    BiomeEdge {
        parent: usize,
    },
    RiverInit {
        parent: usize,
    },
    Hills {
        parent: usize,
        river: usize,
    },
    RareBiome {
        parent: usize,
    },
    Shore {
        parent: usize,
    },
    Smooth {
        parent: usize,
    },
    River {
        parent: usize,
    },
    RiverMix {
        biome: usize,
        river: usize,
    },
    VoronoiZoom {
        parent: usize,
    },
}

#[derive(Debug, Clone, Copy)]
struct LayerNode {
    base_seed: i64,
    world_gen_seed: i64,
    kind: LayerKind,
}

/// Complete Minecraft 1.8.9 `GenLayer` biome generation stack (`WorldType.DEFAULT`).
///
/// Immutable and thread-safe after construction (`Clone + Send + Sync`).
#[derive(Debug, Clone)]
pub struct BiomeGenLayers {
    nodes: Vec<LayerNode>,
    config_key: LayerConfigKey,
    deep_ocean_idx: usize,
    river_init_idx: usize,
    /// Index of `GenLayerRiverMix` (1:4 block scale, pre-Voronoi — used for vanilla height blending).
    gen_biomes_idx: usize,
    /// Index of `GenLayerVoronoiZoom` (1:1 block scale — used for chunk `col.biomes`).
    biome_index_idx: usize,
}

impl BiomeGenLayers {
    /// Builds the exact vanilla 1.8.9 `GenLayer.initializeAllBiomeGenerators(seed, WorldType.DEFAULT)`
    /// stack (`biomeSize = 4`, `riverSize = 4`).
    pub fn new(seed: i64) -> Self {
        Self::new_with_config(seed, 4, 4, -1, false)
    }

    /// Builds the exact vanilla 1.8.9 `GenLayer.initializeAllBiomeGenerators(seed, worldType, options)`
    /// stack with configurable `biome_size` (`4` for Default, `6` for Large Biomes, `1..=8` for
    /// Customized), `river_size` (`4` default), optional `fixed_biome` (`-1` for all biomes, `>= 0`
    /// for Customized single-biome), and `default_1_1` legacy warm-biome table (`GenLayer.java:37-79`,
    /// `GenLayerBiome.java:18-45`).
    pub fn new_with_config(seed: i64, biome_size: i32, river_size: i32, fixed_biome: i32, default_1_1: bool) -> Self {
        let mut nodes = Vec::with_capacity(48);

        fn push(nodes: &mut Vec<LayerNode>, salt: i64, kind: LayerKind) -> usize {
            let idx = nodes.len();
            nodes.push(LayerNode {
                base_seed: compute_base_seed(salt),
                world_gen_seed: 0,
                kind,
            });
            idx
        }

        fn magnify(nodes: &mut Vec<LayerNode>, base_salt: i64, mut layer: usize, times: i32) -> usize {
            for i in 0..times {
                layer = push(nodes, base_salt + i as i64, LayerKind::Zoom { parent: layer });
            }
            layer
        }

        let island = push(&mut nodes, 1, LayerKind::Island);
        let fuzzy = push(&mut nodes, 2000, LayerKind::FuzzyZoom { parent: island });
        let add1 = push(&mut nodes, 1, LayerKind::AddIsland { parent: fuzzy });
        let zoom1 = push(&mut nodes, 2001, LayerKind::Zoom { parent: add1 });
        let add2 = push(&mut nodes, 2, LayerKind::AddIsland { parent: zoom1 });
        let add50 = push(&mut nodes, 50, LayerKind::AddIsland { parent: add2 });
        let add70 = push(&mut nodes, 70, LayerKind::AddIsland { parent: add50 });
        let rem_ocean = push(&mut nodes, 2, LayerKind::RemoveTooMuchOcean { parent: add70 });
        let add_snow = push(&mut nodes, 2, LayerKind::AddSnow { parent: rem_ocean });
        let add3 = push(&mut nodes, 3, LayerKind::AddIsland { parent: add_snow });
        let edge_cw = push(
            &mut nodes,
            2,
            LayerKind::Edge {
                parent: add3,
                mode: EdgeMode::CoolWarm,
            },
        );
        let edge_hi = push(
            &mut nodes,
            2,
            LayerKind::Edge {
                parent: edge_cw,
                mode: EdgeMode::HeatIce,
            },
        );
        let edge_sp = push(
            &mut nodes,
            3,
            LayerKind::Edge {
                parent: edge_hi,
                mode: EdgeMode::Special,
            },
        );
        let zoom2 = push(&mut nodes, 2002, LayerKind::Zoom { parent: edge_sp });
        let zoom3 = push(&mut nodes, 2003, LayerKind::Zoom { parent: zoom2 });
        let add4 = push(&mut nodes, 4, LayerKind::AddIsland { parent: zoom3 });
        let add_mush = push(&mut nodes, 5, LayerKind::AddMushroomIsland { parent: add4 });
        let deep_ocean = push(&mut nodes, 4, LayerKind::DeepOcean { parent: add_mush });

        let biome_size = biome_size.clamp(1, 8);
        let river_size = river_size.clamp(1, 8);

        let river_init = push(&mut nodes, 100, LayerKind::RiverInit { parent: deep_ocean });

        // Biome branch
        let biome = push(
            &mut nodes,
            200,
            LayerKind::Biome {
                parent: deep_ocean,
                fixed_biome,
                default_1_1,
            },
        );
        let biome_zoom = magnify(&mut nodes, 1000, biome, 2);
        let biome_edge = push(&mut nodes, 1000, LayerKind::BiomeEdge { parent: biome_zoom });
        // Note: In vanilla 1.8.9 Java, `var10 = GenLayerZoom.magnify(1000L, riverInit, 2)` is passed
        // to `GenLayerHills` which does NOT override `initWorldGenSeed`, so these two Zoom layers
        // keep `worldGenSeed = 0` while `riverInit` below them gets seeded via `GenLayerRiverMix`.
        let hills_river = magnify(&mut nodes, 1000, river_init, 2);
        let hills = push(
            &mut nodes,
            1000,
            LayerKind::Hills {
                parent: biome_edge,
                river: hills_river,
            },
        );

        // River branch
        let river_z1 = magnify(&mut nodes, 1000, river_init, 2);
        let river_z2 = magnify(&mut nodes, 1000, river_z1, river_size);
        let river = push(&mut nodes, 1, LayerKind::River { parent: river_z2 });
        let river_smooth = push(&mut nodes, 1000, LayerKind::Smooth { parent: river });

        // Rare biome + biome magnification + shore + smooth
        let mut biome_chain = push(&mut nodes, 1001, LayerKind::RareBiome { parent: hills });
        for i in 0..biome_size {
            biome_chain = push(&mut nodes, 1000 + i as i64, LayerKind::Zoom { parent: biome_chain });
            if i == 0 {
                biome_chain = push(&mut nodes, 3, LayerKind::AddIsland { parent: biome_chain });
            }
            if i == 1 || biome_size == 1 {
                biome_chain = push(&mut nodes, 1000, LayerKind::Shore { parent: biome_chain });
            }
        }
        let biome_smooth = push(&mut nodes, 1000, LayerKind::Smooth { parent: biome_chain });

        let river_mix = push(
            &mut nodes,
            100,
            LayerKind::RiverMix {
                biome: biome_smooth,
                river: river_smooth,
            },
        );
        let voronoi = push(&mut nodes, 10, LayerKind::VoronoiZoom { parent: river_mix });

        let mut layers = Self {
            nodes,
            config_key: LayerConfigKey {
                seed,
                biome_size,
                river_size,
                fixed_biome,
                default_1_1,
            },
            deep_ocean_idx: deep_ocean,
            river_init_idx: river_init,
            gen_biomes_idx: river_mix,
            biome_index_idx: voronoi,
        };
        // Exact vanilla `var42.initWorldGenSeed(seed); var12.initWorldGenSeed(seed);`
        layers.init_world_gen_seed(river_mix, seed);
        layers.init_world_gen_seed(voronoi, seed);
        layers
    }

    fn init_world_gen_seed(&mut self, idx: usize, seed: i64) {
        let kind = self.nodes[idx].kind;
        match kind {
            LayerKind::Island => {}
            LayerKind::RiverMix { biome, river } => {
                self.init_world_gen_seed(biome, seed);
                self.init_world_gen_seed(river, seed);
            }
            // Exact vanilla 1.8.9 behavior: `GenLayerHills` does NOT override `initWorldGenSeed`,
            // so only `parent` (biome branch) is traversed here.
            LayerKind::Hills { parent, .. }
            | LayerKind::FuzzyZoom { parent }
            | LayerKind::Zoom { parent }
            | LayerKind::AddIsland { parent }
            | LayerKind::RemoveTooMuchOcean { parent }
            | LayerKind::AddSnow { parent }
            | LayerKind::Edge { parent, .. }
            | LayerKind::AddMushroomIsland { parent }
            | LayerKind::DeepOcean { parent }
            | LayerKind::Biome { parent, .. }
            | LayerKind::BiomeEdge { parent }
            | LayerKind::RiverInit { parent }
            | LayerKind::RareBiome { parent }
            | LayerKind::Shore { parent }
            | LayerKind::Smooth { parent }
            | LayerKind::River { parent }
            | LayerKind::VoronoiZoom { parent } => {
                self.init_world_gen_seed(parent, seed);
            }
        }
        let base = self.nodes[idx].base_seed;
        self.nodes[idx].world_gen_seed = compute_world_gen_seed(seed, base);
    }

    fn sample<T>(&self, layer: usize, area: Area, read: impl FnOnce(&[i32]) -> T) -> T {
        POOL.with(|pool| {
            let mut pool = pool.borrow_mut();
            let raw = self.eval(layer, area, &mut pool);
            let result = read(&raw);
            pool.release(raw);
            result
        })
    }

    fn eval_coarse_cached(
        &self,
        layer_idx: usize,
        area: Area,
        pool: &mut BufferPool,
        compute: impl Fn(&Self, Area, &mut BufferPool) -> Vec<i32>,
    ) -> Option<Vec<i32>> {
        if !safe_tile_area(area) || area.w > 64 || area.h > 64 {
            return None;
        }
        let tx0 = area.x >> COARSE_TILE_SHIFT;
        let tx1 = (area.x + area.w as i32 - 1) >> COARSE_TILE_SHIFT;
        let tz0 = area.z >> COARSE_TILE_SHIFT;
        let tz1 = (area.z + area.h as i32 - 1) >> COARSE_TILE_SHIFT;
        let bank = if layer_idx == self.deep_ocean_idx { 0 } else { 4 };

        let mut out = pool.acquire(area.w * area.h);
        for tz in tz0..=tz1 {
            let tile_z0 = tz << COARSE_TILE_SHIFT;
            let z_start = area.z.max(tile_z0);
            let z_end = (area.z + area.h as i32).min(tile_z0 + COARSE_TILE_SIZE as i32);
            for tx in tx0..=tx1 {
                let tile_x0 = tx << COARSE_TILE_SHIFT;
                let x_start = area.x.max(tile_x0);
                let x_end = (area.x + area.w as i32).min(tile_x0 + COARSE_TILE_SIZE as i32);
                let slot_idx = bank + (((tx as usize) & 1) | (((tz as usize) & 1) << 1));
                let hit = {
                    let s = &pool.coarse_tiles[slot_idx];
                    s.valid && s.layer_idx == layer_idx && s.tile_x == tx && s.tile_z == tz && s.config == self.config_key
                };
                if !hit {
                    let computed = compute(
                        self,
                        Area {
                            x: tile_x0,
                            z: tile_z0,
                            w: COARSE_TILE_SIZE,
                            h: COARSE_TILE_SIZE,
                        },
                        pool,
                    );
                    let s = &mut pool.coarse_tiles[slot_idx];
                    s.data.copy_from_slice(&computed);
                    s.valid = true;
                    s.config = self.config_key;
                    s.layer_idx = layer_idx;
                    s.tile_x = tx;
                    s.tile_z = tz;
                    pool.release(computed);
                }
                let src = &pool.coarse_tiles[slot_idx].data;
                let copy_w = (x_end - x_start) as usize;
                let src_x = (x_start - tile_x0) as usize;
                let dst_x = (x_start - area.x) as usize;
                for wz in z_start..z_end {
                    let src_row = (wz - tile_z0) as usize * COARSE_TILE_SIZE + src_x;
                    let dst_row = (wz - area.z) as usize * area.w + dst_x;
                    out[dst_row..dst_row + copy_w].copy_from_slice(&src[src_row..src_row + copy_w]);
                }
            }
        }
        Some(out)
    }

    fn fill_river_mix_cached(&self, area: Area, out: &mut [u8], pool: &mut BufferPool) {
        debug_assert_eq!(out.len(), area.w * area.h);
        if !safe_tile_area(area) || area.w > 64 || area.h > 64 {
            let raw = self.eval(self.gen_biomes_idx, area, pool);
            copy_ids(&raw, out);
            pool.release(raw);
            return;
        }
        let tx0 = area.x >> RIVER_MIX_TILE_SHIFT;
        let tx1 = (area.x + area.w as i32 - 1) >> RIVER_MIX_TILE_SHIFT;
        let tz0 = area.z >> RIVER_MIX_TILE_SHIFT;
        let tz1 = (area.z + area.h as i32 - 1) >> RIVER_MIX_TILE_SHIFT;

        if tx0 == tx1 && tz0 == tz1 {
            let slot_idx = ((tx0 as usize) & 3) | (((tz0 as usize) & 3) << 2);
            self.ensure_river_mix_tile(slot_idx, tx0, tz0, pool);
            let src = &pool.river_mix_tiles[slot_idx].data;
            let src_x = (area.x & RIVER_MIX_TILE_MASK) as usize;
            let src_z = (area.z & RIVER_MIX_TILE_MASK) as usize;
            for lz in 0..area.h {
                let s0 = (src_z + lz) * RIVER_MIX_TILE_SIZE + src_x;
                let d0 = lz * area.w;
                out[d0..d0 + area.w].copy_from_slice(&src[s0..s0 + area.w]);
            }
            return;
        }

        for tz in tz0..=tz1 {
            let tile_z0 = tz << RIVER_MIX_TILE_SHIFT;
            let z_start = area.z.max(tile_z0);
            let z_end = (area.z + area.h as i32).min(tile_z0 + RIVER_MIX_TILE_SIZE as i32);
            for tx in tx0..=tx1 {
                let tile_x0 = tx << RIVER_MIX_TILE_SHIFT;
                let x_start = area.x.max(tile_x0);
                let x_end = (area.x + area.w as i32).min(tile_x0 + RIVER_MIX_TILE_SIZE as i32);
                let slot_idx = ((tx as usize) & 3) | (((tz as usize) & 3) << 2);
                self.ensure_river_mix_tile(slot_idx, tx, tz, pool);
                let src = &pool.river_mix_tiles[slot_idx].data;
                let copy_w = (x_end - x_start) as usize;
                let src_x = (x_start - tile_x0) as usize;
                let dst_x = (x_start - area.x) as usize;
                for wz in z_start..z_end {
                    let s0 = (wz - tile_z0) as usize * RIVER_MIX_TILE_SIZE + src_x;
                    let d0 = (wz - area.z) as usize * area.w + dst_x;
                    out[d0..d0 + copy_w].copy_from_slice(&src[s0..s0 + copy_w]);
                }
            }
        }
    }

    #[inline]
    fn ensure_river_mix_tile(&self, slot_idx: usize, tx: i32, tz: i32, pool: &mut BufferPool) {
        let hit = {
            let s = &pool.river_mix_tiles[slot_idx];
            s.valid && s.tile_x == tx && s.tile_z == tz && s.config == self.config_key
        };
        if !hit {
            let raw = self.eval(
                self.gen_biomes_idx,
                Area {
                    x: tx << RIVER_MIX_TILE_SHIFT,
                    z: tz << RIVER_MIX_TILE_SHIFT,
                    w: RIVER_MIX_TILE_SIZE,
                    h: RIVER_MIX_TILE_SIZE,
                },
                pool,
            );
            let s = &mut pool.river_mix_tiles[slot_idx];
            copy_ids(&raw, &mut s.data);
            s.valid = true;
            s.config = self.config_key;
            s.tile_x = tx;
            s.tile_z = tz;
            pool.release(raw);
        }
    }

    /// The pre-Voronoi grid has one cell per 4x4 blocks. Height generation
    /// blends a 5x5 neighborhood of these cells.
    pub fn get_biomes_for_generation(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0u8; w * h];
        self.fill_biomes_for_generation(x, z, w, h, &mut out);
        out
    }

    /// One biome per block after the final Voronoi pass, indexed by x + z * w.
    pub fn get_biome_index_block(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<u8> {
        self.sample(self.biome_index_idx, Area { x, z, w, h }, biome_bytes)
    }

    pub fn biome_at(&self, world_x: i32, world_z: i32) -> u8 {
        let block = Area {
            x: world_x,
            z: world_z,
            w: 1,
            h: 1,
        };
        self.sample(self.biome_index_idx, block, |raw| raw[0] as u8)
    }

    /// Fill a caller-owned grid without allocating a result vector.
    pub fn fill_biomes_for_generation(&self, x: i32, z: i32, w: usize, h: usize, out: &mut [u8]) {
        POOL.with(|pool| {
            let mut pool = pool.borrow_mut();
            self.fill_river_mix_cached(Area { x, z, w, h }, out, &mut pool);
        });
    }

    pub fn fill_chunk_biomes(&self, chunk_x: i32, chunk_z: i32, out: &mut [u8; 256]) {
        let parent_x = chunk_x * 4 - 1;
        let parent_z = chunk_z * 4 - 1;
        let mut gen_6x6 = [0u8; 36];
        POOL.with(|pool| {
            let mut pool = pool.borrow_mut();
            self.fill_river_mix_cached(
                Area {
                    x: parent_x,
                    z: parent_z,
                    w: 6,
                    h: 6,
                },
                &mut gen_6x6,
                &mut pool,
            );
        });
        let mut rng = LayerRng::new(self.nodes[self.biome_index_idx].world_gen_seed);
        zoom::voronoi_chunk_16x16(&mut rng, parent_x, parent_z, &gen_6x6, 6, out);
    }

    /// Generate both height and surface grids from one evaluation of the river mix.
    pub fn fill_chunk_biomes_and_gen_grid(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        biomes_10x10: &mut [u8; 100],
        col_biomes: &mut [u8; 256],
    ) {
        let grid = Area {
            x: chunk_x * 4 - 2,
            z: chunk_z * 4 - 2,
            w: 10,
            h: 10,
        };
        POOL.with(|pool| {
            let mut pool = pool.borrow_mut();
            self.fill_river_mix_cached(grid, biomes_10x10, &mut pool);
        });
        let mut rng = LayerRng::new(self.nodes[self.biome_index_idx].world_gen_seed);
        zoom::voronoi_chunk_16x16(&mut rng, grid.x + 1, grid.z + 1, &biomes_10x10[11..], 10, col_biomes);
    }
}

fn biome_bytes(cells: &[i32]) -> Vec<u8> {
    cells.iter().map(|&v| v as u8).collect()
}

fn copy_ids(cells: &[i32], out: &mut [u8]) {
    debug_assert_eq!(cells.len(), out.len());
    for (dst, &src) in out.iter_mut().zip(cells) {
        *dst = src as u8;
    }
}
