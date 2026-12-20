//! BiomeDecorator.genDecorations from flowers through cacti. Each attempted
//! generator consumes the same population stream, including rejected sites.
use super::*;
use crate::interactions::is_material_solid;
use gen_blocks::*;

mod light;
pub(super) use light::{LightEdits, SkyHistory};

#[cfg(test)]
mod parity;

const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

impl Patch<'_> {
    pub(super) fn flora(&mut self, rng: &mut WorldGenRng, biome: u8) {
        use biomes::*;
        if biome == SKY {
            return; // BiomeEndDecorator has its own genDecorations.
        }
        let info = biome_info(biome);
        let (flowers, grass) = match biome {
            PLAINS | SUNFLOWER_PLAINS if self.flower_noise(8, 8, 200.0) < -0.8 => (15, 5),
            // These constructors retain the default flower and grass attempts.
            // Sand or water usually rejects the individual placements.
            DESERT | DESERT_HILLS | DESERT_M | BEACH | STONE_BEACH | COLD_BEACH | OCEAN
            | FROZEN_OCEAN | DEEP_OCEAN | HELL => (2, 1),
            MESA | MESA_PLATEAU_F | MESA_PLATEAU | MESA_BRYCE | MESA_PLATEAU_F_M
            | MESA_PLATEAU_M => (0, 1),
            _ => (info.flowers_per_chunk, info.grass_per_chunk),
        };
        let swamp = matches!(biome, SWAMPLAND | SWAMPLAND_M);
        let mushrooms = match biome {
            SWAMPLAND | SWAMPLAND_M => 8,
            MEGA_TAIGA | MEGA_TAIGA_HILLS | MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M => 3,
            TAIGA
            | TAIGA_HILLS
            | COLD_TAIGA
            | COLD_TAIGA_HILLS
            | TAIGA_M
            | COLD_TAIGA_M
            | MUSHROOM_ISLAND
            | MUSHROOM_ISLAND_SHORE => 1,
            _ => 0,
        };

        for _ in 0..flowers {
            let x = rng.next_int(16) + 8;
            let z = rng.next_int(16) + 8;
            let y = rng.next_int(self.height(x, z) + 32);
            let block = self.flower_type(rng, biome, x, z);
            self.scatter_flora(rng, [x, y, z], block);
        }
        for _ in 0..grass {
            if let Some(pos) = self.flora_position(rng) {
                // BiomeGenMutated usually reuses the base decorator, but
                // picks grass and flowers via its own BiomeGenBase methods.
                let fern = match biome {
                    TAIGA
                    | TAIGA_HILLS
                    | COLD_TAIGA
                    | COLD_TAIGA_HILLS
                    | MEGA_TAIGA
                    | MEGA_TAIGA_HILLS
                    | MEGA_SPRUCE_TAIGA
                    | REDWOOD_TAIGA_HILLS_M => rng.next_int(5) > 0,
                    JUNGLE | JUNGLE_HILLS | JUNGLE_EDGE => rng.next_int(4) == 0,
                    _ => false,
                };
                self.scatter_flora(rng, pos, if fern { FERN } else { TALL_GRASS });
            }
        }
        for _ in 0..info.dead_bush_per_chunk {
            self.scatter_at_random_height(rng, DEAD_BUSH);
        }
        if swamp {
            for _ in 0..4 {
                self.scatter_at_random_height(rng, WATERLILY);
            }
        }
        for _ in 0..mushrooms {
            if rng.next_int(4) == 0 {
                let x = rng.next_int(16) + 8;
                let z = rng.next_int(16) + 8;
                self.scatter_flora(rng, [x, self.height(x, z), z], BROWN_MUSHROOM);
            }
            if rng.next_int(8) == 0 {
                self.scatter_at_random_height(rng, RED_MUSHROOM);
            }
        }
        if rng.next_int(4) == 0 {
            self.scatter_at_random_height(rng, BROWN_MUSHROOM);
        }
        if rng.next_int(8) == 0 {
            self.scatter_at_random_height(rng, RED_MUSHROOM);
        }
        for _ in 0..info.reeds_per_chunk + 10 {
            if let Some(pos) = self.flora_position(rng) {
                self.scatter_reeds(rng, pos);
            }
        }
        if rng.next_int(32) == 0 {
            self.scatter_at_random_height(rng, PUMPKIN);
        }
        for _ in 0..info.cacti_per_chunk {
            self.scatter_at_random_height(rng, CACTUS);
        }
    }

    fn flora_position(&self, rng: &mut WorldGenRng) -> Option<[i32; 3]> {
        let x = rng.next_int(16) + 8;
        let z = rng.next_int(16) + 8;
        let bound = 2 * self.height(x, z);
        (bound > 0).then(|| [x, rng.next_int(bound), z])
    }

    fn flower_noise(&self, x: i32, z: i32, scale: f64) -> f64 {
        let pos = self.input[0].chunk.pos;
        self.g.grass_color_noise.sample_2d(
            f64::from(pos.x * 16 + x) / scale,
            f64::from(pos.z * 16 + z) / scale,
        )
    }

    fn flower_type(&self, rng: &mut WorldGenRng, biome: u8, x: i32, z: i32) -> u16 {
        use biomes::*;
        match biome {
            SWAMPLAND => BLUE_ORCHID,
            FLOWER_FOREST => {
                let noise = ((1.0 + self.flower_noise(x, z, 48.0)) / 2.0).clamp(0.0, 0.9999);
                // EnumFlowerType.values(), with blue orchid replaced by poppy.
                [
                    DANDELION,
                    POPPY,
                    POPPY,
                    ALLIUM,
                    AZURE_BLUET,
                    RED_TULIP,
                    ORANGE_TULIP,
                    WHITE_TULIP,
                    PINK_TULIP,
                    OXEYE_DAISY,
                ][(noise * 10.0) as usize]
            }
            PLAINS | SUNFLOWER_PLAINS => {
                if self.flower_noise(x, z, 200.0) < -0.8 {
                    [ORANGE_TULIP, RED_TULIP, PINK_TULIP, WHITE_TULIP][rng.next_int(4) as usize]
                } else if rng.next_int(3) > 0 {
                    [POPPY, AZURE_BLUET, OXEYE_DAISY][rng.next_int(3) as usize]
                } else {
                    DANDELION
                }
            }
            _ if rng.next_int(3) > 0 => DANDELION,
            _ => POPPY,
        }
    }

    fn scatter_at_random_height(&mut self, rng: &mut WorldGenRng, block: u16) {
        if let Some(pos) = self.flora_position(rng) {
            self.scatter_flora(rng, pos, block);
        }
    }

    /// The 1.8.9 flower, grass, bush, lily, mushroom, pumpkin and cactus
    /// generators share the same six coordinate draws for every attempt.
    fn scatter_flora(&mut self, rng: &mut WorldGenRng, [x, mut y, z]: [i32; 3], block: u16) {
        let attempts = match block {
            TALL_GRASS | FERN | DEAD_BUSH => {
                y = y.min(self.max_height());
                while y > 0 && matches!(blocks::block_id(self.get(x, y, z)), 0 | 18 | 161) {
                    y -= 1;
                }
                if block == DEAD_BUSH { 4 } else { 128 }
            }
            WATERLILY => {
                y = y.min(self.max_height());
                while y > 0 && self.get(x, y - 1, z) == AIR {
                    y -= 1;
                }
                10
            }
            CACTUS => 10,
            _ => 64,
        };
        // Above all possible substrates the six power-of-two draws can be
        // skipped together. Cactus still rolls a height for every air cell.
        if block != CACTUS && y - 3 > self.max_height() {
            rng.skip_next_f64_n(attempts * 3);
            return;
        }
        for _ in 0..attempts {
            let i = x + (rng.next_int(8) - rng.next_int(8));
            let h = y + (rng.next_int(4) - rng.next_int(4));
            let j = z + (rng.next_int(8) - rng.next_int(8));
            if self.get(i, h, j) != AIR {
                continue;
            }
            let ground = self.get(i, h - 1, j);
            let id = blocks::block_id(ground);
            let state = match block {
                DEAD_BUSH if matches!(id, 3 | 12 | 159 | 172) => DEAD_BUSH,
                // WorldGenWaterlily calls canPlaceBlockAt, which tests the
                // stationary-water block type even if its level is nonzero.
                WATERLILY if id == 9 => WATERLILY,
                BROWN_MUSHROOM | RED_MUSHROOM if self.mushroom_can_stay(i, h, j, ground) => block,
                PUMPKIN if id == 2 => PUMPKIN | ((rng.next_int(4) as u16 + 2) & 3),
                CACTUS => {
                    let bound = rng.next_int(3) + 1;
                    let height = 1 + rng.next_int(bound);
                    if matches!(id, 12 | 81)
                        && !SIDES
                            .iter()
                            .any(|&(dx, dz)| is_material_solid(self.get(i + dx, h, j + dz)))
                    {
                        // WorldGenCactus tests the base position on every pass.
                        for dy in 0..height {
                            self.forest_write(i, h + dy, j, CACTUS);
                        }
                    }
                    continue;
                }
                TALL_GRASS | FERN | DANDELION | POPPY..=OXEYE_DAISY if matches!(id, 2 | 3 | 60) => {
                    block
                }
                _ => continue,
            };
            self.set(i, h, j, state);
        }
    }

    fn scatter_reeds(&mut self, rng: &mut WorldGenRng, [x, y, z]: [i32; 3]) {
        if y == 0 || y > self.max_height() {
            rng.skip_next_f64_n(40); // 20 attempts × 4 nextInt(4)
            return;
        }
        for _ in 0..20 {
            let i = x + (rng.next_int(4) - rng.next_int(4));
            let j = z + (rng.next_int(4) - rng.next_int(4));
            if self.get(i, y, j) != AIR
                || !SIDES.iter().any(|&(dx, dz)| {
                    matches!(blocks::block_id(self.get(i + dx, y - 1, j + dz)), 8 | 9)
                })
            {
                continue;
            }
            let bound = rng.next_int(3) + 1;
            let height = 2 + rng.next_int(bound);
            if matches!(blocks::block_id(self.get(i, y - 1, j)), 2 | 3 | 12 | 83) {
                for dy in 0..height {
                    self.forest_write(i, y + dy, j, REEDS);
                }
            }
        }
    }

    fn mushroom_can_stay(&self, x: i32, y: i32, z: i32, ground: u16) -> bool {
        if !(0..256).contains(&y) {
            return false;
        }
        if ground == PODZOL || ground == MYCELIUM {
            return true;
        }
        if !full_block(ground) {
            return false;
        }
        self.mushroom_shade(x, y, z)
    }

    /// A spring can illuminate or remove the substrate of an existing
    /// mushroom. BlockBush rechecks it when the liquid notifies neighbors.
    pub(super) fn check_mushroom_neighbor(&mut self, x: i32, y: i32, z: i32) {
        let ground = self.get(x, y - 1, z);
        if !self.mushroom_can_stay(x, y, z, ground) {
            self.set(x, y, z, AIR);
        }
    }
}
