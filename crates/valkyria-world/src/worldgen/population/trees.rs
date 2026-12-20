//! BiomeDecorator trees and giant mushrooms. The decorator draws the X/Z,
//! selects a generator, then queries the height of the live population window.
use super::canopy::{air_or_leaves, tree_clearance};
use super::*;

mod big_oak;
#[cfg(test)]
mod fixtures;
mod jungle;
#[cfg(test)]
mod parity;
mod taiga;
mod temperate;

const HORIZONTAL: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
const TRUNK: [(i32, i32); 4] = [(0, 0), (1, 0), (1, 1), (0, 1)];
const VINES: [(i32, i32, u16); 4] = [
    (-1, 0, gen_blocks::VINE_EAST),
    (1, 0, gen_blocks::VINE_WEST),
    (0, -1, gen_blocks::VINE_SOUTH),
    (0, 1, gen_blocks::VINE_NORTH),
];

#[derive(Debug, Clone, Copy)]
enum Species {
    Oak,
    BigOak,
    Birch,
    TallBirch,
    Pine,
    Spruce,
    MegaPine,
    MegaSpruce,
    Swamp,
    Acacia,
    Jungle(i32),
    MegaJungle,
    Shrub,
}

pub(super) fn counts(biome: u8) -> (i32, i32) {
    use biomes::*;
    match biome {
        // Roofed forests already populated the 4x4 grid in BiomeGenForest.
        ROOFED_FOREST | ROOFED_FOREST_M => (-999, 0),
        MUSHROOM_ISLAND | MUSHROOM_ISLAND_SHORE => (-100, 1),
        _ => (biome_info(biome).trees_per_chunk, 0),
    }
}

fn species(rng: &mut WorldGenRng, biome: u8) -> Species {
    use Species::*;
    use biomes::*;
    match biome {
        FOREST | FOREST_HILLS | FLOWER_FOREST => {
            if rng.next_int(5) == 0 {
                Birch
            } else {
                Oak
            }
        }
        BIRCH_FOREST | BIRCH_FOREST_HILLS => Birch,
        BIRCH_FOREST_M | BIRCH_FOREST_HILLS_M => {
            if rng.next_bool() {
                TallBirch
            } else {
                Birch
            }
        }
        SWAMPLAND | SWAMPLAND_M => Swamp,
        ICE_PLAINS | ICE_MOUNTAINS | ICE_PLAINS_SPIKES => Spruce,
        TAIGA
        | TAIGA_HILLS
        | COLD_TAIGA
        | COLD_TAIGA_HILLS
        | TAIGA_M
        | COLD_TAIGA_M
        | MEGA_TAIGA
        | MEGA_TAIGA_HILLS
        | MEGA_SPRUCE_TAIGA
        | REDWOOD_TAIGA_HILLS_M => {
            let spruce = matches!(biome, MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M);
            if (spruce || matches!(biome, MEGA_TAIGA | MEGA_TAIGA_HILLS)) && rng.next_int(3) == 0 {
                if spruce || rng.next_int(13) == 0 {
                    MegaSpruce
                } else {
                    MegaPine
                }
            } else if rng.next_int(3) == 0 {
                Pine
            } else {
                Spruce
            }
        }
        JUNGLE | JUNGLE_HILLS | JUNGLE_EDGE | JUNGLE_M | JUNGLE_EDGE_M => {
            if rng.next_int(10) == 0 {
                BigOak
            } else if rng.next_int(2) == 0 {
                Shrub
            } else if !matches!(biome, JUNGLE_EDGE | JUNGLE_EDGE_M) && rng.next_int(3) == 0 {
                MegaJungle
            } else {
                Jungle(4 + rng.next_int(7))
            }
        }
        SAVANNA | SAVANNA_PLATEAU | SAVANNA_M | SAVANNA_PLATEAU_M => {
            if rng.next_int(5) > 0 {
                Acacia
            } else {
                Oak
            }
        }
        MESA_PLATEAU_F | MESA_PLATEAU_F_M => Oak,
        EXTREME_HILLS | EXTREME_HILLS_EDGE | EXTREME_HILLS_PLUS | EXTREME_HILLS_M
        | EXTREME_HILLS_PLUS_M
            if rng.next_int(3) > 0 =>
        {
            Spruce
        }
        _ => {
            if rng.next_int(10) == 0 {
                BigOak
            } else {
                Oak
            }
        }
    }
}

