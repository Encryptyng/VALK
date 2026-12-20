//! Per-chunk tile/biome micro-caches and vanilla 1.8.9 biome climate, colormap,
//! Swampland simplex dither, and altitude temperature cooling tables.

use valkyria_assets::{AtlasTile, BlockAtlas};
use valkyria_core::Face;
use valkyria_mesher::smooth_light::SmoothLightSource;
use valkyria_world::{TintKind, blocks, face_texture_and_tint, fixed_block_tint_rgb};

use super::ChunkNeighborhood;
use super::lighting_ao::face_index;

/// Per-chunk 256-slot direct-mapped cache keyed by immutable `BakedQuad::texture_name` buffer
/// pointer (`as_ptr() as usize`), eliminating SipHash lookups for baked JSON blocks!
pub(super) struct BakedTileMicroCache {
    ptrs: [usize; 256],
    tiles: [AtlasTile; 256],
}

impl BakedTileMicroCache {
    pub(super) fn new() -> Self {
        Self {
            ptrs: [0; 256],
            tiles: [AtlasTile {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
                tile_index: 0,
            }; 256],
        }
    }

    #[inline]
    pub(super) fn reset(&mut self) {
        self.ptrs.fill(0);
    }

    #[inline]
    pub(super) fn get(&mut self, atlas: &BlockAtlas, name: &str) -> AtlasTile {
        let ptr = name.as_ptr() as usize;
        let slot = (ptr.wrapping_mul(0x9E37_79B9_7F4A_7C15usize) >> 56) & 255;
        if self.ptrs[slot] == ptr {
            return self.tiles[slot];
        }
        let tile = atlas.get(name);
        self.ptrs[slot] = ptr;
        self.tiles[slot] = tile;
        tile
    }
}

/// Persistent 256-slot direct-mapped `(state, face, snowy) -> (AtlasTile, TintKind, arr_layer)`
/// stack cache that eliminates `face_texture_and_tint` 200-arm match, `HashMap<String, AtlasTile>`
/// SipHash lookups, AND `AtlasArrayLut::layer_for_tile` indirection on 99.9%+ of terrain faces.
pub(super) struct AtlasTileMicroCache {
    keys: [u32; 256],
    tiles: [AtlasTile; 256],
    tints: [TintKind; 256],
    arr_layers: [u16; 256],
}

const ARR_LAYER_UNRESOLVED: u16 = 0xFFFE;

impl AtlasTileMicroCache {
    #[inline]
    pub(super) fn new() -> Self {
        Self {
            keys: [0; 256],
            tiles: [AtlasTile {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
                tile_index: 0,
            }; 256],
            tints: [TintKind::None; 256],
            arr_layers: [ARR_LAYER_UNRESOLVED; 256],
        }
    }

    #[inline]
    pub(super) fn reset(&mut self) {
        self.keys.fill(0);
        self.arr_layers.fill(ARR_LAYER_UNRESOLVED);
    }

    #[inline]
    pub(super) fn get_full_cube(
        &mut self,
        atlas: &BlockAtlas,
        state: u16,
        face: Face,
        is_snowy_side: bool,
    ) -> (AtlasTile, TintKind) {
        if is_snowy_side {
            let key = 0x8000_0001u32;
            let slot = (key.wrapping_mul(0x9E37_79B1) >> 24) as usize;
            if self.keys[slot] == key {
                return (self.tiles[slot], TintKind::None);
            }
            let tile = atlas.get("grass_side_snowed");
            self.keys[slot] = key;
            self.tiles[slot] = tile;
            self.tints[slot] = TintKind::None;
            self.arr_layers[slot] = ARR_LAYER_UNRESOLVED;
            return (tile, TintKind::None);
        }
        let key = ((state as u32) << 4) | ((face_index(face) as u32) << 1) | 1;
        let slot = (key.wrapping_mul(0x9E37_79B1) >> 24) as usize;
        if self.keys[slot] == key {
            return (self.tiles[slot], self.tints[slot]);
        }
        let (tex_name, tint_kind) = face_texture_and_tint(state, face);
        let tile = atlas.get(tex_name);
        self.keys[slot] = key;
        self.tiles[slot] = tile;
        self.tints[slot] = tint_kind;
        self.arr_layers[slot] = ARR_LAYER_UNRESOLVED;
        (tile, tint_kind)
    }

