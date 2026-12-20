//! Some biomes consume their decoration stream before the common ore pass.
//! The attempted placements (including failures) change every subsequent vein.
use super::*;

impl Patch<'_> {
    pub(super) fn biome_features(&mut self, rng: &mut WorldGenRng, biome: u8) {
        use biomes::*;
        use gen_blocks::*;
        match biome {
            PLAINS | SUNFLOWER_PLAINS => {
                let origin = self.input[0].chunk.pos;
                if self.g.grass_color_noise.sample_2d(
                    (origin.x * 16 + 8) as f64 / 200.0,
                    (origin.z * 16 + 8) as f64 / 200.0,
                ) >= -0.8
                {
                    self.double_plants(rng, 7, DOUBLE_PLANT_TALLGRASS);
                }
                if biome == SUNFLOWER_PLAINS {
                    self.double_plants(rng, 10, DOUBLE_PLANT_SUNFLOWER);
                }
            }
            ICE_PLAINS_SPIKES => self.ice_spikes(rng),
            SAVANNA | SAVANNA_PLATEAU => self.double_plants(rng, 7, DOUBLE_PLANT_TALLGRASS),
            TAIGA
            | TAIGA_HILLS
            | COLD_TAIGA
            | COLD_TAIGA_HILLS
            | MEGA_TAIGA
            | MEGA_TAIGA_HILLS
            | MEGA_SPRUCE_TAIGA
            | REDWOOD_TAIGA_HILLS_M => {
                if matches!(
                    biome,
                    MEGA_TAIGA | MEGA_TAIGA_HILLS | MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M
                ) {
                    self.taiga_boulders(rng);
                }
                self.double_plants(rng, 7, DOUBLE_PLANT_FERN);
            }
            FOREST | FOREST_HILLS | BIRCH_FOREST | BIRCH_FOREST_HILLS | FLOWER_FOREST
            | ROOFED_FOREST | ROOFED_FOREST_M => {
                if matches!(biome, ROOFED_FOREST | ROOFED_FOREST_M) {
                    self.roofed_forest(rng);
                }
                let count = rng.next_int(5) - 3 + if biome == FLOWER_FOREST { 2 } else { 0 };
                for _ in 0..count {
                    let flower = [
                        DOUBLE_PLANT_LILAC,
                        DOUBLE_PLANT_ROSE_BUSH,
                        DOUBLE_PLANT_PEONY,
                    ][rng.next_int(3) as usize];
                    for _ in 0..5 {
                        if self.double_plant_attempt(rng, flower) {
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn double_plants(&mut self, rng: &mut WorldGenRng, count: i32, state: u16) {
        for _ in 0..count {
            self.double_plant_attempt(rng, state);
        }
    }

    fn double_plant_attempt(&mut self, rng: &mut WorldGenRng, state: u16) -> bool {
        let x = rng.next_int(16) + 8;
        let z = rng.next_int(16) + 8;
        let y = rng.next_int(self.height(x, z) + 32);
        // All six bounds in WorldGenDoublePlant are powers of two.
        // Skip the same 384 LCG steps for attempts wholly above the terrain.
        if y > self.max_height() + 3 || y < -2 {
            rng.skip_next_f64_n(192);
            return false;
        }
        let mut placed = false;
        for _ in 0..64 {
            let u = x + rng.next_int(8) - rng.next_int(8);
            let h = y + rng.next_int(4) - rng.next_int(4);
            let w = z + rng.next_int(8) - rng.next_int(8);
            if (1..=255).contains(&h)
                && self.get(u, h, w) == 0
                && matches!(self.get(u, h - 1, w) >> 4, 2 | 3 | 60)
                && self.get(u, h + 1, w) == 0
            {
                self.set(u, h, w, state);
                self.set(u, h + 1, w, gen_blocks::DOUBLE_PLANT_UPPER | 2);
                placed = true;
            }
        }
        placed
    }
}