impl Patch<'_> {
    pub(super) fn trees(&mut self, rng: &mut WorldGenRng, biome: u8) {
        use Species::*;
        let (trees, mushrooms) = counts(biome);
        let attempts = trees + i32::from(rng.next_int(10) == 0);
        // BiomeGenBase holds a reusable WorldGenBigTree. Retain its chosen
        // height even after a failed attempt.
        let mut oak_height = self.decorator.oak_height;
        for _ in 0..attempts {
            let x = rng.next_int(16) + 8;
            let z = rng.next_int(16) + 8;
            let tree = species(rng, biome);
            let y = self.height(x, z);
            match tree {
                Oak | Birch | TallBirch => self.forest_tree(
                    rng,
                    x,
                    y,
                    z,
                    !matches!(tree, Oak),
                    matches!(tree, TallBirch),
                ),
                BigOak => self.big_oak(rng, x, y, z, &mut oak_height),
                Pine | Spruce => self.conifer(rng, x, y, z, matches!(tree, Spruce)),
                MegaPine | MegaSpruce => self.mega_pine(rng, x, y, z, matches!(tree, MegaSpruce)),
                Acacia => self.acacia(rng, x, y, z),
                Swamp => self.swamp_oak(rng, x, y, z),
                Jungle(min_height) => self.jungle_tree(rng, x, y, z, min_height),
                MegaJungle => self.mega_jungle(rng, x, y, z),
                Shrub => self.jungle_shrub(rng, x, y, z),
            }
        }
        self.decorator.oak_height = oak_height;
        for _ in 0..mushrooms {
            let x = rng.next_int(16) + 8;
            let z = rng.next_int(16) + 8;
            let brown = *self
                .decorator
                .brown_mushroom
                .get_or_insert_with(|| rng.next_bool());
            self.huge_mushroom(rng, x, self.height(x, z), z, brown);
        }
    }

    fn huge_tree_base(&mut self, x: i32, y: i32, z: i32, h: i32) -> bool {
        if y < 2 || y + h + 1 >= 256 || !matches!(self.get(x, y - 1, z) >> 4, 2 | 3) {
            return false;
        }
        for layer in 0..=h + 1 {
            let radius = if layer == 0 { 1 } else { 2 };
            for xx in x - radius..=x + radius {
                for zz in z - radius..=z + radius {
                    if !tree_clearance(self.get(xx, y + layer, zz)) {
                        return false;
                    }
                }
            }
        }
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            self.forest_soil(x + dx, y - 1, z + dz);
        }
        true
    }

    // WorldGenHugeTrees uses the union of four circles for a 2x2 trunk
    // and a single circle for a jungle tree's branch tip.
    fn huge_crown(&mut self, [x, y, z]: [i32; 3], r: i32, wide: bool, leaves: u16) {
        let span = i32::from(wide);
        for dx in -r..=r + span {
            for dz in -r..=r + span {
                let u = dx - dx.clamp(0, span);
                let v = dz - dz.clamp(0, span);
                if u * u + v * v <= r * r && air_or_leaves(self.get(x + dx, y, z + dz)) {
                    self.forest_write(x + dx, y, z + dz, leaves);
                }
            }
        }
    }

    fn hanging_vines(&mut self, rng: &mut WorldGenRng, x: i32, top: i32, z: i32) {
        for layer in -3..=0 {
            let r = 2 - layer / 2;
            let y = top + layer;
            for xx in x - r..=x + r {
                for zz in z - r..=z + r {
                    if !matches!(self.get(xx, y, zz) >> 4, 18 | 161) {
                        continue;
                    }
                    for (dx, dz, side) in VINES {
                        if rng.next_int(4) != 0 {
                            continue;
                        }
                        for dy in 0..=4 {
                            if self.get(xx + dx, y - dy, zz + dz) != gen_blocks::AIR {
                                break;
                            }
                            self.set(xx + dx, y - dy, zz + dz, side);
                        }
                    }
                }
            }
        }
    }
}