    #[inline(always)]
    pub(super) fn get_full_cube_with_layer(
        &mut self,
        atlas: &BlockAtlas,
        atlas_lut: Option<&super::AtlasArrayLut>,
        state: u16,
        face: Face,
        is_snowy_side: bool,
    ) -> (AtlasTile, TintKind, u16) {
        let key = if is_snowy_side {
            0x8000_0001u32
        } else {
            ((state as u32) << 4) | ((face_index(face) as u32) << 1) | 1
        };
        let slot = (key.wrapping_mul(0x9E37_79B1) >> 24) as usize;
        if self.keys[slot] == key {
            let mut layer = self.arr_layers[slot];
            if layer == ARR_LAYER_UNRESOLVED {
                if let Some(lut) = atlas_lut {
                    layer = lut.layer_for_tile(self.tiles[slot].tile_index);
                    self.arr_layers[slot] = layer;
                } else {
                    layer = u16::MAX;
                }
            }
            return (self.tiles[slot], self.tints[slot], layer);
        }
        let (tile, tint_kind) = if is_snowy_side {
            (atlas.get("grass_side_snowed"), TintKind::None)
        } else {
            let (tex_name, tk) = face_texture_and_tint(state, face);
            (atlas.get(tex_name), tk)
        };
        let layer = if let Some(lut) = atlas_lut {
            let l = lut.layer_for_tile(tile.tile_index);
            self.arr_layers[slot] = l;
            l
        } else {
            self.arr_layers[slot] = ARR_LAYER_UNRESOLVED;
            u16::MAX
        };
        self.keys[slot] = key;
        self.tiles[slot] = tile;
        self.tints[slot] = tint_kind;
        (tile, tint_kind, layer)
    }
}

/// Generation-tagged O(1)-reset per-chunk `(lx, lz)` lazy cache for 3×3 biome tints (grass,
/// foliage, water) + `18×18` padded biome & `temperature_noise_1234` caches + uniform-biome
/// O(1) chunk fast-path (eliminates 13.3 KB per-chunk `memset`, 2,304 `nh.get_biome` calls,
/// and 11×–14× redundant SimplexNoise evaluations!).
pub(super) struct ChunkBiomeCache {
    gen_id: u32,
    biome_grid_gen: u32,
    /// Cached `18×18` padded biome IDs (`(lz + 1) * 18 + (lx + 1)`), lazily filled on first tint.
    padded_biomes: [u8; 324],
    /// `Some(b)` when all 324 padded biome cells share biome `b` (and `!matches!(b, 6 | 134)`).
    uniform_biome: Option<u8>,
    /// Chunk-wide cached `(gen_id, has_colormaps, rgb)` when `uniform_biome.is_some()` & `wy <= 64`.
    uniform_grass_low: (u32, bool, [f32; 3]),
    uniform_foliage_low: (u32, bool, [f32; 3]),
    uniform_water: (u32, [f32; 3]),
    /// Cached `(gen_id, wy_key, rgb)` per `(lz << 4) | lx`; `wy_key = 0` means `wy <= 64`.
    grass: [(u32, i16, [f32; 3]); 256],
    foliage: [(u32, i16, [f32; 3]); 256],
    water: [(u32, [f32; 3]); 256],
    /// Lazy cached `(gen_id, temperature_noise_1234(sx / 8.0, sz / 8.0) * 4.0)` for `(px, pz) in 0..18`.
    temp_noise: [(u32, f32); 324],
    base_x: i32,
    base_z: i32,
}

impl ChunkBiomeCache {
    pub(super) fn new() -> Self {
        Self {
            gen_id: 0,
            biome_grid_gen: 0,
            padded_biomes: [1; 324],
            uniform_biome: None,
            uniform_grass_low: (0, false, [1.0; 3]),
            uniform_foliage_low: (0, false, [1.0; 3]),
            uniform_water: (0, [1.0; 3]),
            grass: [(0, -1, [1.0; 3]); 256],
            foliage: [(0, -1, [1.0; 3]); 256],
            water: [(0, [1.0; 3]); 256],
            temp_noise: [(0, 0.0); 324],
            base_x: 0,
            base_z: 0,
        }
    }

    #[inline]
    pub(super) fn reset(&mut self) {
        self.gen_id = self.gen_id.wrapping_add(1);
        if self.gen_id == 0 {
            self.gen_id = 1;
            self.biome_grid_gen = 0;
            self.uniform_grass_low.0 = 0;
            self.uniform_foliage_low.0 = 0;
            self.uniform_water.0 = 0;
            self.grass.fill((0, -1, [1.0; 3]));
            self.foliage.fill((0, -1, [1.0; 3]));
            self.water.fill((0, [1.0; 3]));
            self.temp_noise.fill((0, 0.0));
        }
    }

    #[inline]
    pub(super) fn set_chunk_origin(&mut self, base_x: i32, base_z: i32) {
        self.base_x = base_x;
        self.base_z = base_z;
    }

    #[inline]
    fn ensure_biome_grid(&mut self, nh: &ChunkNeighborhood<'_>) {
        if self.biome_grid_gen == self.gen_id {
            return;
        }
        self.biome_grid_gen = self.gen_id;
        // Fill 18×18 padded biome grid directly from the 9 chunk columns (`None => 1` Plains).
        let center_b = nh.cols[4].map(|c| &c.biomes);
        let b0 = center_b.map_or(1, |b| b[0]);
        let mut all_same = true;
        // Center 16×16
        if let Some(cb) = center_b {
            for lz in 0..16usize {
                let src = &cb[lz * 16..lz * 16 + 16];
                let dst = &mut self.padded_biomes[(lz + 1) * 18 + 1..(lz + 1) * 18 + 17];
                dst.copy_from_slice(src);
                if all_same && src.iter().any(|&b| b != b0) {
                    all_same = false;
                }
            }
        } else {
            for lz in 0..16usize {
                self.padded_biomes[(lz + 1) * 18 + 1..(lz + 1) * 18 + 17].fill(1);
            }
            if b0 != 1 {
                all_same = false;
            }
        }
        // North edge (`pz = 0`, `cols[1]` `lz = 15`) & South edge (`pz = 17`, `cols[7]` `lz = 0`)
        for (pz, col_idx, lz_src) in [(0usize, 1usize, 15usize), (17usize, 7usize, 0usize)] {
            let dst = &mut self.padded_biomes[pz * 18 + 1..pz * 18 + 17];
            if let Some(nc) = nh.cols[col_idx] {
                let src = &nc.biomes[lz_src * 16..lz_src * 16 + 16];
                dst.copy_from_slice(src);
                if all_same && src.iter().any(|&b| b != b0) {
                    all_same = false;
                }
            } else {
                dst.fill(1);
                if b0 != 1 {
                    all_same = false;
                }
            }
        }
        // West edge (`px = 0`, `cols[3]` `lx = 15`) & East edge (`px = 17`, `cols[5]` `lx = 0`)
        for (px, col_idx, lx_src) in [(0usize, 3usize, 15usize), (17usize, 5usize, 0usize)] {
            if let Some(nc) = nh.cols[col_idx] {
                for lz in 0..16usize {
                    let b = nc.biomes[(lz << 4) | lx_src];
                    self.padded_biomes[(lz + 1) * 18 + px] = b;
                    if b != b0 {
                        all_same = false;
                    }
                }
            } else {
                for lz in 0..16usize {
                    self.padded_biomes[(lz + 1) * 18 + px] = 1;
                }
                if b0 != 1 {
                    all_same = false;
                }
            }
        }
        // 4 diagonal corners: NW (0,0), NE (17,0), SW (0,17), SE (17,17)
        let corners = [
            (0usize, nh.cols[0].map_or(1, |c| c.biomes[255])),
            (17usize, nh.cols[2].map_or(1, |c| c.biomes[240])),
            (17 * 18, nh.cols[6].map_or(1, |c| c.biomes[15])),
            (17 * 18 + 17, nh.cols[8].map_or(1, |c| c.biomes[0])),
        ];
        for (idx, b) in corners {
            self.padded_biomes[idx] = b;
            if b != b0 {
                all_same = false;
            }
        }
        self.uniform_biome = if all_same && !matches!(b0, 6 | 134) {
            Some(b0)
        } else {
            None
        };
    }

    #[inline(always)]
    fn sum_9_exact(c: [f32; 3]) -> [f32; 3] {
        // Exact 9-step sequential f32 summation matching `compute_3x3_tint` bit-for-bit!
        let mut r = 0.0_f32;
        let mut g = 0.0_f32;
        let mut b = 0.0_f32;
        for _ in 0..9 {
            r += c[0];
            g += c[1];
            b += c[2];
        }
        let inv = 1.0 / 9.0;
        [r * inv, g * inv, b * inv]
    }

    #[inline]
    fn temp_noise_scaled(&mut self, sx: i32, sz: i32) -> f32 {
        let px = sx - self.base_x + 1;
        let pz = sz - self.base_z + 1;
        if (px as u32) < 18 && (pz as u32) < 18 {
            let idx = (pz as usize) * 18 + (px as usize);
            let cached = self.temp_noise[idx];
            if cached.0 == self.gen_id {
                return cached.1;
            }
            let val = (temperature_noise_1234(sx as f64 / 8.0, sz as f64 / 8.0) * 4.0) as f32;
            self.temp_noise[idx] = (self.gen_id, val);
            val
        } else {
            (temperature_noise_1234(sx as f64 / 8.0, sz as f64 / 8.0) * 4.0) as f32
        }
    }

    #[inline]
    fn compute_3x3_tint(
        &mut self,
        nh: &ChunkNeighborhood<'_>,
        wx: i32,
        wy: i32,
        wz: i32,
        tint: TintKind,
        colormaps: Option<&BiomeColormapBuffers>,
    ) -> [f32; 3] {
        self.ensure_biome_grid(nh);
        let mut r_sum = 0.0_f32;
        let mut g_sum = 0.0_f32;
        let mut b_sum = 0.0_f32;
        let rel_x = wx - self.base_x + 1;
        let rel_z = wz - self.base_z + 1;
        let in_pad = (rel_x as u32) >= 1 && (rel_x as u32) <= 16 && (rel_z as u32) >= 1 && (rel_z as u32) <= 16;
        for dz in -1i32..=1 {
            for dx in -1i32..=1 {
                let sx = wx + dx;
                let sz = wz + dz;
                let biome_id = if in_pad {
                    self.padded_biomes[((rel_z + dz) as usize) * 18 + ((rel_x + dx) as usize)]
                } else {
                    nh.get_biome(sx, sz)
                };
                let c = match tint {
                    TintKind::None => [1.0, 1.0, 1.0],
                    TintKind::Water => biome_tint_rgb_189(biome_id, TintKind::Water),
                    TintKind::Grass => match biome_id {
                        6 | 134 => hex_to_rgb(swamp_grass_hex_189(sx, sz)),
                        37 | 38 | 39 | 165 | 166 | 167 => hex_to_rgb(0x90_81_4D),
                        29 | 157 => {
                            let base_hex = if let Some(cm) = colormaps
                                && cm.grass_rgba.len() >= 256 * 256 * 4
                            {
                                let climate = biome_climate_189(biome_id);
                                let temp = if wy > 64 {
                                    let var2 = self.temp_noise_scaled(sx, sz);
                                    climate.temperature - (var2 + wy as f32 - 64.0) * 0.05 / 30.0
                                } else {
                                    climate.temperature
                                };
                                rgb_to_hex(sample_colormap_256(&cm.grass_rgba, temp, climate.rainfall))
                            } else {
                                biome_tint_hex_189(4, TintKind::Grass)
                            };
                            hex_to_rgb(((base_hex & 0xFE_FE_FE) + 0x28_34_0A) >> 1)
                        }
                        _ => {
                            if let Some(cm) = colormaps
                                && cm.grass_rgba.len() >= 256 * 256 * 4
                            {
                                let climate = biome_climate_189(biome_id);
                                let temp = if wy > 64 {
                                    let var2 = self.temp_noise_scaled(sx, sz);
                                    climate.temperature - (var2 + wy as f32 - 64.0) * 0.05 / 30.0
                                } else {
                                    climate.temperature
                                };
                                sample_colormap_256(&cm.grass_rgba, temp, climate.rainfall)
                            } else {
                                biome_tint_rgb_189(biome_id, TintKind::Grass)
                            }
                        }
                    },
                    TintKind::Foliage => match biome_id {
                        6 | 134 => hex_to_rgb(0x6A_70_39),
                        37 | 38 | 39 | 165 | 166 | 167 => hex_to_rgb(0x9E_81_4D),
                        _ => {
                            if let Some(cm) = colormaps
                                && cm.foliage_rgba.len() >= 256 * 256 * 4
                            {
                                let climate = biome_climate_189(biome_id);
                                let temp = if wy > 64 {
                                    let var2 = self.temp_noise_scaled(sx, sz);
                                    climate.temperature - (var2 + wy as f32 - 64.0) * 0.05 / 30.0
                                } else {
                                    climate.temperature
                                };
                                sample_colormap_256(&cm.foliage_rgba, temp, climate.rainfall)
                            } else {
                                biome_tint_rgb_189(biome_id, TintKind::Foliage)
                            }
                        }
                    },
                };
                r_sum += c[0];
                g_sum += c[1];
                b_sum += c[2];
            }
        }
        let inv = 1.0 / 9.0;
        [r_sum * inv, g_sum * inv, b_sum * inv]
    }

    #[inline]
    pub(super) fn get_block_tint(
        &mut self,
        nh: &ChunkNeighborhood<'_>,
        lx: usize,
        lz: usize,
        wx: i32,
        wy: i32,
        wz: i32,
        state: u16,
        tint: TintKind,
        colormaps: Option<&BiomeColormapBuffers>,
    ) -> [f32; 3] {
        if matches!(tint, TintKind::None) {
            return [1.0, 1.0, 1.0];
        }
        if let Some(fixed) = fixed_block_tint_rgb(state) {
            return fixed;
        }
        let id = blocks::block_id(state);
        if id == 55 {
            return redstone_wire_tint(blocks::meta(state));
        }
        if matches!(tint, TintKind::Foliage) && id == 18 {
            match blocks::meta(state) & 3 {
                1 => return [0x61 as f32 / 255.0, 0x99 as f32 / 255.0, 0x61 as f32 / 255.0],
                2 => return [0x80 as f32 / 255.0, 0xA7 as f32 / 255.0, 0x55 as f32 / 255.0],
                _ => {}
            }
        }
        let idx = (lz << 4) | lx;
        let wy_key: i16 = if wy <= 64 || colormaps.is_none() {
            0
        } else {
            wy as i16
        };
        let gid = self.gen_id;
        let has_cm = colormaps.is_some();
        match tint {
            TintKind::None => [1.0, 1.0, 1.0],
            TintKind::Grass => {
                if wy_key == 0
                    && self.uniform_grass_low.0 == gid
                    && self.uniform_grass_low.1 == has_cm
                {
                    return self.uniform_grass_low.2;
                }
                if self.grass[idx].0 == gid && self.grass[idx].1 == wy_key {
                    return self.grass[idx].2;
                }
                self.ensure_biome_grid(nh);
                if wy_key == 0 && let Some(b0) = self.uniform_biome {
                    let single = match b0 {
                        37 | 38 | 39 | 165 | 166 | 167 => hex_to_rgb(0x90_81_4D),
                        29 | 157 => {
                            let base_hex = if let Some(cm) = colormaps
                                && cm.grass_rgba.len() >= 256 * 256 * 4
                            {
                                let climate = biome_climate_189(b0);
                                rgb_to_hex(sample_colormap_256(
                                    &cm.grass_rgba,
                                    climate.temperature,
                                    climate.rainfall,
                                ))
                            } else {
                                biome_tint_hex_189(4, TintKind::Grass)
                            };
                            hex_to_rgb(((base_hex & 0xFE_FE_FE) + 0x28_34_0A) >> 1)
                        }
                        _ => {
                            if let Some(cm) = colormaps
                                && cm.grass_rgba.len() >= 256 * 256 * 4
                            {
                                let climate = biome_climate_189(b0);
                                sample_colormap_256(
                                    &cm.grass_rgba,
                                    climate.temperature,
                                    climate.rainfall,
                                )
                            } else {
                                biome_tint_rgb_189(b0, TintKind::Grass)
                            }
                        }
                    };
                    let rgb = Self::sum_9_exact(single);
                    self.uniform_grass_low = (gid, has_cm, rgb);
                    return rgb;
                }
                let rgb = self.compute_3x3_tint(nh, wx, wy, wz, TintKind::Grass, colormaps);
                self.grass[idx] = (gid, wy_key, rgb);
                rgb
            }
            TintKind::Foliage => {
                if wy_key == 0
                    && self.uniform_foliage_low.0 == gid
                    && self.uniform_foliage_low.1 == has_cm
                {
                    return self.uniform_foliage_low.2;
                }
                if self.foliage[idx].0 == gid && self.foliage[idx].1 == wy_key {
                    return self.foliage[idx].2;
                }
                self.ensure_biome_grid(nh);
                if wy_key == 0 && let Some(b0) = self.uniform_biome {
                    let single = match b0 {
                        37 | 38 | 39 | 165 | 166 | 167 => hex_to_rgb(0x9E_81_4D),
                        _ => {
                            if let Some(cm) = colormaps
                                && cm.foliage_rgba.len() >= 256 * 256 * 4
                            {
                                let climate = biome_climate_189(b0);
                                sample_colormap_256(
                                    &cm.foliage_rgba,
                                    climate.temperature,
                                    climate.rainfall,
                                )
                            } else {
                                biome_tint_rgb_189(b0, TintKind::Foliage)
                            }
                        }
                    };
                    let rgb = Self::sum_9_exact(single);
                    self.uniform_foliage_low = (gid, has_cm, rgb);
                    return rgb;
                }
                let rgb = self.compute_3x3_tint(nh, wx, wy, wz, TintKind::Foliage, colormaps);
                self.foliage[idx] = (gid, wy_key, rgb);
                rgb
            }
            TintKind::Water => {
                if self.uniform_water.0 == gid {
                    return self.uniform_water.1;
                }
                if self.water[idx].0 == gid {
                    return self.water[idx].1;
                }
                self.ensure_biome_grid(nh);
                if let Some(b0) = self.uniform_biome {
                    let rgb = Self::sum_9_exact(biome_tint_rgb_189(b0, TintKind::Water));
                    self.uniform_water = (gid, rgb);
                    return rgb;
                }
                let rgb = self.compute_3x3_tint(nh, wx, 64, wz, TintKind::Water, colormaps);
                self.water[idx] = (gid, rgb);
                rgb
            }
        }
    }

    #[inline]
    pub(super) fn get_water_tint(
        &mut self,
        nh: &ChunkNeighborhood<'_>,
        lx: usize,
        lz: usize,
        wx: i32,
        wz: i32,
    ) -> [f32; 3] {
        let gid = self.gen_id;
        if self.uniform_water.0 == gid {
            return self.uniform_water.1;
        }
        let idx = (lz << 4) | lx;
        if self.water[idx].0 == gid {
            return self.water[idx].1;
        }
        self.ensure_biome_grid(nh);
        if let Some(b0) = self.uniform_biome {
            let rgb = Self::sum_9_exact(biome_tint_rgb_189(b0, TintKind::Water));
            self.uniform_water = (gid, rgb);
            return rgb;
        }
        let rgb = self.compute_3x3_tint(nh, wx, 64, wz, TintKind::Water, None);
        self.water[idx] = (gid, rgb);
        rgb
    }
}

/// Exact vanilla 1.8.9 `BlockRedstoneWire.colorMultiplier` power-level RGB tint (`meta & 0xF` in `0..=15`).
#[inline]
pub fn redstone_wire_tint(meta: u8) -> [f32; 3] {
    let power = meta & 0xF;
    let f = power as f32 / 15.0;
    let r = if power == 0 { 0.3 } else { f * 0.6 + 0.4 };
    let g = (f * f * 0.7 - 0.5).max(0.0);
    let b = (f * f * 0.6 - 0.7).max(0.0);
    [r, g, b]
}

/// Vanilla 1.8.9 `BiomeGenBase` climate parameters `(temperature, rainfall)` used to sample
/// `assets/minecraft/textures/colormap/grass.png` and `foliage.png`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiomeClimate {
    pub temperature: f32,
    pub rainfall: f32,
}

/// All 61 official vanilla Minecraft 1.8.9 biome IDs (`0..=39` base biomes and `129..=167` mutated
/// variants from `net.minecraft.world.biome.BiomeGenBase`), sourced from [`valkyria_world::biomes`].
pub use valkyria_world::biomes::VANILLA_189_BIOME_IDS;

/// Exact vanilla Minecraft 1.8.9 `BiomeGenBase` `(temperature, rainfall)` table for all 61
/// official biome IDs (`0..=167`, defaulting unknown IDs to Plains `(0.8, 0.4)`), sourced from
/// the shared [`valkyria_core::biomes::biome`] registry.
#[inline]
pub const fn biome_climate_189(biome_id: u8) -> BiomeClimate {
    let info = valkyria_core::biomes::biome(biome_id);
    BiomeClimate {
        temperature: info.temperature,
        rainfall: info.rainfall,
    }
}

/// Sample a 256×256 vanilla 1.8.9 `grass.png` or `foliage.png` RGBA8 colormap buffer using exact
/// `ColorizerGrass.getGrassColor` / `ColorizerFoliage.getFoliageColor` coordinates.
pub fn sample_colormap_256(rgba: &[u8], temperature: f32, rainfall: f32) -> [f32; 3] {
    if rgba.len() < 256 * 256 * 4 {
        return [1.0, 1.0, 1.0];
    }
    let t = temperature.clamp(0.0, 1.0);
    let r = rainfall.clamp(0.0, 1.0) * t;
    let x = (((1.0 - t) * 255.0) as usize).min(255);
    let y = (((1.0 - r) * 255.0) as usize).min(255);
    let idx = (y * 256 + x) * 4;
    [
        rgba[idx] as f32 / 255.0,
        rgba[idx + 1] as f32 / 255.0,
        rgba[idx + 2] as f32 / 255.0,
    ]
}

/// Exact vanilla Minecraft 1.8.9 `grass.png` / `foliage.png` + biome-override tint (`0xRRGGBB`)
/// for every official 1.8.9 biome ID (`0..=167`), sourced from [`valkyria_world::biomes::BiomeInfo`].
#[inline]
pub const fn biome_tint_hex_189(biome_id: u8, tint: TintKind) -> u32 {
    use valkyria_world::biomes::BiomeInfo;
    match tint {
        TintKind::None => 0xFF_FF_FF,
        TintKind::Water => BiomeInfo::water_tint_hex_for(biome_id),
        TintKind::Grass => BiomeInfo::grass_tint_hex_for(biome_id),
        TintKind::Foliage => BiomeInfo::foliage_tint_hex_for(biome_id),
    }
}

/// Optional 256×256 vanilla 1.8.9 `grass.png` and `foliage.png` RGBA8 colormaps
/// (`assets/minecraft/textures/colormap/{grass,foliage}.png`).
#[derive(Debug, Clone)]
pub struct BiomeColormapBuffers {
    pub grass_rgba: Vec<u8>,
    pub foliage_rgba: Vec<u8>,
}

static SWAMP_GRASS_NOISE: std::sync::OnceLock<valkyria_core::SimplexNoise2d> =
    std::sync::OnceLock::new();
static TEMPERATURE_NOISE: std::sync::OnceLock<valkyria_core::SimplexNoise2d> =
    std::sync::OnceLock::new();

/// Exact vanilla 1.8.9 `BiomeGenSwamp.getGrassColorAtPos`: 2D simplex dither at `(wx * 0.0225, wz * 0.0225)`
/// selecting `0x4C763C` (`5011004`) when noise `< -0.1` else `0x6A7039` (`6975545`).
#[inline]
pub fn swamp_grass_hex_189(wx: i32, wz: i32) -> u32 {
    let noise = SWAMP_GRASS_NOISE.get_or_init(|| valkyria_core::SimplexNoise2d::new(2345));
    if noise.sample_2d(wx as f64 * 0.0225, wz as f64 * 0.0225) < -0.1 {
        0x4C_76_3C
    } else {
        0x6A_70_39
    }
}

/// Exact vanilla 1.8.9 `BiomeGenBase.temperatureNoise` 1-octave 2D simplex sample
/// (`NoiseGeneratorPerlin(new Random(1234L), 1)`).
#[inline]
pub fn temperature_noise_1234(x: f64, z: f64) -> f64 {
    let noise = TEMPERATURE_NOISE.get_or_init(|| valkyria_core::SimplexNoise2d::new(1234));
    noise.sample_2d(x, z)
}

/// Exact vanilla 1.8.9 `BiomeGenBase.getFloatTemperature(BlockPos)` (`BiomeGenBase.java:408-415`):
/// for `wy > 64`, adds the 2D `temperatureNoise` wobble `var2 = temperature_noise_1234(wx / 8.0, wz / 8.0) * 4.0`
/// and returns `base_temp - (var2 + wy - 64.0) * 0.05 / 30.0` so mountain foliage/grass/snow lines
/// undulate organically (`±~4` blocks) instead of forming ruler-flat horizontal stripes.
#[inline]
pub fn altitude_adjusted_temperature_189_at(base_temp: f32, wx: i32, wy: i32, wz: i32) -> f32 {
    if wy > 64 {
        let var2 = (temperature_noise_1234(wx as f64 / 8.0, wz as f64 / 8.0) * 4.0) as f32;
        valkyria_core::biomes::temperature_with_noise(base_temp, wy, var2)
    } else {
        base_temp
    }
}

#[inline]
const fn hex_to_rgb(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    ]
}

#[inline]
fn rgb_to_hex(rgb: [f32; 3]) -> u32 {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 16) | (g << 8) | b
}

/// Single-biome normalized RGB color from [`biome_tint_hex_189`].
#[inline]
pub const fn biome_tint_rgb_189(biome_id: u8, tint: TintKind) -> [f32; 3] {
    hex_to_rgb(biome_tint_hex_189(biome_id, tint))
}

#[inline]
fn single_biome_tint_rgb_189(
    biome_id: u8,
    wx: i32,
    wy: i32,
    wz: i32,
    tint: TintKind,
    colormaps: Option<&BiomeColormapBuffers>,
) -> [f32; 3] {
    match tint {
        TintKind::None => [1.0, 1.0, 1.0],
        TintKind::Water => biome_tint_rgb_189(biome_id, TintKind::Water),
        TintKind::Grass => match biome_id {
            6 | 134 => hex_to_rgb(swamp_grass_hex_189(wx, wz)),
            37 | 38 | 39 | 165 | 166 | 167 => hex_to_rgb(0x90_81_4D),
            29 | 157 => {
                let base_hex = if let Some(cm) = colormaps
                    && cm.grass_rgba.len() >= 256 * 256 * 4
                {
                    let climate = biome_climate_189(biome_id);
                    let temp = altitude_adjusted_temperature_189_at(climate.temperature, wx, wy, wz);
                    rgb_to_hex(sample_colormap_256(&cm.grass_rgba, temp, climate.rainfall))
                } else {
                    biome_tint_hex_189(4, TintKind::Grass)
                };
                hex_to_rgb(((base_hex & 0xFE_FE_FE) + 0x28_34_0A) >> 1)
            }
            _ => {
                if let Some(cm) = colormaps
                    && cm.grass_rgba.len() >= 256 * 256 * 4
                {
                    let climate = biome_climate_189(biome_id);
                    let temp = altitude_adjusted_temperature_189_at(climate.temperature, wx, wy, wz);
                    sample_colormap_256(&cm.grass_rgba, temp, climate.rainfall)
                } else {
                    biome_tint_rgb_189(biome_id, TintKind::Grass)
                }
            }
        },
        TintKind::Foliage => match biome_id {
            6 | 134 => hex_to_rgb(0x6A_70_39),
            37 | 38 | 39 | 165 | 166 | 167 => hex_to_rgb(0x9E_81_4D),
            _ => {
                if let Some(cm) = colormaps
                    && cm.foliage_rgba.len() >= 256 * 256 * 4
                {
                    let climate = biome_climate_189(biome_id);
                    let temp = altitude_adjusted_temperature_189_at(climate.temperature, wx, wy, wz);
                    sample_colormap_256(&cm.foliage_rgba, temp, climate.rainfall)
                } else {
                    biome_tint_rgb_189(biome_id, TintKind::Foliage)
                }
            }
        },
    }
}

/// Exact vanilla 1.8.9 3×3 `BiomeColorHelper` tint average over `(wx-1..=wx+1, wz-1..=wz+1)` at
/// altitude `wy`, sampling `grass.png` / `foliage.png` via [`sample_colormap_256`] when `colormaps`
/// is provided (falling back to [`biome_tint_hex_189`] when `None`), with altitude temperature
/// cooling (`BiomeGenBase.getFloatTemperature`) and Swampland 2D Perlin grass dither (`BiomeGenSwamp`).
pub fn compute_biome_tint_189_at<S: SmoothLightSource>(
    src: &S,
    wx: i32,
    wy: i32,
    wz: i32,
    tint: TintKind,
    colormaps: Option<&BiomeColormapBuffers>,
) -> [f32; 3] {
    if matches!(tint, TintKind::None) {
        return [1.0, 1.0, 1.0];
    }
    let mut r_sum = 0.0_f32;
    let mut g_sum = 0.0_f32;
    let mut b_sum = 0.0_f32;
    for dz in -1i32..=1 {
        for dx in -1i32..=1 {
            let sx = wx + dx;
            let sz = wz + dz;
            let c = single_biome_tint_rgb_189(
                src.get_biome_id(sx, sz),
                sx,
                wy,
                sz,
                tint,
                colormaps,
            );
            r_sum += c[0];
            g_sum += c[1];
            b_sum += c[2];
        }
    }
    let inv = 1.0 / 9.0;
    [r_sum * inv, g_sum * inv, b_sum * inv]
}

/// Exact vanilla 1.8.9 3×3 `BiomeColorHelper` tint average over `(wx-1..=wx+1, wz-1..=wz+1)`
/// using the full 61-biome [`biome_tint_hex_189`] colormap table + Swampland 2D Perlin dither.
pub fn compute_biome_tint_189_with<S: SmoothLightSource>(
    src: &S,
    wx: i32,
    wz: i32,
    tint: TintKind,
) -> [f32; 3] {
    compute_biome_tint_189_at(src, wx, 64, wz, tint, None)
}
